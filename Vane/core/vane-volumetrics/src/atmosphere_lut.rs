//! Raymarched Rayleigh + Mie + Ozone atmosphere LUT baking, daytime starfield washout,
//! and analytic planet-ring / eclipse shadows (`sebh-atmosphere-wgpu` / `OpenSpace` MIT model).

use std::sync::mpsc;

use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use vane_shader_guard::{ShaderSourceKind, validate_untrusted_shader};
use wgpu::util::DeviceExt;

use crate::VolumetricsError;

/// Embedded WGSL source for the Rayleigh + Mie + Ozone atmosphere transmittance/sky LUT pass.
pub const ATMOSPHERE_LUT_WGSL: &str = include_str!("shaders/atmosphere_lut.wgsl");

/// Validates `shaders/atmosphere_lut.wgsl` against `vane-shader-guard`.
///
/// # Errors
/// Returns [`VolumetricsError::ShaderGuard`] if WGSL validation or loop checks fail.
pub fn validate_atmosphere_lut_shader() -> Result<(), VolumetricsError> {
    validate_untrusted_shader(ATMOSPHERE_LUT_WGSL, ShaderSourceKind::Wgsl)
        .map(|_| ())
        .map_err(|err| VolumetricsError::ShaderGuard(format!("atmosphere_lut.wgsl: {err}")))
}

/// Physical parameters for baking a planet's Rayleigh + Mie + Ozone atmosphere LUT.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AtmosphereLutParams {
    /// Rocky or ocean surface radius in meters.
    pub surface_radius_m: f32,
    /// Outer exosphere radius in meters.
    pub atmosphere_top_m: f32,
    /// Rayleigh scattering multiplier.
    pub rayleigh_scale: f32,
    /// Mie aerosol multiplier.
    pub mie_scale: f32,
    /// Ozone Chappuis-band absorption multiplier.
    pub ozone_scale: f32,
    /// Normalized world/planet-local direction toward the primary star.
    pub sun_dir: Vec3,
}

impl Default for AtmosphereLutParams {
    fn default() -> Self {
        Self {
            surface_radius_m: 12_000.0,
            atmosphere_top_m: 16_500.0,
            rayleigh_scale: 1.0,
            mie_scale: 0.35,
            ozone_scale: 1.0,
            sun_dir: Vec3::new(0.45, 0.78, 0.43).normalize(),
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct AtmosphereLutUniformsGpu {
    width: u32,
    height: u32,
    surface_radius_m: f32,
    atmosphere_top_m: f32,
    rayleigh_scale: f32,
    mie_scale: f32,
    ozone_scale: f32,
    _pad0: f32,
    sun_dir: [f32; 4],
}

/// Output buffer from [`GpuAtmosphereLutBaker::bake_transmittance_sky_lut`].
#[derive(Debug, Clone)]
pub struct AtmosphereLutResult {
    /// Active GPU adapter name executing `atmosphere_lut.wgsl`.
    pub adapter_name: String,
    /// Per-texel `[sky_r, sky_g, sky_b, luminance_transmittance]`.
    pub texels: Vec<[f32; 4]>,
    /// LUT width in texels.
    pub width: u32,
    /// LUT height in texels.
    pub height: u32,
}

/// Headless `wgpu 30.0.2` compute pipeline executing `atmosphere_lut.wgsl`.
pub struct GpuAtmosphereLutBaker {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::ComputePipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    adapter_name: String,
}

impl GpuAtmosphereLutBaker {
    /// Initializes a headless `wgpu 30.0.2` compute baker for `atmosphere_lut.wgsl`.
    ///
    /// # Errors
    /// Returns [`VolumetricsError`] if shader guard or Vulkan/GPU initialization fails.
    pub fn new_headless() -> Result<Self, VolumetricsError> {
        validate_atmosphere_lut_shader()?;
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| VolumetricsError::Gpu(err.to_string()))?;

        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = rt
            .block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
                ..Default::default()
            }))
            .map_err(|err| VolumetricsError::Gpu(format!("no GPU adapter for atmo LUT: {err}")))?;
        let adapter_name = adapter.get_info().name;

