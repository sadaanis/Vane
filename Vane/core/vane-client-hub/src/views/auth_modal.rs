//! Liquid Glass Sign-In / Create Account modal wired to `/v1/auth/{login,register}` + `.vanevault`.

use rust_glass::prelude::*;

use crate::state::HubState;
use crate::theme::{VANE_STATUS_ERR, VANE_TEXT_MUTED, VANE_TEXT_PRIMARY};

/// Renders the Sign-In / Register modal dialog when `state.auth_modal_open` is true.
pub fn render_auth_modal(ctx: &mut Context, state: &mut HubState) {
    let mut open = state.auth_modal_open;
    let waker = ctx.waker();
    modal(ctx, Id::new("vane_auth_modal"), &mut open, 440.0, |ui| {
        ui.styled_text(
            if state.auth_register_mode {
                "Create Vane Account"
            } else {
                "Sign In to Project Vane"
            },
            TextStyle::new(22.0).weight(Weight::Heavy),
            VANE_TEXT_PRIMARY,
        );
        ui.space(2.0);
        ui.styled_text(
            &format!(
                "Authenticates with Argon2id + Ed25519 PoP via {}",
                state.api_origin
            ),
            TextStyle::new(12.0),
            VANE_TEXT_MUTED,
        );
        ui.space(12.0);

        let mut tab = usize::from(state.auth_register_mode);
        if ui
            .segmented(&mut tab, &["Sign In", "Create Account"])
            .changed()
        {
            state.auth_register_mode = tab == 1;
            state.auth_error = None;
        }
        ui.space(12.0);

        ui.label("Username");
        ui.add(
            TextEdit::new(&mut state.auth_username)
                .hint("pilot_callsign")
                .width(ui.available_width()),
        );
        ui.space(8.0);
        ui.label("Password");
        ui.add(
            TextEdit::new(&mut state.auth_password)
                .password()
                .hint("Minimum 8 characters")
                .width(ui.available_width()),
        );

        if let Some(err) = &state.auth_error {
            ui.space(8.0);
            ui.styled_text(err, TextStyle::new(12.0), VANE_STATUS_ERR);
        }

        ui.space(14.0);
        ui.horizontal(|ui| {
            let cta = if state.auth_busy {
                "Verifying…"
            } else if state.auth_register_mode {
                "Create & Sign In"
            } else {
                "Sign In"
            };
            if ui.prominent_button(cta).clicked() && !state.auth_busy {
                state.submit_auth(waker.clone());
            }
            ui.space(8.0);
            if ui.button("Cancel").clicked() {
                state.auth_modal_open = false;
            }
        });
    });
    if !open {
        state.auth_modal_open = false;
    }
}
