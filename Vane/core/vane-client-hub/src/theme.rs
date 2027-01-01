//! Vane Liquid Glass & Solid theme helpers for `rust-glass 0.5.1`.

use rust_glass::Painter;
use rust_glass::prelude::*;
use vane_glass_wgpu::{AccentTheme, GlassSurfaceConfig};

/// Core obsidian background (`#0A0D12`).
pub const VANE_BG_CANVAS: Color = Color::hex(0x000A_0D12);
/// Solid mode flat neutral dark canvas (`#0E1117`).
pub const VANE_BG_SOLID: Color = Color::hex(0x000E_1117);
/// Elevated slate surface (`#121821`).
pub const VANE_BG_SURFACE: Color = Color::hex(0x0012_1821);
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

/// Returns the active primary accent color from [`AccentTheme`].
#[must_use]
pub const fn accent_for_theme(theme: AccentTheme) -> Color {
    Color::hex(theme.primary_u32())
}

/// Returns the active primary accent color from [`GlassSurfaceConfig`].
#[must_use]
pub const fn accent_color(cfg: &GlassSurfaceConfig) -> Color {
    accent_for_theme(cfg.accent_theme)
}

/// Converts `rust-glass` [`Theme`] and materials cleanly for binary Liquid Glass ON/OFF + theme.
pub fn apply_surface_config(ctx: &mut Context, cfg: &GlassSurfaceConfig) {
    let glass_on = cfg.is_glass_enabled();
    let theme = &mut ctx.theme;
    theme.dark = true;
    theme.accent = accent_color(cfg);
    theme.reduce_motion = cfg.reduce_motion;

    if glass_on {
        theme.reduce_transparency = false;
        theme.increase_contrast = false;
        theme.adaptive = true;
        theme.glass_tint = 0.24;
        let mut reg = Material::REGULAR;
        reg.refraction = 34.0;
        reg.depth = 16.0;
        reg.dispersion = 0.35;
        reg.rim = 0.56;
        reg.haze = 0.55;
        reg.haze_radius = 18.0;
        theme.regular = reg;
        theme.thick = Material::THICK;
        theme.clear = Material::CLEAR;
    } else {
        theme.reduce_transparency = true;
        theme.increase_contrast = true;
        theme.adaptive = false;
        theme.glass_tint = 1.0;
        theme.regular = Material::THICK;
        theme.thick = Material::THICK;
        theme.clear = Material::THICK;
    }
}

/// Paints the general desktop backdrop: clean theme-tinted ambient orbs when Liquid Glass is ON
/// (so every refractive widget visibly bends light and color without a noisy game screenshot),
/// and a crisp flat dark surface when Liquid Glass is OFF.
pub fn paint_hub_backdrop(bg: &mut Painter<'_>, screen: Rect, cfg: &GlassSurfaceConfig) {
    if !cfg.is_glass_enabled() {
        bg.fill(screen, Corner::Radius(0.0), VANE_BG_SOLID);
        return;
    }

    let ([r1, g1, b1], [r2, g2, b2]) = cfg.accent_theme.backdrop_orbs();
    let orb1 = Color::hex((u32::from(r1) << 16) | (u32::from(g1) << 8) | u32::from(b1));
    let orb2 = Color::hex((u32::from(r2) << 16) | (u32::from(g2) << 8) | u32::from(b2));

    bg.fill(screen, Corner::Radius(0.0), VANE_BG_CANVAS);
    bg.gradient(
        screen,
        Corner::Radius(0.0),
        orb1.alpha(0.36),
        VANE_BG_CANVAS,
        vec2(0.85, 0.9),
    );

    // Subtle soft ambient geometric light shapes behind glass edges so lensing is unmistakable.
    let w = screen.width();
    let h = screen.height();
    let top_right = Rect::from_min_size(vec2(w * 0.56, -h * 0.14), vec2(w * 0.58, h * 0.62));
    bg.fill(top_right, Corner::Capsule, orb2.alpha(0.30));

    let bot_left = Rect::from_min_size(vec2(-w * 0.10, h * 0.48), vec2(w * 0.46, h * 0.56));
    bg.fill(bot_left, Corner::Capsule, orb1.alpha(0.24));

    let mid_orb = Rect::from_min_size(vec2(w * 0.34, h * 0.22), vec2(w * 0.32, h * 0.38));
    bg.fill(mid_orb, Corner::Capsule, orb2.alpha(0.16));

    // Gentle vignette darkening for comfortable text contrast across the stage.
    bg.gradient(
        screen,
        Corner::Radius(0.0),
        Color::hex(0x0007_090E).alpha(0.12),
        Color::hex(0x0007_090E).alpha(0.54),
        vec2(0.0, 1.0),
    );
}

/// Renders a container card using **genuine refractive `rust-glass` glass** when Liquid Glass is
/// ON, and a crisp opaque solid card when Liquid Glass is OFF.
pub fn surface_card<R>(ui: &mut Ui, glass_on: bool, f: impl FnOnce(&mut Ui) -> R) -> R {
    if glass_on {
        let mut mat = Material::REGULAR;
        mat.refraction = 28.0;
        mat.depth = 14.0;
        mat.dispersion = 0.28;
        mat.rim = 0.48;
        mat.haze = 0.58;
        mat.haze_radius = 22.0;
        ui.glass_panel(mat, f)
    } else {
        ui.card(f)
    }
}

/// Renders a titled section card using **genuine refractive `rust-glass` glass** when Liquid Glass
/// is ON, and a crisp opaque solid card when Liquid Glass is OFF.
pub fn surface_section<R>(
    ui: &mut Ui,
    glass_on: bool,
    title: &str,
    f: impl FnOnce(&mut Ui) -> R,
) -> R {
    surface_card(ui, glass_on, |ui| {
        ui.styled_text(
            title,
            TextStyle::new(15.0).weight(Weight::Semibold),
            VANE_TEXT_PRIMARY,
        );
        ui.space(6.0);
        f(ui)
    })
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