        let (device, queue) = rt
            .block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                label: Some("vane-volumetrics-atmo-lut"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                experimental_features: wgpu::ExperimentalFeatures::disabled(),
                memory_hints: wgpu::MemoryHints::Performance,
                trace: wgpu::Trace::Off,
            }))
            .map_err(|err| VolumetricsError::Gpu(format!("request_device failed: {err}")))?;

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("atmosphere_lut.wgsl"),
            source: wgpu::ShaderSource::Wgsl(ATMOSPHERE_LUT_WGSL.into()),
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("atmo_lut_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });

        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("atmo_lut_pipeline_layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });

        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("atmo_lut_pipeline"),
            layout: Some(&layout),
            module: &shader,
            entry_point: Some("main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });

        Ok(Self {
            device,
            queue,
            pipeline,
            bind_group_layout,
            adapter_name,
        })
    }

    /// Bakes a `(width x height)` skyview + optical transmittance LUT on GPU.
    ///
    /// # Errors
    /// Returns [`VolumetricsError::Gpu`] on invalid dimensions or readback failure.
    pub fn bake_transmittance_sky_lut(
        &self,
        width: u32,
        height: u32,
        params: &AtmosphereLutParams,
    ) -> Result<AtmosphereLutResult, VolumetricsError> {
        let count = usize::try_from(width.saturating_mul(height))
            .map_err(|err| VolumetricsError::Gpu(err.to_string()))?;
        if count == 0 {
            return Err(VolumetricsError::Gpu(
                "atmosphere LUT dimensions must be non-zero".to_owned(),
            ));
        }

        let sun_n = params.sun_dir.normalize_or(Vec3::Y);
        let uniforms = AtmosphereLutUniformsGpu {
            width,
            height,
            surface_radius_m: params.surface_radius_m.max(100.0),
            atmosphere_top_m: params.atmosphere_top_m.max(params.surface_radius_m + 500.0),
            rayleigh_scale: params.rayleigh_scale.clamp(0.0, 10.0),
            mie_scale: params.mie_scale.clamp(0.0, 10.0),
            ozone_scale: params.ozone_scale.clamp(0.0, 10.0),
            _pad0: 0.0,
            sun_dir: [sun_n.x, sun_n.y, sun_n.z, 0.0],
        };
        let uniform_buf = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("atmo_lut_uniforms"),
                contents: bytemuck::bytes_of(&uniforms),
                usage: wgpu::BufferUsages::UNIFORM,
            });

        let out_bytes = u64::try_from(count * std::mem::size_of::<[f32; 4]>())
            .map_err(|err| VolumetricsError::Gpu(err.to_string()))?;
        let out_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("atmo_lut_out"),
            size: out_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let readback_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("atmo_lut_readback"),
            size: out_bytes,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("atmo_lut_bg"),
            layout: &self.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: out_buf.as_entire_binding(),
                },
            ],
        });

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("atmo_lut_encoder"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("atmo_lut_pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
        }
        encoder.copy_buffer_to_buffer(&out_buf, 0, &readback_buf, 0, out_bytes);
        self.queue.submit([encoder.finish()]);

        let slice = readback_buf.slice(..);
        let (tx, rx) = mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        rx.recv()
            .map_err(|err| VolumetricsError::Gpu(format!("map channel failed: {err}")))?
            .map_err(|err| VolumetricsError::Gpu(format!("map_async failed: {err}")))?;

        let view = slice
            .get_mapped_range()
            .map_err(|err| VolumetricsError::Gpu(format!("get_mapped_range failed: {err}")))?;
        let texels: Vec<[f32; 4]> = bytemuck::cast_slice(&view).to_vec();
        drop(view);
        readback_buf.unmap();

        Ok(AtmosphereLutResult {
            adapter_name: self.adapter_name.clone(),
            texels,
            width,
            height,
        })
    }
}

