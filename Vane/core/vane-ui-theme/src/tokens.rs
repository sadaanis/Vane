//! Aerospace-precision dark theme tokens mapped from `vane-branding::tokens` into `egui 0.36`.

use bevy_egui::egui::{self, Color32, CornerRadius, Frame, Stroke, Visuals};
use vane_branding::tokens::{
    ACCENT_HOVER, ACCENT_PRIMARY, BG_CANVAS, BG_ELEVATED, BG_SURFACE, BORDER_SUBTLE,
    RADIUS_CARD_PX, RADIUS_CONTROL_PX, RADIUS_STUDIO_DENSE_PX, Rgb8, STATUS_ERR, STATUS_OK,
    STATUS_WARN, TEXT_MUTED, TEXT_PRIMARY,
};
use vane_glass_wgpu::{AccentTheme, GlassSurfaceConfig, GlassSurfaceMode};

/// Converts an 8-bit [`Rgb8`] brand token into an opaque [`egui::Color32`].
pub const fn rgb(c: Rgb8) -> Color32 {
    Color32::from_rgb(c.r, c.g, c.b)
}

/// Converts an 8-bit [`Rgb8`] brand token with explicit alpha into [`egui::Color32`].
pub fn rgba(c: Rgb8, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r, c.g, c.b, alpha)
}

/// Primary obsidian viewport canvas (`#0B0F14`).
pub const COLOR_BG_CANVAS: Color32 = rgb(BG_CANVAS);
/// Sidebar rail, server rows, inspector panels, and modal cards (`#121821`).
pub const COLOR_BG_SURFACE: Color32 = rgb(BG_SURFACE);
/// Hovered list items, active tabs, dropdown popovers, inputs (`#1A2330`).
pub const COLOR_BG_ELEVATED: Color32 = rgb(BG_ELEVATED);
/// 1 px hairline panel dividers and resting button outlines (`#263244`).
pub const COLOR_BORDER_SUBTLE: Color32 = rgb(BORDER_SUBTLE);
/// Primary Teal 500 CTA, active nav indicator, selection rings (`#14B8A6`).
pub const COLOR_ACCENT_PRIMARY: Color32 = rgb(ACCENT_PRIMARY);
/// Hover Teal 400 CTA, focused input rings (`#2DD4BF`).
pub const COLOR_ACCENT_HOVER: Color32 = rgb(ACCENT_HOVER);
/// Healthy latency / OK status (`#22C55E`).
pub const COLOR_STATUS_OK: Color32 = rgb(STATUS_OK);
/// Warning latency / budget approaching ceiling (`#F59E0B`).
pub const COLOR_STATUS_WARN: Color32 = rgb(STATUS_WARN);
/// Error / disconnect / GPU TDR alert (`#EF4444`).
pub const COLOR_STATUS_ERR: Color32 = rgb(STATUS_ERR);
/// High-contrast primary copy (`#F1F5F9`).
pub const COLOR_TEXT_PRIMARY: Color32 = rgb(TEXT_PRIMARY);
/// Secondary metadata, timestamps, subtle hints (`#94A3B8`).
pub const COLOR_TEXT_MUTED: Color32 = rgb(TEXT_MUTED);

/// Control button/input corner radius (`6 px`).
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Brand corner radii are small positive integers"
)]
pub const CORNER_CONTROL: CornerRadius = CornerRadius::same(RADIUS_CONTROL_PX as u8);

/// Card/modal corner radius (`10 px`).
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Brand corner radii are small positive integers"
)]
pub const CORNER_CARD: CornerRadius = CornerRadius::same(RADIUS_CARD_PX as u8);

/// Dense Studio panel corner radius (`4 px`).
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Brand corner radii are small positive integers"
)]
pub const CORNER_STUDIO_DENSE: CornerRadius = CornerRadius::same(RADIUS_STUDIO_DENSE_PX as u8);

/// Standard 1 px subtle hairline divider stroke (`#263244`).
pub const HAIRLINE_STROKE: Stroke = Stroke {
    width: 1.0,
    color: COLOR_BORDER_SUBTLE,
};

