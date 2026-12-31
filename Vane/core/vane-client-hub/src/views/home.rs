//! Featured Home view with full-bleed hero showcase, live honest telemetry, and 16:9 world cards.

use rust_glass::prelude::*;

use crate::image_cache::HubImageCache;
use crate::state::HubState;
use crate::theme::{
    VANE_ACCENT, VANE_STATUS_OK, VANE_TEXT_MUTED, VANE_TEXT_PRIMARY, draw_image_cover, pill_badge,
};

/// Renders the Home landing stage.
#[expect(
    clippy::too_many_lines,
    reason = "Hero showcase banner, honest status strip, and 2-column world grid"
)]
pub fn render_home(ui: &mut Ui, state: &mut HubState, images: &HubImageCache) {
    let query = state.search_query.trim().to_ascii_lowercase();
    let total_players = state.total_live_players();
    let total_servers = state.servers.len();

    // 1. Hero Banner Card (first featured world, e.g. Vane: Voidbreaker)
    if let Some(hero_world) = state
        .worlds
        .iter()
        .find(|w| w.featured)
        .or_else(|| state.worlds.first())
        .cloned()
    {
        let w = ui.available_width().max(320.0);
        let hero_h = (w * 0.34).clamp(240.0, 340.0);
        let hero_rect = ui.allocate(vec2(w, hero_h));
        let corner = Corner::Radius(26.0);

        {
            let mut p = ui.painter();
            if let Some(url) = hero_world.hero_url.as_deref()
                && let Some(tex) = images.get(url)
            {
                draw_image_cover(
                    &mut p,
                    hero_rect,
                    corner,
                    tex.id,
                    (tex.width, tex.height),
                    Color::WHITE,
                );
            } else {
                p.fill(hero_rect, corner, Color::hex(0x0012_1821));
            }
            p.gradient(
                hero_rect,
                corner,
                Color::hex(0x000B_0F14).alpha(0.18),
                Color::hex(0x000B_0F14).alpha(0.92),
                vec2(0.0, 1.0),
            );
            p.stroke(hero_rect, corner, 1.0, Color::white(0.18));
        }

        let overlay_rect = hero_rect.shrink(28.0);
        ui.in_rect("hero_overlay", overlay_rect, |ui| {
            ui.bottom(|ui| {
                ui.horizontal(|ui| {
                    pill_badge(ui, &hero_world.genre, VANE_ACCENT);
                    ui.space(6.0);
                    if hero_world.creator_verified {
                        pill_badge(ui, "Official", VANE_STATUS_OK);
                    }
                    ui.space(6.0);
                    let live_badge = if total_servers == 0 {
                        "0 live servers · Solo Ready".to_owned()
                    } else {
                        format!("{total_players} online · {total_servers} servers")
                    };
                    pill_badge(ui, &live_badge, Color::hex(0x0094_A3B8));
                });
                ui.space(6.0);
                ui.styled_text(
                    &hero_world.title,
                    TextStyle::new(34.0).weight(Weight::Heavy),
                    VANE_TEXT_PRIMARY,
                );
                ui.space(2.0);
                ui.styled_text(
                    &hero_world.tagline,
                    TextStyle::new(15.0).weight(Weight::Medium),
                    Color::hex(0x00CB_D5E1),
                );
                ui.space(12.0);
                ui.horizontal(|ui| {
                    if ui.prominent_button("Play Now").clicked() {
                        match HubState::launch_voidbreaker_process(&[]) {
                            Ok(()) => {
                                state.status_toast =
                                    Some("Launching Vane: Voidbreaker…".to_owned());
                            }
                            Err(e) => {
                                state.status_toast = Some(format!("Launch failed: {e}"));
                            }
                        }
                    }
                    ui.space(8.0);
                    if ui.button("Details & Gallery").clicked() {
                        state.selected_world_id = Some(hero_world.world_id.clone());
                        state.active_screenshot_idx = 0;
                    }
                    ui.space(8.0);
                    if ui.button("Host for Friends").clicked() {
                        state.host_modal_open = true;
                    }
                });
            });
        });

        ui.space(20.0);
    }

    // 2. Live Ecosystem Status Strip (strictly real values — zero fake counts)
    ui.horizontal(|ui| {
        ui.styled_text(
            "Explore Worlds",
            TextStyle::new(20.0).weight(Weight::Bold),
            VANE_TEXT_PRIMARY,
        );
        ui.spacer();
        ui.styled_text(
            &state.api_status_note,
            TextStyle::new(12.0),
            VANE_TEXT_MUTED,
        );
        ui.space(8.0);
        if ui.button("Refresh").clicked() {
            state.refresh_remote_data(None);
        }
    });
    ui.space(10.0);

    // 3. World Cards Grid
    let filtered: Vec<_> = state
        .worlds
        .iter()
        .filter(|w| {
            query.is_empty()
                || w.title.to_ascii_lowercase().contains(&query)
                || w.genre.to_ascii_lowercase().contains(&query)
                || w.creator_name.to_ascii_lowercase().contains(&query)
                || w.tags
                    .iter()
                    .any(|t| t.to_ascii_lowercase().contains(&query))
        })
        .cloned()
        .collect();

    if filtered.is_empty() {
        ui.card(|ui| {
            ui.heading("No matching worlds");
            ui.secondary("Clear your search query or refresh the live Control Plane catalog.");
        });
        return;
    }

    let card_w = (ui.available_width() - 16.0).max(260.0) * 0.5;
    ui.grid(2, 16.0, |ui, col| {
        for (idx, world) in filtered.iter().enumerate() {
            if idx % 2 != col {
                continue;
            }
            ui.card(|ui| {
                let thumb_h = (card_w * 0.44).clamp(130.0, 190.0);
                let img_w = ui.available_width().max(180.0);
                let r = ui.allocate(vec2(img_w, thumb_h));
                if let Some(url) = world.thumb_url.as_deref().or(world.hero_url.as_deref())
                    && let Some(tex) = images.get(url)
                {
                    let mut p = ui.painter();
                    draw_image_cover(
                        &mut p,
                        r,
                        Corner::Radius(16.0),
                        tex.id,
                        (tex.width, tex.height),
                        Color::WHITE,
                    );
                } else {
                    ui.painter()
                        .fill(r, Corner::Radius(16.0), Color::hex(0x001A_2330));
                }
                ui.space(10.0);
                ui.horizontal(|ui| {
                    ui.styled_text(
                        &world.title,
                        TextStyle::new(16.0).weight(Weight::Semibold),
                        VANE_TEXT_PRIMARY,
                    );
                    ui.spacer();
                    pill_badge(ui, &world.genre, VANE_ACCENT);
                });
                ui.space(4.0);
                ui.secondary(&world.tagline);
                ui.space(8.0);
                ui.horizontal(|ui| {
                    let count_str = if world.active_servers == 0 {
                        "Solo Ready · 0 servers".to_owned()
                    } else {
                        format!(
                            "{} online · {} servers",
                            world.players_online, world.active_servers
                        )
                    };
                    ui.caption(&format!("{} · {}", world.creator_name, count_str));
                    ui.spacer();
                    if ui.button("Open").clicked() {
                        state.selected_world_id = Some(world.world_id.clone());
                        state.active_screenshot_idx = 0;
                    }
                });
            });
        }
    });
}
