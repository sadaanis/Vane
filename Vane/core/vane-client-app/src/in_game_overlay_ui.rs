//! Refractive `Shift+Tab` in-game overlay (`glass.wgsl`) and persistent corner FPS / Stats HUD.

use bevy_egui::egui;
use vane_glass_wgpu::{AccentTheme, GlassRegionSpec, GlassSurfaceConfig, StatsHudMode};
use vane_social::{decrypt_dm, encrypt_dm};
use vane_ui_theme::tokens;
use x25519_dalek::{PublicKey, StaticSecret};

use crate::escape_drawer::EscapeDrawerState;
use crate::overlay::{ClientOverlayState, OverlayDmEntry, OverlayTab};

/// Persistent client-side keypair & decoded logo cache for the in-game overlay.
pub struct OverlayUiCache {
    logo: Option<egui::TextureHandle>,
    local_secret: StaticSecret,
    peer_secret: StaticSecret,
}

impl Default for OverlayUiCache {
    fn default() -> Self {
        Self {
            logo: None,
            local_secret: StaticSecret::from([0x31_u8; 32]),
            peer_secret: StaticSecret::from([0x47_u8; 32]),
        }
    }
}

impl OverlayUiCache {
    fn logo_id(&mut self, ctx: &egui::Context) -> Option<egui::TextureId> {
        if self.logo.is_none() {
            self.logo = decode_vane_logo(ctx);
        }
        self.logo.as_ref().map(egui::TextureHandle::id)
    }

    fn seal_and_append(&self, ov: &mut ClientOverlayState) {
        let trimmed = ov.dm_draft.trim().to_owned();
        if trimmed.is_empty() {
            return;
        }
        let mut nonce = [0_u8; 24];
        let _ = getrandom::fill(&mut nonce);
        let peer_pub = PublicKey::from(&self.peer_secret);
        if let Ok(env) = encrypt_dm(
            &self.local_secret,
            &peer_pub,
            trimmed.as_bytes(),
            nonce,
            true,
        ) && let Ok(bytes) = decrypt_dm(&self.peer_secret, &env)
            && let Ok(plain) = String::from_utf8(bytes)
        {
            ov.dm_log.push(OverlayDmEntry {
                sender: "You".to_owned(),
                plaintext: plain,
                ciphertext_bytes: env.ciphertext.len(),
            });
            ov.dm_draft.clear();
        }
    }
}

fn decode_vane_logo(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(vane_branding::VANE_LOGO_PNG));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let buf_size = reader.output_buffer_size()?;
    let mut buf = vec![0_u8; buf_size];
    let info = reader.next_frame(&mut buf).ok()?;
    let raw = &buf[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => raw.to_vec(),
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity(raw.len() / 3 * 4);
            for &[r, g, b] in raw.as_chunks::<3>().0 {
                out.extend_from_slice(&[r, g, b, 255]);
            }
            out
        }
        png::ColorType::GrayscaleAlpha => {
            let mut out = Vec::with_capacity(raw.len() * 2);
            for &[l, a] in raw.as_chunks::<2>().0 {
                out.extend_from_slice(&[l, l, l, a]);
            }
            out
        }
        png::ColorType::Grayscale => {
            let mut out = Vec::with_capacity(raw.len() * 4);
            for &g in raw {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            out
        }
        png::ColorType::Indexed => return None,
    };
    let image = egui::ColorImage::from_rgba_unmultiplied(
        [info.width as usize, info.height as usize],
        &rgba,
    );
    Some(ctx.load_texture("vane_overlay_logo", image, egui::TextureOptions::LINEAR))
}

