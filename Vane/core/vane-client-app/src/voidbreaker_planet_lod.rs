//! Seamless No-Man's-Sky-style Space-to-Planet Cube-Sphere Quadtree LOD,
//! displaced clouded orbital planets, atmospheric sky transitions, ringed gas
//! giants, and blazing star illumination for *Vane: Voidbreaker*.

use std::collections::{HashMap, HashSet};

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::ecs::system::SystemParam;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::light::atmosphere::{Falloff, PhaseFunction, ScatteringMedium, ScatteringTerm};
use bevy::light::{Atmosphere, CascadeShadowConfig, CascadeShadowConfigBuilder};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::pbr::MaterialPlugin;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use vane_physics::{VANE_GRID_CELL_EDGE_F64, VaneBigPosition, VaneCellCoord, VanePhysicsWorld};
use vane_planet::{
    CubeFace, PhysicsPatchConfig, PlanetBiome, PlanetTerrainSpec, PlanetaryPhysicsPatchStreamer,
    QuadNode, QuadtreeLodConfig, eval_surface_height_m, face_uv_to_dir, hash3_u32,
    select_lod_patches,
};
use vane_volumetrics::{
    ActiveAtmosphereBinding, CloudTopology, PlanetaryAtmosphereParams, VaneCloudsConfig,
    analytic_ring_shadow_factor, starfield_washout_factor,
};

use crate::voidbreaker_cloud_lut::{build_cloud_detail_3d_image, build_cloud_shape_3d_image};
use crate::voidbreaker_materials::{
    EntryPlasmaMaterial, PlanetOceanMaterial, PlanetOceanUniforms, PlanetTerrainMaterial,
    PlanetTerrainUniforms, StarCatalogMaterial, ThrusterPlumeMaterial, VoidbreakerSkyboxMaterial,
    VolumetricCloudMaterial, VolumetricCloudUniforms,
};
use crate::voidbreaker_play::{
    VoidbreakerArenaState, VoidbreakerCamera, VoidbreakerPlayerShip, VoidbreakerSpawnAssets,
};
use crate::voidbreaker_sector::VoidbreakerSectorState;
use crate::voidbreaker_universe::{
    CelestialBodySpec, CelestialKind, CelestialRootEntity, FAR_RENDER_LAYER_IDX, FAR_UNIT_M,
    FarCelestialProxy, NEAR_FAR_HANDOFF_M, NEAR_RENDER_LAYER_IDX, RotatingCosmeticShell,
    SkyDomeFollower, UniverseOrigin, VoidbreakerEntity, ensure_asteroid_assets,
    spawn_belt_asteroids,
};

const PATCH_GRID_RES: u32 = 21;
const SKIRT_DROP_M: f32 = 18.0;
const MAX_CHUNKS_PER_FRAME: usize = 16;
const LOD_ENTER_AGL_M: f32 = 46_000.0;
const LOD_EXIT_AGL_M: f32 = 54_000.0;

/// Directional sunlight updated continuously from the system's active star toward the player.
#[derive(Component)]
pub struct VoidbreakerSunLight;

/// Marker for the low-res orbital terrain sphere belonging to a rocky planet.
#[derive(Component)]
pub struct OrbitalPlanetMesh(pub usize);

/// Marker for a streamed high-res Cube-Sphere LOD surface terrain chunk.
#[derive(Component)]
pub struct PlanetLodChunk {
    /// Owning rocky planet `CelestialBodySpec::id`.
    pub planet_id: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct PatchKey {
    planet_id: usize,
    face: u8,
    depth: u8,
    qx: u32,
    qy: u32,
}

#[derive(Debug, Clone)]
struct RockyPlanetRenderEntry {
    root_entity: Entity,
    orbital_mesh_entity: Entity,
    terrain: PlanetTerrainSpec,
    has_ocean: bool,
    sky_day_rgb: [f32; 3],
    atmosphere_height_m: f32,
    terrain_mat: Handle<PlanetTerrainMaterial>,
    cloud_mat: Handle<VolumetricCloudMaterial>,
    ocean_mat: Option<Handle<PlanetOceanMaterial>>,
}

/// Marker for pooled procedural grass clumps, crystals, and frontier outpost structures.
#[derive(Component)]
pub struct PlanetarySurfaceProp;

/// Marker for pooled Poly Haven CC0 photogrammetry `.gltf` trees, ferns, shrubs, and boulders.
#[derive(Component)]
pub struct PlanetaryGltfProp;

#[derive(Default)]
struct SurfacePropPool {
    entities: Vec<Entity>,
    gltf_entities: Vec<Entity>,
    gltf_planet: Option<usize>,
    grass_mesh: Option<Handle<Mesh>>,
    crystal_mesh: Option<Handle<Mesh>>,
    outpost_mesh: Option<Handle<Mesh>>,
    grass_mats: Vec<Handle<StandardMaterial>>,
    crystal_mat: Option<Handle<StandardMaterial>>,
    outpost_mat: Option<Handle<StandardMaterial>>,
    last_key: Option<(usize, u8, i32, i32)>,
    last_grass_key: Option<(usize, u8, i32, i32)>,
}

impl SurfacePropPool {
    fn reset(&mut self) {
        self.entities.clear();
        self.gltf_entities.clear();
        self.gltf_planet = None;
        self.grass_mats.clear();
        self.crystal_mat = None;
        self.outpost_mat = None;
        self.last_key = None;
        self.last_grass_key = None;
    }
}

/// Manages active Cube-Sphere LOD terrain chunks, orbital sphere swapping, and live planetary materials.
#[derive(Resource, Default)]
pub struct PlanetLodManager {
    rocky_planets: HashMap<usize, RockyPlanetRenderEntry>,
    active_chunks: HashMap<PatchKey, Entity>,
    active_lod_planet: Option<usize>,
    last_physics_planet: Option<usize>,
    ring_texture: Option<Handle<Image>>,
    cloud_shape_3d: Option<Handle<Image>>,
    cloud_detail_3d: Option<Handle<Image>>,
    cloud_temporal_frame: u32,
    surface_props: SurfacePropPool,
}

impl PlanetLodManager {
    /// Clears cached handles and chunk maps when despawning or hyperjumping to a new star system.
    pub fn reset_for_system(&mut self) {
        self.rocky_planets.clear();
        self.active_chunks.clear();
        self.active_lod_planet = None;
        self.last_physics_planet = None;
        self.surface_props.reset();
    }
}

/// Registers Planet LOD resources and live custom WESL material plugins.
pub struct VanePlanetLodPlugin;

impl Plugin for VanePlanetLodPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<UniverseOrigin>()
            .init_resource::<PlanetLodManager>();
        if !app.is_plugin_added::<MaterialPlugin<PlanetTerrainMaterial>>() {
            app.add_plugins((
                MaterialPlugin::<PlanetTerrainMaterial>::default(),
                MaterialPlugin::<VolumetricCloudMaterial>::default(),
                MaterialPlugin::<PlanetOceanMaterial>::default(),
                MaterialPlugin::<EntryPlasmaMaterial>::default(),
                MaterialPlugin::<VoidbreakerSkyboxMaterial>::default(),
                MaterialPlugin::<StarCatalogMaterial>::default(),
                MaterialPlugin::<ThrusterPlumeMaterial>::default(),
                MaterialPlugin::<crate::voidbreaker_materials::HexShieldMaterial>::default(),
                MaterialPlugin::<crate::voidbreaker_materials::BlackHoleMaterial>::default(),
            ));
        }
    }
}

fn biome_ktx2_triplanar_layers(biome: PlanetBiome) -> (&'static str, &'static str, &'static str) {
    match biome {
        PlanetBiome::AridCanyon => ("red_sand", "rock_face", "rock_face_03"),
        PlanetBiome::OceanicArchipelago => ("forrest_ground_03", "rock_face", "snow_floor"),
        PlanetBiome::VolcanicBasalt => ("mud_cracked_dry_03", "rock_ground", "rock_face_03"),
        PlanetBiome::IceMoon => ("snow_floor", "rocky_terrain_03", "rock_face"),
    }
}

fn biome_ground_albedo(biome: PlanetBiome) -> Vec3 {
    match biome {
        PlanetBiome::AridCanyon => Vec3::new(0.45, 0.28, 0.18),
        PlanetBiome::OceanicArchipelago => Vec3::new(0.28, 0.34, 0.24),
        PlanetBiome::VolcanicBasalt => Vec3::new(0.16, 0.14, 0.15),
        PlanetBiome::IceMoon => Vec3::new(0.68, 0.76, 0.85),
    }
}

