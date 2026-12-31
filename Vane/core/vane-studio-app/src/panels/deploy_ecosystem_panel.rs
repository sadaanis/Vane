//! Deployment (`vane-deploy`), Sandboxed VANTAGE Plugins (`vane-plugin-host`), Migration Wizard
//! (`vane-migrate`: Godot `.tscn` / Unity `.yaml` -> `VaneBit`), and Standalone Export checklist.

use std::collections::BTreeSet;

use bevy::prelude::*;
use bevy_egui::egui;
use vane_deploy::{DeploySpec, DeployTarget, generate_deploy_bundle};
use vane_migrate::{import_godot_tscn, import_unity_yaml};
use vane_plugin_host::{PluginCapability, VantagePluginHost};
use vane_protocol::AssetHash;
use vane_ui_theme::tokens;

/// Live Deploy, Plugins & Migration Wizard state.
#[derive(Resource, Debug, Clone)]
pub struct DeployEcosystemPanelState {
    /// Target hosting mode (`0` P2P, `1` Linux systemd, `2` Fly.io, `3` Hetzner, `4` Proxmox LXC).
    pub deploy_target_idx: usize,
    /// Server title advertised in directory.
    pub server_name: String,
    /// Region slug.
    pub region: String,
    /// Generated bundle command preview.
    pub deploy_cmd_preview: String,
    /// Source engine import input text.
    pub migrate_input: String,
    /// `0` Godot `.tscn`, `1` Unity `.yaml`.
    pub migrate_src_idx: usize,
    /// Last migration report summary.
    pub migrate_summary: String,
    /// Installed plugin count.
    pub installed_plugins: usize,
    /// Status message from the last plugin sandbox check.
    pub plugin_status: String,
}

impl Default for DeployEcosystemPanelState {
    fn default() -> Self {
        Self {
            deploy_target_idx: 1,
            server_name: "My Vane World".to_owned(),
            region: "eu-central".to_owned(),
            deploy_cmd_preview: "Click Generate Deploy Bundle to preview command & config."
                .to_owned(),
            migrate_input: "[node name=\"Door\" type=\"Node3D\"]\n".to_owned(),
            migrate_src_idx: 0,
            migrate_summary: "Paste Godot 4 .tscn or Unity YAML and click Import.".to_owned(),
            installed_plugins: 0,
            plugin_status: "No plugins loaded — network capability disabled by default.".to_owned(),
        }
    }
}

/// Renders the Deploy, Plugin Host & Migration Wizard panel.
#[allow(clippy::too_many_lines)]
pub fn render_deploy_ecosystem_panel(ui: &mut egui::Ui, state: &mut DeployEcosystemPanelState) {
    ui.label(
        egui::RichText::new("Deploy, Plugins & Cross-Engine Migration")
            .strong()
            .color(tokens::COLOR_ACCENT_PRIMARY),
    );
    ui.separator();

    ui.label(egui::RichText::new("1-Click Server Deployment (vane-deploy)").strong());
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut state.deploy_target_idx, 0, "Instant P2P");
        ui.selectable_value(&mut state.deploy_target_idx, 1, "Linux systemd");
        ui.selectable_value(&mut state.deploy_target_idx, 2, "Fly.io");
        ui.selectable_value(&mut state.deploy_target_idx, 3, "Hetzner");
        ui.selectable_value(&mut state.deploy_target_idx, 4, "Proxmox LXC");
    });
    ui.horizontal(|ui| {
        ui.label("Server Name:");
        ui.text_edit_singleline(&mut state.server_name);
        ui.label("Region:");
        ui.text_edit_singleline(&mut state.region);
    });
    if ui.button("Generate Deploy Bundle").clicked() {
        let target = match state.deploy_target_idx {
            0 => DeployTarget::InstantP2pHost,
            2 => DeployTarget::FlyIo,
            3 => DeployTarget::HetznerCloudInit,
            4 => DeployTarget::ProxmoxLxc,
            _ => DeployTarget::LinuxSystemdVps,
        };
        let spec = DeploySpec {
            server_name: state.server_name.clone(),
            target,
            region: state.region.clone(),
            world_manifest_hash: AssetHash::hash_bytes(b"vantage-workspace"),
            rollback_manifest_hash: None,
            max_players: 32,
            list_publicly: true,
            relay_url: "https://relay.vane.sadaani.com".to_owned(),
        };
        let bundle = generate_deploy_bundle(&spec);
        state.deploy_cmd_preview = format!(
            "{}: {}",
            bundle.primary_config_name, bundle.bootstrap_command
        );
    }
    ui.monospace(&state.deploy_cmd_preview);

    ui.separator();
    ui.label(egui::RichText::new("Migration Wizard (Godot 4 / Unity -> VaneBit)").strong());
    ui.horizontal(|ui| {
        ui.selectable_value(&mut state.migrate_src_idx, 0, "Godot .tscn");
        ui.selectable_value(&mut state.migrate_src_idx, 1, "Unity .yaml");
    });
    ui.add(
        egui::TextEdit::multiline(&mut state.migrate_input)
            .code_editor()
            .desired_rows(4)
            .desired_width(f32::INFINITY),
    );
    if ui.button("Run Import Analysis").clicked() {
        let report = if state.migrate_src_idx == 1 {
            import_unity_yaml(&state.migrate_input)
        } else {
            import_godot_tscn(&state.migrate_input)
        };
        state.migrate_summary = format!(
            "Imported {} node(s), {} warning(s).",
            report.nodes.len(),
            report.warnings.len()
        );
    }
    ui.label(egui::RichText::new(&state.migrate_summary).color(tokens::COLOR_TEXT_MUTED));

    ui.separator();
    ui.label(format!(
        "Sandboxed VANTAGE Plugins (vane:editor@0.5.0): {} installed",
        state.installed_plugins
    ));
    if ui.button("Run Plugin Capability Self-Test").clicked() {
        let mut host = VantagePluginHost::default();
        let caps = BTreeSet::from([PluginCapability::SceneRead]);
        host.install(
            "com.sadaani.sample-inspector",
            "Sample Inspector",
            caps,
            vec!["Sample: Count Nodes".to_owned()],
        );
        state.installed_plugins = 1;
        let read_ok = host
            .run_guarded(
                "com.sadaani.sample-inspector",
                PluginCapability::SceneRead,
                || "scene:read authorized",
            )
            .is_ok();
        let net_denied = host
            .authorize("com.sadaani.sample-inspector", PluginCapability::Network)
            .is_err();
        state.plugin_status = format!(
            "scene:read={} · network denied by default={}",
            if read_ok { "OK" } else { "FAIL" },
            if net_denied { "YES" } else { "NO" }
        );
    }
    ui.label(egui::RichText::new(&state.plugin_status).color(tokens::COLOR_TEXT_MUTED));
}
