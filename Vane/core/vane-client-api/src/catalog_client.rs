//! Live World Catalog & Server Directory client with honest offline local-manifest fallback.
//!
//! Never fabricates player counts, pings, or phantom servers when `vane.sadaani.com` is unreachable.

use std::path::Path;
use std::time::Duration;

use reqwest::Client;
use serde::{Deserialize, Serialize};

/// Canonical endpoint URLs derived from a single Control Plane origin.
#[derive(Debug, Clone)]
pub struct ControlPlaneEndpoints {
    /// Base origin (e.g. `https://vane.sadaani.com` or `http://127.0.0.1:8787`).
    pub origin: String,
}

impl ControlPlaneEndpoints {
    /// Builds endpoints rooted at `origin`.
    #[must_use]
    pub fn new(origin: impl Into<String>) -> Self {
        Self {
            origin: origin.into().trim_end_matches('/').to_owned(),
        }
    }

    /// World catalog endpoint URL.
    #[must_use]
    pub fn catalog_url(&self) -> String {
        format!("{}/v1/worlds/catalog", self.origin)
    }

    /// World detail endpoint URL.
    #[must_use]
    pub fn world_detail_url(&self, world_id: &str) -> String {
        format!("{}/v1/worlds/{world_id}", self.origin)
    }

    /// Live server directory endpoint URL.
    #[must_use]
    pub fn directory_url(&self) -> String {
        format!("{}/v1/servers/directory", self.origin)
    }

    /// Resolves a relative `/media/...` URL against the active origin.
    #[must_use]
    pub fn resolve_media_url(&self, raw: &str) -> String {
        if raw.starts_with("http://") || raw.starts_with("https://") {
            raw.to_owned()
        } else if raw.starts_with('/') {
            format!("{}{raw}", self.origin)
        } else {
            format!("{}/{raw}", self.origin)
        }
    }
}

/// Media asset bound to a catalog world.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldMediaAsset {
    /// Relative or absolute image URL.
    pub url: String,
    /// Human-readable caption.
    pub caption: String,
    /// Pixel width.
    pub width: u32,
    /// Pixel height.
    pub height: u32,
    /// `"hero" | "thumb" | "screenshot"`.
    pub kind: String,
}

/// Live catalog row enriched by Control Plane heartbeats (`0` when offline).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveWorldEntry {
    /// Stable world identifier.
    pub world_id: String,
    /// URL slug.
    pub slug: String,
    /// Display title.
    pub title: String,
    /// One-line hook.
    pub tagline: String,
    /// Full description.
    pub description: String,
    /// Creator display name.
    pub creator_name: String,
    /// Verified creator flag.
    #[serde(default)]
    pub creator_verified: bool,
    /// Primary genre.
    pub genre: String,
    /// Tags.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Semantic version.
    pub version: String,
    /// License identifier.
    pub license: String,
    /// Supported native platforms.
    #[serde(default)]
    pub supported_platforms: Vec<String>,
    /// Download size in MiB.
    #[serde(default)]
    pub download_size_mb: u32,
    /// Spawn cell size in MiB.
    #[serde(default)]
    pub spawn_size_mb: u32,
    /// Featured hero flag.
    #[serde(default)]
    pub featured: bool,
    /// Hero banner URL/path.
    #[serde(default)]
    pub hero_url: Option<String>,
    /// Card thumbnail URL/path.
    #[serde(default)]
    pub thumb_url: Option<String>,
    /// Gallery screenshots.
    #[serde(default)]
    pub screenshots: Vec<WorldMediaAsset>,
    /// Key control hints.
    #[serde(default)]
    pub controls_summary: Vec<String>,
    /// Latest release notes.
    #[serde(default)]
    pub release_notes: String,
    /// Live active server count (`0` if offline or no heartbeats).
    #[serde(default)]
    pub active_servers: u32,
    /// Live online player count (`0` if offline or no heartbeats).
    #[serde(default)]
    pub players_online: u32,
    /// Best live server `EndpointId`, if available.
    #[serde(default)]
    pub best_server_endpoint: Option<String>,
}

