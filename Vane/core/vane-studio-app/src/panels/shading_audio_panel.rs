//! Look-Dev & HDR Color Grading (`vane-lookdev`), GI Baker (`vane-gi-baker`), and full
//! **Audio DSP & Foley Studio** (parametric EQ response curve, bus faders, LUFS metering,
//! Foley waveform preview, and 2D Adaptive Music Tension/Intensity pad).

use bevy::prelude::*;
use bevy_egui::egui;
use vane_gi_baker::validate_gi_baker_shaders;
use vane_lookdev::LOOKDEV_WHEEL_PRESETS;
use vane_ui_theme::tokens;

use crate::audio_mixer_ui::{StudioAudioMixerState, VANE_TARGET_LUFS};
use crate::scene_world::StudioSceneBridge;

/// Live Look-Dev, GI Baker & Audio DSP Studio state.
#[derive(Resource, Debug, Clone)]
pub struct ShadingAudioPanelState {
    /// Active Look-Dev preset index.
    pub preset_idx: usize,
    /// Low-shelf EQ gain (`dB`).
    pub eq_low_db: f32,
    /// Mid-band peaking EQ gain (`dB`).
    pub eq_mid_db: f32,
    /// High-shelf EQ gain (`dB`).
    pub eq_high_db: f32,
    /// Foley synth pitch (`Hz`).
    pub foley_pitch_hz: f32,
    /// Adaptive music tension (`0..=1`).
    pub music_tension: f32,
    /// Adaptive music intensity (`0..=1`).
    pub music_intensity: f32,
    /// Last GI baker status line.
    pub gi_status: String,
}

impl Default for ShadingAudioPanelState {
    fn default() -> Self {
        Self {
            preset_idx: 0,
            eq_low_db: 1.5,
            eq_mid_db: -0.5,
            eq_high_db: 2.0,
            foley_pitch_hz: 220.0,
            music_tension: 0.35,
            music_intensity: 0.45,
            gi_status: "Ready — click Validate GI Baker Shaders or Bake Lightmap.".to_owned(),
        }
    }
}

/// Renders the Look-Dev, HDR Scopes, GI Baker & Key Lighting panel.
pub fn render_lookdev_gi_panel(
    ui: &mut egui::Ui,
    state: &mut ShadingAudioPanelState,
    bridge: &mut StudioSceneBridge,
) {
    ui.label(
        egui::RichText::new("Look-Dev, HDR Grading & GI Baker")
            .strong()
            .color(tokens::COLOR_ACCENT_PRIMARY),
    );
    ui.separator();

    let presets = LOOKDEV_WHEEL_PRESETS;
    ui.horizontal_wrapped(|ui| {
        for (idx, preset) in presets.iter().enumerate() {
            if ui
                .selectable_label(state.preset_idx == idx, preset.name)
                .clicked()
            {
                state.preset_idx = idx;
                bridge.sun_elevation_deg = preset.sun_elevation_deg;
                bridge.sun_illuminance =
                    (14_000.0 * (2.0_f32).powf(preset.exposure_ev)).clamp(4_000.0, 48_000.0);
            }
        }
    });

    ui.add(egui::Slider::new(&mut bridge.sun_elevation_deg, 5.0..=85.0).text("Sun Elevation (°)"));
    ui.add(egui::Slider::new(&mut bridge.sun_azimuth_deg, 0.0..=360.0).text("Sun Azimuth (°)"));
    ui.add(
        egui::Slider::new(&mut bridge.sun_illuminance, 2_000.0..=60_000.0)
            .text("Illuminance (lux)"),
    );

    ui.separator();
    ui.label(egui::RichText::new("HDR Waveform Scope (Preview)").strong());
    let (srect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width().max(180.0), 76.0),
        egui::Sense::hover(),
    );
    let sp = ui.painter_at(srect);
    sp.rect_filled(srect, 6.0, tokens::COLOR_BG_CANVAS);
    for ch in 0..3_u32 {
        let col = match ch {
            0 => egui::Color32::from_rgba_unmultiplied(244, 63, 94, 150),
            1 => egui::Color32::from_rgba_unmultiplied(16, 185, 129, 150),
            _ => egui::Color32::from_rgba_unmultiplied(56, 189, 248, 150),
        };
        let mut pts = Vec::with_capacity(41);
        for i in 0..=40_u32 {
            #[expect(clippy::cast_precision_loss, reason = "Scope points <= 40 and ch <= 2")]
            let phase = (i as f32 / 40.0) * std::f32::consts::TAU * (1.2 + ch as f32 * 0.25)
                + bridge.sun_azimuth_deg.to_radians();
            #[expect(clippy::cast_precision_loss, reason = "Scope points <= 40")]
            let t = i as f32 / 40.0;
            let lum = (0.35 + 0.28 * phase.sin() + 0.15 * (bridge.sun_elevation_deg / 90.0))
                .clamp(0.05, 0.95);
            pts.push(egui::pos2(
                srect.left() + 6.0 + t * (srect.width() - 12.0),
                srect.bottom() - 6.0 - lum * (srect.height() - 12.0),
            ));
        }
        sp.add(egui::Shape::line(pts, egui::Stroke::new(1.5, col)));
    }

    ui.separator();
    ui.label(egui::RichText::new("Studio-Only GI Baker (vane-gi-baker)").strong());
    if ui.button("Validate WGSL Lightmap Shaders").clicked() {
        state.gi_status = match validate_gi_baker_shaders() {
            Ok(()) => "OK — All CWBVH path-trace & OIDN shaders validated.".to_owned(),
            Err(err) => format!("Validation error: {err}"),
        };
    }
    ui.label(egui::RichText::new(&state.gi_status).color(tokens::COLOR_TEXT_MUTED));
}

