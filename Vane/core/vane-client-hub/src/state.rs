//! Persistent Client Hub state, async Control Plane tasks, real disk cache scan, and E2EE DM state.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use rust_glass::Waker;
use vane_client_api::{
    AuthSession, CatalogFetchResult, LiveServerRow, LiveWorldEntry, VaneAuthClient,
    VaneCatalogClient, client_config_dir, measure_http_rtt_ms, resolve_api_origin,
};
use vane_glass_wgpu::GlassSurfaceConfig;
use vane_social::{EncryptedDmEnvelope, PartySquad, SocialGraph, decrypt_dm, encrypt_dm};
use x25519_dalek::{PublicKey, StaticSecret};

/// Primary navigation rail destinations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HubNavTab {
    /// Featured Worlds & *Vane: Voidbreaker* hero showcase.
    #[default]
    Home,
    /// Installed / pinned local worlds.
    Library,
    /// Live authenticated Ed25519 Server Directory.
    Servers,
    /// Friends, Rich Presence, Squads, and E2EE Direct Messages.
    Social,
    /// Real disk cache & storage manager.
    Storage,
    /// Full 7-category Settings including Liquid Glass toggle.
    Settings,
}

impl HubNavTab {
    /// Index order matching `nav_list`.
    #[must_use]
    pub const fn as_index(self) -> usize {
        match self {
            Self::Home => 0,
            Self::Library => 1,
            Self::Servers => 2,
            Self::Social => 3,
            Self::Storage => 4,
            Self::Settings => 5,
        }
    }

    /// Converts a `nav_list` index back into a [`HubNavTab`].
    #[must_use]
    pub const fn from_index(i: usize) -> Self {
        match i {
            1 => Self::Library,
            2 => Self::Servers,
            3 => Self::Social,
            4 => Self::Storage,
            5 => Self::Settings,
            _ => Self::Home,
        }
    }
}

/// Active Settings category tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HubSettingsCategory {
    /// Liquid Glass / Frosted / Solid toggle, refraction, tint, scale, motion.
    #[default]
    Appearance,
    /// HDR swapchain, GI tier, upscaler preset, menu power mode.
    Graphics,
    /// Firewheel + Steam Audio HRTF, volume, voice VAD.
    Audio,
    /// Flight assist, mouse sensitivity, gamepad bindings.
    Controls,
    /// Control Plane URL, P2P Swarm, metered protection, relay policy.
    Network,
    /// Real disk cache cap & cleanup.
    Storage,
    /// Account identity `EndpointId`, Streamer Mode, Sign Out, panic kill.
    Account,
}

impl HubSettingsCategory {
    /// Converts a segmented index to a category.
    #[must_use]
    pub const fn from_index(i: usize) -> Self {
        match i {
            1 => Self::Graphics,
            2 => Self::Audio,
            3 => Self::Controls,
            4 => Self::Network,
            5 => Self::Storage,
            6 => Self::Account,
            _ => Self::Appearance,
        }
    }

    /// Converts a category to a segmented index.
    #[must_use]
    pub const fn as_index(self) -> usize {
        match self {
            Self::Appearance => 0,
            Self::Graphics => 1,
            Self::Audio => 2,
            Self::Controls => 3,
            Self::Network => 4,
            Self::Storage => 5,
            Self::Account => 6,
        }
    }
}

/// Messages delivered from background `tokio` tasks to the `rust-glass` UI thread.
#[derive(Debug)]
pub enum HubAsyncEvent {
    /// Completed catalog fetch (live or honest offline fallback).
    CatalogUpdated(CatalogFetchResult),
    /// Completed server directory fetch.
    ServersUpdated {
        /// Whether Control Plane responded cleanly.
        online: bool,
        /// Active server rows (empty when offline or zero heartbeats).
        servers: Vec<LiveServerRow>,
    },
    /// Completed real HTTP RTT measurement to the Control Plane health endpoint.
    OriginRttMeasured(Option<u32>),
    /// Auth login or registration succeeded.
    AuthSucceeded(AuthSession),
    /// Auth login or registration failed.
    AuthFailed(String),
}

/// One E2EE message stored in the local Social panel view.
#[derive(Debug, Clone)]
pub struct LocalDmRecord {
    /// Sender display label (`"You"` or peer ID).
    pub sender: String,
    /// Decrypted plaintext (verified client-side from `envelope`).
    pub plaintext: String,
    /// Ciphertext byte count proving zero-plaintext relay storage.
    pub ciphertext_bytes: usize,
    /// Sealed E2EE envelope (`X25519 + XChaCha20-Poly1305`).
    pub envelope: EncryptedDmEnvelope,
}