/// Luminous 1 px Apple-style specular glass rim stroke (`rgba(255, 255, 255, 36)`).
pub const COLOR_GLASS_RIM: Color32 = Color32::from_rgba_premultiplied(36, 36, 36, 36);

/// Builds the canonical Project Vane dark [`egui::Visuals`] in `CrispSolid` mode.
pub fn vane_visuals() -> Visuals {
    vane_visuals_for_mode(GlassSurfaceMode::CrispSolid)
}

/// Returns the primary [`Color32`] accent for the selected [`AccentTheme`].
#[must_use]
pub const fn accent_color(theme: AccentTheme) -> Color32 {
    let [r, g, b] = theme.primary_rgb();
    Color32::from_rgb(r, g, b)
}

/// Returns the hover/bright [`Color32`] accent for the selected [`AccentTheme`].
#[must_use]
pub const fn accent_hover(theme: AccentTheme) -> Color32 {
    let [r, g, b] = theme.hover_rgb();
    Color32::from_rgb(r, g, b)
}

/// Returns the crisp foreground label color with strong contrast on top of `theme`.
#[must_use]
pub const fn on_accent_color(theme: AccentTheme) -> Color32 {
    if theme.uses_dark_on_accent() {
        Color32::from_rgb(10, 13, 18)
    } else {
        Color32::WHITE
    }
}

/// Builds Project Vane visuals adapted for `LiquidGlass`, `Frosted`, or `CrispSolid` mode.
pub fn vane_visuals_for_mode(mode: GlassSurfaceMode) -> Visuals {
    vane_visuals_for_theme(mode, AccentTheme::Jade)
}

/// Builds `egui` visuals adapted for both surface mode and user-selected [`AccentTheme`].
pub fn vane_visuals_for_theme(mode: GlassSurfaceMode, theme: AccentTheme) -> Visuals {
    let mut v = Visuals::dark();
    let acc = accent_color(theme);
    let acc_h = accent_hover(theme);
    let on_acc = on_accent_color(theme);

    let (panel_fill, window_fill, widget_bg, border_stroke, card_radius, ctrl_radius) = match mode {
        GlassSurfaceMode::LiquidGlass | GlassSurfaceMode::Frosted => (
            Color32::from_rgb(17, 21, 28),
            Color32::from_rgb(17, 21, 28),
            Color32::from_rgba_unmultiplied(255, 255, 255, 16),
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 26)),
            CornerRadius::same(16),
            CornerRadius::same(8),
        ),
        GlassSurfaceMode::CrispSolid => (
            COLOR_BG_SURFACE,
            COLOR_BG_SURFACE,
            COLOR_BG_ELEVATED,
            HAIRLINE_STROKE,
            CORNER_CARD,
            CORNER_CONTROL,
        ),
    };

    v.override_text_color = Some(COLOR_TEXT_PRIMARY);
    v.panel_fill = panel_fill;
    v.window_fill = window_fill;
    v.window_stroke = border_stroke;
    v.window_corner_radius = card_radius;
    v.menu_corner_radius = ctrl_radius;
    v.extreme_bg_color = Color32::from_rgb(11, 14, 19);
    v.faint_bg_color = widget_bg;
    v.selection.bg_fill = Color32::from_rgba_unmultiplied(acc.r(), acc.g(), acc.b(), 64);
    v.selection.stroke = Stroke::new(1.0, acc);

    v.widgets.noninteractive.bg_fill = panel_fill;
    v.widgets.noninteractive.weak_bg_fill = panel_fill;
    v.widgets.noninteractive.bg_stroke = border_stroke;
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, COLOR_TEXT_MUTED);
    v.widgets.noninteractive.corner_radius = ctrl_radius;

    v.widgets.inactive.bg_fill = widget_bg;
    v.widgets.inactive.weak_bg_fill = widget_bg;
    v.widgets.inactive.bg_stroke = border_stroke;
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, COLOR_TEXT_PRIMARY);
    v.widgets.inactive.corner_radius = ctrl_radius;

    v.widgets.hovered.bg_fill = Color32::from_rgba_unmultiplied(255, 255, 255, 28);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgba_unmultiplied(255, 255, 255, 28);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, acc_h);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, COLOR_TEXT_PRIMARY);
    v.widgets.hovered.corner_radius = ctrl_radius;

    v.widgets.active.bg_fill = acc;
    v.widgets.active.weak_bg_fill = acc;
    v.widgets.active.bg_stroke = Stroke::new(1.0, acc_h);
    v.widgets.active.fg_stroke = Stroke::new(1.0, on_acc);
    v.widgets.active.corner_radius = ctrl_radius;

    v
}

