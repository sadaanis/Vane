//! Industrial-precision dark visual design tokens, typography helpers, and reusable `bevy_egui`
//! widgets shared across Vane Client and Vane VANTAGE Studio.

pub mod fonts;
pub mod tokens;
pub mod widgets;

pub use tokens::{
    COLOR_ACCENT_HOVER, COLOR_ACCENT_PRIMARY, COLOR_BG_CANVAS, COLOR_BG_ELEVATED, COLOR_BG_SURFACE,
    COLOR_BORDER_SUBTLE, COLOR_GLASS_RIM, COLOR_STATUS_ERR, COLOR_STATUS_OK, COLOR_STATUS_WARN,
    COLOR_TEXT_MUTED, COLOR_TEXT_PRIMARY, CORNER_CARD, CORNER_CONTROL, CORNER_STUDIO_DENSE,
    HAIRLINE_STROKE, accent_color, accent_hover, apply_vane_theme, apply_vane_theme_config,
    apply_vane_theme_with_mode, glass_panel_frame, on_accent_color, rgb, rgba,
    transparent_glass_frame, vane_visuals, vane_visuals_for_mode, vane_visuals_for_theme,
};
pub use vane_glass_wgpu::{AccentTheme, GlassSurfaceConfig, GlassSurfaceMode, StatsHudMode};
pub use widgets::{
    StorageSegment, danger_button, keycap_hint, panel_card, ping_badge, primary_button,
    secondary_button, segmented_storage_bar, status_badge,
};
