//! Infinite `big_space` 2 km integer-grid (`f64`) 1:1 cosmos, Keplerian orbits (`anise`),
//! 8 Campaign Anchor Systems + deterministic 64-bit infinite galaxy, HYG v4.4 / `OpenNGC` catalogs,
//! asteroid belts, and deep-space asteroid cell streaming for *Vane: Voidbreaker*.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;

use bevy::asset::RenderAssetUsages;
use bevy::ecs::query::QueryFilter;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use glam::DVec3;
use vane_physics::{VANE_GRID_CELL_EDGE_F64, VaneBigPosition, VaneCellCoord, VanePhysicsWorld};
pub use vane_planet::{
    AU_METERS, CAMPAIGN_ANCHOR_COUNT, CampaignAnchorId, SPEED_OF_LIGHT_MPS, SpectralClass,
};
use vane_planet::{
    GalaxyBodyArchetype, OrbitalElements, PlanetBiome, PlanetTerrainSpec, generate_galaxy_system,
    hash3_u32, system_seed_for_index,
};

use crate::slice::resolve_voidbreaker_asset_root;

/// Deep-space streaming grid cell size (`3,400 m` cubes).
pub const ASTEROID_CELL_SIZE_M: f64 = 3_400.0;

/// Half-cell rebase trigger threshold (`1,000 m`, keeping every ship axis within `[-1000, +1000] m`
/// of the active `2,000 m` `big_space` integer origin cell).
pub const FLOATING_ORIGIN_REBASE_M: f64 = VANE_GRID_CELL_EDGE_F64 * 0.5;

/// Near-camera Bevy `RenderLayers` index (`0.05 m – 60 km`: ships, asteroids, Raiders, local planet).
pub const NEAR_RENDER_LAYER_IDX: usize = 0;

/// Far-camera Bevy `RenderLayers` index (`50 km – 50 AU`: skybox, stars, gas giants, distant worlds).
pub const FAR_RENDER_LAYER_IDX: usize = 1;

/// World meters per single Far-Frustum camera coordinate unit (`1 far unit = 100 km`).
pub const FAR_UNIT_M: f64 = 100_000.0;

/// Distance threshold (`m`, inside dual-frustum overlap) where bodies hand off
/// between Near (`1:1`) and Far (`1:100_000`) camera layers so 68 km worlds remain crisp in orbit.
pub const NEAR_FAR_HANDOFF_M: f64 = 260_000.0;

/// Marker placed on every root entity belonging to the live Voidbreaker 3D cosmos/match.
#[derive(Component)]
pub struct VoidbreakerEntity;

/// Marker for the distant sky starfield dome fixed on the Far camera origin.
#[derive(Component)]
pub struct SkyDomeFollower;

/// Marker for the Far-Frustum space camera (`order: 0`, `50 km – 50+ AU`).
#[derive(Component)]
pub struct VoidbreakerFarCamera;

/// Marker linking a Far-Frustum (`RenderLayers::layer(1)`) scaled proxy entity to `CelestialBodySpec::id`.
#[derive(Component)]
pub struct FarCelestialProxy(pub usize);

/// Marker linking a spawned Near-layer celestial body's visual root entity to `CelestialBodySpec::id`.
#[derive(Component)]
pub struct CelestialRootEntity(pub usize);

/// Marker for an orbiting gas-giant ring or rotating star corona shell.
#[derive(Component)]
pub struct RotatingCosmeticShell {
    /// Local spin axis.
    pub axis: Vec3,
    /// Angular speed (`rad/s`).
    pub rate: f32,
}

/// Marker for spherical volumetric planetary cloud shell rendered by `voidbreaker_clouds.wesl`.
#[derive(Component)]
pub struct PlanetCloudShell {
    /// Owning planet `CelestialBodySpec::id`.
    pub body_id: usize,
}

/// Shatterable asteroid instance in an orbital belt or infinite deep-space cell.
#[derive(Component)]
pub struct SpaceAsteroid {
    /// Originating spatial cell (`Some` for infinite-streamed asteroids, `None` for belt asteroids).
    pub cell: Option<IVec3>,
    /// Collision radius (`m`).
    pub radius_m: f32,
    /// Remaining structural integrity (`0` shatters into ore sparks).
    pub hp: f32,
    /// Tumbling spin axis.
    pub spin_axis: Vec3,
    /// Tumbling angular velocity (`rad/s`).
    pub spin_rate: f32,
}

/// Archetype of a procedural celestial body in the current star system.
#[derive(Debug, Clone)]
pub enum CelestialKind {
    /// Blazing physical 1:1 star illuminating the entire system.
    Star {
        /// Spectral class.
        spectral: SpectralClass,
    },
    /// Landable solid rocky planet with seamless Cube-Sphere Quadtree terrain & atmosphere.
    RockyPlanet {
        /// Deterministic `vane-planet` terrain generator spec.
        terrain: PlanetTerrainSpec,
        /// `true` for oceans (`OceanicArchipelago`).
        has_ocean: bool,
        /// Sunlit upper-atmosphere sky color (`sRGB`).
        sky_day_rgb: [f32; 3],
        /// Outer atmospheric envelope thickness (`m`).
        atmosphere_height_m: f32,
        /// Cloud deck opacity `[0.25, 0.85]`.
        cloud_opacity: f32,
    },
    /// Massive banded 1:1 gas giant with optional sweeping planetary ring disk.
    GasGiant {
        /// Primary cloud band tint (`sRGB`).
        primary_rgb: [f32; 3],
        /// Secondary storm belt tint (`sRGB`).
        band_rgb: [f32; 3],
        /// Atmospheric scattering limb tint (`sRGB`).
        halo_rgb: [f32; 3],
        /// Whether planetary rings encircle this gas giant.
        has_rings: bool,
        /// Axial ring tilt (`rad`).
        ring_tilt_rad: f32,
        /// Outer turbulent cloud pressure depth (`m`).
        atmosphere_height_m: f32,
    },
}

