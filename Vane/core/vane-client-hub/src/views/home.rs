//! Minimal, clean Home stage with full-bleed hero showcase and 16:9 world cards.

use rust_glass::prelude::*;

use crate::image_cache::HubImageCache;
use crate::state::HubState;
use crate::theme::{VANE_TEXT_MUTED, VANE_TEXT_PRIMARY, draw_image_cover, surface_card};

/// Renders the Home landing stage.
#[expect(
    clippy::too_many_lines,
    reason = "Hero showcase banner and 2-column minimal world card grid"
)]
pub fn render_home(ui: &mut Ui, state: &mut HubState, images: &HubImageCache) {
    let query = state.search_query.trim().to_ascii_lowercase();
    let glass_on = state.surface_cfg.is_glass_enabled();

    // 1. Minimal Hero Showcase (16:9 art, subtle scrim, title, Play + Details only)
    if let Some(hero_world) = state
        .worlds
        .iter()
        .find(|w| w.featured)
        .or_else(|| state.worlds.first())
        .cloned()
    {
        let w = ui.available_width().max(320.0);
        let hero_h = (w * 0.36).clamp(260.0, 380.0);
        let hero_rect = ui.allocate(vec2(w, hero_h));
        let corner = Corner::Radius(24.0);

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
                Color::hex(0x000A_0D12).alpha(0.05),
                Color::hex(0x000A_0D12).alpha(0.84),
                vec2(0.0, 1.0),
            );
            p.stroke(hero_rect, corner, 1.0, Color::white(0.16));
        }

        let overlay_rect = hero_rect.shrink(30.0);
        let hero_pre_alpha = hero_world
            .version
            .to_ascii_lowercase()
            .contains("pre-alpha")
            || hero_world
                .tags
                .iter()
                .any(|t| t.eq_ignore_ascii_case("pre-alpha"));
        ui.in_rect("hero_overlay", overlay_rect, |ui| {
            ui.bottom(|ui| {
                if hero_pre_alpha {
                    ui.styled_text(
                        "PRE-ALPHA",
                        TextStyle::new(11.0).weight(Weight::Semibold),
                        Color::hex(0x00CB_D5E1),
                    );
                    ui.space(2.0);
                }
                ui.styled_text(
                    &hero_world.title,
                    TextStyle::new(36.0).weight(Weight::Heavy),
                    VANE_TEXT_PRIMARY,
                );
                ui.space(12.0);
                ui.horizontal(|ui| {
                    if ui.prominent_button("Play").clicked() {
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
                    if ui.button("Details").clicked() {
                        state.selected_world_id = Some(hero_world.world_id.clone());
                        state.active_screenshot_idx = 0;
                    }
                });
            });
        });

        ui.space(24.0);
    }

    // 2. Section Heading
    ui.styled_text(
        "Worlds",
        TextStyle::new(19.0).weight(Weight::Semibold),
        VANE_TEXT_PRIMARY,
    );
    ui.space(10.0);

    // 3. Clean 2-column World Cards Grid (zero neon pills, zero clutter)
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
        surface_card(ui, glass_on, |ui| {
            ui.heading("No matching worlds");
            ui.secondary("Try a different search term.");
        });
        return;
    }

    let card_w = (ui.available_width() - 16.0).max(260.0) * 0.5;
    ui.grid(2, 16.0, |ui, col| {
        for (idx, world) in filtered.iter().enumerate() {
            if idx % 2 != col {
                continue;
            }
            surface_card(ui, glass_on, |ui| {
                let thumb_h = (card_w * 0.52).clamp(150.0, 220.0);
                let img_w = ui.available_width().max(180.0);
                let r = ui.allocate_response(vec2(img_w, thumb_h), Sense::Press);
                if let Some(url) = world.thumb_url.as_deref().or(world.hero_url.as_deref())
                    && let Some(tex) = images.get(url)
                {
                    let mut p = ui.painter();
                    draw_image_cover(
                        &mut p,
                        r.rect,
                        Corner::Radius(14.0),
                        tex.id,
                        (tex.width, tex.height),
                        Color::WHITE,
                    );
                } else {
                    ui.painter()
                        .fill(r.rect, Corner::Radius(14.0), Color::hex(0x001A_2330));
                }
                if r.clicked {
                    state.selected_world_id = Some(world.world_id.clone());
                    state.active_screenshot_idx = 0;
                }
                ui.space(10.0);
                ui.horizontal_centered(|ui| {
                    ui.vertical((ui.available_width() - 78.0).max(120.0), |ui| {
                        ui.styled_text(
                            &world.title,
                            TextStyle::new(16.0).weight(Weight::Semibold),
                            VANE_TEXT_PRIMARY,
                        );
                        let is_pre_alpha = world.version.to_ascii_lowercase().contains("pre-alpha")
                            || world
                                .tags
                                .iter()
                                .any(|t| t.eq_ignore_ascii_case("pre-alpha"));
                        let meta_line = if is_pre_alpha {
                            format!("Pre-Alpha · {} · {}", world.genre, world.creator_name)
                        } else {
                            format!("{} · {}", world.genre, world.creator_name)
                        };
                        ui.styled_text(&meta_line, TextStyle::new(12.5), VANE_TEXT_MUTED);
                    });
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
