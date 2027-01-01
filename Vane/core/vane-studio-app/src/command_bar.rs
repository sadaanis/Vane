//! 46 px Vane VANTAGE top command bar with real logo, 5 clean workspaces, Play/Stop,
//! `Ctrl+K` / `⌘K` Command Palette, Publish, and compact Settings Gear popover trigger.

use bevy::prelude::*;
use bevy_egui::egui;
use vane_glass_wgpu::GlassSurfaceConfig;
use vane_render::GiTier;
use vane_ui_theme::tokens;

use crate::layout::{StudioLayoutState, StudioWorkspacePreset};

/// Fixed top bar height (`46.0 px`).
pub const COMMAND_BAR_HEIGHT_PX: f32 = 46.0;

#[cfg(target_os = "macos")]
const CMD_PALETTE_SHORTCUT: &str = "⌘K";
#[cfg(not(target_os = "macos"))]
const CMD_PALETTE_SHORTCUT: &str = "Ctrl+K";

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
#[expect(
    clippy::struct_excessive_bools,
    reason = "Independent command-bar intent flags and popover open states"
)]
pub struct StudioCommandBarState {
    /// Active project/world title shown in window metadata.
    pub project_title: String,
    /// Current playtest mode.
    pub play_state: StudioPlayState,
    /// Selected GI ladder preset (editable inside Settings Gear popover).
    pub gi_tier: GiTier,
    /// True during the frame the user clicked Hot Reload.
    pub trigger_hot_reload: bool,
    /// True during the frame the user clicked Publish.
    pub open_publish_wizard: bool,
    /// True while the `Ctrl+K` Command Palette is open.
    pub omni_bar_open: bool,
    /// Live search query typed inside the `Ctrl+K` Command Palette.
    pub omni_query: String,
    /// True while the compact Theme & Appearance popover is open.
    pub settings_popover_open: bool,
}

impl Default for StudioCommandBarState {
    fn default() -> Self {
        Self {
            project_title: "Untitled World".to_owned(),
            play_state: StudioPlayState::Editing,
            gi_tier: GiTier::Tier2VoxelGiModeA,
            trigger_hot_reload: false,
            open_publish_wizard: false,
            omni_bar_open: false,
            omni_query: String::new(),
            settings_popover_open: false,
        }
    }
}

