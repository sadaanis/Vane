//! 1-Click Voronoi Physical Destruction panel wired to `vane-fracture` and live viewport shards.

use bevy::prelude::*;
use bevy_egui::egui;
use vane_fracture::{FractureMaterial, fracture_panel_voronoi};
use vane_ui_theme::tokens;

use crate::scene_world::StudioSceneBridge;

/// Live fracture configuration state.
#[derive(Resource, Debug, Clone)]
pub struct FracturePanelState {
    /// Selected physical preset (`0` Glass, `1` Concrete, `2` Timber, `3` Metal).
    pub material_idx: usize,
    /// Number of Voronoi shards (`4..=24`).
    pub shard_count: usize,
    /// Deterministic fracture seed.
    pub seed: u64,
    /// Last generated shard count.
    pub last_shards: usize,
}

impl Default for FracturePanelState {
    fn default() -> Self {
        Self {
            material_idx: 1,
            shard_count: 10,
            seed: 42,
            last_shards: 0,
        }
    }
}

/// Renders the `vane-fracture` destruction panel.
pub fn render_fracture_panel(
    ui: &mut egui::Ui,
    state: &mut FracturePanelState,
    bridge: &mut StudioSceneBridge,
) {
    ui.label(
        egui::RichText::new("Physical Destruction · Voronoi")
            .strong()
            .color(tokens::COLOR_ACCENT_PRIMARY),
    );
    ui.separator();

    ui.horizontal(|ui| {
        ui.selectable_value(&mut state.material_idx, 0, "Glass");
        ui.selectable_value(&mut state.material_idx, 1, "Concrete");
        ui.selectable_value(&mut state.material_idx, 2, "Wood");
    });
    ui.add(egui::Slider::new(&mut state.shard_count, 4..=24).text("Shards"));
    ui.add(egui::DragValue::new(&mut state.seed).prefix("Seed "));

    ui.horizontal(|ui| {
        if ui.button("Shatter in 3D Viewport").clicked() {
            let mat = match state.material_idx {
                0 => FractureMaterial::Glass,
                2 => FractureMaterial::Wood,
                _ => FractureMaterial::Concrete,
            };
            let shards = fracture_panel_voronoi(3.6, 2.2, 0.25, state.shard_count, mat, state.seed);
            state.last_shards = shards.len();
            bridge.clear_shards = true;
            bridge.pending_shards = Some(shards);
        }
        if ui.button("Clear").clicked() {
            bridge.clear_shards = true;
            state.last_shards = 0;
        }
    });

    ui.label(
        egui::RichText::new(format!("Active shards spawned: {}", state.last_shards))
            .color(tokens::COLOR_TEXT_MUTED),
    );
}
