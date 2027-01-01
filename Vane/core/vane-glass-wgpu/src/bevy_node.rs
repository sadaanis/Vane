//! Embedded Bevy `0.20.1` `Core3d` Liquid Glass render pass porting `heonny/egui-glass`
//! (MIT License) WGSL shaders onto `wgpu 30`.
//!
//! Each frame when Liquid Glass is ON and regions are queued:
//! 1. Copies Bevy's post-processed `target.main_texture()` into mip 0 of a 6-level backdrop pyramid.
//! 2. Runs the 13-tap Jimenez downsample shader (`mipgen.wgsl`) down mips `0 -> 5`.
//! 3. Renders every queued `GlassRegionSpec` directly onto `target.main_texture()` using
//!    continuous-corner SDF lens refraction, RGB chromatic dispersion, Gaussian mip blur,
//!    Fresnel specular rim lighting, hairline bevel border, and soft contact shadow.
//!
//! When Liquid Glass is OFF (`CrispSolid`) or the queue is empty, the pass exits immediately
//! (`0.00 ms` GPU overhead).

use std::sync::{Arc, Mutex};

use bevy::core_pipeline::{Core3d, Core3dSystems, upscaling};
use bevy::prelude::*;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::renderer::{RenderContext, RenderDevice, RenderQueue};
use bevy::render::view::{ExtractedView, ViewTarget};
use bevy::render::{RenderApp, RenderStartup};
use bytemuck::{Pod, Zeroable};

use crate::config::GlassSurfaceConfig;
use crate::scene::{GlassRegionSpec, VaneGlassSurfaceQueue};

const UNIFORM_SLOT_BYTES: u64 = 256;
const MAX_MIP_LEVELS: u32 = 6;

/// System set ordering `vane-glass-wgpu` compositing inside Bevy's `Core3d` schedule.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VaneGlassRenderSystems {
    /// Executes mip-pyramid blur and `glass.wgsl` SDF refraction pass.
    Composite,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GlassUniforms {
    rect_min: [f32; 2],
    rect_max: [f32; 2],
    bd_min: [f32; 2],
    bd_max: [f32; 2],
    tint: [f32; 4],
    radius: f32,
    blur: f32,
    refraction: f32,
    edge_width: f32,
    chroma: f32,
    brightness: f32,
    saturation: f32,
    specular: f32,
    border: f32,
    shadow: f32,
    shadow_radius: f32,
    srgb_out: f32,
    light_dir: [f32; 2],
    max_lod: f32,
    backdrop_scale: f32,
    corner_a: [f32; 4],
    corner_b: [f32; 4],
    fill: [f32; 4],
    shadow_geo: [f32; 4],
}

/// Smoothed corner parameters matching `heonny/egui-glass` (`[cp, ca, cb, cc, cd, cr, theta3]`).
#[expect(
    clippy::many_single_char_names,
    reason = "Matches standard smooth-squircle corner math variables from heonny/egui-glass"
)]
fn corner_params(radius: f32, smoothing: f32, budget: f32) -> [f32; 7] {
    let r = radius.clamp(0.0, budget.max(0.0));
    if r <= 0.0 {
        return [0.0; 7];
    }
    let s = smoothing.clamp(0.0, 1.0).min((budget / r - 1.0).max(0.0));
    let p = ((1.0 + s) * r).min(budget);
    let arc_measure = 90.0 * (1.0 - s);
    let arc_len = (arc_measure / 2.0).to_radians().sin() * r * std::f32::consts::SQRT_2;
    let alpha = (90.0 - arc_measure) / 2.0;
    let p3_to_p4 = r * (alpha / 2.0).to_radians().tan();
    let beta = 45.0 * s;
    let c = p3_to_p4 * beta.to_radians().cos();
    let d = c * beta.to_radians().tan();
    let b = (p - arc_len - c - d) / 3.0;
    let a = 2.0 * b;
    let p3 = [p - a - b - c, d];
    let theta3 = (p3[1] - r).atan2(p3[0] - r);
    [p, a, b, c, d, r, theta3]
}

#[derive(Resource, Clone)]
struct ExtractedGlassFrame {
    config: GlassSurfaceConfig,
    queue: VaneGlassSurfaceQueue,
}

impl ExtractResource<RenderApp> for ExtractedGlassFrame {
    type Source = ExtractedGlassSource;

    fn extract_resource(source: &Self::Source) -> Self {
        Self {
            config: source.config.clone(),
            queue: source.queue.clone(),
        }
    }
}

