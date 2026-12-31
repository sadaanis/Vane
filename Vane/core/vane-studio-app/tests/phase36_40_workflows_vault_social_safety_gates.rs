//! Phases 36–40 exit-gate tests (`0.85–0.9-beta`):
//! - Phase 36: X-Ray auto-fixers, `<= 40 KB` Repro Capsule, Ghost-Play swarm, Feel Pad, Snap Sockets.
//! - Phase 37: `.vanevault` `XChaCha20-Poly1305` + `Argon2id` round-trip & tamper rejection + Storage GC.
//! - Phase 38: Causal Debugger, Replay Director, Architect grid, E2EE DMs, Squads, Shift+Tab Overlay.
//! - Phase 39–40: `< 100 ms` Panic Worker Kill & full 6-pillar release audit.

use glam::Vec3;
use vane_architect::draw_to_build_wall;
use vane_causal_debug::CausalTraceLog;
use vane_client_app::{ClientOverlayState, ClientStorageManager, execute_panic_worker_kill};
use vane_feel::{FeelPreset, rank_omni_commands, try_snap_to_socket};
use vane_replay::{PhotoModeCamera, ReplayDirectorState};
use vane_repro::{
    MAX_REPRO_CAPSULE_BYTES, ReproCapsule, ReproInputTick, generate_ghost_swarm_inputs,
};
use vane_social::{PartySquad, RichPresence, SocialGraph, decrypt_dm, encrypt_dm};
use vane_studio_app::run_baseline_release_audit;
use vane_vault::{open_vault, seal_vault};
use vane_xray::{EntityCostSample, GhostDiffDelta, analyze_and_suggest_fixes};
use x25519_dalek::{PublicKey, StaticSecret};

#[test]
fn phase36_xray_repro_capsule_and_feel_pad() {
    let samples = [EntityCostSample {
        entity_id: 7,
        name: "HeavyCarrier".to_owned(),
        triangle_count: 120_000,
        net_bytes_per_tick: 512,
        has_lod_chain: false,
        script_path: Some("ships/carrier.vbt".to_owned()),
    }];
    let fixes = analyze_and_suggest_fixes(&samples);
    assert_eq!(fixes.len(), 2);

    let ghost = GhostDiffDelta {
        entity_id: 7,
        base_pos: Vec3::ZERO,
        head_pos: Vec3::new(3.0, 4.0, 0.0),
    };
    assert!((ghost.displacement_m() - 5.0).abs() < 1e-4);

    let capsule = ReproCapsule {
        seed: 1337,
        world_hash: "abc123".to_owned(),
        inputs: (0..200)
            .map(|t| ReproInputTick {
                tick: t,
                input_bytes: vec![1, 0, 2, 0],
            })
            .collect(),
        expected_final_hash: "deadbeef".to_owned(),
    };
    let packed = capsule.pack_compressed().expect("pack capsule");
    assert!(packed.len() <= MAX_REPRO_CAPSULE_BYTES);
    assert!(capsule.deep_link_uri(&packed).starts_with("vane://repro/"));
    assert_eq!(
        ReproCapsule::unpack_compressed(&packed).expect("unpack"),
        capsule
    );
    assert_eq!(generate_ghost_swarm_inputs(7, 4, 16).len(), 4);

    let preset = FeelPreset::default();
    assert!(preset.hitstop_ms > 0.0);
    assert_eq!(
        try_snap_to_socket(Vec3::new(0.2, 0.0, 0.0), &[Vec3::ZERO, Vec3::X * 5.0], 0.5),
        Some(Vec3::ZERO)
    );
    let cmds = ["Bake GI", "Open Audio Mixer", "Deploy Server"];
    assert_eq!(rank_omni_commands("deploy", &cmds), vec!["Deploy Server"]);
}

