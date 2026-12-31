//! 40 px Vane VANTAGE top command bar with 8 Blender-style workspaces, live Glass/Frosted/Solid
//! surface toggle, `Ctrl+K` Omni-Bar trigger, Play/Stop, GI Tier selector, and Publish Wizard.

use bevy::prelude::*;
use bevy_egui::egui;
use vane_glass_wgpu::{GlassSurfaceConfig, GlassSurfaceMode};
use vane_render::GiTier;
use vane_ui_theme::tokens;
use vane_ui_theme::widgets;

use crate::layout::{StudioLayoutState, StudioWorkspacePreset};

/// Fixed top bar height (`40.0 px`).
pub const COMMAND_BAR_HEIGHT_PX: f32 = 40.0;

/// Active playtest execution state driven by the command bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StudioPlayState {
    /// Pure edit mode (`viewport gizmos active`).
    #[default]
    Editing,
    /// `F5` local single-player Wasm + physics simulation.
    PlayingSolo,
    /// `Ctrl+F5` embedded authoritative server + 2 loopback clients Multiplayer Lab.
    PlayingMultiplayerLab,
}

/// Command bar UI intent flags emitted per frame.
#[derive(Resource, Debug, Clone)]
pub struct StudioCommandBarState {
    /// Active project/world title shown next to the `VANTAGE` brand badge.
    pub project_title: String,
    /// Current playtest mode.
    pub play_state: StudioPlayState,
    /// Selected GI ladder preset displayed in the quick toggle.
    pub gi_tier: GiTier,
    /// True during the frame the user clicked Hot Reload.
    pub trigger_hot_reload: bool,
    /// True during the frame the user clicked Publish.
    pub open_publish_wizard: bool,
    /// True while the `Ctrl+K` Intent Omni-Bar modal is open.
    pub omni_bar_open: bool,
    /// Live search query typed inside the `Ctrl+K` Omni-Bar.
    pub omni_query: String,
}

impl Default for StudioCommandBarState {
    fn default() -> Self {
        Self {
            project_title: "Untitled Vane World".to_owned(),
            play_state: StudioPlayState::Editing,
            gi_tier: GiTier::Tier2VoxelGiModeA,
            trigger_hot_reload: false,
            open_publish_wizard: false,
            omni_bar_open: false,
            omni_query: String::new(),
        }
    }
}

/// Renders the `40 px` top command bar and returns its exact screen-space rect for glass queueing.
#[allow(clippy::too_many_lines)]
pub fn render_command_bar(
    viewport_ui: &mut egui::Ui,
    bar: &mut StudioCommandBarState,
    layout: &mut StudioLayoutState,
    glass_cfg: &mut GlassSurfaceConfig,
) -> egui::Rect {
    bar.trigger_hot_reload = false;
    bar.open_publish_wizard = false;

    let active_mode = glass_cfg.effective_mode();
    let (bg_fill, border_col) = match active_mode {
        GlassSurfaceMode::LiquidGlass => (
            egui::Color32::from_rgba_unmultiplied(12, 16, 24, 158),
            egui::Color32::from_rgba_unmultiplied(255, 255, 255, 30),
        ),
        GlassSurfaceMode::Frosted => (
            egui::Color32::from_rgba_unmultiplied(14, 19, 28, 214),
            egui::Color32::from_rgba_unmultiplied(255, 255, 255, 22),
        ),
        GlassSurfaceMode::CrispSolid => (tokens::COLOR_BG_SURFACE, tokens::COLOR_BORDER_SUBTLE),
    };

    let resp = egui::Panel::top("vane_vantage_command_bar")
        .exact_size(COMMAND_BAR_HEIGHT_PX)
        .frame(
            egui::Frame::NONE
                .fill(bg_fill)
                .stroke(egui::Stroke::new(1.0, border_col))
                .inner_margin(egui::Margin::symmetric(10, 5)),
        )
        .show(viewport_ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.label(
                    egui::RichText::new(vane_branding::STUDIO_DISPLAY_NAME)
                        .strong()
                        .size(13.5)
                        .color(tokens::COLOR_ACCENT_PRIMARY),
                );
                ui.separator();

                // 8 Blender-style top workspace tabs
                for preset in StudioWorkspacePreset::ALL_WORKSPACES {
                    let selected = layout.active_preset == preset
                        || (preset == StudioWorkspacePreset::Layout
                            && layout.active_preset == StudioWorkspacePreset::ProAaa)
                        || (preset == StudioWorkspacePreset::ShadingAudio
                            && layout.active_preset == StudioWorkspacePreset::ShaderGrading);
                    let text = if selected {
                        egui::RichText::new(preset.label())
                            .size(12.0)
                            .strong()
                            .color(tokens::COLOR_BG_CANVAS)
                    } else {
                        egui::RichText::new(preset.label())
                            .size(12.0)
                            .color(tokens::COLOR_TEXT_PRIMARY)
                    };
                    let btn = egui::Button::new(text)
                        .fill(if selected {
                            tokens::COLOR_ACCENT_PRIMARY
                        } else {
                            egui::Color32::TRANSPARENT
                        })
                        .stroke(if selected {
                            egui::Stroke::NONE
                        } else {
                            egui::Stroke::new(1.0, egui::Color32::TRANSPARENT)
                        })
                        .corner_radius(egui::CornerRadius::same(6))
                        .min_size(egui::vec2(0.0, 24.0));
                    if ui.add(btn).clicked() && !selected {
                        *layout = StudioLayoutState::from_preset(preset);
                    }
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::primary_button(ui, "Publish").clicked() {
                        bar.open_publish_wizard = true;
                    }

                    let glass_label = match active_mode {
                        GlassSurfaceMode::LiquidGlass => "Liquid Glass",
                        GlassSurfaceMode::Frosted => "Frosted",
                        GlassSurfaceMode::CrispSolid => "Crisp Solid",
                    };
                    if widgets::secondary_button(ui, glass_label).clicked() {
                        glass_cfg.mode = glass_cfg.mode.cycle_next();
                        glass_cfg.reduce_transparency_override = false;
                        let _ = glass_cfg.save();
                    }

                    if widgets::secondary_button(ui, "⌘K").clicked() {
                        bar.omni_bar_open = !bar.omni_bar_open;
                    }

                    if bar.play_state == StudioPlayState::Editing {
                        if widgets::secondary_button(ui, "Play").clicked() {
                            bar.play_state = StudioPlayState::PlayingSolo;
                        }
                    } else if widgets::danger_button(ui, "Stop").clicked() {
                        bar.play_state = StudioPlayState::Editing;
                    }

                    let gi_label = match bar.gi_tier {
                        GiTier::Tier1Baked => "GI: Baked",
                        GiTier::Tier2VoxelGiModeA => "GI: 2A",
                        GiTier::Tier2VoxelGiModeB => "GI: 2B",
                        GiTier::Tier3SolariExperimental => "GI: RT",
                    };
                    if widgets::secondary_button(ui, gi_label).clicked() {
                        bar.gi_tier = match bar.gi_tier {
                            GiTier::Tier1Baked => GiTier::Tier2VoxelGiModeA,
                            GiTier::Tier2VoxelGiModeA => GiTier::Tier2VoxelGiModeB,
                            GiTier::Tier2VoxelGiModeB | GiTier::Tier3SolariExperimental => {
                                GiTier::Tier1Baked
                            }
                        };
                    }
                });
            });
        });

    resp.response.rect
}
