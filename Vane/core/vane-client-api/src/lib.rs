//! Shared Project Vane Control Plane client (`vane-client-api`).
//!
//! Used identically by both the standalone `rust-glass` Client Hub (`vane-client-hub`) and the
//! Bevy 3D runtime (`vane-client-app`). Zero fabricated counts or mock server rows exist here:
//! unreachable backends surface honest `Offline` states and unmeasured pings return `None`.

pub mod auth_client;
pub mod catalog_client;
pub mod ping_probe;

pub use auth_client::{
    AccountProfile, AuthClientError, AuthSession, LocalIdentityKey, VaneAuthClient,
};
pub use catalog_client::{
    CatalogFetchResult, ControlPlaneEndpoints, LiveServerRow, LiveWorldDetail, LiveWorldEntry,
    VaneCatalogClient, WorldMediaAsset,
};
pub use ping_probe::{measure_http_rtt_ms, measure_tcp_rtt_ms};

/// Default canonical Control Plane origin.
pub const DEFAULT_API_ORIGIN: &str = "https://vane.sadaani.com";

/// Resolves the active Control Plane base URL from `VANE_API_ORIGIN` or defaults to
/// [`DEFAULT_API_ORIGIN`].
#[must_use]
pub fn resolve_api_origin() -> String {
    std::env::var("VANE_API_ORIGIN")
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_API_ORIGIN.to_owned())
}

/// Resolves the default user config directory for Project Vane client state.
#[must_use]
pub fn client_config_dir() -> std::path::PathBuf {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME")
        && !xdg.is_empty()
    {
        return std::path::PathBuf::from(xdg).join("project-vane");
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.is_empty()
    {
        return std::path::PathBuf::from(home)
            .join(".config")
            .join("project-vane");
    }
    if let Ok(appdata) = std::env::var("APPDATA")
        && !appdata.is_empty()
    {
        return std::path::PathBuf::from(appdata).join("project-vane");
    }
    std::env::temp_dir().join("project-vane")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog_client::local_installed_fallback_worlds;

    #[test]
    fn fallback_catalog_never_fabricates_live_counts() {
        let worlds = local_installed_fallback_worlds();
        assert!(!worlds.is_empty());
        for w in worlds {
            assert_eq!(w.active_servers, 0);
            assert_eq!(w.players_online, 0);
            assert!(w.best_server_endpoint.is_none());
        }
    }

    #[test]
    fn auth_session_vault_roundtrip_and_signout() {
        let tmp = std::env::temp_dir().join(format!(
            "vane-client-api-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        let vault_path = tmp.join("session.vanevault");
        let id = LocalIdentityKey::from_seed([0x5A_u8; 32]);
        let client = VaneAuthClient::with_storage(
            "https://vane.sadaani.com",
            vault_path.clone(),
            id.clone(),
        )
        .expect("client");

        let session = AuthSession {
            user_id: "usr_test".to_owned(),
            username: "pilot".to_owned(),
            roles: vec!["player".to_owned()],
            endpoint_id: id.endpoint_id().to_owned(),
            biscuit_token: "biscuit-sample".to_owned(),
            expires_at_unix: 9_999_999_999,
            refresh_token: "vnr_sample".to_owned(),
            kid: 1,
            origin: "https://vane.sadaani.com".to_owned(),
        };
        client.save_session(&session).expect("save vault");
        let loaded = client.load_session().expect("load vault");
        assert_eq!(loaded.user_id, "usr_test");
        assert_eq!(loaded.username, "pilot");
        assert_eq!(loaded.biscuit_token, "biscuit-sample");
        assert!(!loaded.needs_refresh(1_000_000));
        assert!(loaded.needs_refresh(9_999_999_999));

        client.sign_out().expect("sign out");
        assert!(client.load_session().is_none());
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