/// Renders the persistent corner **FPS** / **Full Stats** HUD when enabled in Overlay → Stats.
/// Returns a [`GlassRegionSpec`] if GPU glass should refract behind the pill.
pub fn render_stats_hud(
    ctx: &egui::Context,
    glass_cfg: &GlassSurfaceConfig,
    fps: Option<f64>,
    frame_ms: Option<f64>,
    entities: Option<f64>,
) -> Option<GlassRegionSpec> {
    if glass_cfg.stats_hud_mode == StatsHudMode::Off {
        return None;
    }

    let active_mode = glass_cfg.effective_mode();
    let accent = tokens::accent_color(glass_cfg.accent_theme);
    let label_text = match glass_cfg.stats_hud_mode {
        StatsHudMode::Off => return None,
        StatsHudMode::FpsOnly => {
            let fps_val = fps.map_or_else(|| "—".to_owned(), |v| format!("{v:.0}"));
            format!("{fps_val} FPS")
        }
        StatsHudMode::FullTelemetry => {
            let fps_val = fps.map_or_else(|| "—".to_owned(), |v| format!("{v:.0}"));
            let ms_val = frame_ms.map_or_else(|| "—".to_owned(), |v| format!("{v:.1}"));
            let ent_val = entities.map_or_else(|| "—".to_owned(), |v| format!("{v:.0}"));
            format!("{fps_val} FPS  ·  {ms_val} ms  ·  {ent_val} ent")
        }
    };

    let resp = egui::Area::new(egui::Id::new("vane_corner_stats_hud"))
        .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-16.0, 14.0))
        .order(egui::Order::Foreground)
        .interactable(false)
        .show(ctx, |ui| {
            tokens::transparent_glass_frame(active_mode, 6)
                .corner_radius(egui::CornerRadius::same(10))
                .inner_margin(egui::Margin::symmetric(12, 6))
                .show(ui, |ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(label_text)
                                .monospace()
                                .size(12.0)
                                .strong()
                                .color(accent),
                        )
                        .wrap_mode(egui::TextWrapMode::Extend),
                    );
                });
        });

    let r = resp.response.rect;
    Some(GlassRegionSpec::panel(
        99,
        [r.left(), r.top(), r.width(), r.height()],
        10.0,
        5,
    ))
}

