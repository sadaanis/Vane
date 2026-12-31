//! Shared LAN / R2 BLAKE3 Derived Data Cache (`DDC`), speculative background cooking,
//! and 2-second delta manifest publishing (Phase 29).

use std::collections::BTreeMap;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use vane_protocol::AssetHash;

/// BLAKE3-keyed derived cook artifact stored inside the shared DDC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DdcEntry {
    /// Source input BLAKE3 digest (mesh/texture/shader source).
    pub source_hash: AssetHash,
    /// Compiler/cooker pipeline version salt.
    pub cooker_version: u32,
    /// Derived output artifact bytes (compressed `.ktx2`, LOD mesh, or collider).
    pub artifact_bytes: Vec<u8>,
    /// BLAKE3 digest of `artifact_bytes`.
    pub artifact_hash: AssetHash,
}

/// Delta publication receipt summarizing a `< 2 s` incremental asset push.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeltaPublishReceipt {
    /// Number of assets reused directly from DDC without recooking.
    pub ddc_hits: usize,
    /// Number of assets newly cooked or uploaded.
    pub newly_cooked: usize,
    /// Total newly uploaded bytes.
    pub uploaded_bytes: usize,
    /// Elapsed wall-clock time in microseconds.
    pub elapsed_us: u64,
}

/// In-memory / LAN-replicated BLAKE3 Derived Data Cache with hit-rate telemetry.
#[derive(Debug, Clone, Default)]
pub struct DerivedDataCache {
    entries: BTreeMap<String, DdcEntry>,
    /// Total cache hits.
    pub hits: u64,
    /// Total cache misses.
    pub misses: u64,
}

impl DerivedDataCache {
    fn key(source_hash: &AssetHash, cooker_version: u32) -> String {
        format!("{source_hash}:v{cooker_version}")
    }

    /// Inserts a cooked artifact keyed by `(source_hash, cooker_version)`.
    pub fn put(&mut self, source_hash: AssetHash, cooker_version: u32, artifact_bytes: Vec<u8>) {
        let artifact_hash = AssetHash::hash_bytes(&artifact_bytes);
        let entry = DdcEntry {
            source_hash,
            cooker_version,
            artifact_bytes,
            artifact_hash,
        };
        self.entries
            .insert(Self::key(&source_hash, cooker_version), entry);
    }

    /// Looks up a previously cooked artifact across local or synced LAN/R2 peers.
    pub fn get(&mut self, source_hash: &AssetHash, cooker_version: u32) -> Option<&DdcEntry> {
        let k = Self::key(source_hash, cooker_version);
        if self.entries.contains_key(&k) {
            self.hits += 1;
            self.entries.get(&k)
        } else {
            self.misses += 1;
            None
        }
    }

    /// Exports all entries for LAN teammate / R2 mirror sync.
    pub fn export_entries(&self) -> Vec<DdcEntry> {
        self.entries.values().cloned().collect()
    }

    /// Imports entries received from a teammate or R2 DDC bucket, verifying BLAKE3 integrity.
    pub fn import_entries(&mut self, entries: Vec<DdcEntry>) -> usize {
        let mut accepted = 0_usize;
        for entry in entries {
            if AssetHash::hash_bytes(&entry.artifact_bytes) == entry.artifact_hash {
                let k = Self::key(&entry.source_hash, entry.cooker_version);
                self.entries.insert(k, entry);
                accepted += 1;
            }
        }
        accepted
    }

    /// Runs a speculative cook & delta publish pass for `assets` `(source_bytes, cooker_fn)`.
    pub fn delta_publish<F>(
        &mut self,
        assets: &[(&[u8], u32)],
        mut cooker: F,
    ) -> DeltaPublishReceipt
    where
        F: FnMut(&[u8]) -> Vec<u8>,
    {
        let start = Instant::now();
        let mut ddc_hits = 0_usize;
        let mut newly_cooked = 0_usize;
        let mut uploaded_bytes = 0_usize;

        for &(src, ver) in assets {
            let src_hash = AssetHash::hash_bytes(src);
            if self.get(&src_hash, ver).is_some() {
                ddc_hits += 1;
            } else {
                let out = cooker(src);
                uploaded_bytes += out.len();
                self.put(src_hash, ver, out);
                newly_cooked += 1;
            }
        }

        let elapsed_us = u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX);
        DeltaPublishReceipt {
            ddc_hits,
            newly_cooked,
            uploaded_bytes,
            elapsed_us,
        }
    }
}
