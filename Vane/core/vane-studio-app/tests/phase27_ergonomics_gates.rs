//! Phase 27 exit-gate tests for Standard Engine Ergonomics & Fast Dev Loop:
//! - 3-level nested prefab propagates base edits to 200 instances preserving overrides.
//! - Moving 50 textures inside `AssetGuidRegistry` breaks ZERO scene links.
//! - `VbtBreakpointMapper` maps `.vbt` <-> `.mbt` lines cleanly for `CodeLLDB`.
//! - `PanicProofEditorHost` quarantines panicking preview scripts while `CrdtUndoJournal`
//!   (`loro 1.21.4`) preserves & recovers Undo cleanly.
//! - `F8` capture / `F9` snap-back across 200 entities completes in `< 15 ms`.
//! - `DesyncDetector` passes deterministic systems and catches synthetic ECS order bugs.

use std::collections::BTreeMap;

use vane_asset_guid::AssetGuidRegistry;
use vane_data_asset::{
    AutoloadEntry, AutoloadRegistry, CollisionLayerMatrix, EntityTagRegistry, InputActionMap,
    InputBinding, InputContext,
};
use vane_prefab::{CreatorShelf, PrefabId, PrefabNode, PrefabRegistry, PropertyValue, ShelfEntry};
use vane_studio_app::{
    CheckpointEntityState, CrdtUndoJournal, DesyncDetector, PanicProofEditorHost,
    PlaytestCheckpoint, PlaytestCheckpointStore, SimSystemFn, VbtBreakpointMapper,
};
use vane_vanebit::{CompileTarget, compile_vbt_to_mbt};

#[test]
fn three_level_nested_prefab_updates_200_instances_preserving_overrides() {
    let mut reg = PrefabRegistry::default();
    let base = PrefabId(1);
    let var_a = PrefabId(2);
    let var_b = PrefabId(3);

    let mut base_props = BTreeMap::new();
    base_props.insert("hp".to_owned(), PropertyValue::Int(100));
    base_props.insert("speed".to_owned(), PropertyValue::Float(5.0));
    reg.register_prefab(PrefabNode {
        id: base,
        name: "EnemyBase".to_owned(),
        base_prefab: None,
        properties: base_props,
        children: Vec::new(),
    });

    let mut a_props = BTreeMap::new();
    a_props.insert("armor".to_owned(), PropertyValue::Int(20));
    reg.register_prefab(PrefabNode {
        id: var_a,
        name: "EnemyArmored".to_owned(),
        base_prefab: Some(base),
        properties: a_props,
        children: Vec::new(),
    });

    let mut b_props = BTreeMap::new();
    b_props.insert("boss".to_owned(), PropertyValue::Bool(true));
    reg.register_prefab(PrefabNode {
        id: var_b,
        name: "EnemyBoss".to_owned(),
        base_prefab: Some(var_a),
        properties: b_props,
        children: Vec::new(),
    });

    for i in 0..200_u64 {
        let mut overrides = BTreeMap::new();
        if i == 42 {
            overrides.insert("speed".to_owned(), PropertyValue::Float(99.0));
        }
        reg.spawn_instance(i, var_b, overrides).expect("spawn");
    }
    assert_eq!(reg.instance_count(), 200);

    // Edit base prefab speed -> updates 199 instances while instance 42 preserves override 99.0!
    reg.set_prefab_property(base, "speed", PropertyValue::Float(12.5))
        .expect("update base");

    for i in 0..200_u64 {
        let props = reg.resolve_instance_properties(i).expect("resolve");
        assert_eq!(props["hp"], PropertyValue::Int(100));
        assert_eq!(props["armor"], PropertyValue::Int(20));
        assert_eq!(props["boss"], PropertyValue::Bool(true));
        if i == 42 {
            assert_eq!(props["speed"], PropertyValue::Float(99.0));
        } else {
            assert_eq!(props["speed"], PropertyValue::Float(12.5));
        }
    }

    let mut shelf = CreatorShelf::default();
    shelf.pin(ShelfEntry {
        guid: "0195-boss".to_owned(),
        display_name: "EnemyBoss".to_owned(),
        kind: "prefab".to_owned(),
    });
    assert!(shelf.to_json().contains("EnemyBoss"));
}

