//! Local Library view displaying installed/cached worlds with honest local package status.

use rust_glass::prelude::*;

use crate::image_cache::HubImageCache;
use crate::state::HubState;
use crate::theme::{VANE_ACCENT, VANE_STATUS_OK, VANE_TEXT_PRIMARY, draw_image_cover, pill_badge};

/// Renders the installed Library stage.
pub fn render_library(ui: &mut Ui, state: &mut HubState, images: &HubImageCache) {
    ui.styled_text(
        "Library",
        TextStyle::new(26.0).weight(Weight::Heavy),
        VANE_TEXT_PRIMARY,
    );
    ui.secondary("Installed and pinned worlds ready for instant offline or networked launch.");
    ui.space(14.0);

    for world in state.worlds.clone() {
        ui.card(|ui| {
            ui.horizontal_centered(|ui| {
                let thumb = ui.allocate(vec2(176.0, 99.0));
                if let Some(url) = world.thumb_url.as_deref().or(world.hero_url.as_deref())
                    && let Some(tex) = images.get(url)
                {
                    let mut p = ui.painter();
                    draw_image_cover(
                        &mut p,
                        thumb,
                        Corner::Radius(12.0),
                        tex.id,
                        (tex.width, tex.height),
                        Color::WHITE,
                    );
                } else {
                    ui.painter()
                        .fill(thumb, Corner::Radius(12.0), Color::hex(0x001A_2330));
                }
                ui.space(14.0);
                ui.vertical(ui.available_width() * 0.52, |ui| {
                    ui.horizontal(|ui| {
                        ui.styled_text(
                            &world.title,
                            TextStyle::new(17.0).weight(Weight::Semibold),
                            VANE_TEXT_PRIMARY,
                        );
                        ui.space(6.0);
                        pill_badge(ui, "INSTALLED", VANE_STATUS_OK);
                    });
                    ui.space(2.0);
                    ui.secondary(&world.tagline);
                    ui.space(4.0);
                    ui.caption(&format!(
                        "v{} · {} · {} MiB full / {} MiB spawn",
                        world.version, world.license, world.download_size_mb, world.spawn_size_mb
                    ));
                });
                ui.spacer();
                if ui.button("Details").clicked() {
                    state.selected_world_id = Some(world.world_id.clone());
                }
                ui.space(6.0);
                if ui.prominent_button("Play").clicked() {
                    let _ = HubState::launch_voidbreaker_process(&[]);
                    state.status_toast = Some(format!("Launching {}…", world.title));
                }
            });
        });
        ui.space(10.0);
    }

    ui.space(8.0);
    section(ui, "Local Runtime", |ui| {
        ui.horizontal(|ui| {
            pill_badge(ui, "Wasm + Cranelift", VANE_ACCENT);
            ui.space(8.0);
            ui.secondary(
                "Sandboxed worlds verify BLAKE3 integrity and Ed25519 signatures before launching.",
            );
        });
    });
}
