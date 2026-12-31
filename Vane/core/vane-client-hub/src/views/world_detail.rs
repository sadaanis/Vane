//! Rich World Detail view with interactive screenshot gallery, live matching servers, controls,
//! license metadata, and Solo / Host actions.

use rust_glass::prelude::*;

use crate::image_cache::HubImageCache;
use crate::state::HubState;
use crate::theme::{
    VANE_ACCENT, VANE_STATUS_OK, VANE_TEXT_MUTED, VANE_TEXT_PRIMARY, draw_image_cover, pill_badge,
};

/// Renders the World Detail page for `world_id`.
#[expect(
    clippy::too_many_lines,
    reason = "Gallery stage, thumbnail strip, launch actions, controls, and release notes"
)]
pub fn render_world_detail(
    ui: &mut Ui,
    state: &mut HubState,
    images: &HubImageCache,
    world_id: &str,
) {
    let Some(world) = state
        .worlds
        .iter()
        .find(|w| w.world_id == world_id)
        .cloned()
    else {
        state.selected_world_id = None;
        return;
    };

    ui.horizontal(|ui| {
        if ui.button("← Back").clicked() {
            state.selected_world_id = None;
            return;
        }
        ui.spacer();
        pill_badge(ui, &format!("v{}", world.version), VANE_ACCENT);
        ui.space(6.0);
        pill_badge(ui, &world.license, VANE_STATUS_OK);
    });
    ui.space(12.0);

    // Large Active Gallery Stage
    let shots = &world.screenshots;
    let active_idx = state
        .active_screenshot_idx
        .min(shots.len().saturating_sub(1));
    let active_shot = shots.get(active_idx);
    let main_w = ui.available_width().max(320.0);
    let main_h = (main_w * 0.44).clamp(240.0, 420.0);
    let main_rect = ui.allocate(vec2(main_w, main_h));
    let key = active_shot
        .map(|s| s.url.as_str())
        .or(world.hero_url.as_deref());
    if let Some(k) = key
        && let Some(tex) = images.get(k)
    {
        let mut p = ui.painter();
        draw_image_cover(
            &mut p,
            main_rect,
            Corner::Radius(24.0),
            tex.id,
            (tex.width, tex.height),
            Color::WHITE,
        );
        p.stroke(main_rect, Corner::Radius(24.0), 1.0, Color::white(0.18));
    } else {
        ui.painter()
            .fill(main_rect, Corner::Radius(24.0), Color::hex(0x0012_1821));
    }
    if let Some(s) = active_shot {
        ui.space(6.0);
        ui.caption(&s.caption);
    }

    // Clickable Thumbnail Strip
    if shots.len() > 1 {
        ui.space(8.0);
        ui.horizontal(|ui| {
            let gap = 10.0;
            let count = shots.len().min(6);
            #[expect(clippy::cast_precision_loss, reason = "Thumbnail count <= 6")]
            let thumb_w = ((main_w - gap * (count.saturating_sub(1) as f32)) / count as f32)
                .clamp(92.0, 175.0);
            let thumb_h = (thumb_w * 0.56).clamp(54.0, 100.0);
            for (idx, shot) in shots.iter().take(6).enumerate() {
                let r = ui.allocate_response(vec2(thumb_w, thumb_h), Sense::Press);
                if let Some(tex) = images.get(&shot.url) {
                    let mut p = ui.painter();
                    draw_image_cover(
                        &mut p,
                        r.rect,
                        Corner::Radius(12.0),
                        tex.id,
                        (tex.width, tex.height),
                        Color::WHITE,
                    );
                    if idx == active_idx {
                        p.stroke(r.rect, Corner::Radius(12.0), 2.0, VANE_ACCENT);
                    }
                }
                if r.clicked {
                    state.active_screenshot_idx = idx;
                }
            }
        });
    }

    ui.space(16.0);

    // Title + Actions Row
    ui.card(|ui| {
        ui.horizontal(|ui| {
            ui.vertical(ui.available_width() * 0.62, |ui| {
                ui.styled_text(
                    &world.title,
                    TextStyle::new(26.0).weight(Weight::Heavy),
                    VANE_TEXT_PRIMARY,
                );
                ui.space(4.0);
                ui.secondary(&format!("by {} · {}", world.creator_name, world.genre));
            });
            ui.spacer();
            if ui.prominent_button("Play Solo").clicked() {
                match HubState::launch_voidbreaker_process(&[]) {
                    Ok(()) => {
                        state.status_toast = Some(format!("Launching {}…", world.title));
                    }
                    Err(e) => {
                        state.status_toast = Some(format!("Launch failed: {e}"));
                    }
                }
            }
            ui.space(6.0);
            if ui.button("Host for Friends").clicked() {
                state.host_modal_open = true;
            }
        });
        ui.space(10.0);
        ui.label(&world.description);
        ui.space(10.0);
        ui.horizontal(|ui| {
            ui.caption(&format!("Full package: {} MiB", world.download_size_mb));
            ui.space(14.0);
            ui.caption(&format!("Spawn cell: {} MiB", world.spawn_size_mb));
            ui.space(14.0);
            ui.caption(&format!("Live servers: {}", world.active_servers));
            ui.space(14.0);
            ui.caption(&format!("Players online: {}", world.players_online));
        });
    });

    ui.space(14.0);

    // Controls & Release Notes
    ui.grid(2, 14.0, |ui, col| match col {
        0 => section(ui, "Controls", |ui| {
            for hint in &world.controls_summary {
                ui.label(hint);
            }
        }),
        _ => section(ui, "Release Notes", |ui| {
            ui.label(&world.release_notes);
            ui.space(6.0);
            ui.styled_text(
                &format!("Platforms: {}", world.supported_platforms.join(", ")),
                TextStyle::new(12.0),
                VANE_TEXT_MUTED,
            );
        }),
    });
}