#[test]
fn moving_50_textures_breaks_zero_guid_links_and_tables_work() {
    let mut guids = AssetGuidRegistry::default();
    let mut pairs = Vec::new();
    for i in 0..50_u32 {
        let old_p = format!("textures/raw/tex_{i:02}.png");
        let guid = guids.register(&old_p, "texture", format!("{i:064x}"));
        guids.register_reference(format!("scene_{i}"), guid);
        pairs.push((old_p, guid));
    }

    for (i, (old_p, guid)) in pairs.iter().enumerate() {
        let new_p = format!("assets/moved/t_{i:02}.png");
        let moved_guid = guids.rename_or_move(old_p, &new_p).expect("move");
        assert_eq!(moved_guid, *guid);
        assert_eq!(guids.path_for(*guid), Some(new_p.as_str()));
        assert_eq!(guids.find_references(*guid), vec![format!("scene_{i}")]);
    }

    // Input action map, collision matrix, tags, and autoload ordering.
    let mut input_map = InputActionMap::default();
    input_map.bind(
        InputContext::OnFoot,
        "Jump",
        InputBinding::Key("Space".to_owned()),
    );
    input_map.push_context(InputContext::OnFoot);
    assert_eq!(input_map.bindings_for_active("Jump").len(), 1);

    let mut matrix = CollisionLayerMatrix::default();
    matrix.set_collides(1, 3, false);
    assert!(!matrix.collides(1, 3));
    assert!(!matrix.collides(3, 1));

    let mut tags = EntityTagRegistry::default();
    tags.add_tag(7, "enemy");
    assert_eq!(tags.entities_with_tag("enemy"), vec![7]);

    let mut autoloads = AutoloadRegistry::default();
    autoloads.register(AutoloadEntry {
        singleton_name: "MusicPlayer".to_owned(),
        script_ref: "audio/music.vbt".to_owned(),
        order: 10,
    });
    autoloads.register(AutoloadEntry {
        singleton_name: "GameManager".to_owned(),
        script_ref: "core/gm.vbt".to_owned(),
        order: 1,
    });
    assert_eq!(autoloads.ordered()[0].singleton_name, "GameManager");
}

#[test]
fn panic_proof_loro_undo_dwarf_mapper_f9_checkpoint_and_desync_detector() {
    // 1. Panic-proof quarantine + Loro CRDT Undo survival.
    let mut host = PanicProofEditorHost::default();
    let mut journal = CrdtUndoJournal::default();
    journal.record_edit("ship.thrust", "12.0");
    journal.record_edit("ship.thrust", "25.0");

    let panic_res = host.run_isolated("bad_preview.vbt", || -> i32 {
        panic!("simulated script boom");
    });
    assert!(panic_res.is_err());
    assert_eq!(host.quarantined.len(), 1);
    assert_eq!(journal.get_value("ship.thrust").as_deref(), Some("25.0"));
    assert_eq!(journal.undo().as_deref(), Some("ship.thrust"));
    assert_eq!(journal.get_value("ship.thrust").as_deref(), Some("12.0"));

    let snap = journal.export_snapshot();
    let recovered = CrdtUndoJournal::recover_from_snapshot(&snap).expect("recover loro");
    assert_eq!(recovered.get_value("ship.thrust").as_deref(), Some("12.0"));

    // 2. Source-mapped breakpoint lookup for CodeLLDB.
    let vbt = "@synced\nvar hp = 100\non_tick(dt) {\n  hp = hp - 1\n}\n";
    let lowered = compile_vbt_to_mbt(vbt, "player.vbt", CompileTarget::Client).expect("lower");
    let mut mapper = VbtBreakpointMapper::default();
    mapper.set_source_map(lowered.source_map);
    let mbt_line = mapper.vbt_to_mbt_line(4).expect("vbt->mbt");
    let (vbt_back, _) = mapper.mbt_to_vbt_line(mbt_line).expect("mbt->vbt");
    assert_eq!(vbt_back, 4);

    // 3. F8 / F9 checkpoint < 15 ms across 200 entities.
    let mut cp_store = PlaytestCheckpointStore::default();
    let entities = (0..200_u64)
        .map(|id| CheckpointEntityState {
            entity_id: id,
            #[allow(clippy::cast_precision_loss)]
            position: [id as f64, 1.0, 2.0],
            velocity: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            rollback_bag: vec![0u8; 64],
        })
        .collect();
    cp_store.save_checkpoint(PlaytestCheckpoint {
        label: "pre-boss".to_owned(),
        tick: 120,
        entities,
    });
    let restored = cp_store.restore_latest().expect("F9 restore");
    assert_eq!(restored.entities.len(), 200);
    assert!(
        cp_store.last_restore_ms() < 15.0,
        "F9 checkpoint restore exceeded 15 ms: {:.3} ms",
        cp_store.last_restore_ms()
    );

    // 4. Desync Detector passes commutative systems & catches synthetic order bug.
    let mut detector = DesyncDetector::default();
    let ok_sys: &[SimSystemFn] = &[("add_one", add_one), ("add_two", add_two)];
    assert!(detector.fuzz_schedule(&[1.0], ok_sys).deterministic);

    let buggy_sys: &[SimSystemFn] = &[("add_one", add_one), ("mul_three", mul_three)];
    let bad_report = detector.fuzz_schedule(&[1.0], buggy_sys);
    assert!(!bad_report.deterministic);
    assert!(bad_report.diverging_order.is_some());
}

fn add_one(s: &mut [f64]) {
    s[0] += 1.0;
}

fn add_two(s: &mut [f64]) {
    s[0] += 2.0;
}

fn mul_three(s: &mut [f64]) {
    s[0] *= 3.0;
}
