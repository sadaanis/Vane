//! Editor-only Animation Studio (`vane-anim-studio`) — NEVER linked into `vane-client` or `vane-server`.
//!
//! Includes:
//! - Analytic 2-bone Control Rig IK solver.
//! - Dope sheet & Bezier curve editing helpers.
//! - Physics-to-keyframe baking.
//! - Live Motion-Capture Path Recording with Ramer-Douglas-Peucker simplification into smooth Bezier curves.
//! - Vane MCP co-animator edit command descriptors.

use glam::Vec3;
use serde::{Deserialize, Serialize};
use vane_anim::{AnimClip, AnimEventMarker, BoneTrack, ScalarCurve, ScalarKeyframe};

/// Two-bone analytic IK pose solution (shoulder/hip -> elbow/knee -> wrist/ankle).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TwoBoneIkResult {
    /// Solved mid-joint world position (elbow/knee).
    pub mid_pos: Vec3,
    /// Solved end-effector world position (clamped to max reach).
    pub end_pos: Vec3,
}

/// Solves a deterministic 2-bone analytic IK chain with a pole vector hint.
pub fn solve_two_bone_ik(
    root: Vec3,
    target: Vec3,
    pole: Vec3,
    len_upper: f32,
    len_lower: f32,
) -> TwoBoneIkResult {
    let to_target = target - root;
    let max_reach = (len_upper + len_lower - 1e-4).max(1e-3);
    let min_reach = (len_upper - len_lower).abs() + 1e-4;
    let dist_raw = to_target.length();
    let dir = if dist_raw > 1e-5 {
        to_target / dist_raw
    } else {
        Vec3::Y
    };
    let dist = dist_raw.clamp(min_reach, max_reach);

    let cos_angle = ((len_upper * len_upper + dist * dist - len_lower * len_lower)
        / (2.0 * len_upper * dist))
        .clamp(-1.0, 1.0);
    let sin_angle = (1.0 - cos_angle * cos_angle).max(0.0).sqrt();

    let pole_dir_raw = pole - root;
    let bend_raw = pole_dir_raw - dir * pole_dir_raw.dot(dir);
    let bend = if bend_raw.length_squared() > 1e-6 {
        bend_raw.normalize()
    } else {
        dir.any_orthogonal_vector().normalize()
    };

    let mid_pos = root + (dir * cos_angle + bend * sin_angle) * len_upper;
    let end_pos = root + dir * dist;
    TwoBoneIkResult { mid_pos, end_pos }
}

/// Recorded raw motion-capture path sample.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MotionSample {
    /// Timestamp in seconds since recording started.
    pub time_s: f32,
    /// Captured world/local position.
    pub position: Vec3,
}

/// Simplifies a recorded 3D motion path with Ramer-Douglas-Peucker into smooth cubic Bezier curves.
pub fn smooth_motion_path_to_clip(
    clip_name: &str,
    bone_name: &str,
    samples: &[MotionSample],
    epsilon_m: f32,
) -> AnimClip {
    if samples.is_empty() {
        return AnimClip {
            name: clip_name.to_owned(),
            ..AnimClip::default()
        };
    }

    let kept_indices = rdp_simplify(samples, epsilon_m.max(1e-4));
    let mut curves = [
        ScalarCurve::default(),
        ScalarCurve::default(),
        ScalarCurve::default(),
    ];

    for (pos, &idx) in kept_indices.iter().enumerate() {
        let curr = samples[idx];
        let prev = if pos > 0 {
            samples[kept_indices[pos - 1]]
        } else {
            curr
        };
        let next = if pos + 1 < kept_indices.len() {
            samples[kept_indices[pos + 1]]
        } else {
            curr
        };
        let dt_span = (next.time_s - prev.time_s).max(1e-3);
        let vel = (next.position - prev.position) / dt_span;

        for (axis, curve) in curves.iter_mut().enumerate() {
            let v = curr.position[axis];
            let dv = vel[axis];
            curve.insert_key(ScalarKeyframe::cubic(curr.time_s, v, dv, dv));
        }
    }

    let duration_s = samples.last().map_or(0.0, |s| s.time_s);
    AnimClip {
        name: clip_name.to_owned(),
        duration_s,
        looping: false,
        bone_tracks: vec![BoneTrack {
            bone_name: bone_name.to_owned(),
            translation: curves,
            rotation_euler: [
                ScalarCurve::default(),
                ScalarCurve::default(),
                ScalarCurve::default(),
            ],
        }],
        events: vec![AnimEventMarker {
            time_s: duration_s,
            event_name: "motion_path_end".to_owned(),
            payload: String::new(),
        }],
    }
}

/// Bakes discrete physics simulation position samples into a linear [`AnimClip`].
pub fn bake_physics_to_clip(
    clip_name: &str,
    bone_name: &str,
    samples: &[MotionSample],
) -> AnimClip {
    let mut curves = [
        ScalarCurve::default(),
        ScalarCurve::default(),
        ScalarCurve::default(),
    ];
    for s in samples {
        for (axis, curve) in curves.iter_mut().enumerate() {
            curve.insert_key(ScalarKeyframe::linear(s.time_s, s.position[axis]));
        }
    }
    AnimClip {
        name: clip_name.to_owned(),
        duration_s: samples.last().map_or(0.0, |s| s.time_s),
        looping: false,
        bone_tracks: vec![BoneTrack {
            bone_name: bone_name.to_owned(),
            translation: curves,
            rotation_euler: [
                ScalarCurve::default(),
                ScalarCurve::default(),
                ScalarCurve::default(),
            ],
        }],
        events: Vec::new(),
    }
}

fn rdp_simplify(samples: &[MotionSample], epsilon: f32) -> Vec<usize> {
    if samples.len() <= 2 {
        return (0..samples.len()).collect();
    }
    let mut keep = vec![false; samples.len()];
    keep[0] = true;
    keep[samples.len() - 1] = true;
    let mut stack = vec![(0_usize, samples.len() - 1)];

    while let Some((start, end)) = stack.pop() {
        if end <= start + 1 {
            continue;
        }
        let a = samples[start].position;
        let b = samples[end].position;
        let ab = b - a;
        let ab_len_sq = ab.length_squared();

        let mut max_dist = -1.0_f32;
        let mut max_idx = start;
        for (i, s) in samples.iter().enumerate().take(end).skip(start + 1) {
            let proj = if ab_len_sq > 1e-8 {
                ((s.position - a).dot(ab) / ab_len_sq).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let closest = a + ab * proj;
            let dist = s.position.distance(closest);
            if dist > max_dist {
                max_dist = dist;
                max_idx = i;
            }
        }
        if max_dist > epsilon {
            keep[max_idx] = true;
            stack.push((start, max_idx));
            stack.push((max_idx, end));
        }
    }

    keep.into_iter()
        .enumerate()
        .filter_map(|(i, k)| k.then_some(i))
        .collect()
}

/// Command issued by Vane MCP co-animator to author keyframes or event markers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum CoAnimatorCommand {
    /// Insert a keyframe onto a bone translation axis (`0=X, 1=Y, 2=Z`).
    SetTranslationKey {
        /// Target bone name.
        bone_name: String,
        /// Axis index (`0`, `1`, or `2`).
        axis: usize,
        /// Keyframe data.
        key: ScalarKeyframe,
    },
    /// Append an event marker onto the clip.
    AddEvent(AnimEventMarker),
}