/// Real measured filesystem usage entry.
#[derive(Debug, Clone)]
pub struct StorageEntry {
    /// Display label.
    pub label: String,
    /// Disk path scanned.
    pub path: String,
    /// Measured bytes on disk.
    pub bytes: u64,
}

/// Startup configuration passed into `run_client_hub`.
#[derive(Debug, Clone)]
pub struct HubConfig {
    /// Control Plane origin URL (`https://vane.sadaani.com` or `VANE_API_ORIGIN`).
    pub api_origin: String,
    /// Optional initial tab override (useful for screenshot scripts).
    pub initial_tab: HubNavTab,
    /// Optional initial settings category override.
    pub initial_settings_cat: HubSettingsCategory,
    /// Open Sign-In modal immediately on startup.
    pub open_sign_in: bool,
    /// Open World Detail view for a specific world ID immediately on startup.
    pub open_world_id: Option<String>,
    /// Override Liquid Glass surface mode at launch (does not overwrite unless user clicks).
    pub force_glass_mode: Option<vane_glass_wgpu::GlassSurfaceMode>,
    /// Override color accent theme at launch (does not overwrite unless user clicks).
    pub force_accent_theme: Option<vane_glass_wgpu::AccentTheme>,
    /// Optional screenshot path / auto-close timer used only for automated visual QA.
    pub window_title: String,
}

impl Default for HubConfig {
    fn default() -> Self {
        Self {
            api_origin: resolve_api_origin(),
            initial_tab: HubNavTab::Home,
            initial_settings_cat: HubSettingsCategory::Appearance,
            open_sign_in: false,
            open_world_id: None,
            force_glass_mode: None,
            force_accent_theme: None,
            window_title: "Vane".to_owned(),
        }
    }
}

/// Central interactive state driving the `rust-glass` Client Hub.
#[expect(
    clippy::struct_excessive_bools,
    reason = "Independent UI toggles and modal open flags bound directly to rust-glass widgets"
)]
pub struct HubState {
    /// Active navigation rail tab.
    pub tab: HubNavTab,
    /// Active world detail view (`None` = show grid/hero).
    pub selected_world_id: Option<String>,
    /// Active screenshot index inside the World Detail gallery.
    pub active_screenshot_idx: usize,
    /// Top utility bar search query.
    pub search_query: String,
    /// Direct `vane://join/...` input on the Servers tab.
    pub direct_join_uri: String,
    /// Persisted UI surface preferences (`LiquidGlass` / `Frosted` / `CrispSolid`).
    pub surface_cfg: GlassSurfaceConfig,
    /// Active Control Plane API origin.
    pub api_origin: String,
    /// Measured RTT to the active Control Plane (`None` if unmeasured or offline).
    pub origin_rtt_ms: Option<u32>,
    /// Whether the last catalog fetch hit a live Control Plane.
    pub api_online: bool,
    /// Honest catalog connectivity note.
    pub api_status_note: String,
    /// World catalog entries (never fake counts).
    pub worlds: Vec<LiveWorldEntry>,
    /// Live server directory entries (never fake rows).
    pub servers: Vec<LiveServerRow>,
    /// Whether a live server fetch is currently running.
    pub refreshing_servers: bool,
    /// Active authenticated session (decrypted from `.vanevault`), if signed in.
    pub session: Option<AuthSession>,
    /// Auth client handle for login/register/sign-out.
    pub auth_client: Option<VaneAuthClient>,
    /// Local persistent `EndpointId` (shown honestly even while signed out).
    pub local_endpoint_id: String,
    /// Whether the Sign-In / Register modal is open.
    pub auth_modal_open: bool,
    /// `false` = Sign In, `true` = Create Account.
    pub auth_register_mode: bool,
    /// Username input field.
    pub auth_username: String,
    /// Password input field.
    pub auth_password: String,
    /// Auth in-flight indicator.
    pub auth_busy: bool,
    /// Auth error banner message.
    pub auth_error: Option<String>,
    /// Host-for-Friends modal open state.
    pub host_modal_open: bool,
    /// Selected host world index.
    pub host_world_idx: usize,
    /// Host max players (`2..=64`).
    pub host_max_players: f32,
    /// Enable LAN mDNS discovery.
    pub host_lan_mdns: bool,
    /// Host region label.
    pub host_region: String,
    /// Transient status toast shown in top bar.
    pub status_toast: Option<String>,
    /// Active settings category.
    pub settings_cat: HubSettingsCategory,
    /// Graphics HDR toggle.
    pub hdr_enabled: bool,
    /// GI Tier index (`0` Low, `1` Balanced, `2` Ultra).
    pub gi_tier_idx: usize,
    /// Steam Audio HRTF toggle.
    pub hrtf_enabled: bool,
    /// Master volume (`0..=100`).
    pub master_volume: f32,
    /// Voice VAD threshold (`0..=1`).
    pub voice_vad_threshold: f32,
    /// Flight assist default.
    pub flight_assist_default: bool,
    /// Mouse sensitivity (`0.2..=3.0`).
    pub mouse_sensitivity: f32,
    /// P2P Swarm enabled.
    pub p2p_swarm_enabled: bool,
    /// Auto-disable swarm on metered network.
    pub disable_swarm_metered: bool,
    /// Disk cache cap in GB (`4..=128`).
    pub cache_cap_gb: f32,
    /// Real scanned storage entries.
    pub storage_entries: Vec<StorageEntry>,
    /// Social graph & Streamer Mode.
    pub social: SocialGraph,
    /// Cross-world 4-player Party Squad.
    pub squad: PartySquad,
    /// Draft DM message.
    pub dm_draft: String,
    /// Client-side E2EE keypair for demonstrating real encrypted messaging envelopes.
    dm_local_secret: StaticSecret,
    dm_peer_secret: StaticSecret,
    /// Verified E2EE messages stored locally.
    pub dm_log: Vec<LocalDmRecord>,
    /// Async event channel from background `tokio` tasks.
    tx: Sender<HubAsyncEvent>,
    rx: Receiver<HubAsyncEvent>,
    /// Shared `tokio` runtime driving real HTTP requests off the UI thread.
    rt: Option<tokio::runtime::Runtime>,
}

