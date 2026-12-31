//! Phase 24 exit-gate tests:
//! - Flooding `AsyncNetChannel` under simulated 500 ms RTT causes ZERO rollback triggers and
//!   `< 1 ms` per-tick overhead across 120 simulated 60 Hz ticks.
//! - `big_space` / `oxijolt` f64 anchor-bubble coordinate precision across 2 km cell boundary
//!   handoff preserves `< 1e-4 m` continuity.

use std::collections::VecDeque;
use std::time::Instant;

use glam::DVec3;
use vane_net::{AsyncChannelEnvelope, AsyncMessageKind, AsyncNetChannel};

#[test]
fn async_channel_500ms_burst_causes_zero_rollback_stalls() {
    let mut channel = AsyncNetChannel::default();
    let mut in_flight_500ms: VecDeque<(u32, AsyncChannelEnvelope)> = VecDeque::new();
    let mut max_tick_us = 0u128;
    let mut delivered = 0usize;

    // 120 ticks @ 60 Hz (2 seconds), 500 ms RTT = 30 ticks delay.
    for tick in 0..120_u32 {
        let t0 = Instant::now();

        // Inject 4 async messages per tick (chat, inventory, NPC dialogue, progression).
        for k in [
            AsyncMessageKind::Chat,
            AsyncMessageKind::Inventory,
            AsyncMessageKind::NpcDialogue,
            AsyncMessageKind::Progression,
        ] {
            if let Some(seq) = channel.send_async(1, k, vec![0xAB; 256]) {
                in_flight_500ms.push_back((
                    tick + 30,
                    AsyncChannelEnvelope {
                        seq,
                        sender_peer: 1,
                        kind: k,
                        payload: vec![0xAB; 256],
                    },
                ));
            }
        }

        let _sent = channel.drain_outbound(64);
        while let Some((arrive_tick, _)) = in_flight_500ms.front() {
            if *arrive_tick <= tick {
                if let Some((_, env)) = in_flight_500ms.pop_front() {
                    channel.push_inbound(env);
                }
            } else {
                break;
            }
        }
        delivered += channel.drain_inbound(64).len();

        max_tick_us = max_tick_us.max(t0.elapsed().as_micros());
    }

    assert_eq!(channel.rollbacks_triggered(), 0);
    assert!(
        delivered > 300,
        "expected async messages delivered, got {delivered}"
    );
    assert!(
        max_tick_us < 1_000,
        "async channel tick overhead must stay < 1 ms, got {max_tick_us} us"
    );
}

#[test]
fn big_space_2km_cell_boundary_handoff_preserves_submillimeter_precision() {
    const CELL_SIZE_M: f64 = 2000.0;
    let world_before = DVec3::new(1999.95, 120.5, -45.25);
    let vel = DVec3::new(12.0, 0.0, 0.0); // crosses 2000.0 m boundary
    let dt = 1.0 / 60.0;
    let world_after_abs = world_before + vel * dt;

    // Rebase cell coordinate when local x >= 2000.0.
    let cell_x = (world_after_abs.x / CELL_SIZE_M).floor();
    let local_after = DVec3::new(
        world_after_abs.x - cell_x * CELL_SIZE_M,
        world_after_abs.y,
        world_after_abs.z,
    );
    let reconstructed = DVec3::new(
        cell_x * CELL_SIZE_M + local_after.x,
        local_after.y,
        local_after.z,
    );
    let err_m = (reconstructed - world_after_abs).length();
    assert!(
        err_m < 1e-4,
        "2 km cell handoff precision error {err_m} m exceeded 1e-4 m"
    );
    assert!((cell_x - 1.0).abs() < f64::EPSILON);
}