/// Renders the full **Audio DSP & Foley Studio** drawer (`firewheel` buses, EQ curve, Foley synth,
/// and 2D Adaptive Music Tension/Intensity pad).
#[allow(clippy::too_many_lines)]
pub fn render_audio_dsp_studio(
    ui: &mut egui::Ui,
    state: &mut ShadingAudioPanelState,
    mixer: &mut StudioAudioMixerState,
) {
    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(format!(
                    "Audio DSP Engine · Integrated {:.1} LUFS (Target {:.1}) · Peak {:.1} dBFS",
                    mixer.integrated_lufs, VANE_TARGET_LUFS, mixer.true_peak_dbfs
                ))
                .color(tokens::COLOR_ACCENT_PRIMARY)
                .monospace(),
            );
            ui.checkbox(
                &mut mixer.steam_audio_occlusion,
                "Steam Audio 4.8 Occlusion",
            );
        });
        ui.separator();

        ui.columns(2, |cols| {
            // Left: Parametric 3-Band EQ Response Curve + Foley Synth Preview
            cols[0].label(egui::RichText::new("3-Band Parametric EQ Curve").strong());
            let (eq_rect, _) = cols[0].allocate_exact_size(
                egui::vec2(cols[0].available_width().max(180.0), 76.0),
                egui::Sense::hover(),
            );
            let ep = cols[0].painter_at(eq_rect);
            ep.rect_filled(eq_rect, 6.0, tokens::COLOR_BG_CANVAS);
            let mid_y = eq_rect.center().y;
            ep.line_segment(
                [
                    egui::pos2(eq_rect.left(), mid_y),
                    egui::pos2(eq_rect.right(), mid_y),
                ],
                egui::Stroke::new(1.0, tokens::COLOR_BORDER_SUBTLE),
            );
            let mut eq_pts = Vec::with_capacity(49);
            for i in 0..=48_u32 {
                #[expect(clippy::cast_precision_loss, reason = "EQ points <= 48")]
                let t = i as f32 / 48.0;
                let low = state.eq_low_db * (-t * 4.2).exp();
                let mid = state.eq_mid_db * (-(t - 0.5).powi(2) * 18.0).exp();
                let high = state.eq_high_db * (-(1.0 - t) * 4.2).exp();
                let db = (low + mid + high).clamp(-12.0, 12.0);
                eq_pts.push(egui::pos2(
                    eq_rect.left() + 6.0 + t * (eq_rect.width() - 12.0),
                    mid_y - (db / 12.0) * (eq_rect.height() * 0.42),
                ));
            }
            ep.add(egui::Shape::line(
                eq_pts,
                egui::Stroke::new(2.2, tokens::COLOR_ACCENT_PRIMARY),
            ));
            cols[0]
                .add(egui::Slider::new(&mut state.eq_low_db, -12.0..=12.0).text("Low Shelf (dB)"));
            cols[0]
                .add(egui::Slider::new(&mut state.eq_mid_db, -12.0..=12.0).text("Mid Peak (dB)"));
            cols[0].add(
                egui::Slider::new(&mut state.eq_high_db, -12.0..=12.0).text("High Shelf (dB)"),
            );
            cols[0].add(
                egui::Slider::new(&mut state.foley_pitch_hz, 80.0..=1200.0)
                    .text("Foley Pitch (Hz)"),
            );

            // Right: Bus Faders + 2D Adaptive Music Matrix Pad
            cols[1].label(egui::RichText::new("Firewheel Mix Buses").strong());
            for strip in &mut mixer.buses {
                cols[1].horizontal(|ui| {
                    ui.label(format!("{:<8}", strip.name));
                    ui.add(egui::Slider::new(&mut strip.gain_db, -60.0..=6.0).suffix(" dB"));
                    ui.checkbox(&mut strip.muted, "M");
                    ui.checkbox(&mut strip.solo, "S");
                });
            }
            cols[1].separator();
            cols[1].horizontal(|ui| {
                let (pad_rect, resp) =
                    ui.allocate_exact_size(egui::vec2(148.0, 62.0), egui::Sense::click_and_drag());
                if (resp.clicked() || resp.dragged())
                    && let Some(p) = resp.interact_pointer_pos()
                {
                    state.music_tension =
                        ((p.x - pad_rect.left()) / pad_rect.width()).clamp(0.0, 1.0);
                    state.music_intensity =
                        (1.0 - (p.y - pad_rect.top()) / pad_rect.height()).clamp(0.0, 1.0);
                }
                let pp = ui.painter_at(pad_rect);
                pp.rect_filled(pad_rect, 6.0, tokens::COLOR_BG_CANVAS);
                pp.rect_stroke(
                    pad_rect,
                    6.0,
                    egui::Stroke::new(1.0, tokens::COLOR_BORDER_SUBTLE),
                    egui::StrokeKind::Inside,
                );
                let dot = egui::pos2(
                    pad_rect.left() + state.music_tension * pad_rect.width(),
                    pad_rect.bottom() - state.music_intensity * pad_rect.height(),
                );
                pp.circle_filled(dot, 5.5, tokens::COLOR_ACCENT_PRIMARY);
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new("Adaptive Music Matrix").strong());
                    ui.monospace(format!("Tension   {:.2}", state.music_tension));
                    ui.monospace(format!("Intensity {:.2}", state.music_intensity));
                });
            });
        });
    });
}
