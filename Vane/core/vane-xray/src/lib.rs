//! Editor-only 3D Cost & Netcode X-Ray, Auto-Fixers & Visual Git Ghost-Diff (`vane-xray`, Phase 36).

use glam::Vec3;
use serde::{Deserialize, Serialize};

/// Per-entity runtime cost & replication telemetry sample inspected by X-Ray.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EntityCostSample {
    /// Logical entity ID.
    pub entity_id: u64,
    /// Display name.
    pub name: String,
    /// Triangle count at current LOD.
    pub triangle_count: u32,
    /// Replicated state bytes per 60 Hz tick.
    pub net_bytes_per_tick: u32,
    /// Whether this entity currently has an active LOD chain.
    pub has_lod_chain: bool,
    /// Attached `VaneBit` script path for View-Source X-Ray.
    pub script_path: Option<String>,
}

/// Actionable 1-click optimization emitted by the X-Ray Auto-Fixer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoFixSuggestion {
    /// Target entity ID.
    pub entity_id: u64,
    /// Concise issue summary.
    pub issue: String,
    /// Concrete automatic fix action (`"generate_lod0_4"`, `"delta_quantize_net"`, etc.).
    pub fix_action: String,
}

/// Evaluates a scene snapshot and proposes 1-click auto-fixes for over-budget entities.
pub fn analyze_and_suggest_fixes(samples: &[EntityCostSample]) -> Vec<AutoFixSuggestion> {
    let mut fixes = Vec::new();
    for s in samples {
        if s.triangle_count > 50_000 && !s.has_lod_chain {
            fixes.push(AutoFixSuggestion {
                entity_id: s.entity_id,
                issue: format!(
                    "'{}' renders {} tris without LODs",
                    s.name, s.triangle_count
                ),
                fix_action: "generate_lod0_4".to_owned(),
            });
        }
        if s.net_bytes_per_tick > 256 {
            fixes.push(AutoFixSuggestion {
                entity_id: s.entity_id,
                issue: format!(
                    "'{}' replicates {} B/tick (budget <= 256 B)",
                    s.name, s.net_bytes_per_tick
                ),
                fix_action: "delta_quantize_net".to_owned(),
            });
        }
    }
    fixes
}

/// Diff record between two Git revisions rendered as translucent 3D Ghost overlays.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GhostDiffDelta {
    /// Entity ID that moved/changed.
    pub entity_id: u64,
    /// Position in base revision (`HEAD~1`).
    pub base_pos: Vec3,
    /// Position in working revision (`HEAD`).
    pub head_pos: Vec3,
}

impl GhostDiffDelta {
    /// Euclidean displacement distance in meters between revisions.
    pub fn displacement_m(&self) -> f32 {
        self.base_pos.distance(self.head_pos)
    }
}
