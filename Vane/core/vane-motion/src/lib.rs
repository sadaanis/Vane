//! Silky-smooth 120/240 Hz GUI motion engine (`vane-motion`) for `vane-client`, Vane VANTAGE,
//! and in-game creator HUDs.

pub mod idle_sleep;
pub mod presets;
pub mod spring;

use bevy::prelude::*;

pub use bevy_tween;
pub use idle_sleep::{ReactiveIdleSleepState, RedrawPowerMode, advance_vane_motion_and_power_mode};
pub use presets::{FrostedGlassStyle, MotionPreset, ReducedMotionConfig};
pub use spring::{SpringParams, SpringValue, SpringVec2};

/// Bevy plugin registering `vane-motion` spring physics, `bevy_tween` interpolation,
/// `prefers-reduced-motion`, and instant zero-CPU [`ReactiveIdleSleepState`] transitions.
#[derive(Debug, Clone, Copy, Default)]
pub struct VaneMotionPlugin;

impl Plugin for VaneMotionPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(bevy_tween::TweenCorePlugin::<()>::default())
            .init_resource::<ReducedMotionConfig>()
            .init_resource::<ReactiveIdleSleepState>()
            .add_systems(Update, advance_vane_motion_and_power_mode);
    }
}