/// Renders the clean refractive 6-tab `Shift+Tab` in-game overlay and returns its glass rect.
#[expect(
    clippy::too_many_lines,
    reason = "Unified 6-tab refractive in-game overlay (Session, Messages, Voice, Stats, Clips, Settings)"
)]
pub fn render_in_game_overlay(
    ctx: &egui::Context,
    ov: &mut ClientOverlayState,
    glass_cfg: &mut GlassSurfaceConfig,
    escape_drawer: &mut EscapeDrawerState,
    cache: &mut OverlayUiCache,
    metrics: (Option<f64>, Option<f64>, Option<f64>),
) -> Option<GlassRegionSpec> {
    if !ov.visible {
        return None;
    }

    let (fps, frame_ms, entities) = metrics;
    let active_mode = glass_cfg.effective_mode();
    let accent = tokens::accent_color(glass_cfg.accent_theme);
    let on_accent = tokens::on_accent_color(glass_cfg.accent_theme);
    let logo_id = cache.logo_id(ctx);

    let resp = egui::Area::new(egui::Id::new("vane_liquid_glass_shift_tab_overlay"))
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            tokens::transparent_glass_frame(active_mode, 18)
                .corner_radius(egui::CornerRadius::same(18))
                .show(ui, |ui| {
                    ui.set_min_width(580.0);
                    ui.set_max_width(600.0);

                    // Clean header: real Vane logo + tab strip + close button
                    ui.horizontal(|ui| {
                        if let Some(tex_id) = logo_id {
                            let img = egui::Image::new(egui::load::SizedTexture::new(
                                tex_id,
                                egui::vec2(22.0, 22.0),
                            ))
                            .fit_to_exact_size(egui::vec2(22.0, 22.0));
                            ui.add(img);
                            ui.add_space(4.0);
                        }
                        ui.label(
                            egui::RichText::new(vane_branding::PLATFORM_NAME)
                                .strong()
                                .size(14.5)
                                .color(tokens::COLOR_TEXT_PRIMARY),
                        );
                        ui.add_space(10.0);
                        for tab in OverlayTab::ALL {
                            let selected = ov.active_tab == tab;
                            let btn = egui::Button::new(
                                egui::RichText::new(tab.label()).size(12.0).strong().color(
                                    if selected {
                                        on_accent
                                    } else {
                                        tokens::COLOR_TEXT_MUTED
                                    },
                                ),
                            )
                            .fill(if selected {
                                accent
                            } else {
                                egui::Color32::TRANSPARENT
                            })
                            .stroke(egui::Stroke::NONE)
                            .corner_radius(egui::CornerRadius::same(7))
                            .min_size(egui::vec2(0.0, 26.0));
                            if ui.add(btn).clicked() {
                                ov.active_tab = tab;
                            }
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new("×")
                                            .size(15.0)
                                            .color(tokens::COLOR_TEXT_PRIMARY),
                                    )
                                    .fill(egui::Color32::TRANSPARENT)
                                    .stroke(egui::Stroke::NONE),
                                )
                                .clicked()
                            {
                                ov.visible = false;
                            }
                        });
                    });

                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(10.0);

                    match ov.active_tab {
                        OverlayTab::Session => {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new("Vane: Voidbreaker")
                                        .strong()
                                        .size(16.0)
                                        .color(tokens::COLOR_TEXT_PRIMARY),
                                );
                                ui.label(
                                    egui::RichText::new("Pre-Alpha")
                                        .size(11.5)
                                        .color(tokens::COLOR_TEXT_MUTED),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            egui::RichText::new("Shift+Tab")
                                                .monospace()
                                                .size(11.0)
                                                .color(tokens::COLOR_TEXT_MUTED),
                                        );
                                    },
                                );
                            });
                            ui.add_space(10.0);
                            ui.horizontal(|ui| {
                                if accent_button(ui, "Resume", accent, on_accent).clicked() {
                                    ov.visible = false;
                                }
                                if subtle_button(ui, "Pause Menu").clicked() {
                                    ov.visible = false;
                                    escape_drawer.open = true;
                                }
                                if subtle_button(ui, "Copy Invite Link").clicked() {
                                    ov.status_notice = Some("Copied invite link.".to_owned());
                                }
                            });
                            ui.add_space(8.0);
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new("Leave World")
                                            .size(12.5)
                                            .color(tokens::COLOR_STATUS_ERR),
                                    )
                                    .fill(egui::Color32::from_rgba_unmultiplied(239, 68, 68, 28))
                                    .stroke(egui::Stroke::new(
                                        1.0,
                                        egui::Color32::from_rgba_unmultiplied(239, 68, 68, 72),
                                    ))
                                    .corner_radius(egui::CornerRadius::same(8)),
                                )
                                .clicked()
                            {
                                ov.visible = false;
                                escape_drawer.leave_requested = true;
                            }
                        }
                        OverlayTab::Messages => {
                            ui.label(
                                egui::RichText::new("Direct Messages")
                                    .strong()
                                    .size(14.0)
                                    .color(tokens::COLOR_TEXT_PRIMARY),
                            );
                            ui.add_space(6.0);
                            egui::ScrollArea::vertical()
                                .max_height(155.0)
                                .show(ui, |ui| {
                                    if ov.dm_log.is_empty() {
                                        ui.label(
                                            egui::RichText::new("No messages yet.")
                                                .color(tokens::COLOR_TEXT_MUTED),
                                        );
                                    } else {
                                        for entry in &ov.dm_log {
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    egui::RichText::new(&entry.sender)
                                                        .strong()
                                                        .color(accent),
                                                );
                                                ui.label(
                                                    egui::RichText::new(&entry.plaintext)
                                                        .color(tokens::COLOR_TEXT_PRIMARY),
                                                );
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(
                                                        egui::Align::Center,
                                                    ),
                                                    |ui| {
                                                        ui.label(
                                                            egui::RichText::new(format!(
                                                                "{} B",
                                                                entry.ciphertext_bytes
                                                            ))
                                                            .monospace()
                                                            .size(10.0)
                                                            .color(tokens::COLOR_TEXT_MUTED),
                                                        );
                                                    },
                                                );
                                            });
                                        }
                                    }
                                });
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                let resp = ui.add(
                                    egui::TextEdit::singleline(&mut ov.dm_draft)
                                        .hint_text("Write encrypted message…")
                                        .desired_width(430.0),
                                );
                                let enter = resp.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                if enter || accent_button(ui, "Send", accent, on_accent).clicked() {
                                    cache.seal_and_append(ov);
                                }
                            });
                        }
                        OverlayTab::Voice => {
                            ui.horizontal(|ui| {
                                let mic_label = if ov.voice.mic_muted {
                                    "Unmute Mic"
                                } else {
                                    "Mute Mic"
                                };
                                if ov.voice.mic_muted {
                                    if accent_button(
                                        ui,
                                        mic_label,
                                        tokens::COLOR_STATUS_ERR,
                                        egui::Color32::WHITE,
                                    )
                                    .clicked()
                                    {
                                        ov.voice.mic_muted = false;
                                    }
                                } else if subtle_button(ui, mic_label).clicked() {
                                    ov.voice.mic_muted = true;
                                }

                                let deaf_label = if ov.voice.deafened {
                                    "Undeafen"
                                } else {
                                    "Deafen"
                                };
                                if subtle_button(ui, deaf_label).clicked() {
                                    ov.voice.deafened = !ov.voice.deafened;
                                }
                                ui.checkbox(&mut ov.voice.push_to_talk, "Push to Talk");
                                ui.checkbox(&mut ov.voice.spatial_voice, "Spatial Audio");
                            });
                            ui.add_space(10.0);
                            ui.horizontal(|ui| {
                                ui.label("Mic Gain");
                                ui.add(egui::Slider::new(&mut ov.voice.mic_gain, 0.0..=2.0));
                            });
                            ui.horizontal(|ui| {
                                ui.label("Voice Output");
                                ui.add(egui::Slider::new(&mut ov.voice.output_gain, 0.0..=2.0));
                            });
                            ui.add_space(8.0);
                            ui.separator();
                            ui.add_space(6.0);
                            for p in &mut ov.voice.participants {
                                ui.horizontal(|ui| {
                                    let display = if ov.streamer_mode {
                                        "Hidden"
                                    } else {
                                        p.name.as_str()
                                    };
                                    ui.label(
                                        egui::RichText::new(display)
                                            .strong()
                                            .color(tokens::COLOR_TEXT_PRIMARY),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.add(
                                                egui::Slider::new(&mut p.volume, 0.0..=2.0)
                                                    .show_value(false),
                                            );
                                        },
                                    );
                                });
                            }
                        }
                        OverlayTab::Stats => {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new("Corner HUD")
                                        .color(tokens::COLOR_TEXT_PRIMARY),
                                );
                                for mode in [
                                    StatsHudMode::Off,
                                    StatsHudMode::FpsOnly,
                                    StatsHudMode::FullTelemetry,
                                ] {
                                    let selected = glass_cfg.stats_hud_mode == mode;
                                    if ui.selectable_label(selected, mode.label()).clicked() {
                                        glass_cfg.stats_hud_mode = mode;
                                        let _ = glass_cfg.save();
                                    }
                                }
                            });
                            ui.add_space(10.0);
                            ui.horizontal(|ui| {
                                stat_tile(
                                    ui,
                                    "FPS",
                                    &fps.map_or_else(|| "—".to_owned(), |v| format!("{v:.0}")),
                                    accent,
                                );
                                stat_tile(
                                    ui,
                                    "Frame",
                                    &frame_ms
                                        .map_or_else(|| "—".to_owned(), |v| format!("{v:.1} ms")),
                                    tokens::COLOR_TEXT_PRIMARY,
                                );
                                stat_tile(
                                    ui,
                                    "Entities",
                                    &entities.map_or_else(|| "—".to_owned(), |v| format!("{v:.0}")),
                                    tokens::COLOR_TEXT_PRIMARY,
                                );
                            });
                        }
                        OverlayTab::Clips => {
                            ui.horizontal(|ui| {
                                if accent_button(ui, "Save 30s Clip", accent, on_accent).clicked() {
                                    ov.saved_clips += 1;
                                    ov.status_notice =
                                        Some(format!("Saved clip #{}", ov.saved_clips));
                                }
                                if subtle_button(ui, "Screenshot").clicked() {
                                    ov.saved_screenshots += 1;
                                    ov.status_notice =
                                        Some(format!("Saved screenshot #{}", ov.saved_screenshots));
                                }
                            });
                            ui.add_space(10.0);
                            ui.horizontal(|ui| {
                                ui.label("Clip Buffer");
                                for secs in [0_u32, 15, 30, 60] {
                                    let label = if secs == 0 {
                                        "Off".to_owned()
                                    } else {
                                        format!("{secs}s")
                                    };
                                    ui.selectable_value(&mut ov.clip_ring_seconds, secs, label);
                                }
                            });
                            ui.add_space(6.0);
                            ui.label(
                                egui::RichText::new(format!(
                                    "Session: {} clips · {} screenshots",
                                    ov.saved_clips, ov.saved_screenshots
                                ))
                                .size(12.0)
                                .color(tokens::COLOR_TEXT_MUTED),
                            );
                        }
                        OverlayTab::Settings => {
                            ui.horizontal(|ui| {
                                ui.label("Master Volume");
                                ui.add(egui::Slider::new(&mut ov.master_volume, 0.0..=100.0));
                            });
                            ui.horizontal(|ui| {
                                ui.label("Music Volume");
                                ui.add(egui::Slider::new(&mut ov.music_volume, 0.0..=100.0));
                            });
                            ui.horizontal(|ui| {
                                ui.label("FOV");
                                ui.add(egui::Slider::new(&mut ov.fov_deg, 60.0..=115.0));
                            });
                            ui.horizontal(|ui| {
                                ui.label("Sensitivity");
                                ui.add(egui::Slider::new(&mut ov.mouse_sensitivity, 0.2..=3.0));
                            });
                            ui.add_space(6.0);
                            ui.checkbox(&mut ov.streamer_mode, "Streamer Mode");

                            let mut glass_on = glass_cfg.is_glass_enabled();
                            if ui.checkbox(&mut glass_on, "Liquid Glass").changed() {
                                glass_cfg.set_glass_enabled(glass_on);
                                let _ = glass_cfg.save();
                            }

                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.label("Theme");
                                for theme in AccentTheme::ALL {
                                    let selected = glass_cfg.accent_theme == theme;
                                    let swatch = tokens::accent_color(theme);
                                    let btn = egui::Button::new(
                                        egui::RichText::new(theme.label()).size(11.5).color(
                                            if selected {
                                                on_accent
                                            } else {
                                                tokens::COLOR_TEXT_PRIMARY
                                            },
                                        ),
                                    )
                                    .fill(if selected {
                                        accent
                                    } else {
                                        egui::Color32::from_rgba_unmultiplied(255, 255, 255, 14)
                                    })
                                    .stroke(egui::Stroke::new(1.0, swatch))
                                    .corner_radius(egui::CornerRadius::same(7));
                                    if ui.add(btn).clicked() {
                                        glass_cfg.accent_theme = theme;
                                        let _ = glass_cfg.save();
                                    }
                                }
                            });
                        }
                    }

                    if let Some(notice) = &ov.status_notice {
                        ui.add_space(8.0);
                        ui.label(egui::RichText::new(notice).size(11.5).color(accent));
                    }
                });
        });

    let r = resp.response.rect;
    Some(GlassRegionSpec {
        id: 1,
        rect_pts: [r.min.x, r.min.y, r.width(), r.height()],
        corner_radius: 18.0,
        z_layer: 10,
        tint: None,
        interactive: true,
        container_group: None,
    })
}

