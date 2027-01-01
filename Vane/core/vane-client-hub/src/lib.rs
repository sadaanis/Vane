//! Standalone native Apple Liquid Glass Client Hub (`vane-client-hub`).
//!
//! Built on `rust-glass 0.5.1` (`wgpu 30`) with zero `bevy_audio`, zero fake player/server counts,
//! real Ed25519 `PoP` + `.vanevault` Auth, live World Catalog, screenshot galleries, 7-category
//! Settings, Social/E2EE DMs, and instant **Liquid Glass / Frosted / Crisp Solid** toggling.

pub mod app;
pub mod image_cache;
pub mod state;
pub mod theme;
pub mod views;

pub use app::VaneClientHubApp;
pub use state::{HubConfig, HubNavTab, HubSettingsCategory, HubState};
pub use vane_glass_wgpu::{AccentTheme, GlassSurfaceMode};

use rust_glass::prelude::*;

/// Opens the native Apple Liquid Glass Client Hub window until the user closes it.
///
/// # Errors
/// Returns an error string if the GPU surface or window loop cannot start.
pub fn run_client_hub(cfg: HubConfig) -> Result<(), String> {
    let options = Options {
        title: cfg.window_title.clone(),
        size: (1280.0, 820.0),
        min_size: Some((960.0, 640.0)),
        vsync: true,
        low_power: true,
        visible: true,
        icon: None,
        title_bar_follows_theme: true,
        title_bar_colors: None,
    };
    let app = VaneClientHubApp::new(cfg);
    run(options, app)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::format_bytes_human;

    #[test]
    fn hub_starts_without_fake_servers_or_players() {
        let state = HubState::new(&HubConfig::default());
        assert_eq!(state.servers.len(), 0);
        assert_eq!(state.total_live_players(), 0);
        for w in &state.worlds {
            assert_eq!(w.active_servers, 0);
            assert_eq!(w.players_online, 0);
        }
    }

    #[test]
    fn format_bytes_human_scales_cleanly() {
        assert_eq!(format_bytes_human(512), "512 B");
        assert_eq!(format_bytes_human(2048), "2 KiB");
        assert_eq!(format_bytes_human(2 * 1024 * 1024), "2.0 MiB");
        assert_eq!(format_bytes_human(3 * 1024 * 1024 * 1024), "3.00 GiB");
    }
}
