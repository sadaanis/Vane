//! Live Bevy `0.20` custom `.wesl` shader materials for *Vane: Voidbreaker*:
//! - [`PlanetTerrainMaterial`] — Planet-locked multi-scale triplanar PBR + slope cliff/snow/shore blending + aerial haze
//! - [`VolumetricCloudMaterial`] — Analytic 3D raymarched spherical cumulus deck with Beer-Powder + blue-noise jitter
//! - [`PlanetOceanMaterial`] — Animated spherical-tangent wave normals, Schlick Fresnel sky reflections & solar glints
//! - [`EntryPlasmaMaterial`] — Roaring incandescent Fresnel/FBM bow-shock plasma compression sheath

use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{Material, MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;

/// GPU uniform block for [`PlanetTerrainMaterial`].
#[derive(Clone, Copy, Debug, ShaderType)]
pub struct PlanetTerrainUniforms {
    /// `xyz = planet_center` in active render space, `w = radius_m`.
    pub planet_center_radius: Vec4,
    /// `xyz = normalized sun direction`, `w = peak mountain amplitude_m`.
    pub sun_dir_amp: Vec4,
    /// `rgb = upper atmosphere sky tint`, `w = atmosphere height_m`.
    pub sky_tint_atmo: Vec4,
    /// `x = biome_id (0..3)`, `y = has_ocean (0 or 1)`, `z = tile_scale`, `w = elapsed_secs`.
    pub biome_params: Vec4,
}

/// Live custom WESL material for seamless orbital & Cube-Sphere LOD planetary terrain.
#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct PlanetTerrainMaterial {
    /// Shader uniform parameters.
    #[uniform(0)]
    pub uniforms: PlanetTerrainUniforms,
    /// Flatland/grass/sand 2K KTX2 Poly Haven albedo texture.
    #[texture(1)]
    #[sampler(2)]
    pub flat_tex: Handle<Image>,
    /// Steep canyon/cliff 2K KTX2 Poly Haven rock texture.
    #[texture(3)]
    #[sampler(4)]
    pub cliff_tex: Handle<Image>,
    /// Alpine snow / pale beach 2K KTX2 Poly Haven texture.
    #[texture(5)]
    #[sampler(6)]
    pub peak_tex: Handle<Image>,
    /// Flatland/grass/sand 2K KTX2 Poly Haven normal map.
    #[texture(7)]
    #[sampler(8)]
    pub flat_norm_tex: Handle<Image>,
    /// Steep canyon/cliff 2K KTX2 Poly Haven rock normal map.
    #[texture(9)]
    #[sampler(10)]
    pub cliff_norm_tex: Handle<Image>,
    /// Flatland/grass/sand 2K KTX2 Poly Haven ORMH (AO/Roughness) map.
    #[texture(11)]
    #[sampler(12)]
    pub flat_ormh_tex: Handle<Image>,
    /// Steep canyon/cliff 2K KTX2 Poly Haven ORMH (AO/Roughness) map.
    #[texture(13)]
    #[sampler(14)]
    pub cliff_ormh_tex: Handle<Image>,
}

impl Material for PlanetTerrainMaterial {
    fn fragment_shader() -> ShaderRef {
        "assets/shaders/voidbreaker_terrain.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Opaque
    }
}

/// GPU uniform block for [`VolumetricCloudMaterial`].
#[derive(Clone, Copy, Debug, ShaderType)]
pub struct VolumetricCloudUniforms {
    /// `xyz = planet_center` in render space, `w = radius_m`.
    pub planet_center_radius: Vec4,
    /// `x = cloud base altitude_m`, `y = cloud top altitude_m`, `z = coverage`, `w = density_scale`.
    pub cloud_band_params: Vec4,
    /// `xyz = sun direction`, `w = elapsed_secs`.
    pub sun_dir_time: Vec4,
    /// `rgb = sunlit cloud top color`, `w = unused`.
    pub sun_color_pad: Vec4,
    /// `rgb = shadowed cloud bottom ambient color`, `w = unused`.
    pub ambient_color_pad: Vec4,
}

/// Live Nubis 3D-texture raymarched volumetric cloud shell rendered from both orbit and surface skies.
#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct VolumetricCloudMaterial {
    /// Shader uniform parameters.
    #[uniform(0)]
    pub uniforms: VolumetricCloudUniforms,
    /// Seamless 64³ 3D Perlin-Worley + Worley FBM base cloud shape texture.
    #[texture(1, dimension = "3d")]
    #[sampler(2)]
    pub shape_tex: Handle<Image>,
    /// Seamless 32³ 3D high-frequency Worley detail erosion texture.
    #[texture(3, dimension = "3d")]
    #[sampler(4)]
    pub detail_tex: Handle<Image>,
}

impl Material for VolumetricCloudMaterial {
    fn fragment_shader() -> ShaderRef {
        "assets/shaders/voidbreaker_clouds.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Premultiplied
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        // Double-sided single-hit raymarch handles outside-orbit (front face) & inside-sky (back face).
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

/// GPU uniform block for [`PlanetOceanMaterial`].
#[derive(Clone, Copy, Debug, ShaderType)]
pub struct PlanetOceanUniforms {
    /// `xyz = planet_center` in render space, `w = ocean radius_m`.
    pub planet_center_radius: Vec4,
    /// `xyz = sun direction`, `w = elapsed_secs`.
    pub sun_dir_time: Vec4,
    /// Shallow turquoise water albedo.
    pub shallow_color: Vec4,
    /// Deep abyssal sapphire/cobalt water albedo.
    pub deep_color: Vec4,
    /// Reflected atmospheric sky color.
    pub sky_color: Vec4,
}

/// Live animated Gerstner-wave & Fresnel specular planetary ocean surface shader.
#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct PlanetOceanMaterial {
    /// Shader uniform parameters.
    #[uniform(0)]
    pub uniforms: PlanetOceanUniforms,
}

impl Material for PlanetOceanMaterial {
    fn fragment_shader() -> ShaderRef {
        "assets/shaders/voidbreaker_ocean.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Opaque
    }
}

/// GPU uniform block for [`EntryPlasmaMaterial`].
#[derive(Clone, Copy, Debug, ShaderType)]
pub struct EntryPlasmaUniforms {
    /// `x = intensity [0, 1]`, `y = elapsed_secs`, `z = speed_norm`, `w = 0.0`.
    pub params: Vec4,
}

/// Live additive HDR bow-shock plasma flame shader for hypersonic atmospheric entry.
#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct EntryPlasmaMaterial {
    /// Shader uniform parameters.
    #[uniform(0)]
    pub uniforms: EntryPlasmaUniforms,
}

