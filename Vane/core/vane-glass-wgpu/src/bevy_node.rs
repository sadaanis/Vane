//! Embedded Bevy `0.20.1` `Core3d` Liquid Glass render pass powered by `liquid-rust 0.2.6`.
//!
//! Runs directly between `Core3dSystems::PostProcess` and `upscaling::upscaling` (strictly
//! before `bevy_egui`'s overlay pass) so docked VANTAGE panels and in-match Client overlays
//! genuinely refract the live 60–120 FPS 3D GPU framebuffer with zero CPU readbacks.
//!
//! When `GlassSurfaceConfig::effective_mode() == GlassSurfaceMode::CrispSolid` or no glass
//! regions are queued, the pass short-circuits immediately (`0.00 ms` GPU work).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use bevy::core_pipeline::{Core3d, Core3dSystems, upscaling};
use bevy::prelude::*;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::renderer::{RenderContext, RenderDevice, RenderQueue};
use bevy::render::view::{ExtractedView, ViewTarget};
use bevy::render::{RenderApp, RenderStartup};
use liquid_rust::{Appearance, Color as LrColor, Frame, Glass, Material, Rect, Renderer, Scene};

use crate::config::{GlassSurfaceConfig, GlassSurfaceMode};
use crate::scene::VaneGlassSurfaceQueue;

/// System set ordering `vane-glass-wgpu` compositing inside Bevy's `Core3d` schedule.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VaneGlassRenderSystems {
    /// Executes `liquid-rust` backdrop copy, blur pyramid, and SDF refraction pass.
    Composite,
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

#[derive(Default)]
struct GlassGpuState {
    renderer: Option<Renderer>,
    renderer_format: Option<wgpu::TextureFormat>,
    backdrop_tex: Option<wgpu::Texture>,
    backdrop_view: Option<wgpu::TextureView>,
    backdrop_size: (u32, u32),
    backdrop_format: Option<wgpu::TextureFormat>,
}

#[derive(Resource, Clone, Default)]
struct GlassGpuResource(Arc<Mutex<GlassGpuState>>);

/// Bevy plugin registering `GlassSurfaceConfig`, `VaneGlassSurfaceQueue`, and the `wgpu 30`
/// `liquid-rust` refraction pass inside `Core3d`.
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

fn build_liquid_scene(cfg: &GlassSurfaceConfig, queue: &VaneGlassSurfaceQueue) -> Scene {
    let mut scene = Scene::new();
    let mode = cfg.effective_mode();
    let is_frosted = mode == GlassSurfaceMode::Frosted;

    let mut base_mat = if is_frosted {
        let mut m = Material::regular();
        m.refraction = cfg.refraction * 0.28;
        m.dispersion = cfg.dispersion * 0.15;
        m.frost = (cfg.frost_radius * 1.15).clamp(8.0, 48.0);
        m.rim = 0.55;
        m.specular = 0.35;
        m
    } else {
        let mut m = Material::regular();
        m.refraction = cfg.refraction.clamp(0.1, 1.5);
        m.dispersion = cfg.dispersion.clamp(0.0, 1.0);
        m.frost = cfg.frost_radius.clamp(2.0, 48.0);
        m.rim = 0.9;
        m.specular = 0.72;
        m.hairline = 1.0;
        m
    };
    base_mat.tint = Some(LrColor::hex(0x000B_0F14).with_alpha(cfg.tint_opacity.clamp(0.15, 0.92)));
    base_mat.adaptive = true;

    scene.appearance = Appearance {
        dark: cfg.dark_mode,
        transparency: if is_frosted { 0.85 } else { 0.5 },
        reduce_transparency: mode == GlassSurfaceMode::CrispSolid,
        increase_contrast: is_frosted,
        reduce_motion: cfg.reduce_motion,
        adapt_to_content: true,
    };
    scene.glass_on_glass = !is_frosted;
    scene.set_light_angle(128.0);

    let mut containers: BTreeMap<u32, liquid_rust::ContainerId> = BTreeMap::new();
    for spec in &queue.regions {
        let [x, y, w, h] = spec.rect_pts;
        let mut mat = base_mat;
        if let Some([r, g, b, a]) = spec.tint {
            mat.tint = Some(LrColor { r, g, b, a });
        }
        let mut glass = Glass::new(Rect::new(x, y, w, h))
            .shape(liquid_rust::Shape::Smooth {
                radius: spec.corner_radius.max(4.0),
                smoothing: 0.6,
            })
            .material(mat)
            .z(spec.z_layer);
        if spec.interactive {
            glass = glass.interactive();
        }
        if let Some(group) = spec.container_group {
            let cid = *containers
                .entry(group)
                .or_insert_with(|| scene.add_container(12.0, spec.z_layer));
            glass = glass.container(cid);
        }
        let _ = scene.add(glass);
    }

    if let Some([px, py]) = queue.pointer_pos_pts {
        let p = liquid_rust::Vec2::new(px, py);
        scene.pointer_move(p);
        if queue.pointer_down {
            let _ = scene.pointer_down(p);
        }
    }
    let _ = scene.update(1.0 / 60.0);
    scene
}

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

    for (target, _view) in &mut view_targets {
        let tex = target.main_texture();
        let format = tex.format();
        let size = (tex.width(), tex.height());
        if size.0 < 8 || size.1 < 8 {
            continue;
        }
        // Only run on standard filterable color targets compatible with liquid-rust.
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

        if state.renderer_format != Some(format) {
            state.renderer = Some(Renderer::new(render_device.wgpu_device(), format));
            state.renderer_format = Some(format);
        }
        if state.backdrop_size != size || state.backdrop_format != Some(format) {
            let backdrop_tex =
                render_device
                    .wgpu_device()
                    .create_texture(&wgpu::TextureDescriptor {
                        label: Some("vane_glass_backdrop_copy"),
                        size: wgpu::Extent3d {
                            width: size.0,
                            height: size.1,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format,
                        usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    });
            let backdrop_view = backdrop_tex.create_view(&wgpu::TextureViewDescriptor::default());
            state.backdrop_tex = Some(backdrop_tex);
            state.backdrop_view = Some(backdrop_view);
            state.backdrop_size = size;
            state.backdrop_format = Some(format);
        }

        let s = &mut *state;
        let (Some(renderer), Some(backdrop_tex), Some(backdrop_view)) = (
            s.renderer.as_mut(),
            s.backdrop_tex.as_ref(),
            s.backdrop_view.as_ref(),
        ) else {
            continue;
        };

        let encoder = ctx.command_encoder();
        encoder.copy_texture_to_texture(
            tex.as_image_copy(),
            backdrop_tex.as_image_copy(),
            wgpu::Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
        );

        let scene = build_liquid_scene(&extracted.config, &extracted.queue);
        let frame = Frame {
            content: backdrop_view,
            target: target.main_texture_view(),
            size,
            scale: extracted.queue.scale_factor.max(0.5),
            content_changed: true,
        };
        renderer.render(
            render_device.wgpu_device(),
            &render_queue,
            encoder,
            &frame,
            &scene,
        );
    }
}
