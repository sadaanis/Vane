//! Deterministic Repro Capsules, Time-Travel & Ghost-Play Swarms (`vane-repro`, Phase 36).

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Strict compressed capsule payload ceiling (`40 KiB`) for `vane://repro/` share links.
pub const MAX_REPRO_CAPSULE_BYTES: usize = 40 * 1024;

/// Errors returned while packing, unpacking, or validating Repro Capsules.
#[derive(Debug, Error)]
pub enum ReproError {
    /// Serialized capsule exceeded the `40 KiB` ceiling.
    #[error("repro capsule too large: {0} bytes (limit {MAX_REPRO_CAPSULE_BYTES})")]
    TooLarge(usize),
    /// Serialization or `zstd` compression/decompression failed.
    #[error("repro codec error: {0}")]
    Codec(String),
}

/// Deterministic input frame recorded inside a Repro Capsule or Time-Travel ring.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReproInputTick {
    /// Fixed simulation tick index.
    pub tick: u32,
    /// Compact quantized player input bitmask/bytes.
    pub input_bytes: Vec<u8>,
}

/// Self-contained bug reproduction capsule shareable as `vane://repro/<blake3>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReproCapsule {
    /// 64-bit deterministic simulation seed.
    pub seed: u64,
    /// World manifest BLAKE3 hex string.
    pub world_hash: String,
    /// Recorded input frames reproducing the bug deterministically.
    pub inputs: Vec<ReproInputTick>,
    /// Final expected state digest for divergence assertions.
    pub expected_final_hash: String,
}

impl ReproCapsule {
    /// Packs and `zstd`-compresses this capsule, asserting size `<= 40 KiB`.
    ///
    /// # Errors
    /// Returns [`ReproError::TooLarge`] or [`ReproError::Codec`].
    pub fn pack_compressed(&self) -> Result<Vec<u8>, ReproError> {
        let json = serde_json::to_vec(self).map_err(|e| ReproError::Codec(e.to_string()))?;
        let compressed =
            zstd::bulk::compress(&json, 3).map_err(|e| ReproError::Codec(e.to_string()))?;
        if compressed.len() > MAX_REPRO_CAPSULE_BYTES {
            return Err(ReproError::TooLarge(compressed.len()));
        }
        Ok(compressed)
    }

    /// Decompresses and decodes a packed capsule with strict size bounding.
    ///
    /// # Errors
    /// Returns [`ReproError::Codec`] on corrupted or oversized payloads.
    pub fn unpack_compressed(bytes: &[u8]) -> Result<Self, ReproError> {
        let json = zstd::bulk::decompress(bytes, 512 * 1024)
            .map_err(|e| ReproError::Codec(e.to_string()))?;
        serde_json::from_slice(&json).map_err(|e| ReproError::Codec(e.to_string()))
    }

    /// Generates the canonical deep-link URI for sharing this capsule.
    pub fn deep_link_uri(&self, packed_bytes: &[u8]) -> String {
        let hash = blake3::hash(packed_bytes);
        format!("vane://repro/{}", hash.to_hex())
    }
}

/// Deterministic Ghost-Play Swarm fuzzer producing synthetic input streams.
pub fn generate_ghost_swarm_inputs(
    seed: u64,
    bot_count: usize,
    ticks: u32,
) -> Vec<Vec<ReproInputTick>> {
    let mut bots = Vec::with_capacity(bot_count);
    for bot_id in 0..bot_count {
        let mut s = seed ^ ((bot_id as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut stream = Vec::with_capacity(ticks as usize);
        for tick in 0..ticks {
            s = s
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            stream.push(ReproInputTick {
                tick,
                input_bytes: vec![(s >> 56) as u8, ((s >> 48) & 0xFF) as u8],
            });
        }
        bots.push(stream);
    }
    bots
}
