//! 3D Studio Viewport camera controller (CAD pan-orbit + right-click WASD fly),
//! 8 diagnostic visualization modes, and live VRAM/draw-call/frame-time budget pill.

use bevy::prelude::*;
use bevy_egui::egui;
use glam::Vec3;
use serde::{Deserialize, Serialize};
use vane_glass_wgpu::GlassSurfaceConfig;
use vane_ui_theme::tokens;

/// Eight viewport diagnostic shading & budget overlays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ViewportVisMode {
    /// Full HDR ACES/AgX lighting & volumetrics.
    #[default]
    LitHdr,
    /// Triangle mesh wireframe inspection.
    Wireframe,
    /// Unlit PBR base-color albedo buffer.
    UnlitAlbedo,
    /// World-space surface normals.
    Normals,
    /// Roughness / metallic channel split.
    RoughnessMetallic,
    /// Mode A / Mode B `VoxelGI` indirect bounce heatmap.
    VoxelGiBounce,
    /// `oxijolt` physics collider & constraint wire overlay.
    PhysicsColliders,
    /// Pixel overdraw / shader cost budget heatmap.
    OverdrawBudget,
}

impl ViewportVisMode {
    /// All 8 visualization presets in display order.
    pub const ALL: [Self; 8] = [
        Self::LitHdr,
        Self::Wireframe,
        Self::UnlitAlbedo,
        Self::Normals,
        Self::RoughnessMetallic,
        Self::VoxelGiBounce,
        Self::PhysicsColliders,
        Self::OverdrawBudget,
    ];

    /// Short UI label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::LitHdr => "Lit HDR",
            Self::Wireframe => "Wireframe",
            Self::UnlitAlbedo => "Albedo",
            Self::Normals => "Normals",
            Self::RoughnessMetallic => "Rough/Metal",
            Self::VoxelGiBounce => "VoxelGI",
            Self::PhysicsColliders => "Colliders",
            Self::OverdrawBudget => "Overdraw",
        }
    }
}

/// Active viewport navigation controller (`Orbit` CAD vs `FlyWasd` right-click look).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CameraNavMode {
    /// CAD orbit around focal pivot.
    #[default]
    Orbit,
    /// Right-mouse-held WASD first-person fly.
    FlyWasd,
}

/// Viewport state resource storing camera rig, shading mode, and live performance telemetry.
#[derive(Resource, Debug, Clone)]
pub struct StudioViewportState {
    /// Active visualization mode (1 of 8).
    pub vis_mode: ViewportVisMode,
    /// Active navigation mode.
    pub nav_mode: CameraNavMode,
    /// Camera focal pivot in world meters.
    pub focus_point_m: Vec3,
    /// Camera world position in meters.
    pub camera_pos_m: Vec3,
    /// Orbit yaw angle (radians).
    pub yaw_rad: f32,
    /// Orbit pitch angle (radians).
    pub pitch_rad: f32,
    /// Orbit distance from `focus_point_m` in meters.
    pub orbit_distance_m: f32,
    /// Fly-cam movement speed in `m/s`.
    pub fly_speed_mps: f32,
    /// Latest measured GPU frame time (`ms`).
    pub frame_time_ms: f32,
    /// Live active draw calls against `4000` platform cap.
    pub active_draw_calls: u32,
    /// Live VRAM usage (`MiB`) against target tier budget.
    pub vram_used_mb: u32,
    /// VRAM budget ceiling (`MiB`).
    pub vram_budget_mb: u32,
}

impl Default for StudioViewportState {
    fn default() -> Self {
        Self {
            vis_mode: ViewportVisMode::LitHdr,
            nav_mode: CameraNavMode::Orbit,
            focus_point_m: Vec3::new(0.0, 1.35, 0.0),
            camera_pos_m: Vec3::new(6.8, 4.9, 8.6),
            yaw_rad: 0.62,
            pitch_rad: -0.34,
            orbit_distance_m: 11.8,
            fly_speed_mps: 24.0,
            frame_time_ms: 0.0,
            active_draw_calls: 0,
            vram_used_mb: 0,
            vram_budget_mb: 0,
        }
    }
}

