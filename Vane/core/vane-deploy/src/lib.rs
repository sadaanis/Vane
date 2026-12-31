//! Seamless 1-Click Server Deployment (`vane-deploy`, Phase 32).
//!
//! Generates hardened, reproducible deployment bundles for:
//! - Instant P2P Host (local embedded worker + `iroh` hole-punching).
//! - 1-Line Self-Host Linux VPS (`systemd`, `DynamicUser=yes`, `ProtectSystem=strict`, Ed25519 keys,
//!   `iroh` / `cloudflared` ingress, automatic listing on `vane.sadaani.com/servers`).
//! - Cloud/VPS templates (`Fly.io`, `Hetzner`, `DigitalOcean`, `Proxmox LXC/VM`).
//! - 2-second BLAKE3 delta updates and instant manifest rollback.

use serde::{Deserialize, Serialize};
use vane_protocol::AssetHash;

/// Supported 1-click deployment target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeployTarget {
    /// Local embedded worker with `iroh` hole-punching for instant play with friends.
    InstantP2pHost,
    /// Hardened native `systemd` unit pushed to any Linux VPS or home server.
    LinuxSystemdVps,
    /// `Fly.io` app machine config.
    FlyIo,
    /// `Hetzner` cloud-init VPS config.
    HetznerCloudInit,
    /// `DigitalOcean` cloud-init Droplet config.
    DigitalOceanCloudInit,
    /// `Proxmox` LXC/VM bootstrap script.
    ProxmoxLxc,
}

/// Complete server deployment specification emitted by the VANTAGE Deploy Drawer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeploySpec {
    /// Human-readable server title displayed on `vane.sadaani.com/servers`.
    pub server_name: String,
    /// Target hosting platform.
    pub target: DeployTarget,
    /// Publicly advertised region slug (e.g. `"eu-central"`, `"me-dubai"`).
    pub region: String,
    /// Target world manifest BLAKE3 hash.
    pub world_manifest_hash: AssetHash,
    /// Previous manifest hash for instant one-click rollback.
    pub rollback_manifest_hash: Option<AssetHash>,
    /// Maximum player slots.
    pub max_players: u32,
    /// Whether to advertise publicly on `https://vane.sadaani.com/servers`.
    pub list_publicly: bool,
    /// Optional `iroh-relay` URL (`https://relay.vane.sadaani.com`).
    pub relay_url: String,
}

/// Generated deployment artifact bundle ready for SSH/API push.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeployBundle {
    /// Target deployment mode.
    pub target: DeployTarget,
    /// Hardened config or template file contents.
    pub primary_config_name: String,
    /// Rendered config content (`systemd` unit, `fly.toml`, `cloud-init.yaml`, etc.).
    pub primary_config_content: String,
    /// Single-line bootstrap shell command (when applicable).
    pub bootstrap_command: String,
    /// Deterministic BLAKE3 digest of this deployment bundle.
    pub bundle_hash: AssetHash,
}

/// Renders a hardened, reproducible deployment bundle for `spec`.
pub fn generate_deploy_bundle(spec: &DeploySpec) -> DeployBundle {
    let (name, content, cmd) = match spec.target {
        DeployTarget::InstantP2pHost => (
            "p2p-host.json".to_owned(),
            serde_json::to_string_pretty(spec).unwrap_or_default(),
            format!(
                "vane-server-linux --p2p-host --world {} --relay {}",
                spec.world_manifest_hash, spec.relay_url
            ),
        ),
        DeployTarget::LinuxSystemdVps => (
            "vane-server.service".to_owned(),
            render_systemd_unit(spec),
            "sudo install -m 0644 vane-server.service /etc/systemd/system/vane-server.service && sudo systemctl enable --now vane-server".to_owned(),
        ),
        DeployTarget::FlyIo => (
            "fly.toml".to_owned(),
            format!(
                "app = \"vane-{}\"\nprimary_region = \"{}\"\n\n[env]\n  VANE_WORLD_HASH = \"{}\"\n  VANE_RELAY_URL = \"{}\"\n  VANE_MAX_PLAYERS = \"{}\"\n",
                slugify(&spec.server_name),
                spec.region,
                spec.world_manifest_hash,
                spec.relay_url,
                spec.max_players
            ),
            "flyctl deploy --config fly.toml".to_owned(),
        ),
        DeployTarget::HetznerCloudInit | DeployTarget::DigitalOceanCloudInit => (
            "cloud-init.yaml".to_owned(),
            format!(
                "#cloud-config\npackage_update: true\nwrite_files:\n  - path: /etc/systemd/system/vane-server.service\n    permissions: '0644'\n    content: |\n{}\nruncmd:\n  - systemctl enable --now vane-server\n",
                indent_lines(&render_systemd_unit(spec), 6)
            ),
            "cloud-init status --wait".to_owned(),
        ),
        DeployTarget::ProxmoxLxc => (
            "proxmox-lxc-bootstrap.sh".to_owned(),
            format!(
                "#!/usr/bin/env bash\nset -euo pipefail\ncat <<'EOF' > /etc/systemd/system/vane-server.service\n{}\nEOF\nsystemctl daemon-reload && systemctl enable --now vane-server\n",
                render_systemd_unit(spec)
            ),
            "bash proxmox-lxc-bootstrap.sh".to_owned(),
        ),
    };

    let bundle_hash = AssetHash::hash_bytes(content.as_bytes());
    DeployBundle {
        target: spec.target,
        primary_config_name: name,
        primary_config_content: content,
        bootstrap_command: cmd,
        bundle_hash,
    }
}

/// Switches a deployment back to its recorded `rollback_manifest_hash` if available.
pub fn rollback_deploy_spec(spec: &DeploySpec) -> Option<DeploySpec> {
    let prev = spec.rollback_manifest_hash?;
    Some(DeploySpec {
        world_manifest_hash: prev,
        rollback_manifest_hash: Some(spec.world_manifest_hash),
        ..spec.clone()
    })
}

fn render_systemd_unit(spec: &DeploySpec) -> String {
    let list_flag = if spec.list_publicly {
        " --list-public"
    } else {
        ""
    };
    format!(
        "[Unit]\nDescription=Project Vane Dedicated Server ({name})\nAfter=network-online.target\nWants=network-online.target\n\n[Service]\nType=simple\nDynamicUser=yes\nProtectSystem=strict\nProtectHome=yes\nPrivateTmp=yes\nNoNewPrivileges=yes\nMemoryMax=4G\nStateDirectory=vane-server\nExecStart=/usr/local/bin/vane-server-linux --world {hash} --region {region} --max-players {max_p} --relay {relay}{list_flag}\nRestart=always\nRestartSec=2\n\n[Install]\nWantedBy=multi-user.target\n",
        name = spec.server_name,
        hash = spec.world_manifest_hash,
        region = spec.region,
        max_p = spec.max_players,
        relay = spec.relay_url,
    )
}

fn slugify(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect()
}

fn indent_lines(text: &str, spaces: usize) -> String {
    let pad = " ".repeat(spaces);
    text.lines()
        .map(|l| format!("{pad}{l}"))
        .collect::<Vec<_>>()
        .join("\n")
}
