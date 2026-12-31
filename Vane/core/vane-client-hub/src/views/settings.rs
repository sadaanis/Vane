//! Full 7-category native Settings panel with live persisted **Liquid Glass / Frosted / Solid**
//! controls, Graphics/HDR, Audio/HRTF, Controls, Network, Storage, and Account & Safety.

use rust_glass::prelude::*;
use vane_glass_wgpu::GlassSurfaceMode;

use crate::state::{HubSettingsCategory, HubState, format_bytes_human};
use crate::theme::{VANE_ACCENT, VANE_STATUS_OK, VANE_TEXT_MUTED, VANE_TEXT_PRIMARY, pill_badge};

/// Renders the full 7-category Settings view.
#[expect(
    clippy::too_many_lines,
    reason = "Unified 7-category native Settings view"
)]
pub fn render_settings(ui: &mut Ui, state: &mut HubState) {
    ui.styled_text(
        "Settings",
        TextStyle::new(26.0).weight(Weight::Heavy),
        VANE_TEXT_PRIMARY,
    );
    ui.secondary("Appearance changes persist live to ~/.config/project-vane/ui_prefs.json across Client Hub and in-match overlays.");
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
            section(ui, "Liquid Glass & Surface Mode", |ui| {
                let mut mode_idx = match state.surface_cfg.mode {
                    GlassSurfaceMode::LiquidGlass => 0,
                    GlassSurfaceMode::Frosted => 1,
                    GlassSurfaceMode::CrispSolid => 2,
                };
                ui.horizontal(|ui| {
                    ui.label("Surface Style");
                    ui.spacer();
                    if ui
                        .segmented(&mut mode_idx, &["Liquid Glass", "Frosted", "Crisp Solid"])
                        .changed()
                    {
                        state.surface_cfg.mode = match mode_idx {
                            1 => GlassSurfaceMode::Frosted,
                            2 => GlassSurfaceMode::CrispSolid,
                            _ => GlassSurfaceMode::LiquidGlass,
                        };
                        state.persist_surface_prefs();
                    }
                });
                ui.space(8.0);
                ui.horizontal(|ui| {
                    ui.label("Glass Tint Opacity");
                    ui.spacer();
                    if ui
                        .slider(&mut state.surface_cfg.tint_opacity, 0.15..=0.92)
                        .changed()
                    {
                        state.persist_surface_prefs();
                    }
                });
                ui.space(6.0);
                ui.horizontal(|ui| {
                    ui.label("Optical Refraction");
                    ui.spacer();
                    if ui
                        .slider(&mut state.surface_cfg.refraction, 0.0..=1.5)
                        .changed()
                    {
                        state.persist_surface_prefs();
                    }
                });
                ui.space(6.0);
                ui.horizontal(|ui| {
                    ui.label("Backdrop Frost Radius");
                    ui.spacer();
                    if ui
                        .slider(&mut state.surface_cfg.frost_radius, 0.0..=48.0)
                        .changed()
                    {
                        state.persist_surface_prefs();
                    }
                });
                ui.space(8.0);
                if ui
                    .toggle(
                        &mut state.surface_cfg.reduce_transparency_override,
                        "Force Crisp Solid (Reduce Transparency)",
                    )
                    .changed()
                {
                    state.persist_surface_prefs();
                }
                ui.space(4.0);
                if ui
                    .toggle(&mut state.surface_cfg.reduce_motion, "Reduce Motion")
                    .changed()
                {
                    state.persist_surface_prefs();
                }
                ui.space(4.0);
                ui.caption(
                    "Crisp Solid completely skips GPU blur/refraction passes (0.00 ms overhead).",
                );
            });
        }
        HubSettingsCategory::Graphics => {
            section(ui, "Display, HDR & Global Illumination", |ui| {
                ui.toggle(&mut state.hdr_enabled, "Native HDR Swapchain (PQ / scRGB)");
                ui.space(8.0);
                ui.horizontal(|ui| {
                    ui.label("Global Illumination Tier");
                    ui.spacer();
                    ui.segmented(&mut state.gi_tier_idx, &["Baked", "VoxelGI", "Solari RT"]);
                });
                ui.space(8.0);
                ui.horizontal(|ui| {
                    ui.label("Upscaler Stack");
                    ui.spacer();
                    pill_badge(ui, "XeSS · DLSS 4 · FSR 4 · TAAU", VANE_ACCENT);
                });
            });
        }
        HubSettingsCategory::Audio => {
            section(ui, "Firewheel + Steam Audio 4.8 Acoustics", |ui| {
                ui.toggle(
                    &mut state.hrtf_enabled,
                    "Enable Steam Audio HRTF & Geometry Occlusion",
                );
                ui.space(8.0);
                ui.horizontal(|ui| {
                    ui.label(&format!("Master Volume ({:.0}%)", state.master_volume));
                    ui.spacer();
                    ui.slider(&mut state.master_volume, 0.0..=100.0);
                });
                ui.space(6.0);
                ui.horizontal(|ui| {
                    ui.label(&format!(
                        "Voice Gate Threshold ({:.2})",
                        state.voice_vad_threshold
                    ));
                    ui.spacer();
                    ui.slider(&mut state.voice_vad_threshold, 0.05..=0.95);
                });
            });
        }
        HubSettingsCategory::Controls => {
            section(ui, "Flight, Mouse & Gamepad", |ui| {
                ui.toggle(
                    &mut state.flight_assist_default,
                    "Flight Assist ON by default",
                );
                ui.space(8.0);
                ui.horizontal(|ui| {
                    ui.label(&format!(
                        "Look Sensitivity ({:.2}×)",
                        state.mouse_sensitivity
                    ));
                    ui.spacer();
                    ui.slider(&mut state.mouse_sensitivity, 0.2..=3.0);
                });
                ui.space(8.0);
                ui.caption("Host-reserved bindings: Esc (Pause Drawer) and Shift+Tab (Liquid Glass Overlay) cannot be hijacked by guest worlds.");
            });
        }
        HubSettingsCategory::Network => {
            section(ui, "Control Plane & iroh QUIC Transport", |ui| {
                ui.label("Control Plane Origin");
                ui.add(TextEdit::new(&mut state.api_origin).width(380.0));
                ui.space(8.0);
                ui.toggle(
                    &mut state.p2p_swarm_enabled,
                    "Opt-in P2P room asset swarming",
                );
                ui.space(4.0);
                ui.toggle(
                    &mut state.disable_swarm_metered,
                    "Auto-disable swarming on metered links",
                );
                ui.space(10.0);
                if ui.button("Reconnect & Refresh Directory").clicked() {
                    state.refresh_remote_data(None);
                }
            });
        }
        HubSettingsCategory::Storage => {
            section(ui, "Cache Management", |ui| {
                ui.label(&format!(
                    "Currently measured on disk: {}",
                    format_bytes_human(state.total_storage_bytes())
                ));
                ui.space(8.0);
                ui.horizontal(|ui| {
                    ui.label(&format!("Budget ({:.0} GiB)", state.cache_cap_gb));
                    ui.spacer();
                    ui.slider(&mut state.cache_cap_gb, 4.0..=128.0);
                });
                ui.space(8.0);
                if ui.button("Rescan Now").clicked() {
                    state.rescan_storage();
                }
            });
        }
        HubSettingsCategory::Account => {
            section(ui, "Identity & Safety", |ui| {
                ui.horizontal(|ui| {
                    ui.label("Device EndpointId:");
                    ui.space(8.0);
                    pill_badge(
                        ui,
                        &state.local_endpoint_id[..state.local_endpoint_id.len().min(18)],
                        VANE_ACCENT,
                    );
                });
                ui.space(6.0);
                ui.styled_text(
                    "Bound locally using a 0600 Ed25519 key in ~/.config/project-vane/client_identity.key",
                    TextStyle::new(11.5),
                    VANE_TEXT_MUTED,
                );
                ui.space(10.0);
                ui.toggle(
                    &mut state.social.streamer_mode,
                    "Streamer Mode (mask IDs & invites)",
                );
                ui.space(10.0);
                if let Some(session) = state.session.clone() {
                    ui.horizontal(|ui| {
                        pill_badge(
                            ui,
                            &format!("Signed in as @{}", session.username),
                            VANE_STATUS_OK,
                        );
                        ui.space(8.0);
                        if ui.button("Sign Out").clicked() {
                            state.sign_out();
                        }
                    });
                } else if ui.prominent_button("Sign In / Create Account").clicked() {
                    state.auth_modal_open = true;
                }
            });
        }
    }
}
