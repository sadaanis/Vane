//! Long-running native Dedicated Server daemon (`--serve`).
//!
//! Binds a real `iroh 1.6` QUIC endpoint, persists its 0600 Ed25519 signing identity, and submits
//! signed `ServerHeartbeatPayload` heartbeats to the Control Plane directory (`POST /v1/servers/heartbeat`)
//! until `SIGINT` / `SIGTERM`.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ed25519_dalek::SigningKey;
use iroh::endpoint::{Endpoint, presets};
use tracing::{info, warn};
use vane_protocol::{decode_hex_32, encode_hex};

use crate::heartbeat::{HeartbeatConfig, OFFICIAL_CONTROL_PLANE_URL, ServerHeartbeatClient};

/// Default maximum players allowed on one dedicated server instance before auto-scaling spawns
/// a fresh instance.
pub const DEFAULT_MAX_PLAYERS_PER_SERVER: u32 = 100;

/// CLI configuration for the long-running dedicated server daemon (`--serve`).
#[derive(Debug, Clone)]
pub struct ServerDaemonConfig {
    /// Whether `--serve` daemon mode was requested.
    pub serve: bool,
    /// Hosted world ID (default `"voidbreaker"`).
    pub world_id: String,
    /// Human-readable server title.
    pub title: String,
    /// Geographic region code.
    pub region: String,
    /// Maximum players supported on this server instance (default `100`).
    pub max_players: u32,
    /// Control Plane HTTP base URL.
    pub control_plane_url: String,
    /// Optional path to a persisted 0600 hex Ed25519 signing key file.
    pub key_file: Option<PathBuf>,
    /// Searchable tags advertised in the server directory.
    pub tags: Vec<String>,
    /// Whether Biscuit token auth is enforced (`false` when `--no-auth`).
    pub requires_biscuit_auth: bool,
    /// Heartbeat submission interval in seconds (default `25 s`, TTL is `90 s`).
    pub heartbeat_secs: u64,
}

impl Default for ServerDaemonConfig {
    fn default() -> Self {
        Self {
            serve: false,
            world_id: "voidbreaker".to_owned(),
            title: "Vane: Voidbreaker [Pre-Alpha]".to_owned(),
            region: "me-central".to_owned(),
            max_players: DEFAULT_MAX_PLAYERS_PER_SERVER,
            control_plane_url: OFFICIAL_CONTROL_PLANE_URL.to_owned(),
            key_file: None,
            tags: vec![
                "pre-alpha".to_owned(),
                "official".to_owned(),
                "6-dof".to_owned(),
            ],
            requires_biscuit_auth: true,
            heartbeat_secs: 25,
        }
    }
}

/// Parses `--serve`, `--world`, `--title`, `--region`, `--max-players`, `--control-plane`,
/// `--key-file`, `--tag`, `--no-auth`, and `--heartbeat-secs` CLI arguments.
#[must_use]
pub fn parse_server_cli_args(args: &[String]) -> ServerDaemonConfig {
    let mut cfg = ServerDaemonConfig::default();
    let mut explicit_tags = Vec::new();
    let mut iter = args.iter().skip(1);
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--serve" => cfg.serve = true,
            "--no-auth" => cfg.requires_biscuit_auth = false,
            "--world" => {
                if let Some(v) = iter.next() {
                    cfg.world_id.clone_from(v);
                }
            }
            "--title" => {
                if let Some(v) = iter.next() {
                    cfg.title.clone_from(v);
                }
            }
            "--region" => {
                if let Some(v) = iter.next() {
                    cfg.region.clone_from(v);
                }
            }
            "--max-players" => {
                if let Some(v) = iter.next()
                    && let Ok(parsed) = v.parse::<u32>()
                {
                    cfg.max_players = parsed.max(1);
                }
            }
            "--control-plane" => {
                if let Some(v) = iter.next() {
                    cfg.control_plane_url.clone_from(v);
                }
            }
            "--key-file" => {
                if let Some(v) = iter.next() {
                    cfg.key_file = Some(PathBuf::from(v));
                }
            }
            "--tag" => {
                if let Some(v) = iter.next() {
                    explicit_tags.push(v.clone());
                }
            }
            "--heartbeat-secs" => {
                if let Some(v) = iter.next()
                    && let Ok(parsed) = v.parse::<u64>()
                {
                    cfg.heartbeat_secs = parsed.clamp(5, 60);
                }
            }
            _ => {}
        }
    }
    if !explicit_tags.is_empty() {
        cfg.tags = explicit_tags;
    }
    cfg
}

