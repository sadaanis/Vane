//! Live Ed25519-authenticated Server Directory view (zero fake rows or fake pings).

use rust_glass::prelude::*;

use crate::state::HubState;
use crate::theme::{
    VANE_ACCENT, VANE_STATUS_OK, VANE_STATUS_WARN, VANE_TEXT_MUTED, VANE_TEXT_PRIMARY, pill_badge,
};

/// Renders the Servers tab.
#[expect(
    clippy::too_many_lines,
    reason = "Direct connect card, honest empty state, and authenticated server table"
)]
pub fn render_servers(ui: &mut Ui, state: &mut HubState) {
    ui.horizontal(|ui| {
        ui.vertical(ui.available_width() * 0.65, |ui| {
            ui.styled_text(
                "Servers",
                TextStyle::new(26.0).weight(Weight::Heavy),
                VANE_TEXT_PRIMARY,
            );
            ui.secondary(&format!(
                "Live Ed25519 directory · {}/v1/servers/directory",
                state.api_origin
            ));
        });
        ui.spacer();
        let refresh_label = if state.refreshing_servers {
            "Refreshing…"
        } else {
            "Refresh"
        };
        if ui.button(refresh_label).clicked() && !state.refreshing_servers {
            state.refresh_remote_data(None);
        }
        ui.space(6.0);
        if ui.prominent_button("Host for Friends").clicked() {
            state.host_modal_open = true;
        }
    });
    ui.space(12.0);

    // Direct `vane://join/<EndpointId>` connect card
    ui.card(|ui| {
        ui.horizontal_centered(|ui| {
            ui.styled_text(
                "Direct Connect",
                TextStyle::new(14.0).weight(Weight::Semibold),
                VANE_TEXT_PRIMARY,
            );
            ui.space(10.0);
            let input_w = (ui.available_width() - 120.0).max(180.0);
            ui.add(
                TextEdit::new(&mut state.direct_join_uri)
                    .hint("vane://join/<EndpointId>")
                    .width(input_w),
            );
            ui.space(8.0);
            if ui.button("Join").clicked() {
                let target = state.direct_join_uri.trim().to_owned();
                if target.is_empty() {
                    state.status_toast = Some("Enter a vane://join/<EndpointId> URI.".to_owned());
                } else {
                    match HubState::launch_voidbreaker_process(std::slice::from_ref(&target)) {
                        Ok(()) => {
                            state.status_toast = Some(format!("Connecting to {target}…"));
                        }
                        Err(e) => {
                            state.status_toast = Some(format!("Launch failed: {e}"));
                        }
                    }
                }
            }
        });
    });
    ui.space(14.0);

    let query = state.search_query.trim().to_ascii_lowercase();
    let rows: Vec<_> = state
        .servers
        .iter()
        .filter(|s| {
            query.is_empty()
                || s.title.to_ascii_lowercase().contains(&query)
                || s.region.to_ascii_lowercase().contains(&query)
                || s.world_id.to_ascii_lowercase().contains(&query)
        })
        .cloned()
        .collect();

    if rows.is_empty() {
        ui.card(|ui| {
            ui.horizontal(|ui| {
                pill_badge(
                    ui,
                    if state.api_online {
                        "0 LIVE SERVERS"
                    } else {
                        "OFFLINE / SOLO READY"
                    },
                    if state.api_online {
                        VANE_ACCENT
                    } else {
                        VANE_STATUS_WARN
                    },
                );
            });
            ui.space(8.0);
            ui.styled_text(
                "No live servers are broadcasting right now.",
                TextStyle::new(17.0).weight(Weight::Semibold),
                VANE_TEXT_PRIMARY,
            );
            ui.space(4.0);
            ui.secondary("Host a private or LAN session for friends, or jump straight into Voidbreaker solo.");
            ui.space(12.0);
            ui.horizontal(|ui| {
                if ui.prominent_button("Play Voidbreaker Solo").clicked() {
                    let _ = HubState::launch_voidbreaker_process(&[]);
                    state.status_toast = Some("Launching Vane: Voidbreaker solo…".to_owned());
                }
                ui.space(8.0);
                if ui.button("Host for Friends").clicked() {
                    state.host_modal_open = true;
                }
            });
        });
        return;
    }

    let table_rows: Vec<Vec<String>> = rows
        .iter()
        .map(|s| {
            let ping = s
                .measured_ping_ms
                .map_or_else(|| "—".to_owned(), |ms| format!("{ms} ms"));
            let verified = if s.verified { "Verified" } else { "Community" };
            vec![
                s.title.clone(),
                s.region.clone(),
                format!("{}/{}", s.players_online, s.max_players),
                verified.to_owned(),
                ping,
            ]
        })
        .collect();

    section(ui, "Active Servers", |ui| {
        table(
            ui,
            &["Server", "Region", "Players", "Trust", "Ping"],
            &table_rows,
        );
        ui.space(10.0);
        for srv in &rows {
            ui.horizontal(|ui| {
                ui.styled_text(
                    &srv.title,
                    TextStyle::new(13.0).weight(Weight::Medium),
                    VANE_TEXT_PRIMARY,
                );
                if srv.verified {
                    ui.space(6.0);
                    pill_badge(ui, "Verified", VANE_STATUS_OK);
                }
                ui.spacer();
                ui.styled_text(
                    &srv.endpoint_id[..srv.endpoint_id.len().min(12)],
                    TextStyle::new(11.0),
                    VANE_TEXT_MUTED,
                );
                ui.space(8.0);
                if ui.button("Connect").clicked() {
                    let uri = format!("vane://join/{}", srv.endpoint_id);
                    let _ = HubState::launch_voidbreaker_process(&[uri]);
                    state.status_toast = Some(format!("Connecting to {}…", srv.title));
                }
            });
            ui.space(4.0);
        }
    });
}
