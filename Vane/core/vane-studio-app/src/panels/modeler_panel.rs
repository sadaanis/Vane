//! In-engine 3D Modeler panel wired directly to `vane-modeler` (CSG Boolean + SDF Sculpt -> LODs),
//! plus `vane-prefab` & `vane-data-asset` inspector summary.

use bevy::prelude::*;
use bevy_egui::egui;
use vane_modeler::{CsgBooleanOp, SdfSphereBrush, csg_box_boolean, sculpt_sdf_to_lods};
use vane_ui_theme::tokens;

use crate::scene_world::StudioSceneBridge;

/// Live modeling tool state.
#[derive(Resource, Debug, Clone)]
pub struct ModelerPanelState {
    /// Active CSG boolean operation (`0` Union, `1` Subtract, `2` Intersect).
    pub op_index: usize,
    /// Primary box half-extent (`m`).
    pub primary_extent: f32,
    /// Cutter box offset (`m`).
    pub cutter_offset: f32,
    /// SDF sculpt sphere radius (`m`).
    pub sdf_radius: f32,
    /// Last computed triangle count readout.
    pub last_triangles: usize,
    /// Last generated SDF LOD0..4 triangle summary.
    pub last_sdf_lods: Vec<usize>,
    /// Status message displayed under actions.
    pub status: String,
}

impl Default for ModelerPanelState {
    fn default() -> Self {
        Self {
            op_index: 1,
            primary_extent: 1.5,
            cutter_offset: 0.85,
            sdf_radius: 1.15,
            last_triangles: 0,
            last_sdf_lods: Vec::new(),
            status: "Ready — click Apply CSG or Sculpt SDF to rebuild the live 3D viewport mesh."
                .to_owned(),
        }
    }
}

/// Renders the `vane-modeler` CSG/SDF studio panel.
pub fn render_modeler_panel(
    ui: &mut egui::Ui,
    state: &mut ModelerPanelState,
    bridge: &mut StudioSceneBridge,
) {
    ui.label(
        egui::RichText::new("3D Modeler · CSG & SDF")
            .strong()
            .color(tokens::COLOR_ACCENT_PRIMARY),
    );
    ui.separator();

    ui.horizontal(|ui| {
        ui.selectable_value(&mut state.op_index, 0, "Union");
        ui.selectable_value(&mut state.op_index, 1, "Subtract");
        ui.selectable_value(&mut state.op_index, 2, "Intersect");
    });
    ui.add(egui::Slider::new(&mut state.primary_extent, 0.8..=3.2).text("Base Half-Size (m)"));
    ui.add(egui::Slider::new(&mut state.cutter_offset, 0.2..=2.0).text("Cutter Offset (m)"));

    if ui.button("Apply CSG to 3D Viewport").clicked() {
        let op = match state.op_index {
            0 => CsgBooleanOp::Union,
            2 => CsgBooleanOp::Intersection,
            _ => CsgBooleanOp::Difference,
        };
        let mesh = csg_box_boolean(
            glam::Vec3::splat(state.primary_extent),
            glam::Vec3::splat(state.primary_extent * 0.68),
            glam::Vec3::splat(state.cutter_offset),
            op,
        );
        state.last_triangles = mesh.triangle_count();
        state.status = format!(
            "Built real BSP CSG mesh ({} tris, {} verts).",
            mesh.triangle_count(),
            mesh.positions.len()
        );
        bridge.pending_modeler_mesh = Some(mesh);
    }

    ui.separator();
    ui.label(egui::RichText::new("SDF Sculpt -> LOD0..4").strong());
    ui.add(egui::Slider::new(&mut state.sdf_radius, 0.6..=2.2).text("Brush Radius (m)"));
    if ui.button("Sculpt & Bake SDF LODs").clicked() {
        let radius_cells = (state.sdf_radius * 3.5).clamp(2.0, 7.5);
        let brushes = [
            SdfSphereBrush {
                center: glam::Vec3::splat(10.0),
                radius: radius_cells,
                smooth_k: 1.5,
                additive: true,
            },
            SdfSphereBrush {
                center: glam::Vec3::new(12.5, 11.5, 11.0),
                radius: (state.sdf_radius * 2.0).clamp(1.2, 4.5),
                smooth_k: 1.2,
                additive: false,
            },
        ];
        match sculpt_sdf_to_lods(&brushes, 0.22) {
            Ok(out) => {
                state.last_triangles = out.lods[0].triangle_count();
                state.last_sdf_lods = out
                    .lods
                    .iter()
                    .map(vane_modeler::TriMeshData::triangle_count)
                    .collect();
                state.status = format!("Baked 5 SDF LODs: {:?}", state.last_sdf_lods);
                bridge.pending_modeler_mesh = Some(out.lods[0].clone());
            }
            Err(err) => {
                state.status = format!("SDF bake error: {err}");
            }
        }
    }

    ui.separator();
    ui.label(egui::RichText::new(&state.status).color(tokens::COLOR_TEXT_MUTED));
    if !state.last_sdf_lods.is_empty() {
        ui.monospace(format!("LOD triangles: {:?}", state.last_sdf_lods));
    }
}
