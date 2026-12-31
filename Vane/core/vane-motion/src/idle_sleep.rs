//! Reactive power-mode scheduler dropping instantly back to zero-work sleep the exact frame
//! all spring and tween animations settle (`< 0.5%` idle CPU target).

use bevy::prelude::*;

use crate::presets::ReducedMotionConfig;
use crate::spring::{SpringValue, SpringVec2};

/// Active redraw cadence selected by [`ReactiveIdleSleepState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RedrawPowerMode {
    /// High-refresh animation active (`120` or `240` Hz target).
    ActiveHighHz {
        /// Target display refresh rate during animation.
        target_hz: u32,
    },
    /// Zero-work reactive sleep (no active springs or tweens).
    ReactiveIdleSleep,
}

/// Bevy resource tracking active motion count and current redraw power state.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReactiveIdleSleepState {
    /// Number of currently animating [`SpringValue`] / [`SpringVec2`] components.
    pub active_springs: usize,
    /// Number of externally registered active `bevy_tween` transitions.
    pub active_tweens: usize,
    /// Consecutive frames spent in idle sleep.
    pub settled_frames: u32,
    /// Current redraw power mode.
    pub mode: RedrawPowerMode,
    /// Preferred refresh rate while animating (default `120 Hz`).
    pub active_refresh_hz: u32,
}

impl Default for ReactiveIdleSleepState {
    fn default() -> Self {
        Self {
            active_springs: 0,
            active_tweens: 0,
            settled_frames: 0,
            mode: RedrawPowerMode::ReactiveIdleSleep,
            active_refresh_hz: 120,
        }
    }
}

/// Steps every [`SpringValue`] and [`SpringVec2`] component and switches immediately to
/// [`RedrawPowerMode::ReactiveIdleSleep`] on the exact frame motion settles.
pub fn advance_vane_motion_and_power_mode(
    time: Res<Time>,
    reduced: Res<ReducedMotionConfig>,
    mut sleep: ResMut<ReactiveIdleSleepState>,
    mut scalars: Query<&mut SpringValue>,
    mut vecs: Query<&mut SpringVec2>,
) {
    let dt = if reduced.enabled {
        1.0
    } else {
        time.delta_secs().max(1.0 / 240.0)
    };
    let mut active = 0usize;

    for mut s in &mut scalars {
        if reduced.enabled {
            s.current = s.target;
            s.velocity = 0.0;
        } else if s.step(dt) {
            active += 1;
        }
    }
    for mut v in &mut vecs {
        if reduced.enabled {
            v.x.current = v.x.target;
            v.x.velocity = 0.0;
            v.y.current = v.y.target;
            v.y.velocity = 0.0;
        } else if v.step(dt) {
            active += 1;
        }
    }

    sleep.active_springs = active;
    if active == 0 && sleep.active_tweens == 0 {
        sleep.mode = RedrawPowerMode::ReactiveIdleSleep;
        sleep.settled_frames = sleep.settled_frames.saturating_add(1);
    } else {
        sleep.mode = RedrawPowerMode::ActiveHighHz {
            target_hz: sleep.active_refresh_hz,
        };
        sleep.settled_frames = 0;
    }
}