impl StudioViewportState {
    /// Updates camera orbit angles cleanly while clamping pitch to avoid gimbal flip.
    pub fn apply_orbit_delta(&mut self, delta_yaw: f32, delta_pitch: f32) {
        self.yaw_rad = (self.yaw_rad + delta_yaw).rem_euclid(std::f32::consts::TAU);
        self.pitch_rad = (self.pitch_rad + delta_pitch).clamp(-1.52, 1.52);
        let dir = Vec3::new(
            self.yaw_rad.sin() * self.pitch_rad.cos(),
            self.pitch_rad.sin(),
            self.yaw_rad.cos() * self.pitch_rad.cos(),
        );
        self.camera_pos_m = self.focus_point_m - dir * self.orbit_distance_m.max(0.5);
    }
}

/// Renders the transparent live 3D Viewport overlay with floating **Liquid Glass** toolbar &
/// camera pills, returning `(top_pill_rect, bottom_pill_rect)` for `vane-glass-wgpu` queueing.
pub fn render_viewport_ui(
    ui: &mut egui::Ui,
    state: &mut StudioViewportState,
    glass_cfg: &GlassSurfaceConfig,
) -> (egui::Rect, egui::Rect) {
    let rect = ui.max_rect();
    let active_mode = glass_cfg.effective_mode();
    let accent = tokens::accent_color(glass_cfg.accent_theme);
    let on_accent = tokens::on_accent_color(glass_cfg.accent_theme);

    let top_bar_rect = egui::Rect::from_min_size(
        egui::pos2(rect.left() + 12.0, rect.top() + 10.0),
        egui::vec2((rect.width() - 24.0).max(160.0), 34.0),
    );
    let mut painted_top = top_bar_rect;
    ui.scope_builder(egui::UiBuilder::new().max_rect(top_bar_rect), |ui| {
        let resp = tokens::transparent_glass_frame(active_mode, 5)
            .corner_radius(egui::CornerRadius::same(12))
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    for mode in ViewportVisMode::ALL {
                        let active = state.vis_mode == mode;
                        let btn =
                            egui::Button::new(egui::RichText::new(mode.label()).size(11.5).color(
                                if active {
                                    on_accent
                                } else {
                                    tokens::COLOR_TEXT_PRIMARY
                                },
                            ))
                            .fill(if active {
                                accent
                            } else {
                                egui::Color32::TRANSPARENT
                            })
                            .stroke(egui::Stroke::NONE)
                            .corner_radius(egui::CornerRadius::same(8))
                            .min_size(egui::vec2(0.0, 22.0));
                        if ui.add(btn).clicked() {
                            state.vis_mode = mode;
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let perf_text = if state.frame_time_ms > 0.0 {
                            let fps = (1_000.0 / state.frame_time_ms).clamp(0.0, 999.0);
                            format!("{fps:.0} FPS · {:.1} ms", state.frame_time_ms)
                        } else {
                            "— FPS".to_owned()
                        };
                        ui.label(
                            egui::RichText::new(perf_text)
                                .size(11.5)
                                .color(accent)
                                .monospace(),
                        );
                    });
                });
            });
        painted_top = resp.response.rect;
    });

    // Compact bottom-left floating camera pill over transparent 3D canvas
    let hint_pos = egui::pos2(rect.left() + 12.0, rect.bottom() - 36.0);
    let hint_rect = egui::Rect::from_min_size(hint_pos, egui::vec2(268.0, 24.0));
    let mut painted_bottom = hint_rect;
    ui.scope_builder(egui::UiBuilder::new().max_rect(hint_rect), |ui| {
        let resp = tokens::transparent_glass_frame(active_mode, 4)
            .corner_radius(egui::CornerRadius::same(10))
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new(format!(
                        "MMB Orbit · RMB+WASD Fly · ({:.1}, {:.1}, {:.1})",
                        state.focus_point_m.x, state.focus_point_m.y, state.focus_point_m.z
                    ))
                    .size(10.5)
                    .color(tokens::COLOR_TEXT_PRIMARY),
                );
            });
        painted_bottom = resp.response.rect;
    });

    (painted_top, painted_bottom)
}
