//! Deduplicated BLAKE3 Storage Manager inside `vane-client` (Phase 37).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Tracks shared content-addressed chunks across installed worlds so duplicates consume zero extra disk.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ClientStorageManager {
    chunks_by_hash: BTreeMap<String, (u64, usize)>,
}

impl ClientStorageManager {
    /// Registers a world's chunk reference list `(blake3_hex, size_bytes)`.
    pub fn install_world_chunks(&mut self, chunks: &[(&str, u64)]) {
        for &(hash, size) in chunks {
            let entry = self
                .chunks_by_hash
                .entry(hash.to_owned())
                .or_insert((size, 0));
            entry.1 += 1;
        }
    }

    /// Removes a world's references and garbage-collects unreferenced chunks, returning freed bytes.
    pub fn uninstall_world_chunks(&mut self, chunks: &[&str]) -> u64 {
        let mut freed = 0_u64;
        for &hash in chunks {
            if let Some((size, ref_count)) = self.chunks_by_hash.get_mut(hash) {
                *ref_count = ref_count.saturating_sub(1);
                if *ref_count == 0 {
                    freed += *size;
                    self.chunks_by_hash.remove(hash);
                }
            }
        }
        freed
    }

    /// Total deduplicated bytes currently occupying disk.
    pub fn total_unique_bytes(&self) -> u64 {
        self.chunks_by_hash.values().map(|(sz, _)| *sz).sum()
    }
}
