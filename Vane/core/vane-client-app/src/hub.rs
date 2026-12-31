//! Native `< 500 ms` / `< 80 MB` / `< 0.5%` CPU `vane-client` Hub & 10-Foot Couch Mode (Phase 34).

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

/// Presentation & power profile for desktop, living-room TV, and handheld battery devices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ClientPowerProfile {
    /// Standard desktop keyboard/mouse + multi-window layout.
    #[default]
    Desktop,
    /// 10-Foot Couch / TV full-screen controller-first UI (`>= 18 px` focus rings).
    Tv10Foot,
    /// Handheld battery saver profile capping idle HUD redraw and background prefetch.
    HandheldBattery,
}

/// Library shelf entry cached locally inside the lightweight Client Hub.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryShelfItem {
    /// World/game identifier (e.g. `"voidbreaker"`).
    pub id: String,
    /// Display title.
    pub title: String,
    /// Last-played UNIX timestamp for recency sorting.
    pub last_played_unix: u64,
    /// Verified BLAKE3 manifest digest.
    pub manifest_hash: String,
}

/// Pre-flight Zero-Surprise Mod Gate report verifying mod hashes and capability diffs before launch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModGateDecision {
    /// True when every enabled mod passed signature/hash verification with no hidden escalations.
    pub approved: bool,
    /// Total mod download size delta in bytes.
    pub delta_bytes: u64,
    /// Explicit warning lines requiring user confirmation if non-empty.
    pub warnings: Vec<String>,
}

/// Lightweight reactive Hub resource (drops caches when entering a world).
#[derive(Resource, Debug, Clone, Default, Serialize, Deserialize)]
pub struct ClientHubState {
    /// Active power & display profile.
    pub profile: ClientPowerProfile,
    /// Library shelves rendered on the home screen.
    pub library: Vec<LibraryShelfItem>,
    /// True when `vane-client` is sitting idle in the Hub (enabling `< 0.5%` CPU reactive sleep).
    pub reactive_idle_sleep: bool,
    /// User-customized action remappings (`action -> binding`).
    pub input_remaps: Vec<(String, String)>,
}

impl ClientHubState {
    /// Evaluates a Zero-Surprise Mod Gate check prior to launching a modded world.
    pub fn evaluate_mod_gate(delta_bytes: u64, unverified_mods: &[String]) -> ModGateDecision {
        let warnings: Vec<String> = unverified_mods
            .iter()
            .map(|m| format!("Unverified mod requires explicit approval: {m}"))
            .collect();
        ModGateDecision {
            approved: warnings.is_empty(),
            delta_bytes,
            warnings,
        }
    }
}