/// Authoritative descriptor of a star, planet, or gas giant in the active 1:1 star system.
#[derive(Debug, Clone)]
pub struct CelestialBodySpec {
    /// Sequential body index within the active system (`0` = host star).
    pub id: usize,
    /// Procedural display name (e.g. `"Kharos Prime"`).
    pub name: String,
    /// Double-precision heliocentric position relative to system origin (`m`).
    pub world_pos: DVec3,
    /// Instantaneous Keplerian orbital velocity (`m/s`).
    pub velocity_mps: DVec3,
    /// Mean rendered sphere radius (`m`).
    pub radius_m: f32,
    /// Scientific body radius (`km`).
    pub scientific_radius_km: f64,
    /// Gravitational Hill sphere-of-influence radius (`m`).
    pub hill_soi_m: f64,
    /// Surface gravity (`m/s^2`).
    pub surface_gravity_mps2: f32,
    /// Keplerian elements around the host star (`None` for the star).
    pub orbital_elements: Option<OrbitalElements>,
    /// Kind-specific terrain/star/gas-giant parameters.
    pub kind: CelestialKind,
}

impl CelestialBodySpec {
    /// Concise classification tag for HUD & Star Map readouts.
    #[must_use]
    pub fn kind_label(&self) -> &'static str {
        match &self.kind {
            CelestialKind::Star { spectral } => spectral.label(),
            CelestialKind::RockyPlanet { terrain, .. } => match terrain.biome {
                PlanetBiome::AridCanyon => "Arid Canyon World",
                PlanetBiome::OceanicArchipelago => "Oceanic Archipelago",
                PlanetBiome::VolcanicBasalt => "Volcanic Basalt World",
                PlanetBiome::IceMoon => "Glacial Ice World",
            },
            CelestialKind::GasGiant { has_rings, .. } => {
                if *has_rings {
                    "Ringed Gas Giant"
                } else {
                    "Jovian Gas Giant"
                }
            }
        }
    }

    /// Semi-major orbital radius in AU (`0.0` for the central star).
    #[must_use]
    pub fn semi_major_axis_au(&self) -> f64 {
        self.orbital_elements
            .map_or(0.0, |el| el.semi_major_axis_au)
    }

    /// Outer atmosphere radius (`m`) including atmospheric height envelope.
    #[must_use]
    pub fn atmosphere_outer_radius_m(&self) -> f32 {
        match &self.kind {
            CelestialKind::Star { .. } => self.radius_m * 1.45,
            CelestialKind::RockyPlanet {
                atmosphere_height_m,
                ..
            }
            | CelestialKind::GasGiant {
                atmosphere_height_m,
                ..
            } => self.radius_m + *atmosphere_height_m,
        }
    }
}

/// Orbital asteroid belt encircling a planet, gas giant, or solar orbit.
#[derive(Debug, Clone)]
pub struct AsteroidBeltSpec {
    /// Display name shown in Star Map.
    pub name: String,
    /// Center coordinate in system `DVec3` space.
    pub center: DVec3,
    /// Mean belt radius (`m`).
    pub radius_m: f64,
    /// Radial width (`m`).
    pub half_width_m: f64,
    /// Belt tilt (`rad`).
    pub tilt_rad: f32,
    /// Asteroid count spawned along the arc.
    pub count: usize,
}

/// Reachable neighboring star system available via Hyperdrive Fold Jump (`J` or Star Map).
#[derive(Debug, Clone)]
pub struct JumpSystemTarget {
    /// Target deterministic system index.
    pub system_index: u64,
    /// Generated system name.
    pub name: String,
    /// Dominant star spectral class.
    pub spectral: SpectralClass,
    /// `true` if this system is one of the 8 Campaign Anchor Systems.
    pub is_campaign_anchor: bool,
    /// Approximate jump distance in light-years.
    pub distance_ly: f32,
    /// Number of planets in target system.
    pub planet_count: usize,
}

/// Single bright star entry parsed from baked `hyg_bright_stars.bin` (`CC-BY-SA-4.0`).
#[derive(Debug, Clone, Copy)]
pub struct CatalogStarEntry {
    /// Right ascension (`rad`).
    pub ra_rad: f32,
    /// Declination (`rad`).
    pub dec_rad: f32,
    /// Visual apparent magnitude.
    pub mag: f32,
    /// B-V color index.
    pub ci_bv: f32,
}

/// Single deep-sky object parsed from baked `openngc_nebulae.bin` (`CC-BY-SA-4.0`).
#[derive(Debug, Clone, Copy)]
pub struct CatalogNebulaEntry {
    /// Right ascension (`rad`).
    pub ra_rad: f32,
    /// Declination (`rad`).
    pub dec_rad: f32,
    /// Apparent magnitude.
    pub mag: f32,
    /// Major angular axis (`arcmin`).
    pub maj_ax_arcmin: f32,
    /// Object category (`0` Galaxy, `1` Planetary Nebula, `2` HII/Emission, `3` SNR, `4` Cluster).
    pub kind_id: u32,
}

/// `big_space`-anchored `2 km` integer floating-origin cosmos & infinite deep-space state.
#[derive(Resource)]
pub struct UniverseOrigin {
    /// Active `2,000 m` integer cell coordinates for Bevy render origin `(0, 0, 0)`.
    pub origin_cell: [i64; 3],
    /// Exact double-precision `big_space` ship position (`cell + local_m`).
    pub ship_big_pos: VaneBigPosition,
    /// Cumulative exact `2,000 m` floating-origin rebases executed this session.
    pub rebase_count: u64,
    /// Active deterministic star system index (`0..8` Campaign Anchors, `8..` infinite cosmos).
    pub system_index: u64,
    /// Deterministic 64-bit system seed.
    pub system_seed: u64,
    /// Human-readable active star system name.
    pub system_name: String,
    /// Frost-line distance (`AU`).
    pub frost_line_au: f64,
    /// Celestial bodies (star, rocky planets, gas giants) in the active system.
    pub bodies: Vec<CelestialBodySpec>,
    /// Named asteroid belts in the active system.
    pub belts: Vec<AsteroidBeltSpec>,
    /// Reachable Campaign Anchor Systems + infinite procedural Fold Jump targets.
    pub neighboring_systems: Vec<JumpSystemTarget>,
    /// Currently targeted celestial body index (for HUD marker & Supercruise lock).
    pub selected_body_id: Option<usize>,
    /// Nearest rocky planet currently driving Cube-Sphere LOD patches & gravity.
    pub active_planet_id: Option<usize>,
    /// Cached procedural rocky asteroid meshes (`5` shapes).
    pub asteroid_meshes: Vec<Handle<Mesh>>,
    /// Cached asteroid rock material variants (`5` mineral finishes).
    pub asteroid_materials: Vec<Handle<StandardMaterial>>,
    /// Cached Poly Haven CC0 photogrammetry moon-rock glTF scenes (`moon_rock_01`, `moon_rock_02`).
    pub moon_rock_scenes: Vec<Handle<WorldAsset>>,
    /// Currently resident deep-space asteroid cell coordinates + spawned entities.
    pub streamed_cells: HashMap<IVec3, Vec<Entity>>,
    /// Last quantized grid cell center where deep-space streaming ran.
    pub last_stream_cell: Option<IVec3>,
}