impl Material for EntryPlasmaMaterial {
    fn fragment_shader() -> ShaderRef {
        "assets/shaders/voidbreaker_plasma.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Add
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

/// GPU uniform block for [`VoidbreakerSkyboxMaterial`].
#[derive(Clone, Copy, Debug, ShaderType)]
pub struct SkyboxUniforms {
    /// `x = starfield visibility [0, 1]`, `y = elapsed_secs`, `z = system_seed_phase`, `w = 0.0`.
    pub washout_time: Vec4,
}

/// Seamless direction-sampled deep-space equirectangular starmap & 3D procedural nebula skybox.
#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct VoidbreakerSkyboxMaterial {
    /// Shader uniform parameters.
    #[uniform(0)]
    pub uniforms: SkyboxUniforms,
    /// Equirectangular 8K BC6H NASA SVS deep-star skybox texture.
    #[texture(1)]
    #[sampler(2)]
    pub starmap_tex: Handle<Image>,
}

impl Material for VoidbreakerSkyboxMaterial {
    fn fragment_shader() -> ShaderRef {
        "assets/shaders/voidbreaker_skybox.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Opaque
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

/// GPU uniform block for [`StarCatalogMaterial`].
#[derive(Clone, Copy, Debug, ShaderType)]
pub struct StarCatalogUniforms {
    /// `x = starfield visibility [0, 1]`, `yzw = 0.0`.
    pub washout_pad: Vec4,
}

/// Radial-Gaussian soft billboard shader for HYG v4.4 stars & `OpenNGC` deep-sky nebulae.
#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct StarCatalogMaterial {
    /// Shader uniform parameters.
    #[uniform(0)]
    pub uniforms: StarCatalogUniforms,
}

impl Material for StarCatalogMaterial {
    fn fragment_shader() -> ShaderRef {
        "assets/shaders/voidbreaker_catalog.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Add
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

/// GPU uniform block for [`ThrusterPlumeMaterial`].
#[derive(Clone, Copy, Debug, ShaderType)]
pub struct ThrusterPlumeUniforms {
    /// `x = thrust_intensity [0, 1.5]`, `y = elapsed_secs`, `z = boost_factor [0, 1]`, `w = 0.0`.
    pub params: Vec4,
    /// Inner hot plasma core HDR color.
    pub core_color: Vec4,
    /// Outer glowing ion envelope HDR color.
    pub outer_color: Vec4,
}

/// Additive supersonic Mach-diamond plasma exhaust shader for starfighter thrusters.
#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct ThrusterPlumeMaterial {
    /// Shader uniform parameters.
    #[uniform(0)]
    pub uniforms: ThrusterPlumeUniforms,
}

impl Material for ThrusterPlumeMaterial {
    fn fragment_shader() -> ShaderRef {
        "assets/shaders/voidbreaker_thruster.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Add
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

/// GPU uniform block for [`HexShieldMaterial`].
#[derive(Clone, Copy, Debug, ShaderType)]
pub struct HexShieldUniforms {
    /// `xyz = hit direction`, `w = seconds since impact`.
    pub hit_dir_age: Vec4,
    /// `x = shield integrity [0, 1]`, `y = impact flash [0, 1]`, `z = elapsed_secs`, `w = hex_scale`.
    pub params_time: Vec4,
    /// `rgb = HDR shield tint`, `w = 1.0`.
    pub base_color: Vec4,
}

/// Additive triplanar honeycomb hex energy shield material with traveling impact ripples.
#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct HexShieldMaterial {
    /// Shader uniform parameters.
    #[uniform(0)]
    pub uniforms: HexShieldUniforms,
}

impl Material for HexShieldMaterial {
    fn fragment_shader() -> ShaderRef {
        "assets/shaders/voidbreaker_shield.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Add
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

/// GPU uniform block for [`BlackHoleMaterial`].
#[derive(Clone, Copy, Debug, ShaderType)]
pub struct BlackHoleUniforms {
    /// `x = elapsed_s`, `y = schwarzschild_radius_frac`, `z = disk_intensity`, `w = doppler_strength`.
    pub params_time: Vec4,
    /// `rgb = hot blue-white inner accretion disk edge`, `w = 1.0`.
    pub disk_inner_color: Vec4,
    /// `rgb = incandescent amber-orange outer accretion disk`, `w = 1.0`.
    pub disk_outer_color: Vec4,
}

/// Relativistic Schwarzschild black hole material with Einstein photon ring & Doppler beaming.
#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct BlackHoleMaterial {
    /// Shader uniform parameters.
    #[uniform(0)]
    pub uniforms: BlackHoleUniforms,
}

impl Material for BlackHoleMaterial {
    fn fragment_shader() -> ShaderRef {
        "assets/shaders/voidbreaker_blackhole.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}
