//! Worldbuilding panel for Terrain (`vane-terrain`), Procedural Planets (`vane-planet`), and
//! PCG Scatter/Spline instancing (`vane-pcg`).

use bevy::prelude::*;
use bevy_egui::egui;
use vane_pcg::PcgScatterGraph;
use vane_ui_theme::tokens;

/// Live terrain, planet, and PCG scatter state.
#[derive(Resource, Debug, Clone)]
pub struct TerrainPlanetPanelState {
    /// Selected planet biome (`0` Arid Canyon, `1` Oceanic, `2` Volcanic, `3` Ice Moon).
    pub biome_idx: usize,
    /// Planet radius in kilometers (`8..=64`).
    pub planet_radius_km: f32,
    /// Hydraulic erosion iterations.
    pub erosion_passes: u32,
    /// PCG scatter target instance count.
    pub pcg_count: usize,
    /// PCG corridor width (`m`).
    pub pcg_corridor_m: f32,
    /// Last evaluated instance count.
    pub evaluated_instances: usize,
    /// Deterministic seed.
    pub seed: u64,
}

impl Default for TerrainPlanetPanelState {
    fn default() -> Self {
        Self {
            biome_idx: 1,
            planet_radius_km: 16.0,
            erosion_passes: 4,
            pcg_count: 1_200,
            pcg_corridor_m: 18.0,
            evaluated_instances: 0,
            seed: 0x5641_4E45,
        }
    }
}

/// Renders the Terrain, Cubesphere Planet & PCG Scatter panel.
pub fn render_terrain_planet_panel(ui: &mut egui::Ui, state: &mut TerrainPlanetPanelState) {
    ui.label(
        egui::RichText::new("Terrain, Planets & PCG")
            .strong()
            .color(tokens::COLOR_ACCENT_PRIMARY),
    );
    ui.separator();

    ui.label(egui::RichText::new("Procedural Planet (vane-planet)").strong());
    ui.horizontal(|ui| {
        ui.selectable_value(&mut state.biome_idx, 0, "Arid Canyon");
        ui.selectable_value(&mut state.biome_idx, 1, "Oceanic");
        ui.selectable_value(&mut state.biome_idx, 2, "Volcanic");
        ui.selectable_value(&mut state.biome_idx, 3, "Ice Moon");
    });
    ui.add(egui::Slider::new(&mut state.planet_radius_km, 8.0..=64.0).text("Radius (km)"));
    ui.add(egui::Slider::new(&mut state.erosion_passes, 0..=16).text("Hydraulic Erosion Passes"));
    ui.add(egui::DragValue::new(&mut state.seed).prefix("Seed "));

    ui.separator();
    ui.label(egui::RichText::new("PCG Spline & Scatter (vane-pcg)").strong());
    ui.add(egui::Slider::new(&mut state.pcg_count, 50..=10_000).text("Target Instances"));
    ui.add(egui::Slider::new(&mut state.pcg_corridor_m, 4.0..=60.0).text("Road Corridor (m)"));

    if ui.button("Evaluate PCG Graph").clicked() {
        let graph = PcgScatterGraph {
            seed: state.seed,
            spline_points: vec![
                glam::Vec3::new(-40.0, 0.0, -20.0),
                glam::Vec3::new(0.0, 0.0, 0.0),
                glam::Vec3::new(40.0, 0.0, 22.0),
            ],
            corridor_width_m: state.pcg_corridor_m,
            road_clear_margin_m: 3.5,
            target_count: state.pcg_count,
            palette_size: 6,
            overrides: std::collections::BTreeMap::new(),
        };
        let instances = graph.evaluate();
        state.evaluated_instances = instances.len();
    }

    ui.label(
        egui::RichText::new(format!(
            "Last evaluated deterministic instances: {}",
            state.evaluated_instances
        ))
        .color(tokens::COLOR_TEXT_MUTED),
    );
}
