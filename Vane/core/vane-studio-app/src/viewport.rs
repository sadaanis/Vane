//! 3D Studio Viewport camera controller (CAD pan-orbit + right-click WASD fly),
//! 8 diagnostic visualization modes, and live VRAM/draw-call/frame-time budget pill.

use bevy::prelude::*;
use bevy_egui::egui;
use glam::Vec3;
use serde::{Deserialize, Serialize};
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

/// Renders the transparent live 3D Viewport overlay (floating shading mode bar + real diagnostics
/// pill + subtle camera control hint) so the Bevy `0.20` HDR scene shines unobstructed beneath.
pub fn render_viewport_ui(ui: &mut egui::Ui, state: &mut StudioViewportState) {
    let rect = ui.max_rect();
    let top_bar_rect = egui::Rect::from_min_size(
        egui::pos2(rect.left() + 10.0, rect.top() + 8.0),
        egui::vec2((rect.width() - 20.0).max(120.0), 30.0),
    );
    ui.scope_builder(egui::UiBuilder::new().max_rect(top_bar_rect), |ui| {
        egui::Frame::NONE
            .fill(egui::Color32::from_rgba_unmultiplied(11, 15, 20, 178))
            .stroke(egui::Stroke::new(
                1.0,
                egui::Color32::from_rgba_unmultiplied(255, 255, 255, 26),
            ))
            .corner_radius(egui::CornerRadius::same(8))
            .inner_margin(egui::Margin::symmetric(8, 3))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for mode in ViewportVisMode::ALL {
                        ui.selectable_value(&mut state.vis_mode, mode, mode.label());
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let perf_text = if state.frame_time_ms > 0.0 {
                            let fps = (1_000.0 / state.frame_time_ms).clamp(0.0, 999.0);
                            format!(
                                "{:.1} ms ({:.0} fps) · {} ent",
                                state.frame_time_ms, fps, state.active_draw_calls
                            )
                        } else {
                            "— ms · awaiting GPU sample".to_owned()
                        };
                        ui.label(
                            egui::RichText::new(perf_text)
                                .size(11.5)
                                .color(tokens::COLOR_ACCENT_PRIMARY)
                                .monospace(),
                        );
                    });
                });
            });
    });

    // Subtle bottom-left navigation hint over transparent 3D canvas
    let hint_pos = egui::pos2(rect.left() + 12.0, rect.bottom() - 26.0);
    let hint_rect = egui::Rect::from_min_size(hint_pos, egui::vec2(390.0, 20.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(hint_rect), |ui| {
        egui::Frame::NONE
            .fill(egui::Color32::from_rgba_unmultiplied(11, 15, 20, 148))
            .corner_radius(egui::CornerRadius::same(6))
            .inner_margin(egui::Margin::symmetric(8, 2))
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new(format!(
                        "MMB / Alt+LMB Orbit · RMB+WASD Fly · Scroll Zoom · Focus ({:.1}, {:.1}, {:.1})",
                        state.focus_point_m.x, state.focus_point_m.y, state.focus_point_m.z
                    ))
                    .size(10.5)
                    .color(tokens::COLOR_TEXT_MUTED),
                );
            });
    });
}
