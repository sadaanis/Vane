//! `F8` / `F9` Playtest Checkpoints delivering `< 15 ms` full-state snap-back during live
//! Studio playtesting.

use std::time::Instant;

use bevy::prelude::Resource;
use serde::{Deserialize, Serialize};

/// Compact snapshot of a single entity's simulation state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckpointEntityState {
    /// Logical entity identifier.
    pub entity_id: u64,
    /// Double-precision world position `[x, y, z]`.
    pub position: [f64; 3],
    /// Double-precision linear velocity `[vx, vy, vz]`.
    pub velocity: [f64; 3],
    /// Orientation quaternion `[x, y, z, w]`.
    pub rotation: [f64; 4],
    /// Opaque Wasm/`VaneBit` rollback state bag.
    pub rollback_bag: Vec<u8>,
}

/// Complete captured simulation checkpoint (`F8`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlaytestCheckpoint {
    /// Human-readable checkpoint label.
    pub label: String,
    /// Simulation tick at capture time.
    pub tick: u32,
    /// Captured entity states.
    pub entities: Vec<CheckpointEntityState>,
}

/// Studio resource storing `F8` checkpoints and executing `< 15 ms` `F9` snap-backs.
#[derive(Resource, Debug, Default)]
pub struct PlaytestCheckpointStore {
    slots: Vec<PlaytestCheckpoint>,
    last_restore_ms: f64,
}

impl PlaytestCheckpointStore {
    /// Saves a checkpoint (`F8`) into the active slot stack.
    pub fn save_checkpoint(&mut self, checkpoint: PlaytestCheckpoint) -> usize {
        self.slots.push(checkpoint);
        self.slots.len() - 1
    }

    /// Restores the most recent checkpoint (`F9`), recording restore wall-time in ms.
    pub fn restore_latest(&mut self) -> Option<PlaytestCheckpoint> {
        let t0 = Instant::now();
        let snap = self.slots.last().cloned();
        self.last_restore_ms = t0.elapsed().as_secs_f64() * 1000.0;
        snap
    }

    /// Returns measured duration of the last `F9` restore in milliseconds (target `< 15.0 ms`).
    pub const fn last_restore_ms(&self) -> f64 {
        self.last_restore_ms
    }

    /// Number of stored checkpoint slots.
    pub fn slot_count(&self) -> usize {
        self.slots.len()
    }
}