/// Main-world bridge synced automatically into Bevy's `RenderWorld` each frame.
#[derive(Resource, Clone, Default)]
pub struct ExtractedGlassSource {
    /// Snapshot of active surface preferences.
    pub config: GlassSurfaceConfig,
    /// Snapshot of queued glass panel rects.
    pub queue: VaneGlassSurfaceQueue,
}

struct GlassPipelines {
    format: wgpu::TextureFormat,
    mip_pipeline: wgpu::RenderPipeline,
    mip_layout: wgpu::BindGroupLayout,
    glass_pipeline: wgpu::RenderPipeline,
    glass_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
}

struct BackdropPyramid {
    tex: wgpu::Texture,
    full_view: wgpu::TextureView,
    mip_views: Vec<wgpu::TextureView>,
    mip_bind_groups: Vec<wgpu::BindGroup>,
    size: (u32, u32),
    format: wgpu::TextureFormat,
    mip_count: u32,
}

#[derive(Default)]
struct GlassGpuState {
    pipelines: Option<GlassPipelines>,
    pyramid: Option<BackdropPyramid>,
    uniform_buf: Option<wgpu::Buffer>,
    uniform_cap: u32,
    glass_bind_group: Option<wgpu::BindGroup>,
    bound_pyramid_key: Option<((u32, u32), wgpu::TextureFormat, u32)>,
}

#[derive(Resource, Clone, Default)]
struct GlassGpuResource(Arc<Mutex<GlassGpuState>>);

/// Bevy plugin registering `GlassSurfaceConfig`, `VaneGlassSurfaceQueue`, and the `wgpu 30`
/// `egui-glass` refraction pass inside `Core3d`.
#[derive(Debug, Default, Clone, Copy)]
pub struct VaneGlassRenderPlugin;

impl Plugin for VaneGlassRenderPlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<GlassSurfaceConfig>() {
            app.insert_resource(GlassSurfaceConfig::load_or_default());
        }
        app.init_resource::<VaneGlassSurfaceQueue>()
            .init_resource::<ExtractedGlassSource>()
            .add_systems(PostUpdate, sync_glass_source_system)
            .add_plugins(ExtractResourcePlugin::<ExtractedGlassFrame>::default());

        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .add_systems(RenderStartup, init_glass_gpu_state)
            .add_systems(
                Core3d,
                glass_composite_pass
                    .in_set(VaneGlassRenderSystems::Composite)
                    .after(Core3dSystems::PostProcess)
                    .before(upscaling::upscaling),
            );
    }
}

fn init_glass_gpu_state(mut commands: Commands) {
    commands.insert_resource(GlassGpuResource::default());
}

fn sync_glass_source_system(
    config: Res<GlassSurfaceConfig>,
    queue: Res<VaneGlassSurfaceQueue>,
    mut source: ResMut<ExtractedGlassSource>,
) {
    source.config = config.clone();
    source.queue = queue.clone();
}

#[expect(
    clippy::too_many_lines,
    reason = "Initializes mipgen downsample and glass SDF composite wgpu pipelines in one cohesive helper"
)]
fn build_pipelines(device: &wgpu::Device, format: wgpu::TextureFormat) -> GlassPipelines {
    let mip_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("vane_glass_mipgen"),
        source: wgpu::ShaderSource::Wgsl(include_str!("shaders/mipgen.wgsl").into()),
    });
    let glass_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("vane_glass_sdf"),
        source: wgpu::ShaderSource::Wgsl(include_str!("shaders/glass.wgsl").into()),
    });

    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("vane_glass_sampler"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Linear,
        ..Default::default()
    });

    let mip_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("vane_glass_mip_bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    });
    let mip_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("vane_glass_mip_pl"),
        bind_group_layouts: &[Some(&mip_layout)],
        immediate_size: 0,
    });
    let mip_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("vane_glass_mip_pipe"),
        layout: Some(&mip_pl),
        vertex: wgpu::VertexState {
            module: &mip_shader,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &mip_shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    });

    let glass_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("vane_glass_bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: wgpu::BufferSize::new(
                        std::mem::size_of::<GlassUniforms>() as u64
                    ),
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    });
    let glass_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("vane_glass_pl"),
        bind_group_layouts: &[Some(&glass_layout)],
        immediate_size: 0,
    });
    let glass_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("vane_glass_pipe"),
        layout: Some(&glass_pl),
        vertex: wgpu::VertexState {
            module: &glass_shader,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &glass_shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    });

    GlassPipelines {
        format,
        mip_pipeline,
        mip_layout,
        glass_pipeline,
        glass_layout,
        sampler,
    }
}

