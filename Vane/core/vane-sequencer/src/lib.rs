//! Editor-only Multi-Actor Sequencer & Offline 4K HDR Movie Render Queue (`vane-sequencer`).

use glam::Vec3;
use serde::{Deserialize, Serialize};
use vane_anim::{AnimEventMarker, ScalarCurve};

/// Camera cut segment on a sequencer timeline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CameraCut {
    /// Start timestamp in seconds.
    pub start_s: f32,
    /// End timestamp in seconds.
    pub end_s: f32,
    /// Active camera actor ID.
    pub camera_id: u64,
    /// Camera vertical field-of-view curve in degrees.
    pub fov_deg: ScalarCurve,
}

/// Actor transform/clip track inside a [`CutsceneSequence`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActorSequenceTrack {
    /// Logical entity ID.
    pub actor_id: u64,
    /// Actor display label.
    pub label: String,
    /// Position curves (`[X, Y, Z]`).
    pub position: [ScalarCurve; 3],
    /// Animation clip asset name active during the track.
    pub active_clip: String,
}

/// Complete multi-actor cutscene timeline.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CutsceneSequence {
    /// Cutscene title.
    pub name: String,
    /// Total duration in seconds.
    pub duration_s: f32,
    /// Camera cut track.
    pub camera_cuts: Vec<CameraCut>,
    /// Multi-actor animation/transform tracks.
    pub actor_tracks: Vec<ActorSequenceTrack>,
    /// Audio/VaneBit cue markers.
    pub cues: Vec<AnimEventMarker>,
}

/// Offline frame-accurate Movie Render Queue configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MovieRenderJob {
    /// Output width in pixels (`3840` for 4K UHD).
    pub width: u32,
    /// Output height in pixels (`2160` for 4K UHD).
    pub height: u32,
    /// Locked deterministic frame rate (`60` for 60 FPS).
    pub fps: u32,
    /// True for 10-bit PQ/HDR10 / linear EXR frame output.
    pub hdr_enabled: bool,
    /// Output directory for frame sequence or encoded video.
    pub output_path: String,
}

impl MovieRenderJob {
    /// Standard 4K 60 FPS HDR trailer render preset.
    pub fn uhd_60_hdr(output_path: impl Into<String>) -> Self {
        Self {
            width: 3840,
            height: 2160,
            fps: 60,
            hdr_enabled: true,
            output_path: output_path.into(),
        }
    }

    /// Computes total exact frame count for `sequence`.
    pub fn total_frames(&self, sequence: &CutsceneSequence) -> u64 {
        let frames = (f64::from(sequence.duration_s.max(0.0)) * f64::from(self.fps.max(1))).round();
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        {
            frames as u64
        }
    }
}

/// Evaluated deterministic snapshot for one offline Movie Render Queue frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvaluatedFrame {
    /// Zero-based frame index.
    pub frame_index: u64,
    /// Exact frame timestamp (`frame_index / fps`).
    pub time_s: f32,
    /// Active camera actor ID (if any cut covers `time_s`).
    pub active_camera_id: Option<u64>,
    /// Active camera vertical FOV (`degrees`).
    pub camera_fov_deg: f32,
    /// Evaluated positions for each actor track.
    pub actor_positions: Vec<(u64, Vec3)>,
    /// Cues fired strictly inside this frame step.
    pub triggered_cues: Vec<String>,
}

/// Evaluates every frame of `sequence` at locked `job.fps` intervals with zero dropped frames.
pub fn evaluate_movie_render_queue(
    sequence: &CutsceneSequence,
    job: &MovieRenderJob,
) -> Vec<EvaluatedFrame> {
    let fps = job.fps.max(1);
    let count = job.total_frames(sequence);
    #[allow(clippy::cast_precision_loss)]
    let dt = 1.0_f32 / fps as f32;
    let mut frames = Vec::with_capacity(usize::try_from(count).unwrap_or(0));

    for idx in 0..count {
        #[allow(clippy::cast_precision_loss)]
        let time_s = idx as f32 * dt;
        let prev_s = if idx == 0 { -1.0 } else { time_s - dt };

        let cut = sequence
            .camera_cuts
            .iter()
            .find(|c| time_s >= c.start_s && time_s < c.end_s);
        let active_camera_id = cut.map(|c| c.camera_id);
        let camera_fov_deg = cut.map_or(60.0, |c| {
            if c.fov_deg.keys.is_empty() {
                60.0
            } else {
                c.fov_deg.sample(time_s)
            }
        });

        let actor_positions = sequence
            .actor_tracks
            .iter()
            .map(|t| {
                (
                    t.actor_id,
                    Vec3::new(
                        t.position[0].sample(time_s),
                        t.position[1].sample(time_s),
                        t.position[2].sample(time_s),
                    ),
                )
            })
            .collect();

        let triggered_cues = sequence
            .cues
            .iter()
            .filter(|c| c.time_s > prev_s && c.time_s <= time_s)
            .map(|c| c.event_name.clone())
            .collect();

        frames.push(EvaluatedFrame {
            frame_index: idx,
            time_s,
            active_camera_id,
            camera_fov_deg,
            actor_positions,
            triggered_cues,
        });
    }
    frames
}