/// Spawns the active system's star, rocky worlds (with real Bevy `Atmosphere`, custom WESL terrain,
/// spherical raymarched volumetric clouds & animated oceans), ringed gas giants, and asteroid belts.
#[expect(
    clippy::too_many_lines,
    clippy::cast_possible_truncation,
    reason = "Spawns complete star system (blazing star, rocky planets with real Atmosphere/clouds/oceans, ringed gas giants, asteroid belts)"
)]
pub fn spawn_star_system_celestials(
    commands: &mut Commands,
    universe: &mut UniverseOrigin,
    lod: &mut PlanetLodManager,
    sector: &mut VoidbreakerSectorState,
    asset_server: &AssetServer,
    assets: &mut VoidbreakerSpawnAssets,
) {
    lod.reset_for_system();
    ensure_asteroid_assets(
        universe,
        &mut assets.meshes,
        &mut assets.materials,
        asset_server,
    );

    let earth_medium = assets
        .scattering_media
        .add(build_planetary_scattering_medium());
    let cloud_shape_3d = lod
        .cloud_shape_3d
        .get_or_insert_with(|| assets.images.add(build_cloud_shape_3d_image()))
        .clone();
    let cloud_detail_3d = lod
        .cloud_detail_3d
        .get_or_insert_with(|| assets.images.add(build_cloud_detail_3d_image()))
        .clone();
    let ring_tex = lod
        .ring_texture
        .get_or_insert_with(|| {
            assets
                .images
                .add(build_planetary_ring_image(universe.system_seed ^ 0x4196))
        })
        .clone();

    let star_light_rgb = universe
        .star()
        .and_then(|s| match s.kind {
            CelestialKind::Star { spectral } => Some(spectral.light_rgb()),
            _ => None,
        })
        .unwrap_or([1.0, 0.94, 0.85]);

    let far_layer = RenderLayers::layer(FAR_RENDER_LAYER_IDX);
    let near_layer = RenderLayers::layer(NEAR_RENDER_LAYER_IDX);
    let both_layers = RenderLayers::from_layers(&[NEAR_RENDER_LAYER_IDX, FAR_RENDER_LAYER_IDX]);
    let cam_origin_world = universe.render_origin();

    // Primary dynamic directional sunlight oriented from the active system's star across both Near & Far frustums.
    commands.spawn((
        VoidbreakerEntity,
        VoidbreakerSunLight,
        both_layers,
        DirectionalLight {
            color: Color::srgb(star_light_rgb[0], star_light_rgb[1], star_light_rgb[2]),
            illuminance: 26_000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        CascadeShadowConfig::from(CascadeShadowConfigBuilder {
            num_cascades: 3,
            minimum_distance: 1.0,
            maximum_distance: 1_500.0,
            first_cascade_far_bound: 85.0,
            ..default()
        }),
        Transform::from_rotation(Quat::from_euler(EulerRot::XYZ, -0.35, -0.45, 0.0)),
    ));

    // Ambient cosmic fill so planet night-sides remain readable without washing out deep space.
    commands.insert_resource(GlobalAmbientLight {
        color: Color::srgb(0.28, 0.42, 0.72),
        brightness: 85.0,
        affects_lightmapped_meshes: true,
    });

    for body in &universe.bodies {
        let render_pos = universe.world_to_render(body.world_pos);
        let far_pos = ((body.world_pos - cam_origin_world) / FAR_UNIT_M).as_vec3();
        let inv_far = (1.0 / FAR_UNIT_M) as f32;

        match &body.kind {
            CelestialKind::Star { spectral } => {
                let [er, eg, eb] = spectral.hdr_core_rgb();
                let [lr, lg, lb] = spectral.light_rgb();
                let far_r = body.radius_m * inv_far;
                let photosphere = assets.meshes.add(Sphere::new(far_r).mesh().uv(48, 36));
                let corona_mesh = assets
                    .meshes
                    .add(Sphere::new(far_r * 1.38).mesh().uv(36, 24));
                let photosphere_mat = assets.materials.add(StandardMaterial {
                    base_color: Color::srgb(lr, lg, lb),
                    emissive: LinearRgba::rgb(er * 1.4, eg * 1.4, eb * 1.4),
                    unlit: true,
                    ..default()
                });
                let corona_mat = assets.materials.add(StandardMaterial {
                    base_color: Color::srgba(lr, lg, lb, 0.28),
                    emissive: LinearRgba::rgb(er * 0.55, eg * 0.55, eb * 0.55),
                    alpha_mode: AlphaMode::Add,
                    cull_mode: None,
                    unlit: true,
                    ..default()
                });

                commands
                    .spawn((
                        VoidbreakerEntity,
                        FarCelestialProxy(body.id),
                        far_layer.clone(),
                        Transform::from_translation(far_pos),
                        Visibility::Visible,
                    ))
                    .with_children(|parent| {
                        parent.spawn((
                            far_layer.clone(),
                            Mesh3d(photosphere),
                            MeshMaterial3d(photosphere_mat),
                            Transform::IDENTITY,
                        ));
                        parent.spawn((
                            far_layer.clone(),
                            RotatingCosmeticShell {
                                axis: Vec3::new(0.15, 1.0, 0.08).normalize(),
                                rate: 0.018,
                            },
                            Mesh3d(corona_mesh),
                            MeshMaterial3d(corona_mat),
                            Transform::IDENTITY,
                        ));
                    });
            }
            CelestialKind::RockyPlanet {
                terrain,
                has_ocean,
                sky_day_rgb,
                atmosphere_height_m,
                cloud_opacity,
            } => {
                let orbital_mesh = assets.meshes.add(build_orbital_planet_mesh(terrain, 48));
                let cloud_base_m = 2_200.0_f32.min(*atmosphere_height_m * 0.25);
                let cloud_top_m = 7_600.0_f32.min(*atmosphere_height_m * 0.68);
                let cloud_shell_mesh = assets
                    .meshes
                    .add(Sphere::new(body.radius_m + cloud_top_m).mesh().uv(64, 42));

                let (flat_layer, cliff_layer, peak_layer) =
                    biome_ktx2_triplanar_layers(terrain.biome);
                let flat_tex: Handle<Image> =
                    asset_server.load(format!("assets/textures/biomes/{flat_layer}/albedo.ktx2"));
                let cliff_tex: Handle<Image> =
                    asset_server.load(format!("assets/textures/biomes/{cliff_layer}/albedo.ktx2"));
                let peak_tex: Handle<Image> =
                    asset_server.load(format!("assets/textures/biomes/{peak_layer}/albedo.ktx2"));
                let flat_norm_tex: Handle<Image> =
                    asset_server.load(format!("assets/textures/biomes/{flat_layer}/normal.ktx2"));
                let cliff_norm_tex: Handle<Image> =
                    asset_server.load(format!("assets/textures/biomes/{cliff_layer}/normal.ktx2"));
                let flat_ormh_tex: Handle<Image> =
                    asset_server.load(format!("assets/textures/biomes/{flat_layer}/ormh.ktx2"));
                let cliff_ormh_tex: Handle<Image> =
                    asset_server.load(format!("assets/textures/biomes/{cliff_layer}/ormh.ktx2"));

                let biome_id = match terrain.biome {
                    PlanetBiome::AridCanyon => 0.0_f32,
                    PlanetBiome::OceanicArchipelago => 1.0_f32,
                    PlanetBiome::VolcanicBasalt => 2.0_f32,
                    PlanetBiome::IceMoon => 3.0_f32,
                };
                let ocean_flag = if *has_ocean { 1.0_f32 } else { 0.0_f32 };
                let terrain_mat_handle = assets.terrain_mats.add(PlanetTerrainMaterial {
                    uniforms: PlanetTerrainUniforms {
                        planet_center_radius: Vec4::new(
                            render_pos.x,
                            render_pos.y,
                            render_pos.z,
                            body.radius_m,
                        ),
                        sun_dir_amp: Vec4::new(0.45, 0.78, 0.43, terrain.amplitude_m),
                        sky_tint_atmo: Vec4::new(
                            sky_day_rgb[0],
                            sky_day_rgb[1],
                            sky_day_rgb[2],
                            *atmosphere_height_m,
                        ),
                        biome_params: Vec4::new(biome_id, ocean_flag, 1.0, 0.0),
                    },
                    flat_tex,
                    cliff_tex,
                    peak_tex,
                    flat_norm_tex,
                    cliff_norm_tex,
                    flat_ormh_tex,
                    cliff_ormh_tex,
                });

                let cloud_mat_handle = assets.cloud_mats.add(VolumetricCloudMaterial {
                    uniforms: VolumetricCloudUniforms {
                        planet_center_radius: Vec4::new(
                            render_pos.x,
                            render_pos.y,
                            render_pos.z,
                            body.radius_m,
                        ),
                        cloud_band_params: Vec4::new(
                            cloud_base_m,
                            cloud_top_m,
                            cloud_opacity.clamp(0.32, 0.52),
                            1.85,
                        ),
                        sun_dir_time: Vec4::new(0.45, 0.78, 0.43, 0.0),
                        sun_color_pad: Vec4::new(1.48, 1.44, 1.38, 0.0),
                        ambient_color_pad: Vec4::new(
                            sky_day_rgb[0] * 0.45 + 0.16,
                            sky_day_rgb[1] * 0.48 + 0.18,
                            sky_day_rgb[2] * 0.56 + 0.24,
                            0.0,
                        ),
                    },
                    shape_tex: cloud_shape_3d.clone(),
                    detail_tex: cloud_detail_3d.clone(),
                });

                let near_initial_vis =
                    if (body.world_pos - cam_origin_world).length() < NEAR_FAR_HANDOFF_M {
                        Visibility::Visible
                    } else {
                        Visibility::Hidden
                    };
                let far_initial_vis = if matches!(near_initial_vis, Visibility::Hidden) {
                    Visibility::Visible
                } else {
                    Visibility::Hidden
                };

                // Far-frustum rocky planet proxy (renders when > 260 km away across AU distances)
                let far_planet_mesh = assets
                    .meshes
                    .add(Sphere::new(body.radius_m * inv_far).mesh().uv(24, 16));
                let far_planet_mat = assets.materials.add(StandardMaterial {
                    base_color: Color::srgb(
                        (sky_day_rgb[0] * 0.7 + 0.22).min(1.0),
                        (sky_day_rgb[1] * 0.7 + 0.22).min(1.0),
                        (sky_day_rgb[2] * 0.7 + 0.22).min(1.0),
                    ),
                    emissive: LinearRgba::rgb(
                        sky_day_rgb[0] * 0.12,
                        sky_day_rgb[1] * 0.12,
                        sky_day_rgb[2] * 0.14,
                    ),
                    perceptual_roughness: 0.85,
                    ..default()
                });
                commands.spawn((
                    VoidbreakerEntity,
                    FarCelestialProxy(body.id),
                    far_layer.clone(),
                    Mesh3d(far_planet_mesh),
                    MeshMaterial3d(far_planet_mat),
                    Transform::from_translation(far_pos),
                    far_initial_vis,
                ));

                // Real Bevy 0.20 Hillaire LUT Atmosphere anchored to this rocky planet
                let root_entity = commands
                    .spawn((
                        VoidbreakerEntity,
                        CelestialRootEntity(body.id),
                        near_layer.clone(),
                        Atmosphere {
                            inner_radius: body.radius_m,
                            outer_radius: body.radius_m + *atmosphere_height_m,
                            ground_albedo: biome_ground_albedo(terrain.biome),
                            medium: earth_medium.clone(),
                        },
                        Transform::from_translation(render_pos),
                        near_initial_vis,
                    ))
                    .id();

                let orbital_mesh_entity = commands
                    .spawn((
                        OrbitalPlanetMesh(body.id),
                        ChildOf(root_entity),
                        near_layer.clone(),
                        Mesh3d(orbital_mesh),
                        MeshMaterial3d(terrain_mat_handle.clone()),
                        Transform::IDENTITY,
                        Visibility::Visible,
                    ))
                    .id();

                let ocean_mat_handle = if *has_ocean {
                    let ocean_mesh = assets.meshes.add(
                        Sphere::new(body.radius_m)
                            .mesh()
                            .ico(5)
                            .unwrap_or_else(|_| Sphere::new(body.radius_m).mesh().uv(72, 48)),
                    );
                    let handle = assets.ocean_mats.add(PlanetOceanMaterial {
                        uniforms: PlanetOceanUniforms {
                            planet_center_radius: Vec4::new(
                                render_pos.x,
                                render_pos.y,
                                render_pos.z,
                                body.radius_m,
                            ),
                            sun_dir_time: Vec4::new(0.45, 0.78, 0.43, 0.0),
                            shallow_color: Vec4::new(0.08, 0.62, 0.68, 1.0),
                            deep_color: Vec4::new(0.02, 0.14, 0.34, 1.0),
                            sky_color: Vec4::new(
                                sky_day_rgb[0] * 0.8 + 0.18,
                                sky_day_rgb[1] * 0.8 + 0.20,
                                sky_day_rgb[2] * 0.8 + 0.25,
                                1.0,
                            ),
                        },
                    });
                    commands.spawn((
                        ChildOf(root_entity),
                        near_layer.clone(),
                        Mesh3d(ocean_mesh),
                        MeshMaterial3d(handle.clone()),
                        Transform::IDENTITY,
                    ));
                    Some(handle)
                } else {
                    None
                };

                // Real 3D Raymarched Volumetric Cloud Shell (works seamlessly from orbit & sky)
                commands.spawn((
                    ChildOf(root_entity),
                    near_layer.clone(),
                    crate::voidbreaker_universe::PlanetCloudShell { body_id: body.id },
                    Mesh3d(cloud_shell_mesh),
                    MeshMaterial3d(cloud_mat_handle.clone()),
                    Transform::IDENTITY,
                ));

                lod.rocky_planets.insert(
                    body.id,
                    RockyPlanetRenderEntry {
                        root_entity,
                        orbital_mesh_entity,
                        terrain: *terrain,
                        has_ocean: *has_ocean,
                        sky_day_rgb: *sky_day_rgb,
                        atmosphere_height_m: *atmosphere_height_m,
                        terrain_mat: terrain_mat_handle,
                        cloud_mat: cloud_mat_handle,
                        ocean_mat: ocean_mat_handle,
                    },
                );
            }
            CelestialKind::GasGiant {
                primary_rgb,
                band_rgb,
                halo_rgb: _,
                has_rings,
                ring_tilt_rad,
                atmosphere_height_m: _,
            } => {
                let gas_tex = assets.images.add(build_gas_giant_image(
                    *primary_rgb,
                    *band_rgb,
                    universe.system_seed ^ (body.id as u64 * 911),
                ));
                let far_gas_r = body.radius_m * inv_far;
                let gas_mesh = assets.meshes.add(Sphere::new(far_gas_r).mesh().uv(64, 48));
                let gas_mat = assets.materials.add(StandardMaterial {
                    base_color: Color::WHITE,
                    base_color_texture: Some(gas_tex),
                    perceptual_roughness: 0.72,
                    metallic: 0.02,
                    ..default()
                });

                let root = commands
                    .spawn((
                        VoidbreakerEntity,
                        FarCelestialProxy(body.id),
                        far_layer.clone(),
                        Transform::from_translation(far_pos),
                        Visibility::Visible,
                    ))
                    .id();

                commands.spawn((
                    ChildOf(root),
                    far_layer.clone(),
                    RotatingCosmeticShell {
                        axis: Vec3::new(0.05, 1.0, 0.02).normalize(),
                        rate: 0.008,
                    },
                    Mesh3d(gas_mesh),
                    MeshMaterial3d(gas_mat),
                    Transform::IDENTITY,
                ));

                if *has_rings {
                    let ring_mesh = assets.meshes.add(build_gas_giant_ring_mesh(
                        far_gas_r * 1.38,
                        far_gas_r * 2.24,
                        96,
                    ));
                    let ring_mat = assets.materials.add(StandardMaterial {
                        base_color: Color::srgba(
                            (primary_rgb[0] + 0.28).min(1.0),
                            (primary_rgb[1] + 0.24).min(1.0),
                            (primary_rgb[2] + 0.20).min(1.0),
                            0.84,
                        ),
                        base_color_texture: Some(ring_tex.clone()),
                        alpha_mode: AlphaMode::Blend,
                        perceptual_roughness: 0.65,
                        cull_mode: None,
                        ..default()
                    });
                    commands.spawn((
                        ChildOf(root),
                        far_layer.clone(),
                        Mesh3d(ring_mesh),
                        MeshMaterial3d(ring_mat),
                        Transform::from_rotation(Quat::from_euler(
                            EulerRot::XZY,
                            *ring_tilt_rad,
                            0.2,
                            0.18,
                        )),
                    ));
                }
            }
        }
    }

    // Seed initial planetary sector spec from hero rocky planet.
    if let Some(first_rocky) = universe
        .bodies
        .iter()
        .find(|b| matches!(b.kind, CelestialKind::RockyPlanet { .. }))
        && let CelestialKind::RockyPlanet { terrain, .. } = &first_rocky.kind
    {
        sector.planet_spec = *terrain;
        let center_render = universe.world_to_render(first_rocky.world_pos).as_dvec3();
        sector.gravity_well.center = VaneBigPosition::from_anchor_offset(
            VaneCellCoord::ZERO,
            center_render,
            VANE_GRID_CELL_EDGE_F64,
        );
        sector.patch_streamer = PlanetaryPhysicsPatchStreamer::new(
            *terrain,
            center_render,
            PhysicsPatchConfig::default(),
        );
    }

    spawn_belt_asteroids(commands, universe);
}

/// Samples exact surface elevation above the active rocky planet's ocean/radius floor.
#[must_use]
pub fn sample_body_surface_radius_m(body: &CelestialBodySpec, unit_dir: Vec3) -> f32 {
    match &body.kind {
        CelestialKind::RockyPlanet {
            terrain, has_ocean, ..
        } => {
            let relief = eval_surface_height_m(terrain, unit_dir);
            let surface = terrain.radius_m + relief;
            if *has_ocean {
                surface.max(terrain.radius_m - 4.0)
            } else {
                surface
            }
        }
        _ => body.radius_m,
    }
}

/// Bundled `vane-volumetrics` runtime resources & custom planetary shader materials.
#[derive(SystemParam)]
pub struct LodVolumetricParams<'w> {
    atmo_binding: ResMut<'w, ActiveAtmosphereBinding>,
    clouds_cfg: ResMut<'w, VaneCloudsConfig>,
    terrain_mats: ResMut<'w, Assets<PlanetTerrainMaterial>>,
    cloud_mats: ResMut<'w, Assets<VolumetricCloudMaterial>>,
    ocean_mats: ResMut<'w, Assets<PlanetOceanMaterial>>,
    skybox_mats: ResMut<'w, Assets<VoidbreakerSkyboxMaterial>>,
    catalog_mats: ResMut<'w, Assets<StarCatalogMaterial>>,
}

