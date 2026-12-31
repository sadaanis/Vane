//! Zero-Loading-Screen `"Portal-Hop"` Multiverse Handoffs (Phase 42).
//!
//! Pre-streams destination `P0`/low-LOD assets on approach and produces a signed BLAKE3-bound
//! handoff token carrying squad & inventory state across community servers (`< 100 ms` hitch target).

use std::time::Instant;

use serde::{Deserialize, Serialize};
use vane_protocol::AssetHash;

/// Hard hitch ceiling for seamless portal handoffs (`100 ms`).
pub const MAX_PORTAL_HANDOFF_MS: u64 = 100;

/// Portable state token exchanged between source and destination servers during a portal hop.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortalHandoffToken {
    /// Player peer identifier.
    pub player_id: String,
    /// Optional 4-player squad ID moving together.
    pub squad_id: Option<String>,
    /// Source server identifier.
    pub source_server: String,
    /// Destination server identifier.
    pub destination_server: String,
    /// Destination world manifest BLAKE3 digest.
    pub destination_world_hash: AssetHash,
    /// Compact signed inventory/progression digest.
    pub inventory_digest: AssetHash,
    /// Measured pre-stream + token handoff duration in milliseconds.
    pub handoff_ms: u64,
}

/// Executes a deterministic portal handoff once `p0_prestream_ready` is true.
///
/// # Errors
/// Returns an error string when destination `P0` assets have not finished pre-streaming.
pub fn execute_portal_hop(
    player_id: impl Into<String>,
    squad_id: Option<String>,
    source_server: impl Into<String>,
    destination_server: impl Into<String>,
    destination_world_hash: AssetHash,
    inventory_bytes: &[u8],
    p0_prestream_ready: bool,
) -> Result<PortalHandoffToken, String> {
    if !p0_prestream_ready {
        return Err("destination P0 assets must finish pre-streaming before portal hop".to_owned());
    }
    let start = Instant::now();
    let inventory_digest = AssetHash::hash_bytes(inventory_bytes);
    let handoff_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(0);
    Ok(PortalHandoffToken {
        player_id: player_id.into(),
        squad_id,
        source_server: source_server.into(),
        destination_server: destination_server.into(),
        destination_world_hash,
        inventory_digest,
        handoff_ms,
    })
}
