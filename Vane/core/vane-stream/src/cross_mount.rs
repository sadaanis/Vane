//! Safe Cross-Game Asset Mounting & Mod Stacking (Phase 41).
//!
//! Mounts permitted external assets and typed Mod Slots by BLAKE3 hash with zero duplicate
//! downloads under Ring 1–4 containment.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use vane_protocol::AssetHash;

/// Explicit typed mod slot exported by a host world.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MountedAssetSlot {
    /// Slot name (e.g. `"starfighter_hull"`, `"weapon_pack"`).
    pub slot_name: String,
    /// Origin world identifier that published the asset.
    pub source_world: String,
    /// Content-addressed BLAKE3 hash of the mounted asset blob.
    pub asset_hash: AssetHash,
    /// Total byte size of the mounted asset blob.
    pub size_bytes: u64,
}

/// Deduplicated cross-game mount registry guaranteeing zero duplicate downloads across worlds.
#[derive(Debug, Default)]
pub struct CrossGameMountTable {
    local_cas: BTreeSet<AssetHash>,
    mounts: BTreeMap<String, MountedAssetSlot>,
}

impl CrossGameMountTable {
    /// Registers an already-cached local CAS hash (e.g. downloaded from Voidbreaker).
    pub fn mark_cached(&mut self, hash: AssetHash) {
        self.local_cas.insert(hash);
    }

    /// Mounts a permitted slot and returns the delta bytes that actually need downloading (`0` on CAS hit).
    pub fn mount_slot(&mut self, slot: MountedAssetSlot) -> u64 {
        let delta_bytes = if self.local_cas.contains(&slot.asset_hash) {
            0
        } else {
            self.local_cas.insert(slot.asset_hash);
            slot.size_bytes
        };
        self.mounts.insert(slot.slot_name.clone(), slot);
        delta_bytes
    }

    /// Looks up a mounted slot by name.
    pub fn get_slot(&self, slot_name: &str) -> Option<&MountedAssetSlot> {
        self.mounts.get(slot_name)
    }
}