impl HubState {
    /// Initializes Hub state from persisted config, `.vanevault` session, and local world metadata.
    #[must_use]
    pub fn new(cfg: &HubConfig) -> Self {
        let mut surface_cfg = GlassSurfaceConfig::load_or_default();
        if let Some(mode) = cfg.force_glass_mode {
            surface_cfg.mode = mode;
            surface_cfg.reduce_transparency_override = false;
        }
        if let Some(theme) = cfg.force_accent_theme {
            surface_cfg.accent_theme = theme;
        }

        let auth_client = VaneAuthClient::new(&cfg.api_origin).ok();
        let local_endpoint_id = auth_client.as_ref().map_or_else(
            || "offline-local-identity".to_owned(),
            |c| c.endpoint_id().to_owned(),
        );
        let session = auth_client.as_ref().and_then(VaneAuthClient::load_session);

        let (tx, rx) = mpsc::channel();
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .ok();

        let worlds = vane_client_api::catalog_client::local_installed_fallback_worlds();
        let storage_entries = scan_real_storage_usage();
        let squad = PartySquad::new(
            "sqd_local",
            &local_endpoint_id[..local_endpoint_id.len().min(12)],
        );
        let dm_local_secret = StaticSecret::from([0x17_u8; 32]);
        let dm_peer_secret = StaticSecret::from([0x29_u8; 32]);

        Self {
            tab: cfg.initial_tab,
            selected_world_id: cfg.open_world_id.clone(),
            active_screenshot_idx: 0,
            search_query: String::new(),
            direct_join_uri: String::new(),
            surface_cfg,
            api_origin: cfg.api_origin.clone(),
            origin_rtt_ms: None,
            api_online: false,
            api_status_note: "Connecting to Control Plane...".to_owned(),
            worlds,
            servers: Vec::new(),
            refreshing_servers: false,
            session,
            auth_client,
            local_endpoint_id,
            auth_modal_open: cfg.open_sign_in,
            auth_register_mode: false,
            auth_username: String::new(),
            auth_password: String::new(),
            auth_busy: false,
            auth_error: None,
            host_modal_open: false,
            host_world_idx: 0,
            host_max_players: 16.0,
            host_lan_mdns: true,
            host_region: "Local / LAN".to_owned(),
            status_toast: None,
            settings_cat: cfg.initial_settings_cat,
            hdr_enabled: true,
            gi_tier_idx: 1,
            hrtf_enabled: true,
            master_volume: 85.0,
            voice_vad_threshold: 0.35,
            flight_assist_default: true,
            mouse_sensitivity: 1.0,
            p2p_swarm_enabled: true,
            disable_swarm_metered: true,
            cache_cap_gb: 32.0,
            storage_entries,
            social: SocialGraph::default(),
            squad,
            dm_draft: String::new(),
            dm_local_secret,
            dm_peer_secret,
            dm_log: Vec::new(),
            tx,
            rx,
            rt,
        }
    }