impl Default for UniverseOrigin {
    fn default() -> Self {
        Self::for_system(0)
    }
}

impl UniverseOrigin {
    /// Builds a fresh deterministic 1:1 star system centered around its hero habitable planet
    /// so opening orbit overlooks the planet, close asteroid belt, and distant 1.00 AU star.
    #[expect(
        clippy::too_many_lines,
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        reason = "System generation, orbital anchoring, and Campaign Anchor setup"
    )]
    #[must_use]
    pub fn for_system(system_index: u64) -> Self {
        let blueprint = generate_galaxy_system(system_index, 0.0);
        let bodies: Vec<CelestialBodySpec> = blueprint
            .bodies
            .into_iter()
            .map(|b| CelestialBodySpec {
                id: b.id,
                name: b.name,
                world_pos: b.world_pos_m,
                velocity_mps: b.velocity_mps,
                radius_m: b.render_radius_m as f32,
                scientific_radius_km: b.scientific_radius_km,
                hill_soi_m: b.hill_soi_m,
                surface_gravity_mps2: b.surface_gravity_mps2,
                orbital_elements: b.orbital_elements,
                kind: match b.archetype {
                    GalaxyBodyArchetype::Star { spectral } => CelestialKind::Star { spectral },
                    GalaxyBodyArchetype::RockyPlanet {
                        terrain,
                        has_ocean,
                        sky_day_rgb,
                        atmosphere_height_m,
                        cloud_opacity,
                    } => CelestialKind::RockyPlanet {
                        terrain,
                        has_ocean,
                        sky_day_rgb,
                        atmosphere_height_m,
                        cloud_opacity,
                    },
                    GalaxyBodyArchetype::GasGiant {
                        primary_rgb,
                        band_rgb,
                        halo_rgb,
                        has_rings,
                        ring_tilt_rad,
                        atmosphere_height_m,
                    } => CelestialKind::GasGiant {
                        primary_rgb,
                        band_rgb,
                        halo_rgb,
                        has_rings,
                        ring_tilt_rad,
                        atmosphere_height_m,
                    },
                },
            })
            .collect();

        // Anchor initial spawn ~16 km AGL above the sunlit golden-hour limb of the hero home planet.
        let home_body = bodies.get(blueprint.home_planet_id);
        let home_pos = home_body.map_or(DVec3::new(AU_METERS, 0.0, 0.0), |b| b.world_pos);
        let home_radius_m = home_body.map_or(68_000.0, |b| f64::from(b.radius_m));
        let spawn_dir = DVec3::new(-0.32, 0.56, 0.76).normalize();
        let initial_ship_world = home_pos + spawn_dir * (home_radius_m + 16_200.0);
        let origin_cell = [
            (initial_ship_world.x / VANE_GRID_CELL_EDGE_F64).round() as i64,
            (initial_ship_world.y / VANE_GRID_CELL_EDGE_F64).round() as i64,
            (initial_ship_world.z / VANE_GRID_CELL_EDGE_F64).round() as i64,
        ];
        let origin_m = cell_to_world_m(origin_cell);
        let ship_big_pos = VaneBigPosition::from_anchor_offset(
            VaneCellCoord::new(origin_cell[0], origin_cell[1], origin_cell[2]),
            initial_ship_world - origin_m,
            VANE_GRID_CELL_EDGE_F64,
        );

        // Local frontier asteroid belt near hero planet + orbital debris ring around outer worlds.
        let mut belts = vec![AsteroidBeltSpec {
            name: format!("{} Frontier Belt", blueprint.system_name),
            center: home_pos
                + spawn_dir * (home_radius_m + 24_000.0)
                + DVec3::new(14_000.0, 2_000.0, -9_000.0),
            radius_m: 16_500.0,
            half_width_m: 2_800.0,
            tilt_rad: 0.18,
            count: 52,
        }];
        if let Some(gas) = bodies
            .iter()
            .find(|b| matches!(b.kind, CelestialKind::GasGiant { .. }))
        {
            belts.push(AsteroidBeltSpec {
                name: format!("{} Tropospheric Ring Debris", gas.name),
                center: gas.world_pos,
                radius_m: f64::from(gas.radius_m) * 1.65,
                half_width_m: f64::from(gas.radius_m) * 0.18,
                tilt_rad: 0.36,
                count: 42,
            });
        }

        // Build Hyperdrive Jump list: all Campaign Anchors + adjacent infinite procedural systems.
        let mut jump_indices: Vec<u64> = (0..CAMPAIGN_ANCHOR_COUNT as u64)
            .filter(|&i| i != system_index)
            .collect();
        let next_base = system_index.max(CAMPAIGN_ANCHOR_COUNT as u64 - 1);
        for off in 1..=3_u64 {
            jump_indices.push(next_base + off);
        }

        let neighboring_systems = jump_indices
            .into_iter()
            .map(|target_idx| {
                let target_bp = generate_galaxy_system(target_idx, 0.0);
                let t_seed = system_seed_for_index(target_idx);
                JumpSystemTarget {
                    system_index: target_idx,
                    name: target_bp.system_name,
                    spectral: target_bp.spectral,
                    is_campaign_anchor: target_bp.campaign_anchor.is_some(),
                    distance_ly: 11.8 + ((t_seed % 340) as f32) * 0.25,
                    planet_count: target_bp.bodies.len().saturating_sub(1),
                }
            })
            .collect();

        let initial_target = bodies
            .iter()
            .find(|b| matches!(b.kind, CelestialKind::RockyPlanet { .. }))
            .map(|b| b.id);

        Self {
            origin_cell,
            ship_big_pos,
            rebase_count: 0,
            system_index,
            system_seed: blueprint.seed,
            system_name: blueprint.system_name,
            frost_line_au: blueprint.frost_line_au,
            bodies,
            belts,
            neighboring_systems,
            selected_body_id: initial_target,
            active_planet_id: initial_target,
            asteroid_meshes: Vec::new(),
            asteroid_materials: Vec::new(),
            moon_rock_scenes: Vec::new(),
            streamed_cells: HashMap::new(),
            last_stream_cell: None,
        }
    }

    /// Returns the exact double-precision world coordinate of Bevy render origin `(0, 0, 0)`.
    #[must_use]
    pub fn render_origin(&self) -> DVec3 {
        cell_to_world_m(self.origin_cell)
    }

    /// Converts a heliocentric `DVec3` coordinate into current `Vec3` Bevy Near render space.
    #[must_use]
    pub fn world_to_render(&self, world_pos: DVec3) -> Vec3 {
        (world_pos - self.render_origin()).as_vec3()
    }

    /// Converts a `Vec3` Bevy Near render-space coordinate back to heliocentric `DVec3`.
    #[must_use]
    pub fn render_to_world(&self, render_pos: Vec3) -> DVec3 {
        self.render_origin() + render_pos.as_dvec3()
    }

    /// Keeps `ship_big_pos` synchronized with the current `origin_cell` and `Vec3` render offset.
    pub fn sync_ship_big_pos(&mut self, ship_render_pos: Vec3) {
        self.ship_big_pos = VaneBigPosition::from_anchor_offset(
            VaneCellCoord::new(
                self.origin_cell[0],
                self.origin_cell[1],
                self.origin_cell[2],
            ),
            ship_render_pos.as_dvec3(),
            VANE_GRID_CELL_EDGE_F64,
        );
    }

    /// Advances the ship directly in `f64` along `delta_world_m` and performs exact `2 km`
    /// `big_space` integer-cell rebasing so multi-AU Supercruise accumulates `< 0.1 mm` drift.
    pub fn apply_f64_step_and_rebase<F: QueryFilter>(
        &mut self,
        delta_world_m: DVec3,
        physics: &mut VanePhysicsWorld,
        ship_pos: &mut Vec3,
        near_root_transforms: &mut Query<&mut Transform, F>,
    ) {
        let step_big = VaneBigPosition::from_cell_local(VaneCellCoord::ZERO, delta_world_m)
            .normalized(VANE_GRID_CELL_EDGE_F64);
        let updated = VaneBigPosition {
            cell: [
                self.ship_big_pos.cell[0].saturating_add(step_big.cell[0]),
                self.ship_big_pos.cell[1].saturating_add(step_big.cell[1]),
                self.ship_big_pos.cell[2].saturating_add(step_big.cell[2]),
            ],
            local: self.ship_big_pos.local + step_big.local,
        }
        .normalized(VANE_GRID_CELL_EDGE_F64);

        let delta_cells = [
            updated.cell[0] - self.origin_cell[0],
            updated.cell[1] - self.origin_cell[1],
            updated.cell[2] - self.origin_cell[2],
        ];
        if delta_cells != [0, 0, 0] {
            let shift_m = cell_to_world_m(delta_cells);
            let shift_f32 = shift_m.as_vec3();
            self.origin_cell = updated.cell;
            self.rebase_count += 1;
            for mut tf in near_root_transforms.iter_mut() {
                tf.translation -= shift_f32;
            }
            let _ = physics.rebase_sector(shift_m);
        }
        self.ship_big_pos = updated;
        *ship_pos = updated.local.as_vec3();
    }

    /// Returns the active system's star descriptor.
    #[must_use]
    pub fn star(&self) -> Option<&CelestialBodySpec> {
        self.bodies
            .iter()
            .find(|b| matches!(b.kind, CelestialKind::Star { .. }))
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "2 km cell indices fit smoothly within 53-bit f64 mantissa"
)]
const fn cell_to_world_m(cell: [i64; 3]) -> DVec3 {
    DVec3::new(
        (cell[0] as f64) * VANE_GRID_CELL_EDGE_F64,
        (cell[1] as f64) * VANE_GRID_CELL_EDGE_F64,
        (cell[2] as f64) * VANE_GRID_CELL_EDGE_F64,
    )
}

