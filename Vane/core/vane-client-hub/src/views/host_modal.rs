//! Clean Host Session modal allowing instant LAN/mDNS or direct-QUIC session hosting.

use rust_glass::prelude::*;

use crate::state::HubState;
use crate::theme::{VANE_TEXT_MUTED, VANE_TEXT_PRIMARY, accent_color};

/// Renders the Host Session modal when `state.host_modal_open` is true.
pub fn render_host_modal(ctx: &mut Context, state: &mut HubState) {
    let mut open = state.host_modal_open;
    let accent = accent_color(&state.surface_cfg);
    modal(ctx, Id::new("vane_host_modal"), &mut open, 440.0, |ui| {
        ui.styled_text(
            "Host Session",
            TextStyle::new(22.0).weight(Weight::Heavy),
            VANE_TEXT_PRIMARY,
        );
        ui.space(12.0);

        ui.horizontal(|ui| {
            ui.label("World");
            ui.spacer();
            ui.styled_text(
                "Vane: Voidbreaker",
                TextStyle::new(13.5).weight(Weight::Semibold),
                accent,
            );
        });
        ui.space(10.0);

        ui.horizontal(|ui| {
            ui.label(&format!("Max Players ({:.0})", state.host_max_players));
            ui.spacer();
            ui.slider(&mut state.host_max_players, 2.0..=64.0);
        });
        ui.space(8.0);
        ui.toggle(&mut state.host_lan_mdns, "LAN Discovery (mDNS)");
        ui.space(8.0);
        let share_uri = format!(
            "vane://join/{}",
            &state.local_endpoint_id[..state.local_endpoint_id.len().min(20)]
        );
        ui.styled_text(&share_uri, TextStyle::new(12.0), VANE_TEXT_MUTED);
        ui.space(14.0);
        ui.horizontal(|ui| {
            if ui.prominent_button("Start").clicked() {
                match HubState::launch_voidbreaker_process(&[]) {
                    Ok(()) => {
                        state.host_modal_open = false;
                        state.status_toast = Some("Hosted session started.".to_owned());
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