/// Computes atmospheric starfield radiance visibility multiplier `[0.04, 1.0]` using Beer-Lambert
/// air-mass washout `exp(-tau_optical * sun_elevation.max(0.0))` so sunlit skies cleanly fade stars
/// while night skies and orbit preserve deep space contrast.
#[must_use]
pub fn starfield_washout_factor(
    altitude_m: f32,
    atmosphere_height_m: f32,
    sun_elevation_sin: f32,
) -> f32 {
    if atmosphere_height_m <= 1.0 || altitude_m >= atmosphere_height_m {
        return 1.0;
    }
    let h_norm = (altitude_m.max(0.0) / atmosphere_height_m).clamp(0.0, 1.0);
    // Optical sky scatter peaks near sea level (tau ~= 4.5) and drops exponentially above cloud tops.
    let tau_optical = 4.5 * (1.0 - h_norm).powi(2);
    let solar_day_weight = sun_elevation_sin.max(0.0);
    (-tau_optical * solar_day_weight).exp().clamp(0.04, 1.0)
}

/// Analytic ray-plane planetary ring shadow transmittance `[0.25, 1.0]` onto terrain and clouds.
#[must_use]
pub fn analytic_ring_shadow_factor(
    world_pos: Vec3,
    planet_center: Vec3,
    ring_normal: Vec3,
    ring_inner_r: f32,
    ring_outer_r: f32,
    sun_dir: Vec3,
) -> f32 {
    let n = ring_normal.normalize_or(Vec3::Y);
    let s = sun_dir.normalize_or(Vec3::Y);
    let denom = n.dot(s);
    if denom.abs() < 1e-4 || ring_outer_r <= ring_inner_r {
        return 1.0;
    }
    let rel = world_pos - planet_center;
    let t = -rel.dot(n) / denom;
    if t <= 0.0 {
        return 1.0;
    }
    let hit_r = (rel + s * t).length();
    if hit_r < ring_inner_r || hit_r > ring_outer_r {
        return 1.0;
    }
    // Analytic Cassini-like multi-band density modulation across radial ring fraction.
    let radial_u = ((hit_r - ring_inner_r) / (ring_outer_r - ring_inner_r)).clamp(0.0, 1.0);
    let cassini_gap = ((radial_u - 0.62).abs() / 0.06).clamp(0.0, 1.0);
    let band_density = 0.72 * cassini_gap * (0.6 + 0.4 * (radial_u * 26.0).sin().abs());
    (1.0 - band_density).clamp(0.25, 1.0)
}

/// Analytic ray-sphere planetary umbra/penumbra eclipse factor `[0.08, 1.0]` cast onto a ring point.
#[must_use]
pub fn analytic_planet_eclipse_on_ring(
    ring_point: Vec3,
    planet_center: Vec3,
    planet_radius_m: f32,
    sun_dir: Vec3,
) -> f32 {
    let sun_unit = sun_dir.normalize_or(Vec3::Y);
    let offset_from_center = ring_point - planet_center;
    let sun_proj = offset_from_center.dot(sun_unit);
    // Point is on the sunlit side if moving toward `sun_dir` moves away from planet center.
    if sun_proj >= 0.0 {
        return 1.0;
    }
    let closest_dist_sq = offset_from_center.length_squared() - sun_proj * sun_proj;
    let radius = planet_radius_m.max(1.0);
    let penumbra_edge = radius * 1.04;
    if closest_dist_sq >= penumbra_edge * penumbra_edge {
        return 1.0;
    }
    let closest_dist = closest_dist_sq.max(0.0).sqrt();
    let penumbra_t = ((closest_dist - radius * 0.96) / (radius * 0.08)).clamp(0.0, 1.0);
    0.08 + 0.92 * penumbra_t
}
