//! Tactile Feel Pad, Smart Drop, Snap Sockets & `Ctrl+K` Omni-Bar (`vane-feel`, Phase 36).

use glam::Vec3;
use serde::{Deserialize, Serialize};

/// Tunable game-feel juice parameters editable live via the Tactile Feel Pad.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FeelPreset {
    /// Preset label (e.g. `"Heavy Impact"`, `"Crisp Sci-Fi"`).
    pub hitstop_ms: f32,
    /// Camera shake amplitude in meters/degrees.
    pub screen_shake: f32,
    /// Temporary FOV kick in degrees.
    pub fov_kick_deg: f32,
    /// Dual-motor haptic pulse peak (`[0, 1]`).
    pub haptic_peak: f32,
}

impl Default for FeelPreset {
    fn default() -> Self {
        Self {
            hitstop_ms: 42.0,
            screen_shake: 0.35,
            fov_kick_deg: 4.5,
            haptic_peak: 0.65,
        }
    }
}

/// Computes the world-space socket snap target when `candidate` is within `snap_radius_m`.
pub fn try_snap_to_socket(candidate: Vec3, sockets: &[Vec3], snap_radius_m: f32) -> Option<Vec3> {
    let max_sq = snap_radius_m.max(0.0) * snap_radius_m.max(0.0);
    sockets
        .iter()
        .copied()
        .filter(|s| s.distance_squared(candidate) <= max_sq)
        .min_by(|a, b| {
            a.distance_squared(candidate)
                .total_cmp(&b.distance_squared(candidate))
        })
}

/// Simple fuzzy scorer for the `Ctrl+K` Intent Omni-Bar command palette.
pub fn rank_omni_commands<'a>(query: &str, commands: &'a [&'a str]) -> Vec<&'a str> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return commands.to_vec();
    }
    let mut matches: Vec<(&'a str, usize)> = commands
        .iter()
        .copied()
        .filter_map(|cmd| {
            let lower = cmd.to_ascii_lowercase();
            lower.find(&q).map(|pos| (cmd, pos))
        })
        .collect();
    matches.sort_by_key(|&(_, pos)| pos);
    matches.into_iter().map(|(c, _)| c).collect()
}