/// Bundled queries for planetary LOD, Near/Far handoff, and atmospheric modulation (`<= 16` Bevy params).
#[derive(SystemParam)]
#[expect(
    clippy::struct_field_names,
    reason = "Bevy SystemParam queries follow consistent *_q suffix"
)]
pub struct LodUpdateQueries<'w, 's> {
    cam_q: Query<
        'w,
        's,
        &'static Transform,
        (
            With<VoidbreakerCamera>,
            Without<VoidbreakerPlayerShip>,
            Without<FarCelestialProxy>,
            Without<CelestialRootEntity>,
        ),
    >,
    sun_q: Query<
        'w,
        's,
        (&'static mut Transform, &'static mut DirectionalLight),
        (
            With<VoidbreakerSunLight>,
            Without<VoidbreakerCamera>,
            Without<VoidbreakerPlayerShip>,
            Without<RotatingCosmeticShell>,
            Without<FarCelestialProxy>,
            Without<CelestialRootEntity>,
        ),
    >,
    shells_q: Query<
        'w,
        's,
        (&'static RotatingCosmeticShell, &'static mut Transform),
        (
            Without<VoidbreakerCamera>,
            Without<VoidbreakerPlayerShip>,
            Without<VoidbreakerSunLight>,
            Without<FarCelestialProxy>,
            Without<CelestialRootEntity>,
        ),
    >,
    far_proxy_q: Query<
        'w,
        's,
        (
            &'static FarCelestialProxy,
            &'static mut Transform,
            &'static mut Visibility,
        ),
        (
            Without<CelestialRootEntity>,
            Without<OrbitalPlanetMesh>,
            Without<VoidbreakerCamera>,
            Without<VoidbreakerPlayerShip>,
            Without<VoidbreakerSunLight>,
            Without<RotatingCosmeticShell>,
        ),
    >,
    near_root_q: Query<
        'w,
        's,
        (
            &'static CelestialRootEntity,
            &'static mut Transform,
            &'static mut Visibility,
        ),
        (
            Without<FarCelestialProxy>,
            Without<OrbitalPlanetMesh>,
            Without<VoidbreakerCamera>,
            Without<VoidbreakerPlayerShip>,
            Without<VoidbreakerSunLight>,
            Without<RotatingCosmeticShell>,
        ),
    >,
    skybox_mat_q:
        Query<'w, 's, &'static MeshMaterial3d<VoidbreakerSkyboxMaterial>, With<SkyDomeFollower>>,
    catalog_mat_q:
        Query<'w, 's, &'static MeshMaterial3d<StarCatalogMaterial>, With<SkyDomeFollower>>,
    vis_q: Query<
        'w,
        's,
        &'static mut Visibility,
        (
            With<OrbitalPlanetMesh>,
            Without<FarCelestialProxy>,
            Without<CelestialRootEntity>,
        ),
    >,
}

