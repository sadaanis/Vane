//! Rigging (`vane-rig`), Animation Curve / Two-Bone IK (`vane-anim-studio`), 2D Pixel & Normal
//! Canvas (`vane-2d-studio`), and Cutscene Sequencer (`vane-sequencer`) panel.

use bevy::prelude::*;
use bevy_egui::egui;
use vane_2d_studio::PixelNormalCanvas;
use vane_anim_studio::solve_two_bone_ik;
use vane_rig::{RigArchetype, build_auto_rig};
use vane_ui_theme::tokens;

use crate::scene_world::StudioSceneBridge;

/// Live rigging, animation curve, 2D canvas & sequencer state.
#[derive(Resource, Debug, Clone)]
pub struct Anim2dPanelState {
    /// Selected rig archetype (`0` Biped, `1` Quadruped, `2` Mech/Vehicle).
    pub archetype_idx: usize,
    /// Height in meters.
    pub rig_height_m: f32,
    /// Last bone count built.
    pub bone_count: usize,
    /// Animation curve keyframe handle heights `[0.0, 1.0]`.
    pub bezier_cp1: f32,
    /// Second curve handle.
    pub bezier_cp2: f32,
    /// IK target X offset.
    pub ik_target_y: f32,
    /// Playhead frame (`0..=180`).
    pub playhead_frame: u32,
    /// Live paintable pixel/normal canvas (`16x16` preview grid).
    pub canvas: PixelNormalCanvas,
    /// Active brush color RGBA.
    pub brush_rgba: [u8; 4],
}

impl Default for Anim2dPanelState {
    fn default() -> Self {
        Self {
            archetype_idx: 0,
            rig_height_m: 1.8,
            bone_count: 0,
            bezier_cp1: 0.25,
            bezier_cp2: 0.85,
            ik_target_y: 0.75,
            playhead_frame: 24,
            canvas: PixelNormalCanvas::new(16, 16),
            brush_rgba: [20, 184, 166, 255],
        }
    }
}

/// Renders the Rigging, Animation Curves, 2D Pixel/Normal Studio & Sequencer panel.
#[allow(clippy::too_many_lines)]
pub fn render_anim_2d_panel(
    ui: &mut egui::Ui,
    state: &mut Anim2dPanelState,
    bridge: &mut StudioSceneBridge,
) {
    ui.label(
        egui::RichText::new("Rigging, Animation & 2D Studio")
            .strong()
            .color(tokens::COLOR_ACCENT_PRIMARY),
    );
    ui.separator();

    ui.horizontal(|ui| {
        ui.selectable_value(&mut state.archetype_idx, 0, "Biped");
        ui.selectable_value(&mut state.archetype_idx, 1, "Quadruped");
    });
    ui.add(egui::Slider::new(&mut state.rig_height_m, 0.8..=4.0).text("Rig Height (m)"));
    ui.horizontal(|ui| {
        if ui.button("Build Auto-Rig in Viewport").clicked() {
            let arch = if state.archetype_idx == 1 {
                RigArchetype::Quadruped
            } else {
                RigArchetype::Biped
            };
            let skel = build_auto_rig(arch, state.rig_height_m);
            state.bone_count = skel.bones.len();
            bridge.active_skeleton = Some(skel);
        }
        if ui.button("Hide Bones").clicked() {
            bridge.active_skeleton = None;
        }
    });
    ui.label(
        egui::RichText::new(format!("Active bones: {}", state.bone_count))
            .color(tokens::COLOR_TEXT_MUTED),
    );

    ui.separator();
    ui.label(egui::RichText::new("Cubic Bezier Animation Curve & Two-Bone IK").strong());
    ui.add(egui::Slider::new(&mut state.bezier_cp1, 0.0..=1.0).text("Ease In"));
    ui.add(egui::Slider::new(&mut state.bezier_cp2, 0.0..=1.0).text("Ease Out"));
    ui.add(egui::Slider::new(&mut state.ik_target_y, 0.1..=1.4).text("IK Hand Height (m)"));
    let ik = solve_two_bone_ik(
        glam::Vec3::ZERO,
        glam::Vec3::new(0.45, state.ik_target_y, 0.25),
        glam::Vec3::new(0.0, 0.5, -1.0),
        0.55,
        0.55,
    );
    ui.monospace(format!(
        "IK elbow=({:.2}, {:.2}, {:.2})",
        ik.mid_pos.x, ik.mid_pos.y, ik.mid_pos.z
    ));

    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width().max(180.0), 86.0),
        egui::Sense::hover(),
    );
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6.0, tokens::COLOR_BG_CANVAS);
    let mut pts = Vec::with_capacity(33);
    for i in 0..=32_u32 {
        #[expect(clippy::cast_precision_loss, reason = "Curve samples <= 32")]
        let t = i as f32 / 32.0;
        let inv = 1.0 - t;
        let y_val = 3.0 * inv * inv * t * state.bezier_cp1
            + 3.0 * inv * t * t * state.bezier_cp2
            + t * t * t;
        pts.push(egui::pos2(
            rect.left() + 8.0 + t * (rect.width() - 16.0),
            rect.bottom() - 8.0 - y_val * (rect.height() - 16.0),
        ));
    }
    painter.add(egui::Shape::line(
        pts,
        egui::Stroke::new(2.0, tokens::COLOR_ACCENT_PRIMARY),
    ));

    ui.separator();
    ui.label(egui::RichText::new("2D Pixel / Normal Canvas (16x16)").strong());
    let cell = 10.0;
    let cw = 16.0 * cell;
    let (grid_rect, resp) =
        ui.allocate_exact_size(egui::vec2(cw, cw), egui::Sense::click_and_drag());
    if (resp.clicked() || resp.dragged())
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let gx = ((pos.x - grid_rect.left()) / cell).floor().clamp(0.0, 15.0);
        let gy = ((pos.y - grid_rect.top()) / cell).floor().clamp(0.0, 15.0);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "Clamped to 0..=15"
        )]
        let (px, py) = (gx as u32, gy as u32);
        state
            .canvas
            .set_pixel(px, py, state.brush_rgba, Some([148, 148, 255]));
    }
    let gp = ui.painter_at(grid_rect);
    gp.rect_filled(grid_rect, 4.0, tokens::COLOR_BG_CANVAS);
    for y in 0..16_u32 {
        for x in 0..16_u32 {
            let idx = ((y * 16 + x) * 4) as usize;
            let a = state.canvas.albedo_rgba[idx + 3];
            if a > 0 {
                let col = egui::Color32::from_rgba_unmultiplied(
                    state.canvas.albedo_rgba[idx],
                    state.canvas.albedo_rgba[idx + 1],
                    state.canvas.albedo_rgba[idx + 2],
                    a,
                );
                #[expect(clippy::cast_precision_loss, reason = "Pixel coords <= 15")]
                let pr = egui::Rect::from_min_size(
                    egui::pos2(
                        grid_rect.left() + x as f32 * cell,
                        grid_rect.top() + y as f32 * cell,
                    ),
                    egui::vec2(cell, cell),
                );
                gp.rect_filled(pr, 0.0, col);
            }
        }
    }

    ui.separator();
    ui.add(egui::Slider::new(&mut state.playhead_frame, 0..=180).text("Sequencer Frame"));
}
