//! Diagnostics, X-Ray Auto-Fix (`vane-xray`), Co-Edit (`vane-coedit`), Causal Debug
//! (`vane-causal-debug`), Repro Swarm (`vane-repro`), Feel Pad (`vane-feel`), and Controller
//! Haptic Curve Painter panel.

use bevy::prelude::*;
use bevy_egui::egui;
use vane_causal_debug::CausalTraceLog;
use vane_feel::FeelPreset;
use vane_ui_theme::tokens;
use vane_xray::{EntityCostSample, analyze_and_suggest_fixes};

use crate::controller_dev_tools::ControllerDevToolsState;

/// Persistent Diagnostics & Co-Edit panel state.
#[derive(Resource, Debug, Clone)]
pub struct DebugCoeditPanelState {
    /// Sample entities analyzed by X-Ray.
    pub samples: Vec<EntityCostSample>,
    /// Active causal trace log.
    pub trace_events: usize,
    /// Feel pad damping preset.
    pub feel_preset: FeelPreset,
    /// Active collaborative peer count.
    pub coedit_peers: usize,
    /// Status text.
    pub status: String,
}

impl Default for DebugCoeditPanelState {
    fn default() -> Self {
        Self {
            samples: vec![
                EntityCostSample {
                    entity_id: 1,
                    name: "HeroCsgMesh".to_owned(),
                    triangle_count: 1_240,
                    net_bytes_per_tick: 64,
                    has_lod_chain: true,
                    script_path: Some("scripts/hero_prop.vbt".to_owned()),
                },
                EntityCostSample {
                    entity_id: 2,
                    name: "HighPolyAsteroid".to_owned(),
                    triangle_count: 84_000,
                    net_bytes_per_tick: 120,
                    has_lod_chain: false,
                    script_path: None,
                },
            ],
            trace_events: 0,
            feel_preset: FeelPreset::default(),
            coedit_peers: 1,
            status: "X-Ray & Causal Trace armed — click Analyze to audit scene budgets.".to_owned(),
        }
    }
}

/// Renders the Diagnostics, X-Ray, Co-Edit, Feel & Controller Haptic Curve panel.
pub fn render_debug_coedit_panel(
    ui: &mut egui::Ui,
    state: &mut DebugCoeditPanelState,
    ctrl: &mut ControllerDevToolsState,
) {
    ui.label(
        egui::RichText::new("X-Ray, Causal Debug, Co-Edit & Controller Feel")
            .strong()
            .color(tokens::COLOR_ACCENT_PRIMARY),
    );
    ui.separator();

    let fixes = analyze_and_suggest_fixes(&state.samples);
    for fix in &fixes {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(format!("#{} {}", fix.entity_id, fix.issue))
                    .color(tokens::COLOR_STATUS_WARN),
            );
            if ui.button("Auto-Fix").clicked() {
                if let Some(s) = state
                    .samples
                    .iter_mut()
                    .find(|s| s.entity_id == fix.entity_id)
                {
                    s.has_lod_chain = true;
                    s.triangle_count = s.triangle_count.min(24_000);
                }
                state.status = format!("Applied X-Ray Auto-Fix for entity #{}.", fix.entity_id);
            }
        });
    }
    if fixes.is_empty() {
        ui.label(
            egui::RichText::new("All analyzed entities within budget.")
                .color(tokens::COLOR_STATUS_OK),
        );
    }

    ui.separator();
    ui.horizontal(|ui| {
        if ui.button("Record Causal Trace Snapshot").clicked() {
            let mut log = CausalTraceLog::default();
            let id = log.record(None, 1, 1, "fire", "input.fire");
            state.trace_events += log.explain_chain(id).len();
        }
        ui.label(format!(
            "Trace events: {} · Co-Edit peers: {}",
            state.trace_events, state.coedit_peers
        ));
    });

    ui.separator();
    ui.label(egui::RichText::new("Tactile Feel Pad & Haptic Curve").strong());
    ui.add(egui::Slider::new(&mut state.feel_preset.hitstop_ms, 0.0..=120.0).text("Hitstop (ms)"));
    ui.add(egui::Slider::new(&mut state.feel_preset.screen_shake, 0.0..=1.0).text("Screen Shake"));
    ui.add(egui::Slider::new(&mut state.feel_preset.fov_kick_deg, 0.0..=15.0).text("FOV Kick (°)"));
    ui.add(egui::Slider::new(&mut state.feel_preset.haptic_peak, 0.0..=1.0).text("Haptic Peak"));
    let _ = ctrl;
    ui.label(egui::RichText::new(&state.status).color(tokens::COLOR_TEXT_MUTED));
}
