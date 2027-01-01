//! Discover view showcasing *Vane: Voidbreaker* and creator experiences.

use bevy_egui::egui;
use vane_ui_theme::fonts::{heading, mono_metric, muted, title};
use vane_ui_theme::{
    COLOR_ACCENT_PRIMARY, COLOR_STATUS_OK, panel_card, primary_button, status_badge,
};

/// Catalog card representing a playable experience in the Discover view.
#[derive(Debug, Clone)]
pub struct DiscoverExperience {
    /// Display title.
    pub name: String,
    /// Creator handle.
    pub creator: String,
    /// Genre tag (`"6-DoF Space Combat"`, `"Sandbox"`, `"Racing"`).
    pub category: String,
    /// Measured live online player count (`None` when offline or unverified).
    pub active_players: Option<u32>,
    /// Short summary copy.
    pub summary: String,
    /// Deep-link join endpoint for quick launch.
    pub join_endpoint_id: String,
    /// Whether this experience is pinned locally on SSD.
    pub pinned: bool,
}

/// Default honest local catalog displayed before Control Plane refresh completes (zero fake counts).
pub fn default_discover_catalog() -> Vec<DiscoverExperience> {
    vec![DiscoverExperience {
        name: "Vane: Voidbreaker (Pre-Alpha)".to_owned(),
        creator: "Vane Official".to_owned(),
        category: "6-DoF Space Combat".to_owned(),
        active_players: None,
        summary: "Seamless zero-G orbital dogfights to procedural canyon runs — 60 Hz deterministic oxijolt physics, destructible ship sub-parts, and Steam Audio HRTF."
            .to_owned(),
        join_endpoint_id: "voidbreaker-local".to_owned(),
        pinned: true,
    }]
}

/// Renders the Discover tab and returns `Some(endpoint_id)` if the user clicks Play.
pub fn render_discover_view(
    ui: &mut egui::Ui,
    catalog: &[DiscoverExperience],
    search_filter: &str,
) -> Option<String> {
    let mut launch_target = None;
    let query = search_filter.trim().to_ascii_lowercase();

    ui.label(title("Discover"));
    ui.label(muted(
        "Featured open-core experiences streaming natively over HTTP/3 CAS & iroh QUIC",
    ));
    ui.add_space(10.0);

    for exp in catalog {
        if !query.is_empty()
            && !exp.name.to_ascii_lowercase().contains(&query)
            && !exp.category.to_ascii_lowercase().contains(&query)
            && !exp.creator.to_ascii_lowercase().contains(&query)
        {
            continue;
        }

        panel_card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(heading(&exp.name));
                status_badge(ui, &exp.category, COLOR_ACCENT_PRIMARY);
                if exp.pinned {
                    status_badge(ui, "PINNED", COLOR_STATUS_OK);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if primary_button(ui, "Play").clicked() {
                        launch_target = Some(exp.join_endpoint_id.clone());
                    }
                    let badge = exp
                        .active_players
                        .map_or_else(|| "Solo Ready".to_owned(), |n| format!("{n} online"));
                    ui.label(mono_metric(badge));
                });
            });
            ui.add_space(4.0);
            ui.label(muted(format!("by {}", exp.creator)));
            ui.add_space(4.0);
            ui.label(&exp.summary);
        });
        ui.add_space(8.0);
    }

    launch_target
}
