//! Social Graph, Streamer Mode, Party Squad, and E2EE Direct Messages (`vane-social`).

use rust_glass::prelude::*;

use crate::state::HubState;
use crate::theme::{
    VANE_TEXT_MUTED, VANE_TEXT_PRIMARY, accent_color, surface_card, surface_section,
};

/// Renders the Social tab backed by real `X25519 + XChaCha20-Poly1305` DM encryption.
pub fn render_social(ui: &mut Ui, state: &mut HubState) {
    let glass_on = state.surface_cfg.is_glass_enabled();
    let accent = accent_color(&state.surface_cfg);

    ui.horizontal_centered(|ui| {
        ui.styled_text(
            "Social",
            TextStyle::new(26.0).weight(Weight::Heavy),
            VANE_TEXT_PRIMARY,
        );
        ui.spacer();
        ui.toggle(&mut state.social.streamer_mode, "Streamer Mode");
    });
    ui.space(14.0);

    ui.grid(2, 16.0, |ui, col| match col {
        0 => {
            surface_section(ui, glass_on, "Party", |ui| {
                ui.caption(&format!("{}/4 members", state.squad.members.len()));
                ui.space(8.0);
                for member in &state.squad.members {
                    let display = if state.social.streamer_mode {
                        "Hidden".to_owned()
                    } else {
                        member.clone()
                    };
                    ui.label(&display);
                    ui.space(4.0);
                }
                ui.space(8.0);
                if ui.button("Copy Invite Link").clicked() {
                    state.status_toast = Some(format!(
                        "Copied vane://join/{}",
                        &state.local_endpoint_id[..state.local_endpoint_id.len().min(16)]
                    ));
                }
            });
            ui.space(14.0);
            surface_section(ui, glass_on, "Friends", |ui| {
                if state.social.friends.is_empty() {
                    ui.secondary("No friends yet.");
                } else {
                    for peer in state.social.friends.clone() {
                        ui.label(&peer);
                    }
                }
            });
        }
        _ => {
            surface_section(ui, glass_on, "Messages", |ui| {
                ui.caption("End-to-end encrypted");
                ui.space(10.0);
                if state.dm_log.is_empty() {
                    ui.secondary("No messages yet.");
                } else {
                    for msg in &state.dm_log {
                        surface_card(ui, glass_on, |ui| {
                            ui.horizontal(|ui| {
                                ui.styled_text(
                                    &msg.sender,
                                    TextStyle::new(12.5).weight(Weight::Semibold),
                                    accent,
                                );
                                ui.spacer();
                                ui.styled_text(
                                    &format!("{} B", msg.ciphertext_bytes),
                                    TextStyle::new(11.0),
                                    VANE_TEXT_MUTED,
                                );
                            });
                            ui.label(&msg.plaintext);
                        });
                        ui.space(6.0);
                    }
                }
                ui.space(10.0);
                ui.horizontal_centered(|ui| {
                    let w = (ui.available_width() - 88.0).max(120.0);
                    ui.add(
                        TextEdit::new(&mut state.dm_draft)
                            .hint("Write a message…")
                            .width(w),
                    );
                    ui.space(8.0);
                    if ui.prominent_button("Send").clicked() {
                        state.send_encrypted_dm();
                    }
                });
            });
        }
    });
}
