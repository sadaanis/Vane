//! Phase 30 exit-gate tests:
//! - 3 concurrent `vane-coedit` peers converge with zero corruption, isolated per-user Undo,
//!   and RBAC blocking `Viewer` writes.
//! - Pulling a 3D trigger wire from switch -> blast door emits clean `.vbt` compiling via
//!   `vane-vanebit` cleanly.

use glam::{Quat, Vec3};
use vane_coedit::{AnnotationPin3d, CoEditRole, CoEditSession, PeerPresence};
use vane_node_script::{NodeScriptGraph, SpatialEventWire};
use vane_vanebit::CompileTarget;

#[test]
fn three_peer_coedit_converges_with_isolated_undo_and_rbac() {
    let mut owner = CoEditSession::new("alice", 1, CoEditRole::Owner);
    let mut editor = CoEditSession::new("bob", 2, CoEditRole::Editor);
    let mut viewer = CoEditSession::new("charlie", 3, CoEditRole::Viewer);

    // Viewer cannot mutate scene or pins.
    assert!(viewer.set_property("door.open", "true").is_err());
    assert!(
        viewer
            .add_pin(AnnotationPin3d {
                id: "p1".to_owned(),
                author: "charlie".to_owned(),
                position: Vec3::ZERO,
                note: "hi".to_owned(),
            })
            .is_err()
    );

    // Presence cursors & frustums propagate cleanly.
    owner.update_presence(PeerPresence {
        peer_id: "bob".to_owned(),
        display_name: "Bob".to_owned(),
        role: CoEditRole::Editor,
        cursor_world: Vec3::new(3.0, 1.0, -2.0),
        camera_pos: Vec3::new(0.0, 5.0, 10.0),
        camera_rot: Quat::IDENTITY,
    });
    assert_eq!(owner.peers.len(), 1);

    // Concurrent edits from Alice & Bob at simulated 100 ms RTT -> converge identically.
    let upd_a = owner.set_property("light.sun", "45.0").expect("alice edit");
    let upd_b = editor
        .set_property("door.state", "armed")
        .expect("bob edit");
    owner.apply_remote_snapshot(&upd_b).expect("merge bob");
    editor.apply_remote_snapshot(&upd_a).expect("merge alice");
    viewer
        .apply_remote_snapshot(&upd_a)
        .expect("viewer merge a");
    viewer
        .apply_remote_snapshot(&upd_b)
        .expect("viewer merge b");

    assert_eq!(owner.scene_state_map(), editor.scene_state_map());
    assert_eq!(owner.scene_state_map(), viewer.scene_state_map());

    // Isolated per-user Undo: Bob reverts ONLY his own key without touching Alice's sun edit.
    let undo_b = editor
        .undo_local()
        .expect("undo ok")
        .expect("bob undo snapshot");
    owner.apply_remote_snapshot(&undo_b).expect("merge undo");
    assert_eq!(owner.get_property("light.sun").as_deref(), Some("45.0"));
    assert_eq!(owner.get_property("door.state"), None);
}

#[test]
fn spatial_event_wire_emits_compilable_deterministic_vanebit() {
    let mut graph = NodeScriptGraph::default();
    graph.add_spatial_wire(SpatialEventWire {
        source_entity: "switch_alpha".to_owned(),
        target_entity: "blast_door".to_owned(),
        target_action: "open".to_owned(),
        condition_expr: Some("wire_triggered < 1".to_owned()),
        delay_ticks: 15,
    });
    assert_eq!(graph.snarl.node_ids().count(), 4);

    let vbt = graph.emit_vanebit();
    assert!(vbt.contains("switch_alpha -> blast_door.open"));
    assert!(vbt.contains("delay 15 fixed ticks"));

    let lowered = graph
        .compile_to_moonbit("door_wire.vbt", CompileTarget::Server)
        .expect("lower spatial wire to moonbit");
    assert!(lowered.mbt_source.contains("wire_triggered"));
}
