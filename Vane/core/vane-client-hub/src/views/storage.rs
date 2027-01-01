//! Real filesystem Cache & Storage Manager.

use rust_glass::prelude::*;

use crate::state::{HubState, format_bytes_human};
use crate::theme::{
    VANE_TEXT_MUTED, VANE_TEXT_PRIMARY, accent_color, surface_card, surface_section,
};

/// Renders the Storage tab with real scanned disk footprints.
pub fn render_storage(ui: &mut Ui, state: &mut HubState) {
    let glass_on = state.surface_cfg.is_glass_enabled();
    let accent = accent_color(&state.surface_cfg);

    ui.horizontal_centered(|ui| {
        ui.styled_text(
            "Storage",
            TextStyle::new(26.0).weight(Weight::Heavy),
            VANE_TEXT_PRIMARY,
        );
        ui.spacer();
        if ui.button("Rescan").clicked() {
            state.rescan_storage();
            state.status_toast = Some("Storage rescanned.".to_owned());
        }
    });
    ui.space(14.0);

    let total_bytes = state.total_storage_bytes();
    let cap_bytes = f64::from(state.cache_cap_gb) * 1024.0 * 1024.0 * 1024.0;
    #[expect(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        reason = "Progress bar fill fraction is clamped to [0.0, 1.0]"
    )]
    let fill = ((total_bytes as f64) / cap_bytes.max(1.0)).clamp(0.0, 1.0) as f32;

    surface_card(ui, glass_on, |ui| {
        ui.horizontal_centered(|ui| {
            ui.styled_text(
                &format_bytes_human(total_bytes),
                TextStyle::new(28.0).weight(Weight::Heavy),
                VANE_TEXT_PRIMARY,
            );
            ui.space(10.0);
            ui.styled_text(
                &format!("of {:.0} GiB", state.cache_cap_gb),
                TextStyle::new(14.0),
                VANE_TEXT_MUTED,
            );
        });
        ui.space(10.0);
        ui.add(ProgressBar::new(fill));
        ui.space(12.0);
        ui.horizontal_centered(|ui| {
            ui.label("Cache Limit");
            ui.space(10.0);
            ui.slider(&mut state.cache_cap_gb, 4.0..=128.0);
            ui.space(10.0);
            ui.caption(&format!("{:.0} GiB", state.cache_cap_gb));
        });
    });

    ui.space(14.0);
    surface_section(ui, glass_on, "Disk Usage", |ui| {
        for entry in &state.storage_entries {
            ui.horizontal_centered(|ui| {
                ui.vertical(ui.available_width() * 0.72, |ui| {
                    ui.styled_text(
                        &entry.label,
                        TextStyle::new(14.0).weight(Weight::Semibold),
                        VANE_TEXT_PRIMARY,
                    );
                    ui.caption(&entry.path);
                });
                ui.spacer();
                ui.styled_text(
                    &format_bytes_human(entry.bytes),
                    TextStyle::new(13.0).weight(Weight::Semibold),
                    accent,
                );
            });
            ui.space(8.0);
            ui.separator();
            ui.space(6.0);
        }
    });
}
