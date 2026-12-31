//! Host-for-Friends modal allowing instant LAN/mDNS or direct-QUIC session hosting.

use rust_glass::prelude::*;

use crate::state::HubState;
use crate::theme::{VANE_ACCENT, VANE_TEXT_MUTED, VANE_TEXT_PRIMARY, pill_badge};

/// Renders the Host-for-Friends modal when `state.host_modal_open` is true.
pub fn render_host_modal(ctx: &mut Context, state: &mut HubState) {
    let mut open = state.host_modal_open;
    modal(ctx, Id::new("vane_host_modal"), &mut open, 460.0, |ui| {
        ui.styled_text(
            "Host for Friends",
            TextStyle::new(22.0).weight(Weight::Heavy),
            VANE_TEXT_PRIMARY,
        );
        ui.secondary("Spin up a dedicated authoritative server over direct iroh QUIC or LAN mDNS.");
        ui.space(12.0);

        ui.horizontal(|ui| {
            ui.label("World:");
            ui.space(8.0);
            pill_badge(ui, "Vane: Voidbreaker", VANE_ACCENT);
        });
        ui.space(10.0);

        ui.horizontal(|ui| {
            ui.label(&format!("Max Players ({:.0})", state.host_max_players));
            ui.spacer();
            ui.slider(&mut state.host_max_players, 2.0..=64.0);
        });
        ui.space(8.0);
        ui.toggle(
            &mut state.host_lan_mdns,
            "Advertise via LAN mDNS (zero internet needed)",
        );
        ui.space(8.0);
        let share_uri = format!(
            "vane://join/{}",
            &state.local_endpoint_id[..state.local_endpoint_id.len().min(20)]
        );
        ui.styled_text(
            &format!("Join URI: {share_uri}"),
            TextStyle::new(12.0),
            VANE_TEXT_MUTED,
        );
        ui.space(14.0);
        ui.horizontal(|ui| {
            if ui.prominent_button("Start Session").clicked() {
                match HubState::launch_voidbreaker_process(&[]) {
                    Ok(()) => {
                        state.host_modal_open = false;
                        state.status_toast = Some("Hosted Voidbreaker session started.".to_owned());
                    }
                    Err(e) => {
                        state.status_toast = Some(format!("Failed to start host: {e}"));
                    }
                }
            }
            ui.space(8.0);
            if ui.button("Copy URI").clicked() {
                state.status_toast = Some(format!("Copied {share_uri}"));
            }
            ui.space(8.0);
            if ui.button("Close").clicked() {
                state.host_modal_open = false;
            }
        });
    });
    if !open {
        state.host_modal_open = false;
    }
}