/// Resolves the `Vane/voidbreaker` root directory cleanly across tests and runtime binaries.
#[must_use]
pub fn voidbreaker_root_dir() -> PathBuf {
    PathBuf::from(resolve_voidbreaker_asset_root())
}

/// Loads baked HYG v4.4 bright stars (`assets/cc-by-sa/catalogs/hyg_bright_stars.bin`).
#[must_use]
pub fn load_hyg_star_catalog() -> Vec<CatalogStarEntry> {
    let path = voidbreaker_root_dir().join("assets/cc-by-sa/catalogs/hyg_bright_stars.bin");
    let Ok(bytes) = fs::read(&path) else {
        return Vec::new();
    };
    if bytes.len() < 8 || &bytes[0..4] != b"VHYG" {
        return Vec::new();
    }
    let count = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    let payload = &bytes[8..];
    let mut stars = Vec::with_capacity(count.min(payload.len() / 16));
    for chunk in payload.as_chunks::<16>().0.iter().take(count) {
        stars.push(CatalogStarEntry {
            ra_rad: f32::from_le_bytes(chunk[0..4].try_into().unwrap_or([0; 4])),
            dec_rad: f32::from_le_bytes(chunk[4..8].try_into().unwrap_or([0; 4])),
            mag: f32::from_le_bytes(chunk[8..12].try_into().unwrap_or([0; 4])),
            ci_bv: f32::from_le_bytes(chunk[12..16].try_into().unwrap_or([0; 4])),
        });
    }
    stars
}

/// Loads baked `OpenNGC` deep-sky objects (`assets/cc-by-sa/catalogs/openngc_nebulae.bin`).
#[must_use]
pub fn load_openngc_nebula_catalog() -> Vec<CatalogNebulaEntry> {
    let path = voidbreaker_root_dir().join("assets/cc-by-sa/catalogs/openngc_nebulae.bin");
    let Ok(bytes) = fs::read(&path) else {
        return Vec::new();
    };
    if bytes.len() < 8 || &bytes[0..4] != b"VNGC" {
        return Vec::new();
    }
    let count = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    let payload = &bytes[8..];
    let mut entries = Vec::with_capacity(count.min(payload.len() / 20));
    for chunk in payload.as_chunks::<20>().0.iter().take(count) {
        let kind_f = f32::from_le_bytes(chunk[16..20].try_into().unwrap_or([0; 4]));
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "Kind ID is 0..=4"
        )]
        let kind_id = kind_f.max(0.0) as u32;
        entries.push(CatalogNebulaEntry {
            ra_rad: f32::from_le_bytes(chunk[0..4].try_into().unwrap_or([0; 4])),
            dec_rad: f32::from_le_bytes(chunk[4..8].try_into().unwrap_or([0; 4])),
            mag: f32::from_le_bytes(chunk[8..12].try_into().unwrap_or([0; 4])),
            maj_ax_arcmin: f32::from_le_bytes(chunk[12..16].try_into().unwrap_or([0; 4])),
            kind_id,
        });
    }
    entries
}