/// Loads an Ed25519 signing key from `path` (64 hex chars), or generates and writes one with `0600`
/// permissions on Unix.
///
/// # Errors
/// Returns an error if key I/O or CSPRNG generation fails.
pub fn load_or_create_server_key(path: Option<&Path>) -> anyhow::Result<SigningKey> {
    if let Some(p) = path
        && p.exists()
    {
        let raw = fs::read_to_string(p)?;
        let trimmed = raw.trim();
        let bytes = decode_hex_32(trimmed)
            .map_err(|e| anyhow::anyhow!("invalid server key hex in {}: {e}", p.display()))?;
        return Ok(SigningKey::from_bytes(&bytes));
    }

    let mut seed = [0_u8; 32];
    getrandom::fill(&mut seed)
        .map_err(|e| anyhow::anyhow!("failed generating server signing key: {e}"))?;
    let key = SigningKey::from_bytes(&seed);

    if let Some(p) = path {
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent)?;
        }
        let hex = encode_hex(&seed);
        fs::write(p, hex)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(p, fs::Permissions::from_mode(0o600));
        }
    }

    Ok(key)
}

/// Starts the dedicated server daemon loop until `SIGINT` / `SIGTERM`.
///
/// # Errors
/// Returns an error if key initialization, Tokio runtime creation, or `iroh` binding fails.
pub fn run_dedicated_server_daemon(cfg: &ServerDaemonConfig) -> anyhow::Result<()> {
    let signing_key = load_or_create_server_key(cfg.key_file.as_deref())?;
    let hb_client = ServerHeartbeatClient::new(
        HeartbeatConfig {
            control_plane_url: cfg.control_plane_url.clone(),
            world_id: cfg.world_id.clone(),
            title: cfg.title.clone(),
            region: cfg.region.clone(),
            tags: cfg.tags.clone(),
            max_players: cfg.max_players,
            requires_biscuit_auth: cfg.requires_biscuit_auth,
        },
        signing_key.clone(),
    )
    .map_err(|e| anyhow::anyhow!("failed initializing heartbeat client: {e}"))?;

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;

    let endpoint_hex = hb_client.endpoint_id_hex();
    let heartbeat_interval = Duration::from_secs(cfg.heartbeat_secs.clamp(5, 60));

    rt.block_on(async move {
        let iroh_secret = iroh::SecretKey::from_bytes(&signing_key.to_bytes());
        let endpoint = Endpoint::builder(presets::Minimal)
            .secret_key(iroh_secret)
            .alpns(vec![b"vane/game/0.1".to_vec()])
            .bind()
            .await
            .map_err(|e| anyhow::anyhow!("failed binding iroh QUIC endpoint: {e}"))?;

        info!(
            endpoint_id = %endpoint_hex,
            iroh_id = %endpoint.id(),
            world = %cfg.world_id,
            title = %cfg.title,
            region = %cfg.region,
            max_players = cfg.max_players,
            control_plane = %cfg.control_plane_url,
            "Vane Dedicated Server daemon listening"
        );

        let mut ticker = tokio::time::interval(heartbeat_interval);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            tokio::select! {
                _ = ticker.tick() => {
                    if let Err(err) = hb_client.send_heartbeat(0).await {
                        warn!(error = %err, "Failed posting server heartbeat");
                    }
                }
                () = shutdown_signal() => {
                    info!(title = %cfg.title, "Shutdown signal received; stopping dedicated server");
                    break;
                }
            }
        }

        endpoint.close().await;
        Ok(())
    })
}

async fn shutdown_signal() {
    #[cfg(unix)]
    {
        if let Ok(mut term) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = term.recv() => {}
            }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}
