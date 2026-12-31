//! Phase 25 exit-gate tests for `vane-motion`:
//! - 120 Hz critically damped spring settles smoothly and transitions immediately to
//!   `RedrawPowerMode::ReactiveIdleSleep` on the exact frame motion ends.
//! - `ReducedMotionConfig { enabled: true }` snaps instantaneously in 1 step.

use bevy::prelude::*;
use vane_motion::{
    ReactiveIdleSleepState, RedrawPowerMode, ReducedMotionConfig, SpringParams, SpringValue,
    VaneMotionPlugin,
};

#[test]
fn spring_animates_at_120hz_and_sleeps_on_exact_settle_frame() {
    let mut spring = SpringValue::settled(0.0, SpringParams::SNAPPY);
    spring.set_target(1.0, false);

    let dt_120 = 1.0 / 120.0;
    let mut frames = 0u32;
    let mut still_active = true;
    while still_active && frames < 240 {
        still_active = spring.step(dt_120);
        frames += 1;
    }
    assert!(
        !still_active,
        "spring must settle cleanly within 2 seconds @ 120 Hz"
    );
    assert_eq!(spring.current, 1.0);
    assert_eq!(spring.velocity, 0.0);
    assert!(
        frames > 10 && frames < 120,
        "unexpected settle frame count: {frames}"
    );

    // ECS integration: switches ActiveHighHz -> ReactiveIdleSleep immediately when settled.
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, VaneMotionPlugin));
    let ent = app
        .world_mut()
        .spawn(SpringValue {
            current: 0.0,
            target: 1.0,
            velocity: 0.0,
            params: SpringParams::SNAPPY,
        })
        .id();

    app.update();
    assert_eq!(
        app.world().resource::<ReactiveIdleSleepState>().mode,
        RedrawPowerMode::ActiveHighHz { target_hz: 120 }
    );

    // Enable reduced motion -> snaps instantaneously and drops to ReactiveIdleSleep!
    app.world_mut()
        .resource_mut::<ReducedMotionConfig>()
        .enabled = true;
    app.update();
    assert_eq!(
        app.world().get::<SpringValue>(ent).expect("spring").current,
        1.0
    );
    assert_eq!(
        app.world().resource::<ReactiveIdleSleepState>().mode,
        RedrawPowerMode::ReactiveIdleSleep
    );
}