fn equatorial_to_dir(ra_rad: f32, dec_rad: f32) -> Vec3 {
    let cos_d = dec_rad.cos();
    Vec3::new(cos_d * ra_rad.cos(), dec_rad.sin(), cos_d * ra_rad.sin()).normalize_or(Vec3::Z)
}

fn bv_color_to_rgb(bv: f32) -> [f32; 3] {
    let t = bv.clamp(-0.35, 1.9);
    if t < 0.0 {
        [0.68, 0.82, 1.0]
    } else if t < 0.4 {
        [0.86, 0.92, 1.0]
    } else if t < 0.85 {
        [1.0, 0.96, 0.86]
    } else if t < 1.35 {
        [1.0, 0.82, 0.62]
    } else {
        [1.0, 0.66, 0.48]
    }
}

/// Builds an unlit billboard mesh of real HYG v4.4 stars & `OpenNGC` deep-sky patches
/// placed onto the Far-Frustum celestial sphere (falling back to procedural stars if catalog absent).
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_possible_wrap,
    reason = "Constructs batched star/nebula billboard quads on Far celestial sphere"
)]
#[must_use]
pub fn build_catalog_sky_mesh(
    radius: f32,
    stars: &[CatalogStarEntry],
    nebulae: &[CatalogNebulaEntry],
    seed: u64,
) -> Mesh {
    let fallback_count = if stars.is_empty() { 1_200_usize } else { 0 };
    let total_quads = stars.len() + nebulae.len() + fallback_count;
    let mut positions = Vec::with_capacity(total_quads * 4);
    let mut normals = Vec::with_capacity(total_quads * 4);
    let mut uvs = Vec::with_capacity(total_quads * 4);
    let mut colors = Vec::with_capacity(total_quads * 4);
    let mut indices = Vec::with_capacity(total_quads * 6);

    let mut push_quad = |dir: Vec3, half_size: f32, col: [f32; 4]| {
        let ref_up = if dir.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
        let tangent = dir.cross(ref_up).normalize_or(Vec3::X);
        let bitangent = dir.cross(tangent).normalize_or(Vec3::Y);
        let center = dir * radius;
        let base = positions.len() as u32;
        for ((sx, sy), (uv_u, uv_v)) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .into_iter()
            .zip([(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)])
        {
            positions.push((center + (tangent * sx + bitangent * sy) * half_size).to_array());
            normals.push((-dir).to_array());
            uvs.push([uv_u, uv_v]);
            colors.push(col);
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    };

    if stars.is_empty() {
        let s_lo = seed as u32;
        let s_hi = (seed >> 32) as u32;
        for i in 0..fallback_count {
            let h1 = hash3_u32(s_lo, s_hi, i as i32, 11, 29);
            let h2 = hash3_u32(s_lo ^ 0xA5A5, s_hi, i as i32, 47, 73);
            let theta = ((h1 & 0xFFFF) as f32 / 65535.0) * std::f32::consts::TAU;
            let z = (((h1 >> 16) & 0xFFFF) as f32 / 65535.0) * 2.0 - 1.0;
            let r_xy = (1.0 - z * z).max(0.0).sqrt();
            let dir = Vec3::new(r_xy * theta.cos(), z, r_xy * theta.sin()).normalize();
            let ang_size = if h2.trailing_zeros() >= 4 {
                0.0022
            } else {
                0.0009
            };
            push_quad(dir, radius * ang_size, [0.92, 0.96, 1.0, 1.0]);
        }
    } else {
        for s in stars {
            let dir = equatorial_to_dir(s.ra_rad, s.dec_rad);
            let lum = (2.8 - s.mag * 0.34).clamp(0.28, 3.2);
            let ang_r = (0.000_65 + (6.8 - s.mag).max(0.0) * 0.000_26).clamp(0.000_6, 0.002_6);
            let rgb = bv_color_to_rgb(s.ci_bv);
            push_quad(
                dir,
                radius * ang_r,
                [rgb[0] * lum, rgb[1] * lum, rgb[2] * lum, 1.0],
            );
        }
        for n in nebulae {
            let dir = equatorial_to_dir(n.ra_rad, n.dec_rad);
            let arc_rad = (n.maj_ax_arcmin.clamp(2.0, 90.0) / 60.0).to_radians() * 0.5;
            let lum = (1.25 - (n.mag - 4.0) * 0.09).clamp(0.18, 0.95);
            let tint = match n.kind_id {
                0 => [0.85, 0.78, 0.98], // Spiral/Elliptical galaxies
                1 => [0.42, 0.88, 0.96], // Planetary nebulae
                2 => [0.92, 0.44, 0.62], // HII emission nebulae
                3 => [0.38, 0.72, 1.0],  // Supernova remnants
                _ => [0.95, 0.92, 0.78], // Open/Globular clusters
            };
            push_quad(
                dir,
                radius * arc_rad.max(0.0018),
                [tint[0] * lum, tint[1] * lum, tint[2] * lum, 0.75],
            );
        }
    }

    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.insert_indices(Indices::U32(indices));
    mesh
}

/// Generates a displaced jagged rocky asteroid mesh with crisp facets & silicate/iron vertex colors.
#[expect(
    clippy::too_many_lines,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    reason = "Procedural icosphere subdivision & flat-shaded rock vertex attributes"
)]
#[must_use]
pub fn build_faceted_asteroid_mesh(seed: u32) -> Mesh {
    let golden = f32::midpoint(1.0, 5.0_f32.sqrt());
    let base_verts = [
        Vec3::new(-1.0, golden, 0.0).normalize(),
        Vec3::new(1.0, golden, 0.0).normalize(),
        Vec3::new(-1.0, -golden, 0.0).normalize(),
        Vec3::new(1.0, -golden, 0.0).normalize(),
        Vec3::new(0.0, -1.0, golden).normalize(),
        Vec3::new(0.0, 1.0, golden).normalize(),
        Vec3::new(0.0, -1.0, -golden).normalize(),
        Vec3::new(0.0, 1.0, -golden).normalize(),
        Vec3::new(golden, 0.0, -1.0).normalize(),
        Vec3::new(golden, 0.0, 1.0).normalize(),
        Vec3::new(-golden, 0.0, -1.0).normalize(),
        Vec3::new(-golden, 0.0, 1.0).normalize(),
    ];
    let base_tris: [[usize; 3]; 20] = [
        [0, 11, 5],
        [0, 5, 1],
        [0, 1, 7],
        [0, 7, 10],
        [0, 10, 11],
        [1, 5, 9],
        [5, 11, 4],
        [11, 10, 2],
        [10, 7, 6],
        [7, 1, 8],
        [3, 9, 4],
        [3, 4, 2],
        [3, 2, 6],
        [3, 6, 8],
        [3, 8, 9],
        [4, 9, 5],
        [2, 4, 11],
        [6, 2, 10],
        [8, 6, 7],
        [9, 8, 1],
    ];

    let mut verts: Vec<Vec3> = base_verts.to_vec();
    let mut tris: Vec<[usize; 3]> = base_tris.to_vec();

    let mut mid_cache: HashMap<(usize, usize), usize> = HashMap::new();
    let mut get_mid = |a: usize, b: usize, v: &mut Vec<Vec3>| -> usize {
        let key = if a < b { (a, b) } else { (b, a) };
        if let Some(&idx) = mid_cache.get(&key) {
            return idx;
        }
        let mid = ((v[a] + v[b]) * 0.5).normalize();
        let idx = v.len();
        v.push(mid);
        mid_cache.insert(key, idx);
        idx
    };

    // Subdivide 3x (20 -> 80 -> 320 -> 1,280 triangles) for smooth cratered rocky silhouettes
    for _ in 0..3_u8 {
        let mut next_tris = Vec::with_capacity(tris.len() * 4);
        for [a, b, c] in tris {
            let ab = get_mid(a, b, &mut verts);
            let bc = get_mid(b, c, &mut verts);
            let ca = get_mid(c, a, &mut verts);
            next_tris.push([a, ab, ca]);
            next_tris.push([b, bc, ab]);
            next_tris.push([c, ca, bc]);
            next_tris.push([ab, bc, ca]);
        }
        tris = next_tris;
    }

    let smooth_noise3 = |p: Vec3, s_off: u32| -> f32 {
        let fl = p.floor();
        let fr = p - fl;
        let u = fr * fr * (Vec3::splat(3.0) - 2.0 * fr);
        let ix = fl.x as i32;
        let iy = fl.y as i32;
        let iz = fl.z as i32;
        let h = |dx: i32, dy: i32, dz: i32| -> f32 {
            let v = hash3_u32(seed ^ s_off, s_off, ix + dx, iy + dy, iz + dz);
            (v & 0xFFFF) as f32 / 65535.0
        };
        let n00 = h(0, 0, 0) * (1.0 - u.x) + h(1, 0, 0) * u.x;
        let n10 = h(0, 1, 0) * (1.0 - u.x) + h(1, 1, 0) * u.x;
        let n01 = h(0, 0, 1) * (1.0 - u.x) + h(1, 0, 1) * u.x;
        let n11 = h(0, 1, 1) * (1.0 - u.x) + h(1, 1, 1) * u.x;
        let n0 = n00 * (1.0 - u.y) + n10 * u.y;
        let n1 = n01 * (1.0 - u.y) + n11 * u.y;
        n0 * (1.0 - u.z) + n1 * u.z
    };

    // Generate 3..5 deterministic spherical impact craters (bowl depression + raised rim)
    let crater_count = 3 + (seed % 3);
    let mut craters: Vec<(Vec3, f32, f32)> = Vec::with_capacity(crater_count as usize);
    for c_idx in 0..crater_count {
        let hc = hash3_u32(seed, seed ^ 0x43A7, c_idx.cast_signed(), 91, 13);
        let cx = ((hc & 0xFF) as f32 / 127.5) - 1.0;
        let cy = (((hc >> 8) & 0xFF) as f32 / 127.5) - 1.0;
        let cz = (((hc >> 16) & 0xFF) as f32 / 127.5) - 1.0;
        let dir = Vec3::new(cx, cy, cz).normalize_or(Vec3::Y);
        let rad = 0.24 + (((hc >> 24) & 0xFF) as f32 / 255.0) * 0.28;
        let depth = 0.14 + (((hc >> 4) & 0x3F) as f32 / 63.0) * 0.10;
        craters.push((dir, rad, depth));
    }

    let stretch = Vec3::new(
        1.0 + ((seed % 7) as f32) * 0.08,
        0.72 + (((seed >> 3) % 5) as f32) * 0.09,
        0.85 + (((seed >> 6) % 6) as f32) * 0.08,
    );
    let mut ridge_vals = Vec::with_capacity(verts.len());
    let mut displaced = Vec::with_capacity(verts.len());
    for unit_v in &verts {
        let p0 = *unit_v * 2.1 + Vec3::splat(3.7);
        let fbm = smooth_noise3(p0, 0x11) * 0.58
            + smooth_noise3(p0 * 2.15, 0x29) * 0.28
            + smooth_noise3(p0 * 4.5, 0x57) * 0.14;
        let ridged = 1.0 - (fbm * 2.0 - 1.0).abs();
        let mut r_mod = 0.78 + fbm * 0.36 + ridged * 0.10;
        let mut crater_shade = 0.0_f32;
        for &(c_dir, c_rad, c_depth) in &craters {
            let d = unit_v.distance(c_dir) / c_rad;
            if d < 1.35 {
                let bowl = (1.0 - (d * d)).max(0.0);
                let rim = (-(d - 0.96).powi(2) * 28.0).exp() * 0.38;
                r_mod += (-bowl * bowl + rim) * c_depth;
                crater_shade += bowl * 0.24;
            }
        }
        ridge_vals.push((ridged, crater_shade));
        displaced.push((*unit_v * stretch) * r_mod);
    }

    // Area-weighted smooth vertex normals eliminate boxy low-poly facets
    let mut accum_norms = vec![Vec3::ZERO; displaced.len()];
    for &[i0, i1, i2] in &tris {
        let p0 = displaced[i0];
        let p1 = displaced[i1];
        let p2 = displaced[i2];
        let face_n = (p1 - p0).cross(p2 - p0);
        accum_norms[i0] += face_n;
        accum_norms[i1] += face_n;
        accum_norms[i2] += face_n;
    }

    let positions: Vec<[f32; 3]> = displaced.iter().map(|v| (*v).into()).collect();
    let normals: Vec<[f32; 3]> = accum_norms
        .iter()
        .enumerate()
        .map(|(idx, n)| n.normalize_or(verts[idx]).into())
        .collect();
    let uvs: Vec<[f32; 2]> = verts
        .iter()
        .map(|u| {
            [
                u.z.atan2(u.x) / std::f32::consts::TAU + 0.5,
                u.y.asin() / std::f32::consts::PI + 0.5,
            ]
        })
        .collect();
    let colors: Vec<[f32; 4]> = ridge_vals
        .iter()
        .map(|&(ridged, crater_shade)| {
            let tone = (0.42 + ridged * 0.24 - crater_shade).clamp(0.20, 0.78);
            [tone * 1.06, tone * 0.98, tone * 0.92, 1.0]
        })
        .collect();
    let indices: Vec<u32> = tris
        .into_iter()
        .flat_map(|[i0, i1, i2]| [i0 as u32, i1 as u32, i2 as u32])
        .collect();

    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.insert_indices(Indices::U32(indices));
    mesh
}

