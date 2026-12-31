//! Editor-only deterministic PCG scatter graph (`vane-pcg`).
//!
//! Guarantees that re-running a spline or biome scatter rule across 10,000+ instances preserves
//! every manual move, rotation, scale tweak, or deletion keyed by stable instance ID.

use std::collections::{BTreeMap, BTreeSet};

use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};

/// Single scattered prop/foliage instance generated deterministically by a PCG graph.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PcgInstance {
    /// Stable deterministic ID derived from `(seed, index)`.
    pub id: u64,
    /// World-space position.
    pub position: Vec3,
    /// Orientation quaternion.
    pub rotation: Quat,
    /// Uniform scale factor.
    pub scale: f32,
    /// Index into the graph's biome/asset palette.
    pub palette_index: u32,
}

/// Manual artist edit applied on top of a generated instance ID.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum PcgManualOverride {
    /// Instance was explicitly moved/rotated/rescaled by an artist.
    Transform {
        /// Overridden world position.
        position: Vec3,
        /// Overridden rotation.
        rotation: Quat,
        /// Overridden uniform scale.
        scale: f32,
    },
    /// Instance was explicitly deleted by an artist and must stay hidden on re-run.
    Deleted,
}

/// Deterministic spline-road / biome scatter graph configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PcgScatterGraph {
    /// Root 64-bit deterministic seed.
    pub seed: u64,
    /// Spline polyline control points.
    pub spline_points: Vec<Vec3>,
    /// Lateral scatter corridor half-width around the spline (`m`).
    pub corridor_width_m: f32,
    /// Minimum spacing clearance from the road centerline (`m`).
    pub road_clear_margin_m: f32,
    /// Target number of scattered instances.
    pub target_count: usize,
    /// Number of asset variants in the biome palette.
    pub palette_size: u32,
    /// Manual artist overrides preserved across graph re-runs.
    pub overrides: BTreeMap<u64, PcgManualOverride>,
}

impl PcgScatterGraph {
    /// Evaluates the scatter graph deterministically, applying manual artist overrides and omitting
    /// deleted instance IDs.
    pub fn evaluate(&self) -> Vec<PcgInstance> {
        if self.spline_points.len() < 2 || self.target_count == 0 {
            return Vec::new();
        }
        let palette_len = self.palette_size.max(1);
        let seg_count = self.spline_points.len() - 1;
        let mut out = Vec::with_capacity(self.target_count);

        for i in 0..self.target_count {
            let id = stable_instance_id(self.seed, i as u64);
            if matches!(self.overrides.get(&id), Some(PcgManualOverride::Deleted)) {
                continue;
            }
            if let Some(PcgManualOverride::Transform {
                position,
                rotation,
                scale,
            }) = self.overrides.get(&id)
            {
                out.push(PcgInstance {
                    id,
                    position: *position,
                    rotation: *rotation,
                    scale: *scale,
                    palette_index: hash_u32(id, 3) % palette_len,
                });
                continue;
            }

            #[allow(clippy::cast_precision_loss)]
            let t_norm = i as f32 / self.target_count.max(1) as f32;
            #[allow(clippy::cast_precision_loss)]
            let seg_f = t_norm * seg_count as f32;
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let seg_idx = (seg_f.floor() as usize).min(seg_count - 1);
            let local_t = seg_f - seg_f.floor();

            let a = self.spline_points[seg_idx];
            let b = self.spline_points[seg_idx + 1];
            let tangent = (b - a).normalize_or(Vec3::Z);
            let side = tangent.cross(Vec3::Y).normalize_or(Vec3::X);

            let sign = if hash_u32(id, 0) & 1 == 0 { 1.0 } else { -1.0 };
            let r_lat = hash_unit_f32(id, 1);
            let lateral =
                sign * (self.road_clear_margin_m + r_lat * self.corridor_width_m.max(0.1));
            let pos = a.lerp(b, local_t) + side * lateral;
            let yaw = hash_unit_f32(id, 2) * std::f32::consts::TAU;
            let scale = 0.75 + hash_unit_f32(id, 4) * 0.65;

            out.push(PcgInstance {
                id,
                position: pos,
                rotation: Quat::from_rotation_y(yaw),
                scale,
                palette_index: hash_u32(id, 3) % palette_len,
            });
        }
        out
    }

    /// Computes a set of deleted instance IDs for audit reporting.
    pub fn deleted_ids(&self) -> BTreeSet<u64> {
        self.overrides
            .iter()
            .filter_map(|(id, ov)| matches!(ov, PcgManualOverride::Deleted).then_some(*id))
            .collect()
    }
}

/// Derives a deterministic 64-bit instance ID from `(seed, index)` via BLAKE3.
pub fn stable_instance_id(seed: u64, index: u64) -> u64 {
    let mut hasher = blake3::Hasher::new();
    hasher.update(&seed.to_le_bytes());
    hasher.update(&index.to_le_bytes());
    let digest = hasher.finalize();
    let mut buf = [0u8; 8];
    buf.copy_from_slice(&digest.as_bytes()[..8]);
    u64::from_le_bytes(buf)
}

fn hash_u32(id: u64, salt: u64) -> u32 {
    let mut x = id.wrapping_add(salt.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    x ^= x >> 30;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    (x & 0xFFFF_FFFF) as u32
}

#[allow(clippy::cast_precision_loss)]
fn hash_unit_f32(id: u64, salt: u64) -> f32 {
    hash_u32(id, salt) as f32 / u32::MAX as f32
}
