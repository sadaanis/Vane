//! Shared lightweight animation runtime (`vane-anim`).
//!
//! Contains zero authoring or editor dependencies so it links cleanly into both
//! `vane-client` and `Vane VANTAGE`.

use std::collections::BTreeMap;

use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Errors raised by runtime animation evaluation and retargeting.
#[derive(Debug, Error)]
pub enum AnimError {
    /// Referenced bone index is outside the skeleton bounds.
    #[error("bone index {index} out of bounds (count {count})")]
    BoneOutOfBounds {
        /// Requested bone index.
        index: usize,
        /// Total bone count in skeleton.
        count: usize,
    },
    /// Referenced bone name was not found in the skeleton.
    #[error("unknown bone name '{0}'")]
    UnknownBone(String),
}

/// Interpolation mode between adjacent animation keyframes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CurveInterp {
    /// Hold the previous keyframe value until the next keyframe.
    Step,
    /// Linearly interpolate between keyframes.
    #[default]
    Linear,
    /// Cubic Hermite / Bezier interpolation using explicit tangent handles.
    CubicBezier,
}

/// Single scalar keyframe with optional cubic Bezier tangents.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ScalarKeyframe {
    /// Keyframe timestamp in seconds.
    pub time_s: f32,
    /// Scalar value at `time_s`.
    pub value: f32,
    /// Incoming tangent slope (`dValue / dTime`).
    pub in_tangent: f32,
    /// Outgoing tangent slope (`dValue / dTime`).
    pub out_tangent: f32,
    /// Interpolation curve leaving this keyframe.
    pub interp: CurveInterp,
}

impl ScalarKeyframe {
    /// Creates a linear keyframe with zero tangents.
    pub const fn linear(time_s: f32, value: f32) -> Self {
        Self {
            time_s,
            value,
            in_tangent: 0.0,
            out_tangent: 0.0,
            interp: CurveInterp::Linear,
        }
    }

    /// Creates a cubic Hermite/Bezier keyframe with explicit tangent slopes.
    pub const fn cubic(time_s: f32, value: f32, in_tangent: f32, out_tangent: f32) -> Self {
        Self {
            time_s,
            value,
            in_tangent,
            out_tangent,
            interp: CurveInterp::CubicBezier,
        }
    }
}

/// Sorted scalar animation curve supporting `Step`, `Linear`, and `CubicBezier` modes.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ScalarCurve {
    /// Keyframes ordered strictly by `time_s`.
    pub keys: Vec<ScalarKeyframe>,
}

impl ScalarCurve {
    /// Inserts or replaces a keyframe while keeping keys sorted by timestamp.
    pub fn insert_key(&mut self, key: ScalarKeyframe) {
        match self
            .keys
            .binary_search_by(|k| k.time_s.total_cmp(&key.time_s))
        {
            Ok(idx) => self.keys[idx] = key,
            Err(idx) => self.keys.insert(idx, key),
        }
    }

    /// Evaluates the curve at `time_s`, clamping outside the keyframe range.
    pub fn sample(&self, time_s: f32) -> f32 {
        let Some(first) = self.keys.first() else {
            return 0.0;
        };
        if time_s <= first.time_s || self.keys.len() == 1 {
            return first.value;
        }
        let Some(last) = self.keys.last() else {
            return first.value;
        };
        if time_s >= last.time_s {
            return last.value;
        }

        let pos = self
            .keys
            .partition_point(|k| k.time_s <= time_s)
            .saturating_sub(1);
        let a = &self.keys[pos];
        let b = &self.keys[pos + 1];
        let dt = (b.time_s - a.time_s).max(f32::EPSILON);
        let t = ((time_s - a.time_s) / dt).clamp(0.0, 1.0);

        match a.interp {
            CurveInterp::Step => a.value,
            CurveInterp::Linear => a.value + (b.value - a.value) * t,
            CurveInterp::CubicBezier => {
                let t2 = t * t;
                let t3 = t2 * t;
                let h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
                let h10 = t3 - 2.0 * t2 + t;
                let h01 = -2.0 * t3 + 3.0 * t2;
                let h11 = t3 - t2;
                h00 * a.value + h10 * dt * a.out_tangent + h01 * b.value + h11 * dt * b.in_tangent
            }
        }
    }
}

