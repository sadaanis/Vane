//! LAN / P2P Distributed Bake Swarm (Phase 43).
//!
//! Deterministically partitions lightmap bake regions across helper nodes (e.g. home Proxmox
//! server or teammate machines) and merges finished BLAKE3-verified tiles bit-identically.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use vane_protocol::AssetHash;

/// Single lightmap tile work unit assigned to a swarm worker node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BakeTileJob {
    /// Deterministic tile index (`0..total_tiles`).
    pub tile_index: u32,
    /// Origin texel `(x, y)` inside the lightmap atlas.
    pub origin_xy: (u32, u32),
    /// Tile edge length in texels.
    pub tile_size: u32,
    /// Assigned worker node identifier.
    pub assigned_worker: String,
}

/// Completed tile returned by a worker node over encrypted `iroh` streams.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompletedBakeTile {
    /// Matching tile index.
    pub tile_index: u32,
    /// Raw rendered/denoised tile bytes.
    pub pixels: Vec<u8>,
    /// BLAKE3 integrity digest computed by the worker.
    pub tile_hash: AssetHash,
}

/// Partitions a square atlas into deterministic tile jobs round-robin across `workers`.
pub fn partition_bake_tiles(atlas_size: u32, tile_size: u32, workers: &[&str]) -> Vec<BakeTileJob> {
    if workers.is_empty() || tile_size == 0 || atlas_size == 0 {
        return Vec::new();
    }
    let cols = atlas_size.div_ceil(tile_size);
    let mut jobs = Vec::with_capacity((cols * cols) as usize);
    let mut idx = 0_u32;
    for ty in 0..cols {
        for tx in 0..cols {
            let worker = workers[(idx as usize) % workers.len()];
            jobs.push(BakeTileJob {
                tile_index: idx,
                origin_xy: (tx * tile_size, ty * tile_size),
                tile_size,
                assigned_worker: worker.to_owned(),
            });
            idx += 1;
        }
    }
    jobs
}

/// Verifies every tile's BLAKE3 digest and merges tiles in strict `tile_index` order so the final
/// lightmap hash is bit-identical regardless of network arrival order.
///
/// # Errors
/// Returns an error string when any tile hash mismatches or a tile is missing.
pub fn merge_bake_tiles(
    expected_tile_count: u32,
    tiles: Vec<CompletedBakeTile>,
) -> Result<(Vec<u8>, AssetHash), String> {
    let mut ordered: BTreeMap<u32, CompletedBakeTile> = BTreeMap::new();
    for tile in tiles {
        if AssetHash::hash_bytes(&tile.pixels) != tile.tile_hash {
            return Err(format!("bake tile {} failed BLAKE3 check", tile.tile_index));
        }
        ordered.insert(tile.tile_index, tile);
    }
    if u32::try_from(ordered.len()).unwrap_or(0) != expected_tile_count {
        return Err(format!(
            "incomplete bake swarm merge: expected {expected_tile_count}, got {}",
            ordered.len()
        ));
    }
    let mut merged = Vec::new();
    for idx in 0..expected_tile_count {
        let Some(tile) = ordered.get(&idx) else {
            return Err(format!("missing bake tile {idx}"));
        };
        merged.extend_from_slice(&tile.pixels);
    }
    let hash = AssetHash::hash_bytes(&merged);
    Ok((merged, hash))
}