/// Updates directional sunlight, Near/Far frustum proxy handoffs, cloud/halo entry transparency,
/// sky clear color, Cube-Sphere Quadtree LOD chunks, and `oxijolt` patch streaming every frame.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Coordinates planetary sky blending, Quadtree LOD streaming (max 6 chunks/frame), and oxijolt physics patches"
)]
pub fn update_planet_lod_and_atmosphere(
    mut commands: Commands,
    time: Res<Time>,
    arena: Res<VoidbreakerArenaState>,
    mut universe: ResMut<UniverseOrigin>,
    mut lod: ResMut<PlanetLodManager>,
    mut sector: ResMut<VoidbreakerSectorState>,
    mut physics: ResMut<VanePhysicsWorld>,
    mut clear_color: ResMut<ClearColor>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut q: LodUpdateQueries,
    mut vol: LodVolumetricParams,
) {
    if !arena.active {
        return;
    }
    let dt = time.delta_secs().min(0.05);
    lod.cloud_temporal_frame = lod.cloud_temporal_frame.wrapping_add(1);

    // 1. Rotate clouds & solar corona smoothly
    for (shell, mut tf) in &mut q.shells_q {
        tf.rotate(Quat::from_axis_angle(shell.axis, shell.rate * dt));
    }

    let cam_render_pos = q.cam_q.single().map_or(arena.ship_pos, |t| t.translation);
    let cam_world_pos = universe.render_to_world(cam_render_pos);

    // 2. Position Far-Frustum Celestial Proxies & hand off Near Rocky Planets inside 55 km
    for (proxy, mut p_tf, mut p_vis) in &mut q.far_proxy_q {
        if let Some(body) = universe.bodies.get(proxy.0) {
            let rel = body.world_pos - cam_world_pos;
            p_tf.translation = (rel / FAR_UNIT_M).as_vec3();
            let in_near_band = matches!(body.kind, CelestialKind::RockyPlanet { .. })
                && rel.length() < NEAR_FAR_HANDOFF_M;
            *p_vis = if in_near_band {
                Visibility::Hidden
            } else {
                Visibility::Visible
            };
        }
    }
    for (near_id, mut r_tf, mut r_vis) in &mut q.near_root_q {
        if let Some(body) = universe.bodies.get(near_id.0) {
            let rel = body.world_pos - cam_world_pos;
            let visible = rel.length() < NEAR_FAR_HANDOFF_M;
            *r_vis = if visible {
                r_tf.translation = universe.world_to_render(body.world_pos);
                Visibility::Visible
            } else {
                Visibility::Hidden
            };
        }
    }

    // 3. Point system DirectionalLight from real Star toward camera/ship & evaluate ring shadows
    let star_world_opt = universe.star().map(|s| s.world_pos);
    let mut primary_sun_dir = Vec3::new(0.45, 0.78, 0.43).normalize();
    let mut ring_shadow_mult = 1.0_f32;
    let elapsed_s = time.elapsed_secs();
    if let Some(star_world) = star_world_opt {
        let to_star = (star_world - cam_world_pos).normalize_or_zero().as_vec3();
        if to_star.length_squared() > 1e-4 {
            primary_sun_dir = to_star;
        }
        for body in &universe.bodies {
            if let CelestialKind::GasGiant {
                has_rings: true,
                ring_tilt_rad,
                ..
            } = &body.kind
            {
                let rel = cam_world_pos - body.world_pos;
                if rel.length() < f64::from(body.radius_m * 4.0) {
                    let ring_n =
                        Quat::from_euler(EulerRot::XZY, *ring_tilt_rad, 0.2, 0.18) * Vec3::Y;
                    ring_shadow_mult = ring_shadow_mult.min(analytic_ring_shadow_factor(
                        cam_render_pos,
                        universe.world_to_render(body.world_pos),
                        ring_n,
                        body.radius_m * 1.38,
                        body.radius_m * 2.24,
                        primary_sun_dir,
                    ));
                }
            }
        }
        if let Ok((mut sun_tf, mut sun_light)) = q.sun_q.single_mut() {
            let light_dir = -primary_sun_dir;
            if light_dir.length_squared() > 1e-4 {
                sun_tf.rotation = Quat::from_rotation_arc(Vec3::NEG_Z, light_dir);
            }
            sun_light.illuminance = 26_000.0 * ring_shadow_mult;
        }
    }

    // 4. Find nearest planet (rocky or gas giant) for atmosphere LUT binding, washout, and sky blend
    let mut nearest_rocky_id: Option<usize> = None;
    let mut nearest_rocky_agl = f32::MAX;
    let mut nearest_atmo_t = 0.0_f32;
    let mut nearest_sky_rgb = [0.012_f32, 0.016_f32, 0.028_f32];
    let mut nearest_washout = 1.0_f32;
    let mut atmo_candidates: Vec<(f32, PlanetaryAtmosphereParams)> = Vec::new();
    let mut nearest_cloud_planet: Option<(f32, f32)> = None;

    for body in &universe.bodies {
        let delta = cam_world_pos - body.world_pos;
        let center_dist = delta.length() as f32;
        let unit_dir = if center_dist > 1e-3 {
            (delta / f64::from(center_dist)).as_vec3()
        } else {
            Vec3::Y
        };
        let agl = center_dist - body.radius_m;

        match &body.kind {
            CelestialKind::RockyPlanet {
                sky_day_rgb,
                atmosphere_height_m,
                ..
            } => {
                atmo_candidates.push((
                    agl,
                    PlanetaryAtmosphereParams {
                        center: universe.world_to_render(body.world_pos),
                        surface_radius_m: body.radius_m,
                        atmosphere_top_m: body.radius_m + *atmosphere_height_m,
                        rayleigh_scale: 1.0,
                        mie_scale: 0.35,
                    },
                ));
                if agl < nearest_rocky_agl {
                    nearest_rocky_agl = agl;
                    nearest_rocky_id = Some(body.id);
                    nearest_cloud_planet = Some((body.radius_m, *atmosphere_height_m));
                }
                if agl < *atmosphere_height_m {
                    let raw_t = (1.0 - (agl / *atmosphere_height_m).clamp(0.0, 1.0)).powf(1.35);
                    let sun_elev = star_world_opt.map_or(0.5, |sw| {
                        let to_star = (sw - body.world_pos).normalize_or_zero().as_vec3();
                        unit_dir.dot(to_star)
                    });
                    let sun_dot = (sun_elev * 0.5 + 0.5).clamp(0.18, 1.0);
                    if raw_t > nearest_atmo_t {
                        nearest_atmo_t = raw_t;
                        nearest_sky_rgb = [
                            sky_day_rgb[0] * sun_dot,
                            sky_day_rgb[1] * sun_dot,
                            sky_day_rgb[2] * sun_dot,
                        ];
                        nearest_washout =
                            starfield_washout_factor(agl.max(0.0), *atmosphere_height_m, sun_elev);
                    }
                }
            }
            CelestialKind::GasGiant {
                halo_rgb,
                atmosphere_height_m,
                ..
            } => {
                atmo_candidates.push((
                    agl,
                    PlanetaryAtmosphereParams {
                        center: universe.world_to_render(body.world_pos),
                        surface_radius_m: body.radius_m,
                        atmosphere_top_m: body.radius_m + *atmosphere_height_m,
                        rayleigh_scale: 0.75,
                        mie_scale: 0.65,
                    },
                ));
                if agl < *atmosphere_height_m {
                    let raw_t = (1.0 - (agl / *atmosphere_height_m).clamp(0.0, 1.0)).powf(1.4);
                    if raw_t > nearest_atmo_t {
                        nearest_atmo_t = raw_t;
                        nearest_sky_rgb = *halo_rgb;
                        nearest_washout =
                            starfield_washout_factor(agl.max(0.0), *atmosphere_height_m, 0.5);
                    }
                }
            }
            CelestialKind::Star { spectral } => {
                let corona_h = body.radius_m * 0.65;
                if agl < corona_h {
                    let raw_t = (1.0 - (agl / corona_h).clamp(0.0, 1.0)).powf(1.5);
                    if raw_t > nearest_atmo_t {
                        nearest_atmo_t = raw_t * 0.72;
                        nearest_sky_rgb = spectral.light_rgb();
                    }
                }
            }
        }
    }

    atmo_candidates.sort_by(|a, b| a.0.total_cmp(&b.0));
    vol.atmo_binding.set_nearest_two(
        atmo_candidates.first().map(|c| c.1),
        atmo_candidates.get(1).map(|c| c.1),
    );
    if let Some((planet_r, atmo_h)) = nearest_cloud_planet {
        vol.clouds_cfg.topology = CloudTopology::SphericalShell;
        vol.clouds_cfg.planet_radius_m = planet_r;
        vol.clouds_cfg.altitude_min_m = 2_200.0_f32.min(atmo_h * 0.25);
        vol.clouds_cfg.altitude_max_m = 7_600.0_f32.min(atmo_h * 0.68);
        vol.clouds_cfg.sun_dir = primary_sun_dir;
        vol.clouds_cfg.temporal_frame = lod.cloud_temporal_frame;
    }

    universe.active_planet_id = if nearest_rocky_agl < LOD_EXIT_AGL_M * 1.8 {
        nearest_rocky_id
    } else {
        None
    };

    // Smooth space -> planet atmosphere sky transition & daytime starfield washout
    let space_bg = [0.004_f32, 0.006_f32, 0.014_f32];
    clear_color.0 = Color::srgb(
        space_bg[0] + (nearest_sky_rgb[0] - space_bg[0]) * nearest_atmo_t,
        space_bg[1] + (nearest_sky_rgb[1] - space_bg[1]) * nearest_atmo_t,
        space_bg[2] + (nearest_sky_rgb[2] - space_bg[2]) * nearest_atmo_t,
    );
    let vis_w = nearest_washout.clamp(0.05, 1.0);
    for sky_mat in &q.skybox_mat_q {
        if let Some(mut mat) = vol.skybox_mats.get_mut(&sky_mat.0) {
            mat.uniforms.washout_time.x = vis_w;
            mat.uniforms.washout_time.y = elapsed_s;
        }
    }
    for cat_mat in &q.catalog_mat_q {
        if let Some(mut mat) = vol.catalog_mats.get_mut(&cat_mat.0) {
            mat.uniforms.washout_pad.x = vis_w;
        }
    }

    // 5. Update custom WESL Terrain, Volumetric Cloud & Ocean shader uniforms (rebase-invariant render coords)
    for (body_id, entry) in &lod.rocky_planets {
        if let Some(body) = universe.bodies.get(*body_id) {
            let p_render = universe.world_to_render(body.world_pos);
            let body_sun_dir = star_world_opt.map_or(primary_sun_dir, |sw| {
                (sw - body.world_pos).normalize_or_zero().as_vec3()
            });
            if let Some(mut t_mat) = vol.terrain_mats.get_mut(&entry.terrain_mat) {
                t_mat.uniforms.planet_center_radius =
                    Vec4::new(p_render.x, p_render.y, p_render.z, body.radius_m);
                t_mat.uniforms.sun_dir_amp = Vec4::new(
                    body_sun_dir.x,
                    body_sun_dir.y,
                    body_sun_dir.z,
                    entry.terrain.amplitude_m,
                );
                t_mat.uniforms.biome_params.y = if entry.has_ocean { 1.0 } else { 0.0 };
                t_mat.uniforms.biome_params.w = elapsed_s;
            }
            if let Some(mut c_mat) = vol.cloud_mats.get_mut(&entry.cloud_mat) {
                c_mat.uniforms.planet_center_radius =
                    Vec4::new(p_render.x, p_render.y, p_render.z, body.radius_m);
                c_mat.uniforms.sun_dir_time =
                    Vec4::new(body_sun_dir.x, body_sun_dir.y, body_sun_dir.z, elapsed_s);
                c_mat.uniforms.ambient_color_pad = Vec4::new(
                    entry.sky_day_rgb[0] * 0.45 + 0.16,
                    entry.sky_day_rgb[1] * 0.48 + 0.18,
                    entry.sky_day_rgb[2] * 0.56 + 0.24,
                    entry.atmosphere_height_m,
                );
            }
            if let Some(ocean_h) = &entry.ocean_mat
                && let Some(mut o_mat) = vol.ocean_mats.get_mut(ocean_h)
            {
                o_mat.uniforms.planet_center_radius =
                    Vec4::new(p_render.x, p_render.y, p_render.z, body.radius_m);
                o_mat.uniforms.sun_dir_time =
                    Vec4::new(body_sun_dir.x, body_sun_dir.y, body_sun_dir.z, elapsed_s);
            }
        }
    }

    // 6. Seamless Cube-Sphere Quadtree LOD Streaming for Nearest Rocky Planet
    let want_lod_planet = if let Some(pid) = nearest_rocky_id {
        if lod.active_lod_planet == Some(pid) {
            (nearest_rocky_agl < LOD_EXIT_AGL_M).then_some(pid)
        } else {
            (nearest_rocky_agl < LOD_ENTER_AGL_M).then_some(pid)
        }
    } else {
        None
    };

    if lod.active_lod_planet != want_lod_planet {
        for (_, ent) in lod.active_chunks.drain() {
            commands.entity(ent).despawn();
        }
        for entry in lod.rocky_planets.values() {
            if let Ok(mut vis) = q.vis_q.get_mut(entry.orbital_mesh_entity) {
                *vis = Visibility::Visible;
            }
        }
        lod.active_lod_planet = want_lod_planet;
    }

    let Some(pid) = want_lod_planet else {
        sector.sector_active = false;
        lod.last_physics_planet = None;
        return;
    };

    let Some(entry) = lod.rocky_planets.get(&pid).cloned() else {
        return;
    };
    let Some(body_spec) = universe.bodies.iter().find(|b| b.id == pid).cloned() else {
        return;
    };

    let cam_local = cam_world_pos - body_spec.world_pos;
    let config = QuadtreeLodConfig {
        max_depth: 10,
        split_ratio: 0.54,
        patch_grid_res: PATCH_GRID_RES,
    };
    let desired_nodes = select_lod_patches(&entry.terrain, cam_local, config);

    let mut desired_map: HashMap<PatchKey, QuadNode> = HashMap::with_capacity(desired_nodes.len());
    for node in desired_nodes {
        let scale = 2.0_f32.powi(i32::from(node.depth.min(20)));
        let key = PatchKey {
            planet_id: pid,
            face: node.face as u8,
            depth: node.depth,
            qx: (node.uv_min.x * scale).round() as u32,
            qy: (node.uv_min.y * scale).round() as u32,
        };
        desired_map.insert(key, node);
    }

    let desired_count = desired_map.len();
    let desired_keys: HashSet<PatchKey> = desired_map.keys().copied().collect();
    let mut missing: Vec<(PatchKey, QuadNode, f32)> = desired_map
        .into_iter()
        .filter(|(k, _)| !lod.active_chunks.contains_key(k))
        .map(|(k, n)| {
            let patch_center = n.center_dir * entry.terrain.radius_m;
            let d2 = patch_center.distance_squared(cam_local.as_vec3());
            (k, n, d2)
        })
        .collect();
    missing.sort_by(|a, b| a.2.total_cmp(&b.2));

    let spawned_now = missing.len().min(MAX_CHUNKS_PER_FRAME);
    let remaining_missing = missing.len().saturating_sub(spawned_now);
    let near_layer = RenderLayers::layer(NEAR_RENDER_LAYER_IDX);
    for (key, node, _) in missing.into_iter().take(MAX_CHUNKS_PER_FRAME) {
        let mesh = meshes.add(build_lod_patch_mesh(&entry.terrain, &node, PATCH_GRID_RES));
        let ent = commands
            .spawn((
                PlanetLodChunk { planet_id: pid },
                ChildOf(entry.root_entity),
                near_layer.clone(),
                Mesh3d(mesh),
                MeshMaterial3d(entry.terrain_mat.clone()),
                Transform::IDENTITY,
            ))
            .id();
        lod.active_chunks.insert(key, ent);
    }

    // Wait to retire stale parent/child patches until missing replacement chunks finish streaming
    if remaining_missing == 0 {
        let stale_keys: Vec<PatchKey> = lod
            .active_chunks
            .keys()
            .copied()
            .filter(|k| !desired_keys.contains(k))
            .collect();
        for key in stale_keys {
            if let Some(ent) = lod.active_chunks.remove(&key) {
                commands.entity(ent).despawn();
            }
        }
    }

    if let Ok(mut orbital_vis) = q.vis_q.get_mut(entry.orbital_mesh_entity) {
        let hide_orbital =
            remaining_missing == 0 && lod.active_chunks.len() >= desired_count.min(24);
        *orbital_vis = if hide_orbital {
            Visibility::Hidden
        } else {
            Visibility::Visible
        };
    }

    let planet_render = universe.world_to_render(body_spec.world_pos).as_dvec3();
    sector.sector_active = nearest_rocky_agl < 6_500.0;
    if sector.sector_active {
        sector.planet_spec = entry.terrain;
        sector.gravity_well.center = VaneBigPosition::from_anchor_offset(
            VaneCellCoord::new(
                universe.origin_cell[0],
                universe.origin_cell[1],
                universe.origin_cell[2],
            ),
            planet_render,
            VANE_GRID_CELL_EDGE_F64,
        );
        if lod.last_physics_planet == Some(pid) {
            let _ = sector
                .patch_streamer
                .update_for_observer(arena.ship_pos.as_dvec3(), &mut physics);
        } else {
            sector.patch_streamer = PlanetaryPhysicsPatchStreamer::new(
                entry.terrain,
                planet_render,
                PhysicsPatchConfig::default(),
            );
            lod.last_physics_planet = Some(pid);
        }
    }
}