/// Local TRS transform for one skeleton bone.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BoneTransform {
    /// Local translation relative to parent bone.
    pub translation: Vec3,
    /// Local rotation relative to parent bone.
    pub rotation: Quat,
    /// Local non-uniform scale relative to parent bone.
    pub scale: Vec3,
}

impl Default for BoneTransform {
    fn default() -> Self {
        Self {
            translation: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }
    }
}

/// Single bone descriptor within a [`SkeletonDef`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoneDef {
    /// Unique bone name within the skeleton.
    pub name: String,
    /// Parent bone index (`None` for root bones).
    pub parent: Option<usize>,
    /// Rest/bind local transform.
    pub bind_local: BoneTransform,
}

/// Immutable skeleton hierarchy definition.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SkeletonDef {
    /// Ordered bones (parents precede children when built via standard builders).
    pub bones: Vec<BoneDef>,
}

impl SkeletonDef {
    /// Looks up a bone index by name.
    pub fn find_bone(&self, name: &str) -> Option<usize> {
        self.bones.iter().position(|b| b.name == name)
    }

    /// Computes model-space transforms for every bone from `local_pose`.
    ///
    /// # Errors
    /// Returns [`AnimError::BoneOutOfBounds`] when `local_pose.len() != self.bones.len()`.
    pub fn evaluate_model_pose(
        &self,
        local_pose: &[BoneTransform],
    ) -> Result<Vec<BoneTransform>, AnimError> {
        if local_pose.len() != self.bones.len() {
            return Err(AnimError::BoneOutOfBounds {
                index: local_pose.len(),
                count: self.bones.len(),
            });
        }
        let mut model = vec![BoneTransform::default(); self.bones.len()];
        for (idx, bone) in self.bones.iter().enumerate() {
            let local = local_pose[idx];
            if let Some(parent_idx) = bone.parent {
                if parent_idx >= idx && parent_idx >= model.len() {
                    return Err(AnimError::BoneOutOfBounds {
                        index: parent_idx,
                        count: self.bones.len(),
                    });
                }
                let p = model[parent_idx];
                model[idx] = BoneTransform {
                    translation: p.translation + p.rotation * (p.scale * local.translation),
                    rotation: (p.rotation * local.rotation).normalize(),
                    scale: p.scale * local.scale,
                };
            } else {
                model[idx] = local;
            }
        }
        Ok(model)
    }
}

/// Discrete event emitted on an animation event track when playback crosses `time_s`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimEventMarker {
    /// Trigger timestamp in seconds.
    pub time_s: f32,
    /// Signal/event name (e.g. `"footstep_left"`, `"muzzle_flash"`).
    pub event_name: String,
    /// Optional compact JSON or string payload.
    pub payload: String,
}

/// Named bone translation/rotation channel set inside an [`AnimClip`].
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct BoneTrack {
    /// Target bone name.
    pub bone_name: String,
    /// Translation curves (`[x, y, z]`).
    pub translation: [ScalarCurve; 3],
    /// Euler XYZ rotation curves in radians.
    pub rotation_euler: [ScalarCurve; 3],
}

/// Complete runtime animation clip with bone tracks and event markers.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct AnimClip {
    /// Clip identifier.
    pub name: String,
    /// Total duration in seconds.
    pub duration_s: f32,
    /// Whether playback wraps modulo `duration_s`.
    pub looping: bool,
    /// Bone animation tracks.
    pub bone_tracks: Vec<BoneTrack>,
    /// Ordered event markers.
    pub events: Vec<AnimEventMarker>,
}