/// Ensures procedural asteroid meshes/materials and Poly Haven photogrammetry moon-rock scenes exist.
pub fn ensure_asteroid_assets(
    universe: &mut UniverseOrigin,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    asset_server: &AssetServer,
) {
    if universe.moon_rock_scenes.is_empty() {
        for pid in ["moon_rock_01", "moon_rock_02"] {
            universe.moon_rock_scenes.push(
                asset_server.load(
                    GltfAssetLabel::Scene(0)
                        .from_asset(format!("assets/meshes/props/{pid}/{pid}.gltf")),
                ),
            );
        }
    }
    if !universe.asteroid_meshes.is_empty() {
        return;
    }
    for i in 0..5_u32 {
        universe
            .asteroid_meshes
            .push(meshes.add(build_faceted_asteroid_mesh(10_000 + i * 7919)));
    }
    for (r, g, b, metal, rough) in [
        (0.54_f32, 0.48_f32, 0.44_f32, 0.14_f32, 0.88_f32),
        (0.38, 0.40, 0.46, 0.38, 0.72),
        (0.62, 0.44, 0.34, 0.10, 0.90),
        (0.46, 0.48, 0.40, 0.18, 0.85),
        (0.30, 0.31, 0.36, 0.48, 0.68),
    ] {
        universe
            .asteroid_materials
            .push(materials.add(StandardMaterial {
                base_color: Color::srgb(r, g, b),
                metallic: metal,
                perceptual_roughness: rough,
                ..default()
            }));
    }
}