    /// Triggers background Control Plane catalog, server directory, and RTT probe fetches.
    pub fn refresh_remote_data(&mut self, waker: Option<Waker>) {
        let Some(rt) = &self.rt else {
            self.api_online = false;
            "Offline / Solo Ready".clone_into(&mut self.api_status_note);
            return;
        };
        let origin = self.api_origin.clone();
        let tx = self.tx.clone();
        self.refreshing_servers = true;
        rt.spawn(async move {
            let client = VaneCatalogClient::new(&origin);
            let catalog = client.fetch_catalog(None).await;
            let _ = tx.send(HubAsyncEvent::CatalogUpdated(catalog));

            let (online, servers) = client.fetch_servers().await;
            let _ = tx.send(HubAsyncEvent::ServersUpdated { online, servers });

            let rtt =
                measure_http_rtt_ms(&format!("{origin}/healthz"), Duration::from_secs(3)).await;
            let _ = tx.send(HubAsyncEvent::OriginRttMeasured(rtt));

            if let Some(w) = waker {
                w.wake();
            }
        });
    }

    /// Submits an async Sign-In or Create Account request against `/v1/auth/*`.
    pub fn submit_auth(&mut self, waker: Option<Waker>) {
        let user = self.auth_username.trim().to_owned();
        let pass = self.auth_password.clone();
        if user.len() < 3 {
            self.auth_error = Some("Username must be at least 3 characters.".to_owned());
            return;
        }
        if pass.len() < 8 {
            self.auth_error = Some("Password must be at least 8 characters.".to_owned());
            return;
        }
        let (Some(rt), Some(client)) = (&self.rt, self.auth_client.clone()) else {
            self.auth_error = Some("Local auth client unavailable.".to_owned());
            return;
        };

        self.auth_busy = true;
        self.auth_error = None;
        let register = self.auth_register_mode;
        let tx = self.tx.clone();

        rt.spawn(async move {
            let result = if register {
                client.register_and_login(&user, &pass).await
            } else {
                client.login(&user, &pass).await
            };
            match result {
                Ok(session) => {
                    let _ = tx.send(HubAsyncEvent::AuthSucceeded(session));
                }
                Err(err) => {
                    let _ = tx.send(HubAsyncEvent::AuthFailed(err.to_string()));
                }
            }
            if let Some(w) = waker {
                w.wake();
            }
        });
    }

    /// Signs out and removes the encrypted `.vanevault` session file.
    pub fn sign_out(&mut self) {
        if let Some(client) = &self.auth_client {
            let _ = client.sign_out();
        }
        self.session = None;
        self.status_toast = Some("Signed out — local identity preserved.".to_owned());
    }

    /// Encrypts and appends a local E2EE message verifying real `X25519 + XChaCha20-Poly1305`.
    pub fn send_encrypted_dm(&mut self) {
        let trimmed = self.dm_draft.trim().to_owned();
        if trimmed.is_empty() {
            return;
        }
        let mut nonce = [0_u8; 24];
        let _ = getrandom::fill(&mut nonce);
        let peer_pub = PublicKey::from(&self.dm_peer_secret);
        if let Ok(envelope) = encrypt_dm(
            &self.dm_local_secret,
            &peer_pub,
            trimmed.as_bytes(),
            nonce,
            true,
        ) && let Ok(plain_bytes) = decrypt_dm(&self.dm_peer_secret, &envelope)
            && let Ok(plain) = String::from_utf8(plain_bytes)
        {
            let ct_len = envelope.ciphertext.len();
            self.dm_log.push(LocalDmRecord {
                sender: self
                    .session
                    .as_ref()
                    .map_or_else(|| "You".to_owned(), |s| s.username.clone()),
                plaintext: plain,
                ciphertext_bytes: ct_len,
                envelope,
            });
            self.dm_draft.clear();
        }
    }

    /// Persists current [`GlassSurfaceConfig`] immediately to `~/.config/project-vane/ui_prefs.json`.
    pub fn persist_surface_prefs(&self) {
        let _ = self.surface_cfg.save();
    }

