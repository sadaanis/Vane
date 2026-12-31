//! Potato-to-Ultra Hardware Tier Simulator inside Vane VANTAGE (Phase 35).

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

/// Simulated target GPU/CPU hardware envelope for instant visual & budget previews.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SimulatedHardwareTier {
    /// Entry laptop / older integrated GPU (`720p`, `0.5×` render scale, baked GI).
    Potato,
    /// Intel Lunar Lake / modern handheld APU (`1080p`, `XeSS` Quality, `VoxelGI` Mode A).
    #[default]
    IntegratedLnl,
    /// Mid-range discrete desktop GPU (`1440p`, `0.67×` upscaling, `VoxelGI` Mode B).
    MidDesktop,
    /// Enthusiast RT GPU (`4K`, DLSS/FSR Quality, opt-in Solari RT GI).
    UltraRt,
}

/// Active simulator resource driving resolution, memory, and GI tier budgets.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct HardwareTierSimulator {
    /// Selected simulated tier.
    pub tier: SimulatedHardwareTier,
}

impl HardwareTierSimulator {
    /// Maximum target VRAM budget in MiB for the simulated tier.
    pub const fn vram_budget_mib(self) -> u32 {
        match self.tier {
            SimulatedHardwareTier::Potato => 1_536,
            SimulatedHardwareTier::IntegratedLnl => 4_096,
            SimulatedHardwareTier::MidDesktop => 8_192,
            SimulatedHardwareTier::UltraRt => 16_384,
        }
    }

    /// Recommended target draw-call ceiling per frame.
    pub const fn draw_call_budget(self) -> u32 {
        match self.tier {
            SimulatedHardwareTier::Potato => 450,
            SimulatedHardwareTier::IntegratedLnl => 1_200,
            SimulatedHardwareTier::MidDesktop => 2_500,
            SimulatedHardwareTier::UltraRt => 6_000,
        }
    }
}