/// Spawns belt asteroids belonging to the active system's [`AsteroidBeltSpec`] list (within Near frustum range).
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "Belt index counts are <= 100 and hashed into orbital positions"
)]
pub fn spawn_belt_asteroids(commands: &mut Commands, universe: &UniverseOrigin) {
    if universe.asteroid_meshes.is_empty() || universe.asteroid_materials.is_empty() {
        return;
    }
    let ship_world = universe.render_origin();
    for (b_idx, belt) in universe.belts.iter().enumerate() {
        // Only spawn belt asteroids whose belt lies within Near/orbital reach of spawn.
        if (belt.center - ship_world).length() > 150_000.0 + belt.radius_m {
            continue;
        }
        let tilt = Quat::from_rotation_x(belt.tilt_rad);
        let center_render = universe.world_to_render(belt.center);
        for i in 0..belt.count {
            let h = hash3_u32(
                b_idx as u32 + 11,
                (universe.system_seed >> 32) as u32,
                i as i32,
                b_idx as i32,
                77,
            );
            let frac = (i as f32) / (belt.count.max(1) as f32);
            let jitter_a = ((h & 0xFF) as f32 / 255.0 - 0.5) * 0.14;
            let angle = frac * std::f32::consts::TAU + jitter_a;
            let radial_jitter = (((h >> 8) & 0xFF) as f32 / 255.0 - 0.5) * 2.0;
            let r = (belt.radius_m as f32) + radial_jitter * (belt.half_width_m as f32);
            let vertical = (((h >> 16) & 0xFF) as f32 / 255.0 - 0.5) * 950.0;

            let local_pt = tilt * Vec3::new(angle.cos() * r, vertical, angle.sin() * r);
            let scale = 14.0 + (((h >> 24) & 0x1F) as f32) * 3.8;
            let spin_axis = Vec3::new(((h & 7) as f32) - 3.5, (((h >> 3) & 7) as f32) - 3.5, 1.2)
                .normalize_or(Vec3::Y);
            let spin_rate = 0.12 + (((h >> 6) & 0xF) as f32) * 0.025;
            let ast = SpaceAsteroid {
                cell: None,
                radius_m: scale * 1.15,
                hp: 2.0 + scale * 0.04,
                spin_axis,
                spin_rate,
            };
            if i.is_multiple_of(2) && !universe.moon_rock_scenes.is_empty() {
                let scene =
                    universe.moon_rock_scenes[(i / 2) % universe.moon_rock_scenes.len()].clone();
                commands.spawn((
                    VoidbreakerEntity,
                    ast,
                    WorldAssetRoot(scene),
                    Transform::from_translation(center_render + local_pt)
                        .with_scale(Vec3::splat(scale * 9.5)),
                ));
            } else {
                let mesh = universe.asteroid_meshes[i % universe.asteroid_meshes.len()].clone();
                let mat = universe.asteroid_materials
                    [(i + b_idx) % universe.asteroid_materials.len()]
                .clone();
                commands.spawn((
                    VoidbreakerEntity,
                    ast,
                    Mesh3d(mesh),
                    MeshMaterial3d(mat),
                    Transform::from_translation(center_render + local_pt)
                        .with_scale(Vec3::splat(scale)),
                ));
            }
        }
    }
}