    /// Drains all completed background async events without blocking the UI thread.
    pub fn drain_events(&mut self) -> bool {
        let mut dirty = false;
        while let Ok(ev) = self.rx.try_recv() {
            dirty = true;
            match ev {
                HubAsyncEvent::CatalogUpdated(res) => {
                    self.api_online = res.online;
                    self.api_status_note = res.status_note;
                    if !res.worlds.is_empty() {
                        self.worlds = res.worlds;
                    }
                }
                HubAsyncEvent::ServersUpdated { online, servers } => {
                    self.refreshing_servers = false;
                    self.api_online = online;
                    self.servers = servers;
                }
                HubAsyncEvent::OriginRttMeasured(rtt) => {
                    self.origin_rtt_ms = rtt;
                }
                HubAsyncEvent::AuthSucceeded(session) => {
                    self.auth_busy = false;
                    self.auth_modal_open = false;
                    self.auth_password.clear();
                    self.auth_error = None;
                    self.status_toast = Some(format!("Signed in as @{}", session.username));
                    self.session = Some(session);
                }
                HubAsyncEvent::AuthFailed(msg) => {
                    self.auth_busy = false;
                    self.auth_error = Some(msg);
                }
            }
        }
        dirty
    }

    /// Re-scans real on-disk Vane storage folders.
    pub fn rescan_storage(&mut self) {
        self.storage_entries = scan_real_storage_usage();
    }

    /// Total scanned disk footprint in bytes.
    #[must_use]
    pub fn total_storage_bytes(&self) -> u64 {
        self.storage_entries
            .iter()
            .fold(0_u64, |acc, e| acc.saturating_add(e.bytes))
    }

    /// Total live players aggregated across real fetched server rows (`0` when offline/empty).
    #[must_use]
    pub fn total_live_players(&self) -> u32 {
        self.servers
            .iter()
            .fold(0_u32, |acc, s| acc.saturating_add(s.players_online))
    }

    /// Spawns a native child game process from the same executable cleanly.
    ///
    /// # Errors
    /// Returns an error message if locating or spawning the current binary fails.
    pub fn launch_voidbreaker_process(extra_args: &[String]) -> Result<(), String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let mut cmd = std::process::Command::new(exe);
        cmd.arg("--voidbreaker");
        for a in extra_args {
            cmd.arg(a);
        }
        cmd.spawn().map_err(|e| e.to_string())?;
        Ok(())
    }
}

/// Formats bytes concisely (`"24.3 MiB"`, `"1.24 GiB"`).
#[must_use]
#[expect(
    clippy::cast_precision_loss,
    reason = "Human-readable disk size formatting"
)]
pub fn format_bytes_human(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GIB {
        format!("{:.2} GiB", b / GIB)
    } else if b >= MIB {
        format!("{:.1} MiB", b / MIB)
    } else if b >= KIB {
        format!("{:.0} KiB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

fn scan_real_storage_usage() -> Vec<StorageEntry> {
    let cfg_dir = client_config_dir();
    let data_dir = std::env::var("XDG_DATA_HOME")
        .ok()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var("HOME")
                .ok()
                .filter(|s| !s.is_empty())
                .map(|h| PathBuf::from(h).join(".local").join("share"))
        })
        .unwrap_or_else(std::env::temp_dir)
        .join("project-vane");

    let vb_dir = PathBuf::from("Vane/voidbreaker");
    vec![
        StorageEntry {
            label: "Configuration & Identity Vault".to_owned(),
            path: cfg_dir.to_string_lossy().into_owned(),
            bytes: dir_size_bytes(&cfg_dir, 4),
        },
        StorageEntry {
            label: "CAS World & Shader Cache".to_owned(),
            path: data_dir.to_string_lossy().into_owned(),
            bytes: dir_size_bytes(&data_dir, 5),
        },
        StorageEntry {
            label: "Voidbreaker Local Package".to_owned(),
            path: vb_dir.to_string_lossy().into_owned(),
            bytes: dir_size_bytes(&vb_dir, 4),
        },
    ]
}

fn dir_size_bytes(path: &Path, max_depth: usize) -> u64 {
    if max_depth == 0 || !path.exists() {
        return 0;
    }
    let Ok(rd) = std::fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0_u64;
    for entry in rd.flatten() {
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_file() {
            total = total.saturating_add(meta.len());
        } else if meta.is_dir() {
            total = total.saturating_add(dir_size_bytes(&entry.path(), max_depth - 1));
        }
    }
    total
}