/// Returns a panel [`Frame`] that is **100% transparent** when GPU Liquid Glass is enabled
/// (so `vane-glass-wgpu`'s `glass.wgsl` curved-edge refraction & Fresnel bevel shine unobstructed!)
/// and a crisp opaque dark card when `CrispSolid` is selected.
pub fn transparent_glass_frame(mode: GlassSurfaceMode, margin: i8) -> Frame {
    if mode.uses_gpu_glass() {
        Frame::NONE
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::NONE)
            .inner_margin(egui::Margin::same(margin))
    } else {
        Frame::NONE
            .fill(Color32::from_rgb(17, 21, 28))
            .stroke(Stroke::new(1.0, Color32::from_rgb(38, 46, 60)))
            .corner_radius(CornerRadius::same(14))
            .inner_margin(egui::Margin::same(margin))
    }
}

/// Applies Vane visuals configured for the full [`GlassSurfaceConfig`] (surface mode + accent).
pub fn apply_vane_theme_config(ctx: &egui::Context, cfg: &GlassSurfaceConfig) {
    ctx.set_visuals(vane_visuals_for_theme(
        cfg.effective_mode(),
        cfg.accent_theme,
    ));
    ctx.style_mut_of(egui::Theme::Dark, |style| {
        style.spacing.item_spacing = egui::vec2(8.0, 7.0);
        style.spacing.button_padding = egui::vec2(12.0, 6.0);
        style.spacing.window_margin = egui::Margin::same(14);
    });
}

/// Returns a panel [`Frame`] styled cleanly for the active [`GlassSurfaceMode`].
pub fn glass_panel_frame(mode: GlassSurfaceMode, margin: i8) -> Frame {
    let (fill, stroke, radius) = match mode {
        GlassSurfaceMode::LiquidGlass => (
            Color32::from_rgba_unmultiplied(12, 16, 24, 128),
            Stroke::new(1.0, COLOR_GLASS_RIM),
            CornerRadius::same(12),
        ),
        GlassSurfaceMode::Frosted => (
            Color32::from_rgba_unmultiplied(14, 19, 28, 196),
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 22)),
            CornerRadius::same(10),
        ),
        GlassSurfaceMode::CrispSolid => (COLOR_BG_SURFACE, HAIRLINE_STROKE, CORNER_STUDIO_DENSE),
    };
    Frame::NONE
        .fill(fill)
        .stroke(stroke)
        .corner_radius(radius)
        .inner_margin(egui::Margin::same(margin))
}

/// Applies Project Vane's industrial-precision visuals and typography spacing to an [`egui::Context`].
pub fn apply_vane_theme(ctx: &egui::Context) {
    apply_vane_theme_with_mode(ctx, GlassSurfaceMode::CrispSolid);
}

/// Applies Project Vane visuals configured for the requested [`GlassSurfaceMode`].
pub fn apply_vane_theme_with_mode(ctx: &egui::Context, mode: GlassSurfaceMode) {
    ctx.set_visuals(vane_visuals_for_mode(mode));
    ctx.style_mut_of(egui::Theme::Dark, |style| {
        style.spacing.item_spacing = egui::vec2(8.0, 7.0);
        style.spacing.button_padding = egui::vec2(12.0, 6.0);
        style.spacing.window_margin = egui::Margin::same(14);
    });
}
