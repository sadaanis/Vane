//! 3D Replay Director & Photo Mode (`vane-replay`, Phase 38).

use glam::Vec3;
use serde::{Deserialize, Serialize};

/// Photo Mode camera override settings (never mutates authoritative simulation state).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PhotoModeCamera {
    /// Free-camera offset relative to subject.
    pub offset: Vec3,
    /// Vertical FOV in degrees.
    pub fov_deg: f32,
    /// Camera roll angle in degrees (`Dutch angle`).
    pub roll_deg: f32,
    /// Focal distance for depth-of-field (`m`).
    pub focus_distance_m: f32,
    /// Simulated lens aperture (`f-stop`).
    pub aperture_f: f32,
}

impl Default for PhotoModeCamera {
    fn default() -> Self {
        Self {
            offset: Vec3::new(0.0, 2.0, 6.0),
            fov_deg: 50.0,
            roll_deg: 0.0,
            focus_distance_m: 6.0,
            aperture_f: 2.8,
        }
    }
}

/// Replay playback scrubber state supporting freeze-frame, slow-mo, and reverse scrubbing.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ReplayDirectorState {
    /// Current playback tick cursor.
    pub current_tick: u32,
    /// Total recorded ticks in the replay buffer.
    pub total_ticks: u32,
    /// Playback speed multiplier (`0.0` paused, `0.25` slow-mo, `1.0` real-time).
    pub speed: f32,
}

impl ReplayDirectorState {
    /// Scrubs safely clamped inside `[0, total_ticks]`.
    pub fn seek(&mut self, tick: u32) {
        self.current_tick = tick.min(self.total_ticks);
    }
}