fn biome_vertex_color(
    biome: PlanetBiome,
    height_m: f32,
    amplitude_m: f32,
    normal: Vec3,
    up: Vec3,
) -> [f32; 4] {
    let slope = (1.0 - normal.dot(up).clamp(0.0, 1.0)).clamp(0.0, 1.0);
    let rel = (height_m / amplitude_m.max(1.0)).clamp(-1.0, 1.4);
    let [r, g, b] = match biome {
        PlanetBiome::AridCanyon => {
            if slope > 0.34 {
                [0.44, 0.24, 0.16]
            } else if rel > 0.35 {
                [0.72, 0.42, 0.25]
            } else if rel > -0.15 {
                [0.62, 0.35, 0.20]
            } else {
                [0.34, 0.20, 0.14]
            }
        }
        PlanetBiome::OceanicArchipelago => {
            if rel < 0.04 {
                [0.82, 0.76, 0.56]
            } else if rel < 0.36 && slope < 0.35 {
                [0.24, 0.54, 0.28]
            } else if rel > 0.72 {
                [0.72, 0.74, 0.78]
            } else {
                [0.36, 0.39, 0.34]
            }
        }
        PlanetBiome::VolcanicBasalt => {
            if rel < -0.22 {
                [0.92, 0.26, 0.08]
            } else if slope > 0.30 {
                [0.18, 0.17, 0.19]
            } else {
                [0.26, 0.23, 0.24]
            }
        }
        PlanetBiome::IceMoon => {
            if slope > 0.36 {
                [0.52, 0.66, 0.78]
            } else if rel > 0.42 {
                [0.92, 0.96, 1.0]
            } else {
                [0.74, 0.85, 0.94]
            }
        }
    };
    [r, g, b, 1.0]
}

#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    reason = "Face grid resolution is small (24)"
)]
fn build_orbital_planet_mesh(terrain: &PlanetTerrainSpec, res: u32) -> Mesh {
    let side = res + 1;
    let total_verts = (side * side * 6) as usize;
    let mut positions = Vec::with_capacity(total_verts);
    let mut normals = Vec::with_capacity(total_verts);
    let mut uvs = Vec::with_capacity(total_verts);
    let mut tangents = Vec::with_capacity(total_verts);
    let mut colors = Vec::with_capacity(total_verts);
    let mut indices = Vec::with_capacity((res * res * 6 * 6) as usize);

    for face in CubeFace::ALL {
        let base_idx = positions.len() as u32;
        for iy in 0..side {
            let v_coord = (iy as f32) / (res as f32);
            for ix in 0..side {
                let u_coord = (ix as f32) / (res as f32);
                let dir = face_uv_to_dir(face, Vec2::new(u_coord, v_coord));
                let height_m = eval_surface_height_m(terrain, dir);
                let radial_m = terrain.radius_m + height_m;
                positions.push((dir * radial_m).to_array());

                // Central finite difference for crisp orbital ridge shading
                let eps = 0.008;
                let dir_right = face_uv_to_dir(face, Vec2::new((u_coord + eps).min(1.0), v_coord));
                let dir_up = face_uv_to_dir(face, Vec2::new(u_coord, (v_coord + eps).min(1.0)));
                let pt_c = dir * radial_m;
                let pt_u =
                    dir_right * (terrain.radius_m + eval_surface_height_m(terrain, dir_right));
                let pt_v = dir_up * (terrain.radius_m + eval_surface_height_m(terrain, dir_up));
                let raw_cross = (pt_u - pt_c).cross(pt_v - pt_c);
                let surf_norm = if raw_cross.dot(dir) >= 0.0 {
                    raw_cross
                } else {
                    -raw_cross
                }
                .normalize_or(dir);
                normals.push(surf_norm.to_array());
                uvs.push([u_coord, v_coord]);
                let tang = (pt_u - pt_c).normalize_or(Vec3::X);
                tangents.push([tang.x, tang.y, tang.z, 1.0]);
                colors.push(biome_vertex_color(
                    terrain.biome,
                    height_m,
                    terrain.amplitude_m,
                    surf_norm,
                    dir,
                ));
            }
        }

        for iy in 0..res {
            for ix in 0..res {
                let i0 = base_idx + iy * side + ix;
                let i1 = i0 + 1;
                let i2 = i0 + side;
                let i3 = i2 + 1;
                let n0 = Vec3::from_array(positions[i0 as usize]);
                let e1 = Vec3::from_array(positions[i1 as usize]) - n0;
                let e2 = Vec3::from_array(positions[i2 as usize]) - n0;
                if e1.cross(e2).dot(n0) >= 0.0 {
                    indices.extend_from_slice(&[i0, i1, i2, i1, i3, i2]);
                } else {
                    indices.extend_from_slice(&[i0, i2, i1, i1, i2, i3]);
                }
            }
        }
    }

    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_attribute(Mesh::ATTRIBUTE_TANGENT, tangents);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.insert_indices(Indices::U32(indices));
    mesh
}

#[expect(clippy::cast_precision_loss, reason = "Quadtree grid resolution is 17")]
fn build_lod_patch_mesh(terrain: &PlanetTerrainSpec, node: &QuadNode, grid_res: u32) -> Mesh {
    // Include 1 border skirt ring around all 4 edges (grid_res + 2 total rows/cols)
    let total_side = grid_res + 2;
    let mut positions = Vec::with_capacity((total_side * total_side) as usize);
    let mut normals = Vec::with_capacity((total_side * total_side) as usize);
    let mut uvs = Vec::with_capacity((total_side * total_side) as usize);
    let mut tangents = Vec::with_capacity((total_side * total_side) as usize);
    let mut colors = Vec::with_capacity((total_side * total_side) as usize);
    let mut indices = Vec::with_capacity(((total_side - 1) * (total_side - 1) * 6) as usize);

    let uv_step = node.uv_size / ((grid_res - 1) as f32);
    let eps = (uv_step * 0.35).max(1e-5);

    for iy in 0..total_side {
        let skirt_row = iy == 0 || iy == total_side - 1;
        let cy = iy.clamp(1, grid_res) - 1;
        let v_coord = node.uv_min.y + (cy as f32) * uv_step;
        for ix in 0..total_side {
            let skirt_col = ix == 0 || ix == total_side - 1;
            let cx = ix.clamp(1, grid_res) - 1;
            let u_coord = node.uv_min.x + (cx as f32) * uv_step;

            let dir = face_uv_to_dir(node.face, Vec2::new(u_coord, v_coord));
            let height_m = eval_surface_height_m(terrain, dir);
            let skirt = if skirt_col || skirt_row {
                SKIRT_DROP_M
            } else {
                0.0
            };
            let radial_m = terrain.radius_m + height_m - skirt;
            positions.push((dir * radial_m).to_array());

            let dir_right = face_uv_to_dir(node.face, Vec2::new(u_coord + eps, v_coord));
            let dir_up = face_uv_to_dir(node.face, Vec2::new(u_coord, v_coord + eps));
            let pt_c = dir * (terrain.radius_m + height_m);
            let pt_u = dir_right * (terrain.radius_m + eval_surface_height_m(terrain, dir_right));
            let pt_v = dir_up * (terrain.radius_m + eval_surface_height_m(terrain, dir_up));
            let cross = (pt_u - pt_c).cross(pt_v - pt_c);
            let surf_norm = if cross.dot(dir) >= 0.0 { cross } else { -cross }.normalize_or(dir);
            normals.push(surf_norm.to_array());
            uvs.push([u_coord, v_coord]);
            let tang = (pt_u - pt_c).normalize_or(Vec3::X);
            tangents.push([tang.x, tang.y, tang.z, 1.0]);
            colors.push(biome_vertex_color(
                terrain.biome,
                height_m,
                terrain.amplitude_m,
                surf_norm,
                dir,
            ));
        }
    }

    // Compute consistent outward winding ONCE from the center non-skirt quad so border skirt drops
    // never flip winding or produce sawtooth vertical curtains.
    let mid_col = (total_side / 2).min(total_side - 2);
    let mid_row = (total_side / 2).min(total_side - 2);
    let ci0 = mid_row * total_side + mid_col;
    let cn0 = Vec3::from_array(positions[ci0 as usize]);
    let ce1 = Vec3::from_array(positions[(ci0 + 1) as usize]) - cn0;
    let ce2 = Vec3::from_array(positions[(ci0 + total_side) as usize]) - cn0;
    let ccw_outward = ce1.cross(ce2).dot(cn0) >= 0.0;

    for iy in 0..(total_side - 1) {
        for ix in 0..(total_side - 1) {
            let i0 = iy * total_side + ix;
            let i1 = i0 + 1;
            let i2 = i0 + total_side;
            let i3 = i2 + 1;
            if ccw_outward {
                indices.extend_from_slice(&[i0, i1, i2, i1, i3, i2]);
            } else {
                indices.extend_from_slice(&[i0, i2, i1, i1, i2, i3]);
            }
        }
    }

    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_attribute(Mesh::ATTRIBUTE_TANGENT, tangents);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.insert_indices(Indices::U32(indices));
    mesh
}