/// Live server entry returned by `/v1/servers/directory` or `/v1/worlds/{id}`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveServerRow {
    /// Server `iroh` `EndpointId`.
    pub endpoint_id: String,
    /// Hosted `world_id`.
    pub world_id: String,
    /// Server title.
    pub title: String,
    /// Region string (`"EU-West"`).
    pub region: String,
    /// Live players connected.
    pub players_online: u32,
    /// Maximum capacity.
    pub max_players: u32,
    /// Tags.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Streaming source (`"r2"`, `"swarm"`, `"host"`).
    #[serde(default)]
    pub stream_mode: String,
    /// Optional relay URL.
    #[serde(default)]
    pub relay_url: Option<String>,
    /// Official verification flag.
    #[serde(default)]
    pub verified: bool,
    /// Client-measured RTT in milliseconds (`None` until actually measured).
    #[serde(skip)]
    pub measured_ping_ms: Option<u32>,
}

/// World detail payload including live server list.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveWorldDetail {
    /// World metadata and aggregate counts.
    pub world: LiveWorldEntry,
    /// Matching active servers.
    pub servers: Vec<LiveServerRow>,
}

#[derive(Debug, Deserialize)]
struct CatalogApiEnvelope {
    worlds: Vec<LiveWorldEntry>,
}

#[derive(Debug, Deserialize)]
struct DirectoryApiEnvelope {
    servers: Vec<LiveServerRow>,
}

/// Outcome of fetching the catalog: distinguishes live Control Plane data from offline solo mode.
#[derive(Debug, Clone)]
pub struct CatalogFetchResult {
    /// `true` when fetched live from the Control Plane API.
    pub online: bool,
    /// Honest status note displayed in UI when offline or empty.
    pub status_note: String,
    /// World rows (never contains fake player/server counts).
    pub worlds: Vec<LiveWorldEntry>,
}

/// Async client fetching live catalog and server rows with honest offline fallback.
#[derive(Debug, Clone)]
pub struct VaneCatalogClient {
    endpoints: ControlPlaneEndpoints,
    http: Client,
}

impl VaneCatalogClient {
    /// Constructs a catalog client pointing at `origin`.
    #[must_use]
    pub fn new(origin: impl Into<String>) -> Self {
        let http = Client::builder()
            .timeout(Duration::from_secs(6))
            .build()
            .unwrap_or_else(|_| Client::new());
        Self {
            endpoints: ControlPlaneEndpoints::new(origin),
            http,
        }
    }

    /// Returns endpoint URLs used by this client.
    #[must_use]
    pub const fn endpoints(&self) -> &ControlPlaneEndpoints {
        &self.endpoints
    }

    /// Fetches `/v1/worlds/catalog`, falling back strictly to honest local installed metadata
    /// (`active_servers: 0`, `players_online: 0`) if the Control Plane is unreachable.
    pub async fn fetch_catalog(&self, query: Option<&str>) -> CatalogFetchResult {
        let mut url = self.endpoints.catalog_url();
        if let Some(q) = query.map(str::trim).filter(|s| !s.is_empty()) {
            let encoded = percent_encode_query(q);
            url.push_str("?q=");
            url.push_str(&encoded);
        }

        match self.http.get(&url).send().await {
            Ok(resp) if resp.status().is_success() => {
                if let Ok(text) = resp.text().await
                    && let Ok(env) = serde_json::from_str::<CatalogApiEnvelope>(&text)
                {
                    let note = if env.worlds.is_empty() {
                        "No published worlds match your filter.".to_owned()
                    } else {
                        format!("Connected to {}", self.endpoints.origin)
                    };
                    return CatalogFetchResult {
                        online: true,
                        status_note: note,
                        worlds: env.worlds,
                    };
                }
                CatalogFetchResult {
                    online: false,
                    status_note: "Catalog returned invalid JSON — showing local installed worlds."
                        .to_owned(),
                    worlds: local_installed_fallback_worlds(),
                }
            }
            Ok(resp) => CatalogFetchResult {
                online: false,
                status_note: format!(
                    "Control plane returned HTTP {} — offline solo mode ready.",
                    resp.status().as_u16()
                ),
                worlds: local_installed_fallback_worlds(),
            },
            Err(_) => CatalogFetchResult {
                online: false,
                status_note: "Offline / Solo Ready — could not reach Control Plane.".to_owned(),
                worlds: local_installed_fallback_worlds(),
            },
        }
    }

    /// Fetches `/v1/worlds/{world_id}`. Returns `None` if unreachable or not found.
    pub async fn fetch_world_detail(&self, world_id: &str) -> Option<LiveWorldDetail> {
        let resp = self
            .http
            .get(self.endpoints.world_detail_url(world_id))
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let text = resp.text().await.ok()?;
        serde_json::from_str(&text).ok()
    }

