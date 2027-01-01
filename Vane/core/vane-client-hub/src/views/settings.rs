//! Clean 7-category native Settings panel with binary Liquid Glass toggle and Color Theme switcher.

use rust_glass::prelude::*;
use vane_glass_wgpu::AccentTheme;

use crate::state::{HubSettingsCategory, HubState, format_bytes_human};
use crate::theme::{
    VANE_STATUS_OK, VANE_TEXT_MUTED, VANE_TEXT_PRIMARY, accent_for_theme, surface_section,
};

/// Renders the 7-category Settings view.
#[expect(
    clippy::too_many_lines,
    reason = "Unified 7-category native Settings view"
)]
pub fn render_settings(ui: &mut Ui, state: &mut HubState) {
    let glass_on = state.surface_cfg.is_glass_enabled();

    ui.styled_text(
        "Settings",
        TextStyle::new(26.0).weight(Weight::Heavy),
        VANE_TEXT_PRIMARY,
    );
    ui.space(12.0);

    let mut cat_idx = state.settings_cat.as_index();
    let cats = [
        "Appearance",
        "Graphics",
        "Audio",
        "Controls",
        "Network",
        "Storage",
        "Account",
    ];
    if ui.segmented(&mut cat_idx, &cats).changed() {
        state.settings_cat = HubSettingsCategory::from_index(cat_idx);
    }
    ui.space(14.0);

    match state.settings_cat {
        HubSettingsCategory::Appearance => {
            surface_section(ui, glass_on, "Appearance", |ui| {
                let mut enabled = state.surface_cfg.is_glass_enabled();
                if ui.toggle(&mut enabled, "Liquid Glass").changed() {
                    state.surface_cfg.set_glass_enabled(enabled);
                    state.persist_surface_prefs();
                }
                ui.space(14.0);
                ui.styled_text(
                    "Color Theme",
                    TextStyle::new(13.5).weight(Weight::Medium),
                    VANE_TEXT_PRIMARY,
                );
                ui.space(8.0);
                ui.horizontal(|ui| {
                    for theme in AccentTheme::ALL {
                        let active = state.surface_cfg.accent_theme == theme;
                        let r = ui.allocate_response(vec2(96.0, 34.0), Sense::Press);
                        let lbl_style = TextStyle::new(12.5).weight(if active {
                            Weight::Semibold
                        } else {
                            Weight::Medium
                        });
                        let layout = ui.layout_text(theme.label(), &lbl_style);
                        {
                            let mut p = ui.painter();
                            let bg = if active {
                                Color::white(0.14)
                            } else {
                                Color::white(0.05)
                            };
                            p.fill(r.rect, Corner::Radius(10.0), bg);
                            let border = if active {
                                accent_for_theme(theme)
                            } else {
                                Color::white(0.12)
                            };
                            p.stroke(
                                r.rect,
                                Corner::Radius(10.0),
                                if active { 1.75 } else { 1.0 },
                                border,
                            );
                            let swatch = Rect::from_min_size(
                                vec2(r.rect.min.x + 11.0, r.rect.center().y - 6.0),
                                vec2(12.0, 12.0),
                            );
                            p.fill(swatch, Corner::Capsule, accent_for_theme(theme));
                            let lbl_color = if active {
                                VANE_TEXT_PRIMARY
                            } else {
                                VANE_TEXT_MUTED
                            };
                            let text_rect = Rect::from_min_size(
                                vec2(r.rect.min.x + 26.0, r.rect.min.y),
                                vec2(r.rect.width() - 32.0, r.rect.height()),
                            );
                            p.text_centered(text_rect, &layout, lbl_color, 1.0);
                        }
                        if r.clicked {
                            state.surface_cfg.accent_theme = theme;
                            state.persist_surface_prefs();
                        }
                        ui.space(8.0);
                    }
                });
                ui.space(14.0);
                if ui
                    .toggle(&mut state.surface_cfg.reduce_motion, "Reduce Motion")
                    .changed()
                {
                    state.persist_surface_prefs();
                }
            });
        }
        HubSettingsCategory::Graphics => {
            surface_section(ui, glass_on, "Display & Rendering", |ui| {
                ui.toggle(&mut state.hdr_enabled, "HDR Output");
                ui.space(10.0);
                ui.horizontal(|ui| {
                    ui.label("Lighting Quality");
                    ui.spacer();
                    ui.segmented(&mut state.gi_tier_idx, &["Baked", "VoxelGI", "Solari RT"]);
                });
            });
        }
        HubSettingsCategory::Audio => {
            surface_section(ui, glass_on, "Audio", |ui| {
                ui.toggle(&mut state.hrtf_enabled, "Spatial Audio (HRTF)");
                ui.space(10.0);
                ui.horizontal(|ui| {
                    ui.label(&format!("Master Volume ({:.0}%)", state.master_volume));
                    ui.spacer();
                    ui.slider(&mut state.master_volume, 0.0..=100.0);
                });
                ui.space(8.0);
                ui.horizontal(|ui| {
                    ui.label(&format!("Voice Gate ({:.2})", state.voice_vad_threshold));
                    ui.spacer();
                    ui.slider(&mut state.voice_vad_threshold, 0.05..=0.95);
                });
            });
        }
        HubSettingsCategory::Controls => {
            surface_section(ui, glass_on, "Controls", |ui| {
                ui.toggle(&mut state.flight_assist_default, "Flight Assist");
                ui.space(10.0);
                ui.horizontal(|ui| {
                    ui.label(&format!(
                        "Look Sensitivity ({:.2}×)",
                        state.mouse_sensitivity
                    ));
                    ui.spacer();
                    ui.slider(&mut state.mouse_sensitivity, 0.2..=3.0);
                });
                ui.space(8.0);
                ui.caption("Esc opens Pause · Shift+Tab opens Overlay");
            });
        }
        HubSettingsCategory::Network => {
            surface_section(ui, glass_on, "Network", |ui| {
                ui.label("Server Directory Origin");
                ui.add(TextEdit::new(&mut state.api_origin).width(380.0));
                ui.space(10.0);
                ui.toggle(&mut state.p2p_swarm_enabled, "P2P Asset Sharing");
                ui.space(6.0);
                ui.toggle(
                    &mut state.disable_swarm_metered,
                    "Pause Sharing on Metered Links",
                );
                ui.space(10.0);
                if ui.button("Refresh Directory").clicked() {
                    state.refresh_remote_data(None);
                }
            });
        }
        HubSettingsCategory::Storage => {
            surface_section(ui, glass_on, "Cache", |ui| {
                ui.label(&format!(
                    "Used: {}",
                    format_bytes_human(state.total_storage_bytes())
                ));
                ui.space(8.0);
                ui.horizontal(|ui| {
                    ui.label(&format!("Limit ({:.0} GiB)", state.cache_cap_gb));
                    ui.spacer();
                    ui.slider(&mut state.cache_cap_gb, 4.0..=128.0);
                });
                ui.space(8.0);
                if ui.button("Rescan").clicked() {
                    state.rescan_storage();
                }
            });
        }
        HubSettingsCategory::Account => {
            surface_section(ui, glass_on, "Account & Privacy", |ui| {
                ui.horizontal(|ui| {
                    ui.label("Device ID");
                    ui.spacer();
                    ui.styled_text(
                        &state.local_endpoint_id[..state.local_endpoint_id.len().min(20)],
                        TextStyle::new(12.5).weight(Weight::Medium),
                        VANE_TEXT_MUTED,
                    );
                });
                ui.space(10.0);
                ui.toggle(&mut state.social.streamer_mode, "Streamer Mode");
                ui.space(12.0);
                if let Some(session) = state.session.clone() {
                    ui.horizontal(|ui| {
                        ui.styled_text(
                            &format!("Signed in as @{}", session.username),
                            TextStyle::new(13.0).weight(Weight::Semibold),
                            VANE_STATUS_OK,
                        );
                        ui.spacer();
                        if ui.button("Sign Out").clicked() {
                            state.sign_out();
                        }
                    });
                } else if ui.prominent_button("Sign In").clicked() {
                    state.auth_modal_open = true;
                }
            });
        }
    }
}
