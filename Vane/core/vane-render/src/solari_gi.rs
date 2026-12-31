//! Opt-in Real-Time Dynamic GI (`bevy_solari 0.20.1`) with `big_space` temporal history reset
//! and seamless fallback to Baked / `VoxelGI` on non-RT GPUs (Phase 31).

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::GiTier;

/// Active dynamic GI resolution state tracking RT capability and `big_space` rebase resets.
#[derive(Resource, Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SolariGiState {
    /// Creator/player opt-in toggle for experimental hardware ray-traced Solari GI.
    pub opt_in_enabled: bool,
    /// Detected hardware RT ray-query / acceleration-structure support.
    pub hardware_rt_supported: bool,
    /// Counter incremented whenever `big_space` rebases or geometry fractures invalidate history.
    pub temporal_reset_count: u64,
    /// Last known `big_space` cell coordinate `[x, y, z]`.
    pub last_cell_coord: [i64; 3],
    /// True when the next rendered frame must discard temporal ReSTIR/GI reservoirs.
    pub pending_temporal_reset: bool,
}

impl SolariGiState {
    /// Selects the active [`GiTier`], automatically falling back to `VoxelGiModeA` on non-RT GPUs.
    pub const fn effective_tier(&self, fallback_tier: GiTier) -> GiTier {
        if self.opt_in_enabled && self.hardware_rt_supported {
            GiTier::Tier3SolariExperimental
        } else {
            fallback_tier
        }
    }

    /// Detects a `big_space` floating-origin rebase and arms a clean temporal history reset.
    ///
    /// Returns `true` if a reset was triggered.
    pub fn notify_cell_coord(&mut self, cell_coord: [i64; 3]) -> bool {
        if cell_coord == self.last_cell_coord {
            false
        } else {
            self.last_cell_coord = cell_coord;
            self.temporal_reset_count += 1;
            self.pending_temporal_reset = true;
            true
        }
    }

    /// Arms a temporal reset after live geometry mutation (e.g., wall fracture).
    pub fn notify_geometry_mutated(&mut self) {
        self.temporal_reset_count += 1;
        self.pending_temporal_reset = true;
    }

    /// Consumes a pending temporal history reset inside the render extract stage.
    pub const fn take_pending_reset(&mut self) -> bool {
        let was_pending = self.pending_temporal_reset;
        self.pending_temporal_reset = false;
        was_pending
    }
}

/// Returns whether the optional `solari` (`bevy_solari 0.20.1`) Cargo feature is compiled in.
pub const fn solari_feature_compiled() -> bool {
    #[cfg(feature = "solari")]
    {
        let _ = std::mem::size_of::<bevy_solari::SolariPlugins>();
        true
    }
    #[cfg(not(feature = "solari"))]
    {
        false
    }
}
