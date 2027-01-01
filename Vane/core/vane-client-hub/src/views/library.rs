//! Local Library view displaying installed/cached worlds.

use rust_glass::prelude::*;

use crate::image_cache::HubImageCache;
use crate::state::HubState;
use crate::theme::{VANE_TEXT_MUTED, VANE_TEXT_PRIMARY, draw_image_cover, surface_card};

/// Renders the installed Library stage.
pub fn render_library(ui: &mut Ui, state: &mut HubState, images: &HubImageCache) {
    let glass_on = state.surface_cfg.is_glass_enabled();

    ui.styled_text(
        "Library",
        TextStyle::new(26.0).weight(Weight::Heavy),
        VANE_TEXT_PRIMARY,
    );
    ui.space(14.0);

    for world in state.worlds.clone() {
        surface_card(ui, glass_on, |ui| {
            ui.horizontal_centered(|ui| {
                let thumb = ui.allocate(vec2(184.0, 104.0));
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
                    ui.styled_text(
                        &world.title,
                        TextStyle::new(17.0).weight(Weight::Semibold),
                        VANE_TEXT_PRIMARY,
                    );
                    ui.space(4.0);
                    let is_pre_alpha = world.version.to_ascii_lowercase().contains("pre-alpha")
                        || world
                            .tags
                            .iter()
                            .any(|t| t.eq_ignore_ascii_case("pre-alpha"));
                    let meta = if is_pre_alpha {
                        format!(
                            "Pre-Alpha · v{} · {} MiB",
                            world.version, world.download_size_mb
                        )
                    } else {
                        format!("v{} · {} MiB", world.version, world.download_size_mb)
                    };
                    ui.styled_text(&meta, TextStyle::new(12.5), VANE_TEXT_MUTED);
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
}