fn build_pyramid(
    device: &wgpu::Device,
    pipelines: &GlassPipelines,
    size: (u32, u32),
    format: wgpu::TextureFormat,
) -> BackdropPyramid {
    let max_dim = size.0.max(size.1).max(1);
    let mip_count = (max_dim.ilog2() + 1).min(MAX_MIP_LEVELS);
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("vane_glass_backdrop_pyramid"),
        size: wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: mip_count,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let full_view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    let mut mip_views = Vec::with_capacity(mip_count as usize);
    for m in 0..mip_count {
        mip_views.push(tex.create_view(&wgpu::TextureViewDescriptor {
            base_mip_level: m,
            mip_level_count: Some(1),
            ..Default::default()
        }));
    }
    let mut mip_bind_groups = Vec::with_capacity(mip_count.saturating_sub(1) as usize);
    for src_view in mip_views.iter().take(mip_count.saturating_sub(1) as usize) {
        mip_bind_groups.push(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vane_glass_mip_bg"),
            layout: &pipelines.mip_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(src_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&pipelines.sampler),
                },
            ],
        }));
    }
    BackdropPyramid {
        tex,
        full_view,
        mip_views,
        mip_bind_groups,
        size,
        format,
        mip_count,
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "Screen dimensions fit cleanly in f32"
)]
#[expect(
    clippy::many_single_char_names,
    reason = "Matches standard smooth-squircle corner math variables from heonny/egui-glass"
)]
fn build_uniform(
    cfg: &GlassSurfaceConfig,
    spec: &GlassRegionSpec,
    scale: f32,
    size: (u32, u32),
    mip_count: u32,
    format: wgpu::TextureFormat,
) -> GlassUniforms {
    let [x, y, w, h] = spec.rect_pts;
    let rmin = [x * scale, y * scale];
    let rmax = [(x + w) * scale, (y + h) * scale];
    let half_w = (rmax[0] - rmin[0]) * 0.5;
    let half_h = (rmax[1] - rmin[1]) * 0.5;
    let budget = half_w.min(half_h);
    let radius_px = spec.corner_radius.max(2.0) * scale;
    let [p, a, b, c, d, r, theta3] = corner_params(radius_px, 0.6, budget);

    let tint = spec
        .tint
        .unwrap_or([0.075, 0.095, 0.135, cfg.tint_opacity.clamp(0.14, 0.42)]);
    let srgb_out = if matches!(
        format,
        wgpu::TextureFormat::Rgba16Float
            | wgpu::TextureFormat::Bgra8UnormSrgb
            | wgpu::TextureFormat::Rgba8UnormSrgb
    ) {
        1.0
    } else {
        0.0
    };
    let light_angle = 128.0_f32.to_radians();

    GlassUniforms {
        rect_min: rmin,
        rect_max: rmax,
        bd_min: [0.0, 0.0],
        bd_max: [size.0 as f32, size.1 as f32],
        tint,
        radius: radius_px,
        blur: cfg.frost_radius.clamp(6.0, 28.0) * scale,
        refraction: (20.0 * cfg.refraction.clamp(0.25, 1.4)) * scale,
        edge_width: 24.0 * scale,
        chroma: cfg.dispersion.clamp(0.0, 0.75),
        brightness: 0.88,
        saturation: 1.18,
        specular: 0.68,
        border: 0.44,
        shadow: 0.24,
        shadow_radius: 22.0 * scale,
        srgb_out,
        light_dir: [light_angle.cos(), -light_angle.sin()],
        max_lod: (mip_count.saturating_sub(1)) as f32,
        backdrop_scale: 1.0,
        corner_a: [p, a, b, c],
        corner_b: [d, r, theta3, 0.0],
        fill: [0.0, 0.0, 0.0, 0.0],
        shadow_geo: [4.0 * scale, 0.0, 1.0, 0.0],
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "Single GPU pass: lazy pipeline/pyramid setup, mip downsample, and SDF glass composite"
)]
fn glass_composite_pass(
    extracted: Option<Res<ExtractedGlassFrame>>,
    gpu_res: Option<Res<GlassGpuResource>>,
    render_device: Res<RenderDevice>,
    render_queue: Res<RenderQueue>,
    mut view_targets: Query<(&ViewTarget, &ExtractedView)>,
    mut ctx: RenderContext,
) {
    let (Some(extracted), Some(gpu_res)) = (extracted, gpu_res) else {
        return;
    };
    if !extracted.config.glass_pass_enabled() || extracted.queue.is_empty() {
        return;
    }
    let Ok(mut state) = gpu_res.0.lock() else {
        return;
    };

    let mut regions = extracted.queue.regions.clone();
    regions.sort_by_key(|r| r.z_layer);
    let region_count = u32::try_from(regions.len()).unwrap_or(u32::MAX).max(1);
    let device = render_device.wgpu_device();

    for (target, _view) in &mut view_targets {
        let tex = target.main_texture();
        let format = tex.format();
        let size = (tex.width(), tex.height());
        if size.0 < 8 || size.1 < 8 {
            continue;
        }
        if !matches!(
            format,
            wgpu::TextureFormat::Bgra8UnormSrgb
                | wgpu::TextureFormat::Rgba8UnormSrgb
                | wgpu::TextureFormat::Bgra8Unorm
                | wgpu::TextureFormat::Rgba8Unorm
                | wgpu::TextureFormat::Rgba16Float
        ) {
            continue;
        }

        if state.pipelines.as_ref().is_none_or(|p| p.format != format) {
            state.pipelines = Some(build_pipelines(device, format));
            state.pyramid = None;
            state.bound_pyramid_key = None;
        }
        if state
            .pyramid
            .as_ref()
            .is_none_or(|p| p.size != size || p.format != format)
            && let Some(pipes) = state.pipelines.as_ref()
        {
            state.pyramid = Some(build_pyramid(device, pipes, size, format));
            state.bound_pyramid_key = None;
        }
        if state.uniform_buf.is_none() || state.uniform_cap < region_count {
            let cap = region_count.max(32).next_power_of_two();
            state.uniform_buf = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("vane_glass_uniforms"),
                size: u64::from(cap) * UNIFORM_SLOT_BYTES,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            state.uniform_cap = cap;
            state.bound_pyramid_key = None;
        }

        let (key, mip_count) = match state.pyramid.as_ref() {
            Some(pyr) => ((pyr.size, pyr.format, state.uniform_cap), pyr.mip_count),
            None => continue,
        };
        if state.bound_pyramid_key != Some(key) {
            let new_bg = match (
                state.pipelines.as_ref(),
                state.pyramid.as_ref(),
                state.uniform_buf.as_ref(),
            ) {
                (Some(pipes), Some(pyr), Some(ubuf)) => {
                    Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("vane_glass_bg"),
                        layout: &pipes.glass_layout,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                    buffer: ubuf,
                                    offset: 0,
                                    size: wgpu::BufferSize::new(
                                        std::mem::size_of::<GlassUniforms>() as u64,
                                    ),
                                }),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::TextureView(&pyr.full_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: wgpu::BindingResource::Sampler(&pipes.sampler),
                            },
                        ],
                    }))
                }
                _ => None,
            };
            if let Some(bg) = new_bg {
                state.glass_bind_group = Some(bg);
                state.bound_pyramid_key = Some(key);
            } else {
                continue;
            }
        }

        let Some(ubuf) = state.uniform_buf.as_ref() else {
            continue;
        };
        let scale = extracted.queue.scale_factor.max(0.5);
        for (idx, spec) in regions.iter().enumerate() {
            let u = build_uniform(&extracted.config, spec, scale, size, mip_count, format);
            let offset = (idx as u64) * UNIFORM_SLOT_BYTES;
            render_queue.write_buffer(ubuf, offset, bytemuck::bytes_of(&u));
        }

        let s = &mut *state;
        let (Some(pipes), Some(pyr), Some(gbg)) = (
            s.pipelines.as_ref(),
            s.pyramid.as_ref(),
            s.glass_bind_group.as_ref(),
        ) else {
            continue;
        };

        let encoder = ctx.command_encoder();
        encoder.copy_texture_to_texture(
            tex.as_image_copy(),
            pyr.tex.as_image_copy(),
            wgpu::Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
        );

        // Downsample 13-tap Jimenez mip pyramid (`0 -> mip_count - 1`).
        for (m, bg) in pyr.mip_bind_groups.iter().enumerate() {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vane_glass_mip_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &pyr.mip_views[m + 1],
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&pipes.mip_pipeline);
            pass.set_bind_group(0, bg, &[]);
            pass.draw(0..3, 0..1);
        }

        // Composite all curved-edge SDF refractive glass panels over `target.main_texture()`.
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("vane_glass_composite_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target.main_texture_view(),
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&pipes.glass_pipeline);
        for (idx, _) in regions.iter().enumerate() {
            let dyn_offset = u32::try_from((idx as u64) * UNIFORM_SLOT_BYTES).unwrap_or(0);
            pass.set_bind_group(0, gbg, &[dyn_offset]);
            pass.draw(0..3, 0..1);
        }
    }
}