impl AnimClip {
    /// Evaluates local bone transforms onto `skeleton`'s bind pose at `time_s`.
    pub fn sample_pose(&self, skeleton: &SkeletonDef, time_s: f32) -> Vec<BoneTransform> {
        let t = if self.looping && self.duration_s > f32::EPSILON {
            time_s.rem_euclid(self.duration_s)
        } else {
            time_s.clamp(0.0, self.duration_s.max(0.0))
        };
        let mut pose: Vec<BoneTransform> = skeleton.bones.iter().map(|b| b.bind_local).collect();
        for track in &self.bone_tracks {
            let Some(idx) = skeleton.find_bone(&track.bone_name) else {
                continue;
            };
            let tx = if track.translation[0].keys.is_empty() {
                pose[idx].translation.x
            } else {
                track.translation[0].sample(t)
            };
            let ty = if track.translation[1].keys.is_empty() {
                pose[idx].translation.y
            } else {
                track.translation[1].sample(t)
            };
            let tz = if track.translation[2].keys.is_empty() {
                pose[idx].translation.z
            } else {
                track.translation[2].sample(t)
            };
            let rx = track.rotation_euler[0].sample(t);
            let ry = track.rotation_euler[1].sample(t);
            let rz = track.rotation_euler[2].sample(t);
            pose[idx].translation = Vec3::new(tx, ty, tz);
            pose[idx].rotation = Quat::from_euler(glam::EulerRot::XYZ, rx, ry, rz).normalize();
        }
        pose
    }

    /// Returns event markers crossed during the interval `(prev_time_s, curr_time_s]`.
    pub fn collect_events(&self, prev_time_s: f32, curr_time_s: f32) -> Vec<&AnimEventMarker> {
        self.events
            .iter()
            .filter(|ev| ev.time_s > prev_time_s && ev.time_s <= curr_time_s)
            .collect()
    }
}

/// Bone mapping table for VRM/humanoid retargeting between two skeletons.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct RetargetMap {
    /// Map from source bone name to target bone name.
    pub bone_map: BTreeMap<String, String>,
}

impl RetargetMap {
    /// Applies source local rotations onto `target` bind pose using mapped bone names.
    pub fn retarget_pose(
        &self,
        source_skel: &SkeletonDef,
        source_pose: &[BoneTransform],
        target_skel: &SkeletonDef,
    ) -> Vec<BoneTransform> {
        let mut out: Vec<BoneTransform> = target_skel.bones.iter().map(|b| b.bind_local).collect();
        for (src_name, dst_name) in &self.bone_map {
            let (Some(si), Some(di)) = (
                source_skel.find_bone(src_name),
                target_skel.find_bone(dst_name),
            ) else {
                continue;
            };
            if let Some(src_bone) = source_pose.get(si) {
                out[di].rotation = src_bone.rotation;
            }
        }
        out
    }
}

/// Codeless mechanical property driver (`target = clamp(source * scale + offset, min, max)`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MechanicalDriver {
    /// Logical driver name (e.g. `"front_left_suspension"`).
    pub name: String,
    /// Source property channel (e.g. `"wheel_compression"`).
    pub source_channel: String,
    /// Target joint or bone property (e.g. `"strut_y_offset"`).
    pub target_channel: String,
    /// Linear multiplier applied to source value.
    pub scale: f32,
    /// Constant bias added after scaling.
    pub offset: f32,
    /// Minimum clamped output value.
    pub clamp_min: f32,
    /// Maximum clamped output value.
    pub clamp_max: f32,
}

impl MechanicalDriver {
    /// Evaluates the clamped linear driver output for `source_value`.
    pub fn evaluate(&self, source_value: f32) -> f32 {
        (source_value * self.scale + self.offset).clamp(self.clamp_min, self.clamp_max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cubic_curve_interpolates_and_clamps() {
        let mut curve = ScalarCurve::default();
        curve.insert_key(ScalarKeyframe::cubic(0.0, 0.0, 0.0, 2.0));
        curve.insert_key(ScalarKeyframe::cubic(1.0, 1.0, 0.0, 0.0));
        assert!((curve.sample(-1.0) - 0.0).abs() < 1e-5);
        assert!((curve.sample(2.0) - 1.0).abs() < 1e-5);
        let mid = curve.sample(0.5);
        assert!(mid > 0.5 && mid < 1.0, "unexpected mid sample: {mid}");
    }
}
