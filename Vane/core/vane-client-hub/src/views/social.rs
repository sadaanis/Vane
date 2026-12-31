//! Social Graph, Streamer Mode, 4-Player Party Squad, and E2EE Direct Messages (`vane-social`).

use rust_glass::prelude::*;

use crate::state::HubState;
use crate::theme::{VANE_ACCENT, VANE_STATUS_OK, VANE_TEXT_MUTED, VANE_TEXT_PRIMARY, pill_badge};

/// Renders the Social tab backed by real `X25519 + XChaCha20-Poly1305` DM encryption.
#[expect(
    clippy::too_many_lines,
    reason = "2-column squad, friends, and E2EE DM composer layout"
)]
pub fn render_social(ui: &mut Ui, state: &mut HubState) {
    ui.horizontal(|ui| {
        ui.vertical(ui.available_width() * 0.65, |ui| {
            ui.styled_text(
                "Social & Squads",
                TextStyle::new(26.0).weight(Weight::Heavy),
                VANE_TEXT_PRIMARY,
            );
            ui.secondary("End-to-end encrypted direct messages, rich presence, and cross-world 4-player squads.");
        });
        ui.spacer();
        ui.toggle(&mut state.social.streamer_mode, "Streamer Mode");
    });
    ui.space(14.0);

    ui.grid(2, 16.0, |ui, col| match col {
        0 => {
            section(ui, "Party Squad (Max 4)", |ui| {
                ui.horizontal(|ui| {
                    pill_badge(
                        ui,
                        &format!("{}/4 MEMBERS", state.squad.members.len()),
                        VANE_ACCENT,
                    );
                    ui.space(8.0);
                    ui.caption(&format!("Squad ID: {}", state.squad.squad_id));
                });
                ui.space(8.0);
                for member in &state.squad.members {
                    let display = if state.social.streamer_mode {
                        "Hidden (Streamer Mode)".to_owned()
                    } else {
                        member.clone()
                    };
                    ui.horizontal(|ui| {
                        pill_badge(ui, "Leader", VANE_STATUS_OK);
                        ui.space(8.0);
                        ui.label(&display);
                    });
                    ui.space(4.0);
                }
                ui.space(8.0);
                if ui.button("Copy Invite Link").clicked() {
                    state.status_toast = Some(format!(
                        "Copied squad link: vane://join/{}",
                        &state.local_endpoint_id[..state.local_endpoint_id.len().min(16)]
                    ));
                }
            });
            ui.space(14.0);
            section(ui, "Friends", |ui| {
                if state.social.friends.is_empty() {
                    ui.secondary("No friends added yet. Sign in to sync your encrypted social graph across devices.");
                } else {
                    for peer in state.social.friends.clone() {
                        ui.label(&peer);
                    }
                }
            });
        }
        _ => {
            section(ui, "E2EE Direct Messages", |ui| {
                ui.horizontal(|ui| {
                    pill_badge(ui, "X25519 + XChaCha20-Poly1305", VANE_STATUS_OK);
                    ui.space(6.0);
                    ui.caption("Zero-plaintext relay envelopes");
                });
                ui.space(10.0);
                if state.dm_log.is_empty() {
                    ui.secondary("Send a message below to seal and verify a real client-side AEAD envelope.");
                } else {
                    for msg in &state.dm_log {
                        ui.card(|ui| {
                            ui.horizontal(|ui| {
                                ui.styled_text(
                                    &msg.sender,
                                    TextStyle::new(12.5).weight(Weight::Semibold),
                                    VANE_ACCENT,
                                );
                                ui.spacer();
                                ui.styled_text(
                                    &format!("{} B ciphertext", msg.ciphertext_bytes),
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
                            .hint("Write encrypted message…")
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
