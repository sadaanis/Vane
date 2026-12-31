//! Studio Profiler & Budgets drawer displaying frame timings, VRAM utilization, and
//! HDR exposure telemetry.

use bevy::prelude::*;
use bevy_egui::egui;
use serde::{Deserialize, Serialize};
use vane_render::ScopesReport;
use vane_ui_theme::tokens;

/// Snapshot of runtime frame timings and GPU/ECS budgets rendered in the Profiler tab.
#[derive(Resource, Debug, Clone, Serialize, Deserialize)]
pub struct StudioProfilerState {
    /// Smoothed frame time in milliseconds (`16.67 ms` = 60 FPS).
    pub frame_time_ms: f32,
    /// Fixed deterministic simulation tick duration in milliseconds.
    pub sim_tick_ms: f32,
    /// Active VRAM consumption (`MiB`).
    pub vram_used_mb: u32,
    /// Active VRAM ceiling (`MiB`).
    pub vram_budget_mb: u32,
    /// Current draw call count (`<= 4000` ceiling).
    pub draw_calls: u32,
    /// Active ECS entity count.
    pub entity_count: u32,
    /// Latest optional GPU compute scopes report from `vane-render`.
    #[serde(skip)]
    pub latest_scopes: Option<ScopesReport>,
}

impl Default for StudioProfilerState {
    fn default() -> Self {
        Self {
            frame_time_ms: 0.0,
            sim_tick_ms: 0.0,
            vram_used_mb: 0,
            vram_budget_mb: 0,
            draw_calls: 0,
            entity_count: 0,
            latest_scopes: None,
        }
    }
}

/// Renders the Profiler & Budgets drawer inside an `egui::Ui`.
pub fn render_profiler_ui(ui: &mut egui::Ui, prof: &StudioProfilerState) {
    let frame_str = if prof.frame_time_ms > 0.0 {
        format!("{:.2} ms", prof.frame_time_ms)
    } else {
        "—".to_owned()
    };
    let sim_str = if prof.sim_tick_ms > 0.0 {
        format!("{:.2} ms", prof.sim_tick_ms)
    } else {
        "—".to_owned()
    };
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(format!("Frame: {frame_str}")).color(tokens::COLOR_ACCENT_PRIMARY),
        );
        ui.separator();
        ui.label(format!("Sim Tick: {sim_str}"));
        ui.separator();
        ui.label(format!("Draws: {} / 4000", prof.draw_calls));
        ui.separator();
        ui.label(format!("Entities: {}", prof.entity_count));
    });
    if prof.vram_budget_mb > 0 {
        #[allow(clippy::cast_precision_loss)]
        let vram_frac = (prof.vram_used_mb as f32 / prof.vram_budget_mb as f32).clamp(0.0, 1.0);
        ui.add(egui::ProgressBar::new(vram_frac).text(format!(
            "VRAM: {} / {} MiB",
            prof.vram_used_mb, prof.vram_budget_mb
        )));
    } else {
        ui.label(
            egui::RichText::new("VRAM telemetry: live GPU allocator hook inactive")
                .color(tokens::COLOR_TEXT_MUTED),
        );
    }
    if let Some(scopes) = &prof.latest_scopes {
        ui.label(
            egui::RichText::new(format!(
                "HDR Compute Scopes Adapter: {} ({} px analyzed)",
                scopes.adapter_name, scopes.total_pixels
            ))
            .color(tokens::COLOR_TEXT_MUTED),
        );
    }
}
