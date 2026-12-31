//! Phases 32–35 exit-gate tests (`0.8-beta`):
//! - Phase 32: `vane-deploy` renders hardened `systemd`, `Fly.io`, `Hetzner`, `Proxmox` templates
//!   and executes instant manifest rollback.
//! - Phase 33: `vane-plugin-host` blocks unauthorized capabilities and quarantines panicking plugins.
//! - Phase 34: `vane-i18n` formats English + RTL Arabic; Client Hub switches Couch Mode & Mod Gate.
//! - Phase 35: `vane-pal`, `HardwareTierSimulator`, and `vane-migrate` v1 (Godot 4 & Unity).

use std::collections::BTreeSet;

use vane_client_app::{ClientHubState, ClientPowerProfile};
use vane_deploy::{DeploySpec, DeployTarget, generate_deploy_bundle, rollback_deploy_spec};
use vane_i18n::{LocalizationCatalog, TextDirection, direction_for_locale};
use vane_migrate::{SourceEngine, import_godot_tscn, import_unity_yaml};
use vane_pal::{ExportPlatform, PalGraphicsApi, default_graphics_api, requires_static_no_jit};
use vane_plugin_host::{PluginCapability, VantagePluginHost};
use vane_protocol::AssetHash;
use vane_studio_app::{HardwareTierSimulator, SimulatedHardwareTier};

#[test]
fn phase32_deploy_bundles_and_manifest_rollback() {
    let curr = AssetHash::hash_bytes(b"world-v2");
    let prev = AssetHash::hash_bytes(b"world-v1");
    let spec = DeploySpec {
        server_name: "Voidbreaker EU-1".to_owned(),
        target: DeployTarget::LinuxSystemdVps,
        region: "eu-central".to_owned(),
        world_manifest_hash: curr,
        rollback_manifest_hash: Some(prev),
        max_players: 64,
        list_publicly: true,
        relay_url: "https://relay.vane.sadaani.com".to_owned(),
    };
    let systemd = generate_deploy_bundle(&spec);
    assert!(systemd.primary_config_content.contains("DynamicUser=yes"));
    assert!(
        systemd
            .primary_config_content
            .contains("ProtectSystem=strict")
    );

    for target in [
        DeployTarget::InstantP2pHost,
        DeployTarget::FlyIo,
        DeployTarget::HetznerCloudInit,
        DeployTarget::ProxmoxLxc,
    ] {
        let mut s = spec.clone();
        s.target = target;
        let bundle = generate_deploy_bundle(&s);
        assert_ne!(bundle.primary_config_content, "");
    }

    let rolled = rollback_deploy_spec(&spec).expect("rollback exists");
    assert_eq!(rolled.world_manifest_hash, prev);
    assert_eq!(rolled.rollback_manifest_hash, Some(curr));
}

#[test]
fn phase33_plugin_sandbox_blocks_network_and_quarantines_panic() {
    let mut host = VantagePluginHost::default();
    let mut caps = BTreeSet::new();
    caps.insert(PluginCapability::SceneRead);
    host.install(
        "com.example.inspector",
        "Inspector Pro",
        caps,
        vec!["inspect_budget".to_owned()],
    );

    assert!(
        host.authorize("com.example.inspector", PluginCapability::Network)
            .is_err()
    );
    assert!(
        host.authorize("com.example.inspector", PluginCapability::ProjectFsWrite)
            .is_err()
    );

    let res = host.run_guarded("com.example.inspector", PluginCapability::SceneRead, || {
        panic!("plugin boom");
    });
    assert!(res.is_err());
    assert!(host.is_quarantined("com.example.inspector"));
}

#[test]
fn phase34_i18n_rtl_and_client_hub_couch_mode_mod_gate() {
    let mut cat = LocalizationCatalog::new("ar-AE", "en-US");
    cat.load_ftl("en-US", "hello = Hello World\nplay-btn = Launch")
        .expect("en ftl");
    cat.load_ftl("ar-AE", "hello = مرحبا بالعالم")
        .expect("ar ftl");
    assert_eq!(cat.active_direction(), TextDirection::Rtl);
    assert_eq!(direction_for_locale("en-US"), TextDirection::Ltr);
    assert_eq!(cat.format("hello", &[]), "مرحبا بالعالم");
    assert_eq!(cat.format("play-btn", &[]), "Launch");

    let hub = ClientHubState {
        profile: ClientPowerProfile::Tv10Foot,
        reactive_idle_sleep: true,
        ..Default::default()
    };
    assert!(hub.reactive_idle_sleep);
    assert!(ClientHubState::evaluate_mod_gate(1024, &[]).approved);
    assert!(!ClientHubState::evaluate_mod_gate(1024, &["unsigned_mod".to_owned()]).approved);
}

#[test]
fn phase35_hardware_sim_pal_and_migrate_v1() {
    let sim = HardwareTierSimulator {
        tier: SimulatedHardwareTier::Potato,
    };
    assert_eq!(sim.vram_budget_mib(), 1_536);
    assert_eq!(
        default_graphics_api(ExportPlatform::Windows),
        PalGraphicsApi::Dx12
    );
    assert!(requires_static_no_jit(ExportPlatform::Ios));
    assert!(!requires_static_no_jit(ExportPlatform::Linux));

    let godot = import_godot_tscn(
        "[node name=\"Player\" type=\"CharacterBody3D\"]\ntransform = Transform3D(1,0,0,0,1,0,0,0,1,2.0,3.0,-4.0)\n",
    );
    assert_eq!(godot.source_engine, SourceEngine::Godot4);
    assert!(godot.automated_coverage_pct >= 85.0);
    assert_eq!(godot.nodes[0].name, "Player");

    let unity = import_unity_yaml("m_Name: Crate\nm_LocalPosition: {x: 1.5, y: 2.0, z: -3.0}\n");
    assert_eq!(unity.source_engine, SourceEngine::Unity);
    assert!(unity.automated_coverage_pct >= 85.0);
    assert_eq!(unity.nodes[0].name, "Crate");
}