    /// Fetches live servers from `/v1/servers/directory`. Returns `(online, servers)`.
    pub async fn fetch_servers(&self) -> (bool, Vec<LiveServerRow>) {
        match self.http.get(self.endpoints.directory_url()).send().await {
            Ok(resp) if resp.status().is_success() => {
                if let Ok(text) = resp.text().await
                    && let Ok(env) = serde_json::from_str::<DirectoryApiEnvelope>(&text)
                {
                    return (true, env.servers);
                }
                (false, Vec::new())
            }
            _ => (false, Vec::new()),
        }
    }
}

/// Returns honest locally available world metadata (zero fake player/server counts).
#[must_use]
pub fn local_installed_fallback_worlds() -> Vec<LiveWorldEntry> {
    let media_dir = Path::new("Vane/voidbreaker/assets/media");
    let local_img = |name: &str| {
        let p = media_dir.join(name);
        if p.is_file() {
            Some(p.to_string_lossy().into_owned())
        } else {
            None
        }
    };

    let mut screenshots = Vec::new();
    for (file, caption) in [
        (
            "shot_orbit.png",
            "Concord Dreadnought and shielded starfighter in orbit",
        ),
        (
            "shot_surface.png",
            "Low-altitude atmospheric flight over Kharos Prime",
        ),
        (
            "shot_cockpit.png",
            "Live 3D cockpit with flight instruments",
        ),
        ("shot_interior.png", "Walkable pressurized ship cabin"),
        (
            "shot_blackhole.png",
            "Schwarzschild black hole singularity approach",
        ),
        (
            "shot_mech.png",
            "Planetary recon rover and spider-tank mech encounter",
        ),
    ] {
        if let Some(path) = local_img(file) {
            screenshots.push(WorldMediaAsset {
                url: path,
                caption: caption.to_owned(),
                width: 1920,
                height: 1080,
                kind: "screenshot".to_owned(),
            });
        }
    }

    vec![LiveWorldEntry {
        world_id: "voidbreaker".to_owned(),
        slug: "voidbreaker".to_owned(),
        title: "Vane: Voidbreaker".to_owned(),
        tagline: "Zero-load orbital flight, planetary entry, and EVA starship combat.".to_owned(),
        description: "Pilot modular starships seamlessly from deep space down through volumetric atmosphere into canyon-scarred procedural planets. Walk inside your pressurized cabin, trigger airlock decompression, and lock mag-boots onto derelict hulls in full 6-DoF multiplayer with deterministic 60 Hz oxijolt physics and Steam Audio acoustics."
            .to_owned(),
        creator_name: "Vane Official".to_owned(),
        creator_verified: true,
        genre: "Space Combat".to_owned(),
        tags: vec![
            "Pre-Alpha".to_owned(),
            "6-DoF".to_owned(),
            "Procedural Planets".to_owned(),
            "EVA".to_owned(),
        ],
        version: "0.09-pre-alpha".to_owned(),
        license: "MIT OR Apache-2.0".to_owned(),
        supported_platforms: vec!["linux-x86_64".to_owned(), "windows-x86_64".to_owned()],
        download_size_mb: 185,
        spawn_size_mb: 24,
        featured: true,
        hero_url: local_img("hero_banner.png"),
        thumb_url: local_img("thumb_card.png"),
        screenshots,
        controls_summary: vec![
            "WASD / Q / E — 6-DoF Thrusters & Roll".to_owned(),
            "Mouse / Right Stick — Pitch & Yaw".to_owned(),
            "Z — Toggle Flight Assist (Coupled / Newtonian)".to_owned(),
            "F — Stand Up / Pilot Seat / Airlock Interact".to_owned(),
            "Shift+Tab — Vane Liquid Glass Overlay".to_owned(),
        ],
        release_notes: "Pre-Alpha build (v0.09) — core flight, seamless planetary entry, and 60 Hz rollback multiplayer."
            .to_owned(),
        active_servers: 0,
        players_online: 0,
        best_server_endpoint: None,
    }]
}

fn percent_encode_query(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else if b == b' ' {
            out.push('+');
        } else {
            out.push('%');
            let hi = b >> 4;
            let lo = b & 0x0f;
            out.push(char::from(if hi < 10 { b'0' + hi } else { b'A' + hi - 10 }));
            out.push(char::from(if lo < 10 { b'0' + lo } else { b'A' + lo - 10 }));
        }
    }
    out
}
