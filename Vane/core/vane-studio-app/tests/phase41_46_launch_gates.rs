//! Phases 41–46 (`1.0-launch`) exit-gate tests:
//! - Phase 41: Cross-game asset mounting deduplicates BLAKE3 CAS blobs cleanly.
//! - Phase 42: Portal-Hop handoff validates P0 pre-stream and executes `< 100 ms`.
//! - Phase 43: Distributed Bake Swarm partitions & merges tiles bit-identically regardless of order.
//! - Phase 44: Procedural Foley synth & bar-locked Adaptive Music Matrix.
//! - Phase 45: Zero-JIT iOS + clean-room mock console certification contract.
//! - Phase 46: UE5 Bridge `Z-up cm -> Y-up m` conversion & compiling `VaneBit` Blueprint lowering.

use vane_audio::{
    AdaptiveMusicMatrix, FoleyMaterial, MusicIntensityState, synthesize_impact_foley,
};
use vane_gi_baker::{CompletedBakeTile, merge_bake_tiles, partition_bake_tiles};
use vane_migrate::{SourceEngine, Ue5BridgeActor, import_ue5_bridge, ue5_cm_to_vane_m};
use vane_net::{MAX_PORTAL_HANDOFF_MS, execute_portal_hop};
use vane_pal::{CleanRoomConsoleTemplate, PlatformExportTemplate};
use vane_protocol::AssetHash;
use vane_stream::{CrossGameMountTable, MountedAssetSlot};

#[test]
fn phase41_46_launch_gates() {
    // Phase 41: Cross-game mount hits local CAS with zero duplicate download.
    let mut table = CrossGameMountTable::default();
    let ship_hash = AssetHash::hash_bytes(b"viper-hull-glb");
    table.mark_cached(ship_hash);
    let delta = table.mount_slot(MountedAssetSlot {
        slot_name: "starfighter".to_owned(),
        source_world: "voidbreaker".to_owned(),
        asset_hash: ship_hash,
        size_bytes: 4_200_000,
    });
    assert_eq!(delta, 0);

    // Phase 42: Portal-Hop handoff requires pre-stream & meets < 100 ms SLA.
    assert!(execute_portal_hop("p1", None, "srv-a", "srv-b", ship_hash, b"inv", false).is_err());
    let tok = execute_portal_hop(
        "p1",
        Some("sq1".to_owned()),
        "srv-a",
        "srv-b",
        ship_hash,
        b"inv",
        true,
    )
    .expect("portal hop");
    assert!(tok.handoff_ms < MAX_PORTAL_HANDOFF_MS);

    // Phase 43: Distributed Bake Swarm merges deterministically out-of-order.
    let jobs = partition_bake_tiles(512, 256, &["node-a", "node-b", "node-c"]);
    assert_eq!(jobs.len(), 4);
    let make_tile = |i: u32| {
        let px = vec![u8::try_from(i).unwrap_or(0); 16];
        let hash = AssetHash::hash_bytes(&px);
        CompletedBakeTile {
            tile_index: i,
            pixels: px,
            tile_hash: hash,
        }
    };
    let (_, h_ord) = merge_bake_tiles(
        4,
        vec![make_tile(0), make_tile(1), make_tile(2), make_tile(3)],
    )
    .expect("ordered");
    let (_, h_rev) = merge_bake_tiles(
        4,
        vec![make_tile(3), make_tile(1), make_tile(0), make_tile(2)],
    )
    .expect("reversed");
    assert_eq!(h_ord, h_rev);

    // Phase 44: Zero-alloc foley synth + bar-locked Adaptive Music Matrix.
    let mut pcm = [0.0_f32; 256];
    synthesize_impact_foley(FoleyMaterial::Metal, 8.0, 12.0, 48_000.0, &mut pcm);
    assert!(pcm.iter().any(|&s| s.abs() > 0.01));

    let mut music = AdaptiveMusicMatrix::new(120.0, 4);
    music.queue_transition(MusicIntensityState::Combat);
    assert!(!music.tick_beat(1));
    assert!(!music.tick_beat(3));
    assert!(music.tick_beat(4));
    assert_eq!(music.current, MusicIntensityState::Combat);

    // Phase 45: Clean-room console certification contract (zero NDA symbols).
    let console = CleanRoomConsoleTemplate {
        name: "MockConsoleHAL",
    };
    assert!(console.requires_zero_jit_aot());
    assert!(
        console
            .validate_certification("com.vane.voidbreaker")
            .is_ok()
    );

    // Phase 46: UE5 Bridge Z-up cm -> Y-up m & Blueprint VaneBit compilation.
    let p = ue5_cm_to_vane_m([100.0, 200.0, 300.0]);
    assert!((p.x - 2.0).abs() < 1e-4 && (p.y - 3.0).abs() < 1e-4 && (p.z + 1.0).abs() < 1e-4);
    let report = import_ue5_bridge(&[Ue5BridgeActor {
        name: "ReactorGate".to_owned(),
        class_name: "StaticMeshActor".to_owned(),
        location_cm: [0.0, 500.0, 100.0],
        blueprint_action: Some("OpenGate".to_owned()),
    }]);
    assert_eq!(report.source_engine, SourceEngine::Unreal5);
    assert!(report.automated_coverage_pct >= 90.0);
    assert_eq!(report.warnings, Vec::<String>::new());
}