/// Renders the crisp solid `42 px` top command bar and returns its rect.
#[expect(
    clippy::too_many_lines,
    reason = "Single 42px top bar with VANTAGE logo, 5 workspaces, Play/Stop, Command Palette, Publish, and Settings Gear"
)]
pub fn render_command_bar(
    viewport_ui: &mut egui::Ui,
    bar: &mut StudioCommandBarState,
    layout: &mut StudioLayoutState,
    glass_cfg: &GlassSurfaceConfig,
    logo_tex: Option<egui::TextureId>,
) -> egui::Rect {
    bar.trigger_hot_reload = false;
    bar.open_publish_wizard = false;

    let accent = tokens::accent_color(glass_cfg.accent_theme);
    let on_accent = tokens::on_accent_color(glass_cfg.accent_theme);
    let bar_bg = egui::Color32::from_rgb(17, 21, 28);
    let border_col = egui::Color32::from_rgb(36, 43, 56);

    let resp = egui::Panel::top("vane_vantage_command_bar")
        .exact_size(COMMAND_BAR_HEIGHT_PX)
        .frame(
            egui::Frame::NONE
                .fill(bar_bg)
                .stroke(egui::Stroke::new(1.0, border_col))
                .inner_margin(egui::Margin::symmetric(12, 5)),
        )
        .show(viewport_ui, |ui| {
            ui.horizontal_centered(|ui| {
                // Real VANTAGE logo wordmark (720x357 ~2:1 aspect, zero duplicate text)
                if let Some(tex_id) = logo_tex {
                    let img = egui::Image::new(egui::load::SizedTexture::new(
                        tex_id,
                        egui::vec2(68.0, 34.0),
                    ))
                    .fit_to_exact_size(egui::vec2(68.0, 34.0));
                    ui.add(img);
                } else {
                    ui.label(
                        egui::RichText::new(vane_branding::STUDIO_DISPLAY_NAME)
                            .strong()
                            .size(14.0)
                            .color(tokens::COLOR_TEXT_PRIMARY),
                    );
                }
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(4.0);

                // 5 clean top-level workspaces
                for preset in StudioWorkspacePreset::ALL_WORKSPACES {
                    let selected = layout.active_preset == preset
                        || (preset == StudioWorkspacePreset::Layout
                            && layout.active_preset == StudioWorkspacePreset::ProAaa)
                        || (preset == StudioWorkspacePreset::ShadingAudio
                            && layout.active_preset == StudioWorkspacePreset::ShaderGrading);
                    let text = if selected {
                        egui::RichText::new(preset.label())
                            .size(12.5)
                            .strong()
                            .color(on_accent)
                    } else {
                        egui::RichText::new(preset.label())
                            .size(12.5)
                            .color(tokens::COLOR_TEXT_MUTED)
                    };
                    let btn = egui::Button::new(text)
                        .fill(if selected {
                            accent
                        } else {
                            egui::Color32::TRANSPARENT
                        })
                        .stroke(egui::Stroke::NONE)
                        .corner_radius(egui::CornerRadius::same(7))
                        .min_size(egui::vec2(0.0, 26.0));
                    if ui.add(btn).clicked() && !selected {
                        *layout = StudioLayoutState::from_preset(preset);
                    }
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    // Compact Settings Gear button (Color Theme + Liquid Glass toggle popover)
                    let gear_btn = egui::Button::new(egui::RichText::new("⚙").size(14.5).color(
                        if bar.settings_popover_open {
                            on_accent
                        } else {
                            tokens::COLOR_TEXT_PRIMARY
                        },
                    ))
                    .fill(if bar.settings_popover_open {
                        accent
                    } else {
                        egui::Color32::from_rgba_unmultiplied(255, 255, 255, 16)
                    })
                    .stroke(egui::Stroke::new(
                        1.0,
                        egui::Color32::from_rgba_unmultiplied(255, 255, 255, 24),
                    ))
                    .corner_radius(egui::CornerRadius::same(7))
                    .min_size(egui::vec2(28.0, 26.0));
                    if ui
                        .add(gear_btn)
                        .on_hover_text("Appearance & Theme")
                        .clicked()
                    {
                        bar.settings_popover_open = !bar.settings_popover_open;
                    }

                    let pub_btn = egui::Button::new(
                        egui::RichText::new("Publish")
                            .size(12.0)
                            .strong()
                            .color(on_accent),
                    )
                    .fill(accent)
                    .stroke(egui::Stroke::NONE)
                    .corner_radius(egui::CornerRadius::same(7))
                    .min_size(egui::vec2(0.0, 26.0));
                    if ui.add(pub_btn).clicked() {
                        bar.open_publish_wizard = true;
                    }

                    let cmd_btn = egui::Button::new(
                        egui::RichText::new(CMD_PALETTE_SHORTCUT)
                            .size(12.0)
                            .color(tokens::COLOR_TEXT_PRIMARY),
                    )
                    .fill(egui::Color32::from_rgba_unmultiplied(255, 255, 255, 14))
                    .stroke(egui::Stroke::new(
                        1.0,
                        egui::Color32::from_rgba_unmultiplied(255, 255, 255, 24),
                    ))
                    .corner_radius(egui::CornerRadius::same(7))
                    .min_size(egui::vec2(0.0, 26.0));
                    if ui.add(cmd_btn).clicked() {
                        bar.omni_bar_open = !bar.omni_bar_open;
                    }

                    if bar.play_state == StudioPlayState::Editing {
                        let play_btn = egui::Button::new(
                            egui::RichText::new("▶ Play")
                                .size(12.0)
                                .color(tokens::COLOR_TEXT_PRIMARY),
                        )
                        .fill(egui::Color32::from_rgba_unmultiplied(255, 255, 255, 14))
                        .stroke(egui::Stroke::new(
                            1.0,
                            egui::Color32::from_rgba_unmultiplied(255, 255, 255, 24),
                        ))
                        .corner_radius(egui::CornerRadius::same(7))
                        .min_size(egui::vec2(0.0, 26.0));
                        if ui.add(play_btn).clicked() {
                            bar.play_state = StudioPlayState::PlayingSolo;
                        }
                    } else {
                        let stop_btn = egui::Button::new(
                            egui::RichText::new("■ Stop")
                                .size(12.0)
                                .strong()
                                .color(egui::Color32::WHITE),
                        )
                        .fill(tokens::COLOR_STATUS_ERR)
                        .stroke(egui::Stroke::NONE)
                        .corner_radius(egui::CornerRadius::same(7))
                        .min_size(egui::vec2(0.0, 26.0));
                        if ui.add(stop_btn).clicked() {
                            bar.play_state = StudioPlayState::Editing;
                        }
                    }
                });
            });
        });

    resp.response.rect
}