#[expect(clippy::cast_precision_loss, reason = "Ring segment count is <= 128")]
fn build_gas_giant_ring_mesh(inner_r: f32, outer_r: f32, segments: u32) -> Mesh {
    let mut positions = Vec::with_capacity(((segments + 1) * 2) as usize);
    let mut normals = Vec::with_capacity(((segments + 1) * 2) as usize);
    let mut uvs = Vec::with_capacity(((segments + 1) * 2) as usize);
    let mut indices = Vec::with_capacity((segments * 6) as usize);

    for i in 0..=segments {
        let t = (i as f32) / (segments as f32);
        let ang = t * std::f32::consts::TAU;
        let c = ang.cos();
        let s = ang.sin();
        positions.push([c * inner_r, 0.0, s * inner_r]);
        positions.push([c * outer_r, 0.0, s * outer_r]);
        normals.push([0.0, 1.0, 0.0]);
        normals.push([0.0, 1.0, 0.0]);
        uvs.push([0.0, t]);
        uvs.push([1.0, t]);
    }
    for i in 0..segments {
        let b = i * 2;
        indices.extend_from_slice(&[b, b + 1, b + 2, b + 1, b + 3, b + 2]);
    }

    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_indices(Indices::U32(indices));
    mesh
}

#[expect(clippy::cast_precision_loss, reason = "Hash residue masked to 16 bits")]
fn value_noise_3d(seed_lo: u32, seed_hi: u32, point: Vec3) -> f32 {
    let cell = point.floor();
    let frac = point - cell;
    let smooth = frac * frac * (Vec3::splat(3.0) - 2.0 * frac);
    #[expect(
        clippy::cast_possible_truncation,
        reason = "Noise lattice coordinates are small"
    )]
    let (ix, iy, iz) = (cell.x as i32, cell.y as i32, cell.z as i32);
    let sample = |dx: i32, dy: i32, dz: i32| -> f32 {
        let hash_val = hash3_u32(seed_lo, seed_hi, ix + dx, iy + dy, iz + dz);
        ((hash_val & 0xFFFF) as f32) / 65535.0
    };
    let n000 = sample(0, 0, 0);
    let n100 = sample(1, 0, 0);
    let n010 = sample(0, 1, 0);
    let n110 = sample(1, 1, 0);
    let n001 = sample(0, 0, 1);
    let n101 = sample(1, 0, 1);
    let n011 = sample(0, 1, 1);
    let n111 = sample(1, 1, 1);
    let blend_x00 = n000 + (n100 - n000) * smooth.x;
    let blend_x10 = n010 + (n110 - n010) * smooth.x;
    let blend_x01 = n001 + (n101 - n001) * smooth.x;
    let blend_x11 = n011 + (n111 - n011) * smooth.x;
    let val_y0 = blend_x00 + (blend_x10 - blend_x00) * smooth.y;
    let val_y1 = blend_x01 + (blend_x11 - blend_x01) * smooth.y;
    val_y0 + (val_y1 - val_y0) * smooth.z
}

fn fbm_sphere(seed_lo: u32, seed_hi: u32, dir: Vec3, base_freq: f32) -> f32 {
    let mut sum = 0.0_f32;
    let mut amp = 0.52_f32;
    let mut freq = base_freq;
    for octave in 0..4_u32 {
        sum += amp * value_noise_3d(seed_lo.wrapping_add(octave * 131), seed_hi, dir * freq);
        freq *= 2.08;
        amp *= 0.5;
    }
    sum
}

#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Fixed 320x160 gas giant texture generation"
)]
fn build_gas_giant_image(primary: [f32; 3], band: [f32; 3], seed: u64) -> Image {
    let (width, height) = (320_u32, 160_u32);
    let seed_lo = seed as u32;
    let seed_hi = (seed >> 32) as u32;
    let mut data = vec![0_u8; (width * height * 4) as usize];

    for py in 0..height {
        let v_frac = ((py as f32) + 0.5) / (height as f32);
        let phi = v_frac * std::f32::consts::PI;
        let sin_phi = phi.sin();
        let cos_phi = phi.cos();
        for px in 0..width {
            let theta = ((px as f32) + 0.5) / (width as f32) * std::f32::consts::TAU;
            let dir = Vec3::new(sin_phi * theta.cos(), cos_phi, sin_phi * theta.sin());
            let turb = fbm_sphere(seed_lo, seed_hi, dir * Vec3::new(1.0, 4.2, 1.0), 4.5);
            let stripe = ((v_frac * 22.0 + turb * 2.8).sin() * 0.5 + 0.5).powf(0.85);
            let storm = fbm_sphere(seed_lo ^ 0x51A7, seed_hi, dir, 9.0);
            let mix_t = (stripe * 0.78 + storm * 0.22).clamp(0.0, 1.0);
            let ch_r =
                ((primary[0] * (1.0 - mix_t) + band[0] * mix_t) * 255.0).clamp(0.0, 255.0) as u8;
            let ch_g =
                ((primary[1] * (1.0 - mix_t) + band[1] * mix_t) * 255.0).clamp(0.0, 255.0) as u8;
            let ch_b =
                ((primary[2] * (1.0 - mix_t) + band[2] * mix_t) * 255.0).clamp(0.0, 255.0) as u8;
            let idx = ((py * width + px) * 4) as usize;
            data[idx] = ch_r;
            data[idx + 1] = ch_g;
            data[idx + 2] = ch_b;
            data[idx + 3] = 255;
        }
    }

    let mut image = Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    });
    image
}

#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Fixed 256x16 radial ring texture"
)]
fn build_planetary_ring_image(seed: u64) -> Image {
    let (w, h) = (256_u32, 16_u32);
    let seed_lo = seed as u32;
    let seed_hi = (seed >> 32) as u32;
    let mut data = vec![0_u8; (w * h * 4) as usize];

    for x in 0..w {
        let u = (x as f32) / (w as f32);
        let edge_fade = (u * 8.0).min(1.0) * ((1.0 - u) * 7.0).min(1.0);
        // Classic Cassini gap around u = 0.56..0.64
        let cassini = if (0.55..=0.63).contains(&u) {
            0.10
        } else {
            1.0
        };
        let noise = value_noise_3d(seed_lo, seed_hi, Vec3::new(u * 42.0, 0.5, 1.0));
        let bands = ((u * 38.0).sin() * 0.5 + 0.5) * 0.45 + 0.55;
        let alpha = (edge_fade * cassini * bands * (0.45 + noise * 0.55)).clamp(0.0, 1.0);
        let lum = (195.0 + noise * 55.0) as u8;
        let a_u8 = (alpha * 225.0) as u8;
        for y in 0..h {
            let idx = ((y * w + x) * 4) as usize;
            data[idx] = lum;
            data[idx + 1] = lum.saturating_sub(8);
            data[idx + 2] = lum.saturating_sub(22);
            data[idx + 3] = a_u8;
        }
    }

    let mut image = Image::new(
        Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    });
    image
}

const SURFACE_PROP_POOL_SIZE: usize = 140;
const GLTF_PROP_POOL_SIZE: usize = 48;
const PROP_GRID_RES: i32 = 640;
const GRASS_GRID_RES: i32 = 3_400;

/// Physically calibrated Rayleigh + Mie + Ozone scattering medium yielding crystal-clear air
/// (`0–5 km` AGL with zero blue-white fog washout) and a luminous blue limb from space.
fn build_planetary_scattering_medium() -> ScatteringMedium {
    ScatteringMedium::new(
        128,
        128,
        [
            ScatteringTerm {
                absorption: Vec3::ZERO,
                scattering: Vec3::new(4.8e-6, 1.18e-5, 3.25e-5),
                falloff: Falloff::Exponential { scale: 0.12 },
                phase: PhaseFunction::Rayleigh,
            },
            ScatteringTerm {
                absorption: Vec3::splat(0.3e-6),
                scattering: Vec3::splat(0.85e-6),
                falloff: Falloff::Exponential { scale: 0.04 },
                phase: PhaseFunction::Mie { asymmetry: 0.80 },
            },
            ScatteringTerm {
                absorption: Vec3::new(0.85e-6, 2.4e-6, 0.12e-6),
                scattering: Vec3::ZERO,
                falloff: Falloff::Tent {
                    center: 0.72,
                    width: 0.30,
                },
                phase: PhaseFunction::Isotropic,
            },
        ],
    )
}

