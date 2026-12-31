//! Project Vane Apple Liquid Glass theme helpers for `rust-glass 0.5.1`.

use rust_glass::Painter;
use rust_glass::prelude::*;
use vane_glass_wgpu::{GlassSurfaceConfig, GlassSurfaceMode};

/// Core obsidian background (`#0B0F14`).
pub const VANE_BG_CANVAS: Color = Color::hex(0x000B_0F14);
/// Elevated slate surface (`#121821`).
pub const VANE_BG_SURFACE: Color = Color::hex(0x0012_1821);
/// Card border hairline (`#263244`).
pub const VANE_BORDER: Color = Color::hex(0x0026_3244);
/// Signature teal accent (`#14B8A6`).
pub const VANE_ACCENT: Color = Color::hex(0x0014_B8A6);
/// Hover teal accent (`#2DD4BF`).
pub const VANE_ACCENT_BRIGHT: Color = Color::hex(0x002D_D4BF);
/// Status emerald OK (`#10B981`).
pub const VANE_STATUS_OK: Color = Color::hex(0x0010_B981);
/// Status amber warning (`#F59E0B`).
pub const VANE_STATUS_WARN: Color = Color::hex(0x00F5_9E0B);
/// Status coral error (`#F43F5E`).
pub const VANE_STATUS_ERR: Color = Color::hex(0x00F4_3F5E);
/// Primary crisp text (`#F1F5F9`).
pub const VANE_TEXT_PRIMARY: Color = Color::hex(0x00F1_F5F9);
/// Muted secondary text (`#94A3B8`).
pub const VANE_TEXT_MUTED: Color = Color::hex(0x0094_A3B8);

/// Syncs [`GlassSurfaceConfig`] directly into `rust-glass`'s [`Theme`] and materials.
pub fn apply_surface_config(ctx: &mut Context, cfg: &GlassSurfaceConfig) {
    let mode = cfg.effective_mode();
    let theme = &mut ctx.theme;
    theme.dark = cfg.dark_mode;
    theme.accent = VANE_ACCENT;
    theme.reduce_motion = cfg.reduce_motion;
    theme.increase_contrast = mode == GlassSurfaceMode::CrispSolid;
    theme.reduce_transparency = mode == GlassSurfaceMode::CrispSolid;
    theme.adaptive = mode == GlassSurfaceMode::LiquidGlass;

    match mode {
        GlassSurfaceMode::LiquidGlass => {
            theme.glass_tint = cfg.tint_opacity.clamp(0.18, 0.72);
            theme.regular = Material::REGULAR;
            theme.thick = Material::THICK;
            theme.clear = Material::CLEAR;
        }
        GlassSurfaceMode::Frosted => {
            theme.glass_tint = (cfg.tint_opacity + 0.18).clamp(0.45, 0.85);
            theme.regular = Material::THICK;
            theme.thick = Material::THICK;
            theme.clear = Material::REGULAR;
        }
        GlassSurfaceMode::CrispSolid => {
            theme.glass_tint = 1.0;
            theme.regular = Material::THICK;
            theme.thick = Material::THICK;
            theme.clear = Material::THICK;
        }
    }
}

/// Draws `img` into `bounds` with CSS `object-fit: cover` aspect preservation and rounded corners.
pub fn draw_image_cover(
    painter: &mut Painter<'_>,
    bounds: Rect,
    corner: impl Into<Corner>,
    img: ImageId,
    img_size: (u32, u32),
    tint: Color,
) {
    #[expect(
        clippy::cast_precision_loss,
        reason = "Texture dimensions fit in f32 mantissa"
    )]
    let (iw, ih) = (img_size.0.max(1) as f32, img_size.1.max(1) as f32);
    let target_aspect = (bounds.width() / bounds.height().max(1.0)).max(0.01);
    let img_aspect = iw / ih;

    let uv = if img_aspect > target_aspect {
        let vis_w = (target_aspect / img_aspect).clamp(0.0, 1.0);
        let x0 = (1.0 - vis_w) * 0.5;
        Rect::from_min_size(vec2(x0, 0.0), vec2(vis_w, 1.0))
    } else {
        let vis_h = (img_aspect / target_aspect).clamp(0.0, 1.0);
        let y0 = (1.0 - vis_h) * 0.5;
        Rect::from_min_size(vec2(0.0, y0), vec2(1.0, vis_h))
    };
    painter.image(bounds, corner, img, uv, tint);
}

/// Draws a crisp capsule status badge inline inside `ui`.
pub fn pill_badge(ui: &mut Ui, label: &str, color: Color) {
    let style = TextStyle::new(11.0).weight(Weight::Semibold);
    let layout = ui.layout_text(label, &style);
    let size = vec2(layout.size.x + 18.0, 22.0);
    let r = ui.allocate(size);
    let mut p = ui.painter();
    p.fill(r, Corner::Capsule, color.alpha(0.18));
    p.stroke(r, Corner::Capsule, 1.0, color.alpha(0.45));
    p.text(
        vec2(
            r.min.x + (r.width() - layout.size.x) * 0.5,
            r.center().y - layout.size.y * 0.5,
        ),
        &layout,
        color.lerp(Color::WHITE, 0.35),
    );
}