#[test]
fn phase37_vanevault_encryption_and_storage_dedup_gc() {
    let secret = b"offline save state: level 9 sector omega";
    let salt = [7_u8; 16];
    let nonce = [3_u8; 24];
    let sealed = seal_vault(secret, b"correct horse", salt, nonce).expect("seal");
    assert!(!sealed.windows(6).any(|w| w == b"sector"));
    assert!(open_vault(&sealed, b"wrong pass").is_err());
    let opened = open_vault(&sealed, b"correct horse").expect("open");
    assert_eq!(opened, secret);

    let mut storage = ClientStorageManager::default();
    storage.install_world_chunks(&[("aaa", 100), ("bbb", 200)]);
    storage.install_world_chunks(&[("aaa", 100), ("ccc", 300)]);
    assert_eq!(storage.total_unique_bytes(), 600);
    assert_eq!(storage.uninstall_world_chunks(&["aaa", "ccc"]), 300);
    assert_eq!(storage.total_unique_bytes(), 300);
}

#[test]
fn phase38_40_causal_replay_architect_e2ee_social_overlay_and_audit() {
    let mut trace = CausalTraceLog::default();
    let e1 = trace.record(None, 10, 1, "fire", "player.vbt:12");
    let e2 = trace.record(Some(e1), 12, 2, "hp", "missile_hit");
    let chain = trace.explain_chain(e2);
    assert_eq!(chain.len(), 2);
    assert_eq!(chain[0].source_label, "player.vbt:12");

    let mut replay = ReplayDirectorState {
        current_tick: 0,
        total_ticks: 600,
        speed: 0.5,
    };
    replay.seek(999);
    assert_eq!(replay.current_tick, 600);
    assert_eq!(PhotoModeCamera::default().fov_deg, 50.0);

    let wall = draw_to_build_wall(
        Vec3::new(0.1, 0.0, 0.2),
        Vec3::new(4.9, 0.0, 0.1),
        1.0,
        3.0,
        0.2,
    );
    assert_eq!(wall.end, Vec3::new(5.0, 0.0, 0.0));

    // E2EE DM round-trip (relay sees strictly ciphertext) + age-gate.
    let alice = StaticSecret::from([11_u8; 32]);
    let bob = StaticSecret::from([22_u8; 32]);
    let bob_pub = PublicKey::from(&bob);
    let msg = b"squad up in orbit";
    assert!(encrypt_dm(&alice, &bob_pub, msg, [5_u8; 24], false).is_err());
    let env = encrypt_dm(&alice, &bob_pub, msg, [5_u8; 24], true).expect("encrypt");
    assert_ne!(env.ciphertext, msg);
    assert_eq!(decrypt_dm(&bob, &env).expect("decrypt"), msg);

    let mut squad = PartySquad::new("sq1", "alice");
    for id in ["bob", "carol", "dave"] {
        squad.add_member(id).expect("join");
    }
    assert!(squad.add_member("eve").is_err());
    squad.transition_world("eu-sector-7");
    assert_eq!(squad.target_world_endpoint.as_deref(), Some("eu-sector-7"));

    let mut social = SocialGraph {
        streamer_mode: true,
        ..Default::default()
    };
    social.presence.insert(
        "bob".to_owned(),
        RichPresence {
            status: "In-Game".to_owned(),
            world_name: Some("Secret Test".to_owned()),
            join_token: Some("tok-123".to_owned()),
        },
    );
    assert!(
        social
            .visible_presence("bob")
            .expect("bob")
            .join_token
            .is_none()
    );

    let mut overlay = ClientOverlayState::default();
    overlay.toggle();
    assert!(overlay.visible);
    assert!(overlay.last_open_us < 16_000);

    let kill = execute_panic_worker_kill("guest-7", "epoch timeout", || {});
    assert!(kill.returned_to_hub);
    assert!(kill.elapsed_ms < 100);

    let audit = run_baseline_release_audit();
    assert!(audit.all_passed());
    assert_eq!(audit.flagship_title, "Vane: Voidbreaker");
}