fn dir_to_face_uv(dir: Vec3) -> (CubeFace, Vec2) {
    let ax = dir.x.abs();
    let ay = dir.y.abs();
    let az = dir.z.abs();
    if ax >= ay && ax >= az {
        let inv = 1.0 / ax.max(1e-6);
        if dir.x >= 0.0 {
            (
                CubeFace::PosX,
                Vec2::new(0.5 - 0.5 * dir.z * inv, 0.5 + 0.5 * dir.y * inv),
            )
        } else {
            (
                CubeFace::NegX,
                Vec2::new(0.5 + 0.5 * dir.z * inv, 0.5 + 0.5 * dir.y * inv),
            )
        }
    } else if ay >= ax && ay >= az {
        let inv = 1.0 / ay.max(1e-6);
        if dir.y >= 0.0 {
            (
                CubeFace::PosY,
                Vec2::new(0.5 + 0.5 * dir.x * inv, 0.5 - 0.5 * dir.z * inv),
            )
        } else {
            (
                CubeFace::NegY,
                Vec2::new(0.5 + 0.5 * dir.x * inv, 0.5 + 0.5 * dir.z * inv),
            )
        }
    } else {
        let inv = 1.0 / az.max(1e-6);
        if dir.z >= 0.0 {
            (
                CubeFace::PosZ,
                Vec2::new(0.5 + 0.5 * dir.x * inv, 0.5 + 0.5 * dir.y * inv),
            )
        } else {
            (
                CubeFace::NegZ,
                Vec2::new(0.5 - 0.5 * dir.x * inv, 0.5 + 0.5 * dir.y * inv),
            )
        }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::too_many_arguments,
    reason = "Procedural prop prisms contain <= 64 vertices"
)]
fn push_tapered_prism(
    positions: &mut Vec<[f32; 3]>,
    normals: &mut Vec<[f32; 3]>,
    colors: &mut Vec<[f32; 4]>,
    indices: &mut Vec<u32>,
    p_bot: Vec3,
    p_top: Vec3,
    r_bot: f32,
    r_top: f32,
    sides: u32,
    col_bot: [f32; 4],
    col_top: [f32; 4],
) {
    let axis = (p_top - p_bot).normalize_or(Vec3::Y);
    let ref_v = if axis.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
    let t0 = axis.cross(ref_v).normalize();
    let b0 = axis.cross(t0).normalize();
    let base = positions.len() as u32;
    for i in 0..=sides {
        #[expect(clippy::cast_precision_loss, reason = "Prism sides <= 12")]
        let ang = (i as f32 / sides as f32) * std::f32::consts::TAU;
        let radial = t0 * ang.cos() + b0 * ang.sin();
        positions.push((p_bot + radial * r_bot).into());
        normals.push(radial.into());
        colors.push(col_bot);
        positions.push((p_top + radial * r_top).into());
        normals.push((radial + axis * 0.25).normalize().into());
        colors.push(col_top);
    }
    for i in 0..sides {
        let k = base + i * 2;
        indices.extend_from_slice(&[k, k + 2, k + 1, k + 1, k + 2, k + 3]);
    }
    if r_top > 0.01 {
        let tip_idx = positions.len() as u32;
        positions.push((p_top + axis * (r_top * 0.35)).into());
        normals.push(axis.into());
        colors.push(col_top);
        for i in 0..sides {
            let k = base + i * 2;
            indices.extend_from_slice(&[k + 1, k + 3, tip_idx]);
        }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "Fixed 6-blade grass clump <= 18 vertices"
)]
fn build_grass_clump_mesh() -> Mesh {
    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut normals: Vec<[f32; 3]> = Vec::new();
    let mut colors: Vec<[f32; 4]> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    let root_c = [0.46, 0.44, 0.32, 1.0];
    let tip_c = [1.0, 1.0, 1.0, 1.0];
    for (ang_deg, blade_h, blade_r) in [
        (0.0_f32, 1.00, 0.38),
        (58.0, 0.85, 0.34),
        (124.0, 0.92, 0.36),
        (192.0, 0.78, 0.32),
        (256.0, 0.95, 0.35),
        (314.0, 0.82, 0.33),
    ] {
        let angle = ang_deg.to_radians();
        let dir_xz = Vec3::new(angle.cos(), 0.0, angle.sin());
        let side = Vec3::new(-angle.sin(), 0.0, angle.cos()) * 0.11;
        let base_p = dir_xz * (blade_r * 0.35);
        let tip_p = dir_xz * blade_r + Vec3::new(0.0, blade_h, 0.0);
        let norm: [f32; 3] = (Vec3::Y + dir_xz * 0.25).normalize().into();
        let base_idx = positions.len() as u32;
        positions.push((base_p - side).into());
        positions.push((base_p + side).into());
        positions.push(tip_p.into());
        normals.extend_from_slice(&[norm, norm, norm]);
        colors.extend_from_slice(&[root_c, root_c, tip_c]);
        indices.extend_from_slice(&[base_idx, base_idx + 1, base_idx + 2]);
        indices.extend_from_slice(&[base_idx, base_idx + 2, base_idx + 1]);
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.insert_indices(Indices::U32(indices));
    mesh
}

fn build_crystal_cluster_mesh() -> Mesh {
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut colors = Vec::new();
    let mut indices = Vec::new();
    let col_b = [0.45, 0.72, 1.0, 1.0];
    let col_t = [0.85, 0.98, 1.0, 1.0];
    for (dir, h, rad) in [
        (Vec3::new(0.0, 1.0, 0.0), 1.0, 0.14),
        (Vec3::new(0.35, 0.92, 0.16), 0.78, 0.11),
        (Vec3::new(-0.32, 0.88, 0.28), 0.72, 0.10),
        (Vec3::new(0.14, 0.86, -0.38), 0.65, 0.09),
        (Vec3::new(-0.26, 0.84, -0.30), 0.58, 0.08),
    ] {
        push_tapered_prism(
            &mut positions,
            &mut normals,
            &mut colors,
            &mut indices,
            Vec3::ZERO,
            dir.normalize() * h,
            rad,
            rad * 0.22,
            6,
            col_b,
            col_t,
        );
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.insert_indices(Indices::U32(indices));
    mesh
}

fn build_frontier_outpost_mesh() -> Mesh {
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut colors = Vec::new();
    let mut indices = Vec::new();
    let hull = [0.76, 0.80, 0.86, 1.0];
    let pad = [0.28, 0.31, 0.36, 1.0];
    let trim = [0.35, 0.92, 1.0, 1.0];
    // Octagonal landing pad deck + central geodesic habitat dome + wing pod + glowing comms beacon
    push_tapered_prism(
        &mut positions,
        &mut normals,
        &mut colors,
        &mut indices,
        Vec3::new(-0.34, 0.0, 0.0),
        Vec3::new(-0.34, 0.07, 0.0),
        0.48,
        0.45,
        8,
        pad,
        trim,
    );
    push_tapered_prism(
        &mut positions,
        &mut normals,
        &mut colors,
        &mut indices,
        Vec3::new(0.28, 0.0, 0.0),
        Vec3::new(0.28, 0.36, 0.0),
        0.34,
        0.18,
        10,
        hull,
        [0.92, 0.95, 1.0, 1.0],
    );
    push_tapered_prism(
        &mut positions,
        &mut normals,
        &mut colors,
        &mut indices,
        Vec3::new(0.28, 0.36, 0.0),
        Vec3::new(0.28, 0.96, 0.0),
        0.045,
        0.012,
        6,
        hull,
        trim,
    );
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.insert_indices(Indices::U32(indices));
    mesh
}

fn biome_gltf_prop_specs(biome: PlanetBiome) -> [(&'static str, f32, f32); 4] {
    match biome {
        PlanetBiome::OceanicArchipelago => [
            ("jacaranda_tree", 0.95, 1.45),
            ("island_tree_01", 2.40, 3.80),
            ("fern_02", 6.50, 11.5),
            ("rock_moss_set_01", 2.60, 5.20),
        ],
        PlanetBiome::AridCanyon => [
            ("quiver_tree_01", 3.60, 5.80),
            ("shrub_01", 4.50, 7.80),
            ("namaqualand_boulder_02", 4.20, 8.20),
            ("coast_rocks_01", 0.35, 0.65),
        ],
        PlanetBiome::VolcanicBasalt => [
            ("moon_rock_01", 26.0, 48.0),
            ("moon_rock_02", 24.0, 44.0),
            ("coast_rocks_01", 0.38, 0.72),
            ("namaqualand_boulder_02", 4.50, 8.80),
        ],
        PlanetBiome::IceMoon => [
            ("pine_tree_01", 0.90, 1.38),
            ("boulder_01", 4.40, 8.60),
            ("rock_moss_set_01", 2.80, 5.40),
            ("moon_rock_02", 24.0, 46.0),
        ],
    }
}

fn ensure_prop_pool_assets(
    pool: &mut SurfacePropPool,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    if pool.grass_mesh.is_none() {
        pool.grass_mesh = Some(meshes.add(build_grass_clump_mesh()));
    }
    if pool.crystal_mesh.is_none() {
        pool.crystal_mesh = Some(meshes.add(build_crystal_cluster_mesh()));
    }
    if pool.outpost_mesh.is_none() {
        pool.outpost_mesh = Some(meshes.add(build_frontier_outpost_mesh()));
    }
    if pool.grass_mats.is_empty() {
        for (r, g, b) in [
            (0.92_f32, 0.64_f32, 0.22_f32), // OceanicArchipelago warm autumn grass
            (0.84, 0.44, 0.20),             // AridCanyon amber scrub
            (0.32, 0.28, 0.34),             // VolcanicBasalt dark ash tuft
            (0.74, 0.88, 0.98),             // IceMoon frost sedge
        ] {
            pool.grass_mats.push(materials.add(StandardMaterial {
                base_color: Color::srgb(r, g, b),
                perceptual_roughness: 0.86,
                ..default()
            }));
        }
    }
    if pool.crystal_mat.is_none() {
        pool.crystal_mat = Some(materials.add(StandardMaterial {
            base_color: Color::srgb(0.32, 0.88, 1.0),
            emissive: LinearRgba::rgb(0.42, 1.35, 1.85),
            perceptual_roughness: 0.24,
            ..default()
        }));
    }
    if pool.outpost_mat.is_none() {
        pool.outpost_mat = Some(materials.add(StandardMaterial {
            base_color: Color::srgb(0.76, 0.80, 0.86),
            metallic: 0.72,
            emissive: LinearRgba::rgb(0.14, 0.48, 0.78),
            perceptual_roughness: 0.34,
            ..default()
        }));
    }
}

/// Scatters real Poly Haven CC0 photogrammetry `.gltf` trees/ferns/boulders, lush biome grass
/// carpets, crystals, and frontier outpost complexes below `4,800 m` AGL.
#[expect(
    clippy::too_many_lines,
    clippy::too_many_arguments,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    reason = "Coordinates dual pooled glTF photogrammetry & grass/landmark surface scattering"
)]
pub fn update_planetary_surface_props(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    arena: Res<VoidbreakerArenaState>,
    universe: Res<UniverseOrigin>,
    mut lod: ResMut<PlanetLodManager>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut prop_q: Query<
        (
            &mut Transform,
            &mut Visibility,
            &mut Mesh3d,
            &mut MeshMaterial3d<StandardMaterial>,
            &ChildOf,
        ),
        (With<PlanetarySurfaceProp>, Without<PlanetaryGltfProp>),
    >,
    mut gltf_q: Query<
        (&mut Transform, &mut Visibility, &ChildOf),
        (With<PlanetaryGltfProp>, Without<PlanetarySurfaceProp>),
    >,
) {
    if !arena.active {
        return;
    }
    let Some(pid) = lod.active_lod_planet else {
        lod.surface_props.last_key = None;
        lod.surface_props.last_grass_key = None;
        for &ent in &lod.surface_props.entities {
            if let Ok((_, mut vis, _, _, _)) = prop_q.get_mut(ent) {
                *vis = Visibility::Hidden;
            }
        }
        for &ent in &lod.surface_props.gltf_entities {
            if let Ok((_, mut vis, _)) = gltf_q.get_mut(ent) {
                *vis = Visibility::Hidden;
            }
        }
        return;
    };
    let agl = arena.nearest_planet_agl_m.unwrap_or(f32::MAX);
    if agl > 4_800.0 {
        lod.surface_props.last_key = None;
        lod.surface_props.last_grass_key = None;
        for &ent in &lod.surface_props.entities {
            if let Ok((_, mut vis, _, _, _)) = prop_q.get_mut(ent) {
                *vis = Visibility::Hidden;
            }
        }
        for &ent in &lod.surface_props.gltf_entities {
            if let Ok((_, mut vis, _)) = gltf_q.get_mut(ent) {
                *vis = Visibility::Hidden;
            }
        }
        return;
    }
    let Some(entry) = lod.rocky_planets.get(&pid).cloned() else {
        return;
    };
    let Some(body_spec) = universe.bodies.iter().find(|b| b.id == pid) else {
        return;
    };

    let ship_world = universe.render_to_world(arena.ship_pos);
    let ship_dir = (ship_world - body_spec.world_pos)
        .normalize_or_zero()
        .as_vec3();
    if ship_dir.length_squared() < 0.5 {
        return;
    }
    let (face, uv) = dir_to_face_uv(ship_dir);
    let (seed_lo, seed_hi) = (entry.terrain.seed as u32, (entry.terrain.seed >> 32) as u32);
    let grass_idx = match entry.terrain.biome {
        PlanetBiome::OceanicArchipelago => 0_usize,
        PlanetBiome::AridCanyon => 1,
        PlanetBiome::VolcanicBasalt => 2,
        PlanetBiome::IceMoon => 3,
    };

    ensure_prop_pool_assets(&mut lod.surface_props, &mut meshes, &mut materials);
    let (Some(grass_m), Some(crystal_m), Some(outpost_m), Some(crystal_mat), Some(outpost_mat)) = (
        lod.surface_props.grass_mesh.clone(),
        lod.surface_props.crystal_mesh.clone(),
        lod.surface_props.outpost_mesh.clone(),
        lod.surface_props.crystal_mat.clone(),
        lod.surface_props.outpost_mat.clone(),
    ) else {
        return;
    };
    let grass_mat = lod.surface_props.grass_mats[grass_idx].clone();

    if lod.surface_props.entities.is_empty() {
        let near_layer = RenderLayers::layer(NEAR_RENDER_LAYER_IDX);
        for _ in 0..SURFACE_PROP_POOL_SIZE {
            let ent = commands
                .spawn((
                    VoidbreakerEntity,
                    PlanetarySurfaceProp,
                    ChildOf(entry.root_entity),
                    near_layer.clone(),
                    Mesh3d(grass_m.clone()),
                    MeshMaterial3d(grass_mat.clone()),
                    Transform::IDENTITY,
                    Visibility::Hidden,
                ))
                .id();
            lod.surface_props.entities.push(ent);
        }
    }

    let specs = biome_gltf_prop_specs(entry.terrain.biome);
    let scene_handles: [Handle<WorldAsset>; 4] = std::array::from_fn(|b| {
        let id = specs[b].0;
        asset_server.load(
            GltfAssetLabel::Scene(0).from_asset(format!("assets/meshes/props/{id}/{id}.gltf")),
        )
    });
    if lod.surface_props.gltf_entities.is_empty() {
        for idx in 0..GLTF_PROP_POOL_SIZE {
            let ent = commands
                .spawn((
                    VoidbreakerEntity,
                    PlanetaryGltfProp,
                    ChildOf(entry.root_entity),
                    WorldAssetRoot(scene_handles[idx % 4].clone()),
                    Transform::IDENTITY,
                    Visibility::Hidden,
                ))
                .id();
            lod.surface_props.gltf_entities.push(ent);
        }
        lod.surface_props.gltf_planet = Some(pid);
    } else if lod.surface_props.gltf_planet != Some(pid) {
        for (idx, &ent) in lod.surface_props.gltf_entities.iter().enumerate() {
            commands.entity(ent).insert((
                ChildOf(entry.root_entity),
                WorldAssetRoot(scene_handles[idx % 4].clone()),
            ));
        }
        lod.surface_props.gltf_planet = Some(pid);
    }

    // Pass 1: Macro Poly Haven Photogrammetry Trees, Ferns, Boulders & Frontier Outposts (`AGL <= 4,800 m`)
    let cell_u = (uv.x * PROP_GRID_RES as f32).floor() as i32;
    let cell_v = (uv.y * PROP_GRID_RES as f32).floor() as i32;
    let macro_key = (pid, face as u8, cell_u, cell_v);
    let mut mesh_used = 0_usize;

    if lod.surface_props.last_key == Some(macro_key) {
        // Keep outpost/crystal count reserved at the front of `entities` while grass runs below
        mesh_used = 16;
    } else {
        lod.surface_props.last_key = Some(macro_key);
        let mut bucket_cursors = [0_usize; 4];
        let max_per_bucket = GLTF_PROP_POOL_SIZE / 4;
        let eps = 0.0012_f32;

        for dv in -6..=6_i32 {
            for du in -6..=6_i32 {
                let cu = cell_u + du;
                let cv = cell_v + dv;
                if !(0..PROP_GRID_RES).contains(&cu) || !(0..PROP_GRID_RES).contains(&cv) {
                    continue;
                }
                let cell_hash = hash3_u32(seed_lo, seed_hi, cu, cv, face as i32);
                if (cell_hash & 1) != 0 {
                    continue;
                }
                let jx = 0.15 + ((cell_hash >> 4) & 0xFF) as f32 / 255.0 * 0.70;
                let jy = 0.15 + ((cell_hash >> 12) & 0xFF) as f32 / 255.0 * 0.70;
                let u_coord = (cu as f32 + jx) / PROP_GRID_RES as f32;
                let v_coord = (cv as f32 + jy) / PROP_GRID_RES as f32;
                let p_dir = face_uv_to_dir(face, Vec2::new(u_coord, v_coord));
                let height_m = eval_surface_height_m(&entry.terrain, p_dir);
                if entry.has_ocean && height_m < 14.0 {
                    continue;
                }
                let h_u = eval_surface_height_m(
                    &entry.terrain,
                    face_uv_to_dir(face, Vec2::new((u_coord + eps).min(1.0), v_coord)),
                );
                let h_v = eval_surface_height_m(
                    &entry.terrain,
                    face_uv_to_dir(face, Vec2::new(u_coord, (v_coord + eps).min(1.0))),
                );
                let tangent_step = entry.terrain.radius_m * 2.0 * eps;
                let slope_est = ((h_u - height_m).abs() + (h_v - height_m).abs()) / tangent_step;
                if slope_est > 0.38 {
                    continue;
                }

                let roll = (cell_hash >> 20) & 0xFF;
                let yaw = (((cell_hash >> 28) & 0xF) as f32 / 15.0) * std::f32::consts::TAU;
                let size_f = ((cell_hash >> 8) & 0xF) as f32 / 15.0;
                let pos = p_dir * (entry.terrain.radius_m + height_m - 0.35);
                let rot = Quat::from_rotation_arc(Vec3::Y, p_dir) * Quat::from_rotation_y(yaw);

                if roll < 8 && slope_est < 0.16 && mesh_used < 16 {
                    let outpost_scale = 22.0 + size_f * 10.0;
                    let ent = lod.surface_props.entities[mesh_used];
                    if let Ok((mut tf, mut vis, mut mesh_c, mut mat_c, child_of)) =
                        prop_q.get_mut(ent)
                    {
                        tf.translation = pos;
                        tf.rotation = rot;
                        tf.scale = Vec3::splat(outpost_scale);
                        *vis = Visibility::Visible;
                        mesh_c.0 = outpost_m.clone();
                        mat_c.0 = outpost_mat.clone();
                        if child_of.parent() != entry.root_entity {
                            commands.entity(ent).insert(ChildOf(entry.root_entity));
                        }
                    }
                    mesh_used += 1;
                } else if roll < 26 && mesh_used < 16 {
                    let crystal_scale = 5.5 + size_f * 4.5;
                    let ent = lod.surface_props.entities[mesh_used];
                    if let Ok((mut tf, mut vis, mut mesh_c, mut mat_c, child_of)) =
                        prop_q.get_mut(ent)
                    {
                        tf.translation = pos;
                        tf.rotation = rot;
                        tf.scale = Vec3::splat(crystal_scale);
                        *vis = Visibility::Visible;
                        mesh_c.0 = crystal_m.clone();
                        mat_c.0 = crystal_mat.clone();
                        if child_of.parent() != entry.root_entity {
                            commands.entity(ent).insert(ChildOf(entry.root_entity));
                        }
                    }
                    mesh_used += 1;
                } else {
                    let bucket_idx = ((roll as usize) % 4).min(3);
                    if bucket_cursors[bucket_idx] < max_per_bucket {
                        let pool_idx = bucket_cursors[bucket_idx] * 4 + bucket_idx;
                        let ent = lod.surface_props.gltf_entities[pool_idx];
                        let prop_scale = specs[bucket_idx].1
                            + size_f * (specs[bucket_idx].2 - specs[bucket_idx].1);
                        if let Ok((mut tf, mut vis, child_of)) = gltf_q.get_mut(ent) {
                            tf.translation = pos;
                            tf.rotation = rot;
                            tf.scale = Vec3::splat(prop_scale);
                            *vis = Visibility::Visible;
                            if child_of.parent() != entry.root_entity {
                                commands.entity(ent).insert(ChildOf(entry.root_entity));
                            }
                        }
                        bucket_cursors[bucket_idx] += 1;
                    }
                }
            }
        }

        for b in 0..4_usize {
            for slot in bucket_cursors[b]..max_per_bucket {
                let ent = lod.surface_props.gltf_entities[slot * 4 + b];
                if let Ok((_, mut vis, _)) = gltf_q.get_mut(ent) {
                    *vis = Visibility::Hidden;
                }
            }
        }
    }

    // Pass 2: Dense Grass Carpet below `950 m` AGL (`~32 m` spacing fills meadows around trees)
    if agl <= 950.0 {
        let g_u = (uv.x * GRASS_GRID_RES as f32).floor() as i32;
        let g_v = (uv.y * GRASS_GRID_RES as f32).floor() as i32;
        let g_key = (pid, face as u8, g_u, g_v);
        if lod.surface_props.last_grass_key != Some(g_key) {
            lod.surface_props.last_grass_key = Some(g_key);
            let mut cursor = 16_usize;
            'grass: for dv in -5..=5_i32 {
                for du in -5..=5_i32 {
                    if cursor >= lod.surface_props.entities.len() {
                        break 'grass;
                    }
                    let cu = g_u + du;
                    let cv = g_v + dv;
                    if !(0..GRASS_GRID_RES).contains(&cu) || !(0..GRASS_GRID_RES).contains(&cv) {
                        continue;
                    }
                    let grass_hash = hash3_u32(seed_lo ^ 0x4752, seed_hi, cu, cv, face as i32);
                    if grass_hash.trailing_zeros() >= 2 {
                        continue;
                    }
                    let jx = 0.1 + ((grass_hash >> 4) & 0xFF) as f32 / 255.0 * 0.80;
                    let jy = 0.1 + ((grass_hash >> 12) & 0xFF) as f32 / 255.0 * 0.80;
                    let u_coord = (cu as f32 + jx) / GRASS_GRID_RES as f32;
                    let v_coord = (cv as f32 + jy) / GRASS_GRID_RES as f32;
                    let p_dir = face_uv_to_dir(face, Vec2::new(u_coord, v_coord));
                    let height_m = eval_surface_height_m(&entry.terrain, p_dir);
                    if entry.has_ocean && height_m < 8.0 {
                        continue;
                    }
                    let yaw = (((grass_hash >> 24) & 0xF) as f32 / 15.0) * std::f32::consts::TAU;
                    let size_f = ((grass_hash >> 20) & 0xF) as f32 / 15.0;
                    let grass_scale = 3.2 + size_f * 2.8;
                    let ent = lod.surface_props.entities[cursor];
                    if let Ok((mut tf, mut vis, mut mesh_c, mut mat_c, child_of)) =
                        prop_q.get_mut(ent)
                    {
                        tf.translation = p_dir * (entry.terrain.radius_m + height_m - 0.15);
                        tf.rotation =
                            Quat::from_rotation_arc(Vec3::Y, p_dir) * Quat::from_rotation_y(yaw);
                        tf.scale = Vec3::new(grass_scale * 1.25, grass_scale, grass_scale * 1.25);
                        *vis = Visibility::Visible;
                        mesh_c.0 = grass_m.clone();
                        mat_c.0 = grass_mat.clone();
                        if child_of.parent() != entry.root_entity {
                            commands.entity(ent).insert(ChildOf(entry.root_entity));
                        }
                    }
                    cursor += 1;
                }
            }
            for &ent in lod.surface_props.entities.iter().skip(cursor) {
                if let Ok((_, mut vis, _, _, _)) = prop_q.get_mut(ent) {
                    *vis = Visibility::Hidden;
                }
            }
        }
    } else if lod.surface_props.last_grass_key.is_some() || mesh_used < 16 {
        lod.surface_props.last_grass_key = None;
        for &ent in lod.surface_props.entities.iter().skip(mesh_used) {
            if let Ok((_, mut vis, _, _, _)) = prop_q.get_mut(ent) {
                *vis = Visibility::Hidden;
            }
        }
    }
}