/// Streams deep-space procedural asteroids cleanly across `3.4 km` deterministic `IVec3` cells
/// whenever the player flies outside planetary atmospheres.
#[expect(
    clippy::too_many_lines,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    reason = "Streams deterministic 3D space cells (<= 4 asteroids per cell) across infinite coordinates"
)]
pub fn stream_deep_space_asteroids(
    commands: &mut Commands,
    universe: &mut UniverseOrigin,
    player_render_pos: Vec3,
) {
    if universe.asteroid_meshes.is_empty() || universe.asteroid_materials.is_empty() {
        return;
    }

    let player_world = universe.render_to_world(player_render_pos);
    for body in &universe.bodies {
        let dist = (player_world - body.world_pos).length();
        if dist < f64::from(body.atmosphere_outer_radius_m()) + 2_200.0 {
            if !universe.streamed_cells.is_empty() {
                for (_, entities) in universe.streamed_cells.drain() {
                    for e in entities {
                        commands.entity(e).despawn();
                    }
                }
                universe.last_stream_cell = None;
            }
            return;
        }
    }

    let center_cell = IVec3::new(
        (player_world.x / ASTEROID_CELL_SIZE_M).floor() as i32,
        (player_world.y / ASTEROID_CELL_SIZE_M).floor() as i32,
        (player_world.z / ASTEROID_CELL_SIZE_M).floor() as i32,
    );

    if universe.last_stream_cell == Some(center_cell) {
        return;
    }
    universe.last_stream_cell = Some(center_cell);

    let mut desired = HashSet::new();
    for dz in -1..=1 {
        for dy in -1..=1 {
            for dx in -1..=1 {
                desired.insert(center_cell + IVec3::new(dx, dy, dz));
            }
        }
    }

    let stale: Vec<IVec3> = universe
        .streamed_cells
        .keys()
        .copied()
        .filter(|c| !desired.contains(c))
        .collect();
    for c in stale {
        if let Some(entities) = universe.streamed_cells.remove(&c) {
            for e in entities {
                commands.entity(e).despawn();
            }
        }
    }

    let seed_lo = universe.system_seed as u32;
    let seed_hi = (universe.system_seed >> 32) as u32;
    for cell in desired {
        if universe.streamed_cells.contains_key(&cell) {
            continue;
        }
        let cell_hash = hash3_u32(seed_lo, seed_hi, cell.x, cell.y, cell.z);
        if !cell_hash.is_multiple_of(3) && cell_hash.trailing_zeros() < 3 {
            universe.streamed_cells.insert(cell, Vec::new());
            continue;
        }
        let count = 2 + ((cell_hash >> 4) % 4) as usize;
        let mut spawned = Vec::with_capacity(count);
        for i in 0..count {
            let h = hash3_u32(
                seed_lo.wrapping_add(i as u32 * 97),
                seed_hi,
                cell.x,
                cell.y,
                cell.z,
            );
            let ox = (f64::from(h & 0xFF) / 255.0) * ASTEROID_CELL_SIZE_M;
            let oy = (f64::from((h >> 8) & 0xFF) / 255.0) * ASTEROID_CELL_SIZE_M;
            let oz = (f64::from((h >> 16) & 0xFF) / 255.0) * ASTEROID_CELL_SIZE_M;
            let world_pos = DVec3::new(
                f64::from(cell.x) * ASTEROID_CELL_SIZE_M + ox,
                f64::from(cell.y) * ASTEROID_CELL_SIZE_M + oy,
                f64::from(cell.z) * ASTEROID_CELL_SIZE_M + oz,
            );
            let overlaps_body = universe.bodies.iter().any(|b| {
                (world_pos - b.world_pos).length()
                    < f64::from(b.atmosphere_outer_radius_m()) + 800.0
            });
            if overlaps_body {
                continue;
            }

            let rock_scale = 16.0 + (((h >> 24) & 0x1F) as f32) * 3.2;
            let render_pos = universe.world_to_render(world_pos);
            let ast = SpaceAsteroid {
                cell: Some(cell),
                radius_m: rock_scale * 1.15,
                hp: 2.0 + rock_scale * 0.04,
                spin_axis: Vec3::new(1.0, ((h & 3) as f32) - 1.5, 0.7).normalize(),
                spin_rate: 0.14 + (((h >> 5) & 7) as f32) * 0.03,
            };
            let ent = if i.is_multiple_of(2) && !universe.moon_rock_scenes.is_empty() {
                let scene =
                    universe.moon_rock_scenes[(i / 2) % universe.moon_rock_scenes.len()].clone();
                commands
                    .spawn((
                        VoidbreakerEntity,
                        ast,
                        WorldAssetRoot(scene),
                        Transform::from_translation(render_pos)
                            .with_scale(Vec3::splat(rock_scale * 9.5)),
                    ))
                    .id()
            } else {
                let mesh = universe.asteroid_meshes[i % universe.asteroid_meshes.len()].clone();
                let mat = universe.asteroid_materials
                    [(i + (h as usize)) % universe.asteroid_materials.len()]
                .clone();
                commands
                    .spawn((
                        VoidbreakerEntity,
                        ast,
                        Mesh3d(mesh),
                        MeshMaterial3d(mat),
                        Transform::from_translation(render_pos).with_scale(Vec3::splat(rock_scale)),
                    ))
                    .id()
            };
            spawned.push(ent);
        }
        universe.streamed_cells.insert(cell, spawned);
    }
}

/// Rebases Near-layer `origin_cell` in exact `2,000 m` (`big_space`) integer multiples
/// whenever the player ship strays beyond `1,000 m` along any axis, preserving sub-millimeter
/// `oxijolt` & GPU vertex precision across `30+ AU`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "Per-axis cell deltas fit comfortably inside i64"
)]
pub fn maybe_rebase_floating_origin<F: QueryFilter>(
    universe: &mut UniverseOrigin,
    physics: &mut VanePhysicsWorld,
    ship_pos: &mut Vec3,
    root_transforms: &mut Query<&mut Transform, F>,
) {
    let max_axis = ship_pos.x.abs().max(ship_pos.y.abs()).max(ship_pos.z.abs());
    if f64::from(max_axis) <= FLOATING_ORIGIN_REBASE_M {
        universe.sync_ship_big_pos(*ship_pos);
        return;
    }

    let delta_cells = [
        (f64::from(ship_pos.x) / VANE_GRID_CELL_EDGE_F64).round() as i64,
        (f64::from(ship_pos.y) / VANE_GRID_CELL_EDGE_F64).round() as i64,
        (f64::from(ship_pos.z) / VANE_GRID_CELL_EDGE_F64).round() as i64,
    ];
    if delta_cells == [0, 0, 0] {
        universe.sync_ship_big_pos(*ship_pos);
        return;
    }

    let shift = cell_to_world_m(delta_cells);
    let shift_f32 = shift.as_vec3();
    universe.origin_cell[0] += delta_cells[0];
    universe.origin_cell[1] += delta_cells[1];
    universe.origin_cell[2] += delta_cells[2];
    universe.rebase_count += 1;

    *ship_pos -= shift_f32;
    for mut tf in root_transforms.iter_mut() {
        tf.translation -= shift_f32;
    }
    let _ = physics.rebase_sector(shift);
    universe.sync_ship_big_pos(*ship_pos);
}