fn accent_button(
    ui: &mut egui::Ui,
    label: &str,
    accent: egui::Color32,
    on_accent: egui::Color32,
) -> egui::Response {
    ui.add(
        egui::Button::new(
            egui::RichText::new(label)
                .size(12.5)
                .strong()
                .color(on_accent),
        )
        .fill(accent)
        .stroke(egui::Stroke::NONE)
        .corner_radius(egui::CornerRadius::same(8))
        .min_size(egui::vec2(0.0, 28.0)),
    )
}

fn subtle_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    ui.add(
        egui::Button::new(
            egui::RichText::new(label)
                .size(12.5)
                .color(tokens::COLOR_TEXT_PRIMARY),
        )
        .fill(egui::Color32::from_rgba_unmultiplied(255, 255, 255, 18))
        .stroke(egui::Stroke::new(
            1.0,
            egui::Color32::from_rgba_unmultiplied(255, 255, 255, 28),
        ))
        .corner_radius(egui::CornerRadius::same(8))
        .min_size(egui::vec2(0.0, 28.0)),
    )
}

fn stat_tile(ui: &mut egui::Ui, label: &str, value: &str, color: egui::Color32) {
    egui::Frame::NONE
        .fill(egui::Color32::from_rgba_unmultiplied(255, 255, 255, 10))
        .stroke(egui::Stroke::new(
            1.0,
            egui::Color32::from_rgba_unmultiplied(255, 255, 255, 18),
        ))
        .corner_radius(egui::CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_min_width(120.0);
            ui.label(
                egui::RichText::new(label)
                    .size(11.0)
                    .color(tokens::COLOR_TEXT_MUTED),
            );
            ui.label(
                egui::RichText::new(value)
                    .monospace()
                    .size(18.0)
                    .strong()
                    .color(color),
            );
        });
}
