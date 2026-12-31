//! Phase 25 exit-gate tests for Universal Controller Stack (`vane-input`).

use bevy::prelude::Vec2;
use vane_input::{
    GamepadPlatform, NavDirection, RumbleRequest, SpatialFocusNavigator, SpatialNavNode,
    UniversalControllerState,
};

#[test]
fn hot_swap_dynamic_glyphs_deadzone_rumble_and_spatial_nav() {
    let mut state = UniversalControllerState::default();
    assert_eq!(state.glyph_for("confirm"), "Enter");

    state.on_device_activity(GamepadPlatform::PlayStation);
    assert_eq!(state.glyph_for("confirm"), "Cross");
    assert_eq!(state.glyph_for("fire"), "R2");
    assert_eq!(state.hot_swap_count, 1);

    state.on_device_activity(GamepadPlatform::Xbox);
    assert_eq!(state.glyph_for("confirm"), "A");
    assert_eq!(state.glyph_for("fire"), "RT");
    assert_eq!(state.hot_swap_count, 2);

    state.on_device_activity(GamepadPlatform::SteamDeck);
    assert_eq!(state.glyph_for("paddle_l"), "L4");
    assert_eq!(state.glyph_for("paddle_r"), "R4");

    assert_eq!(
        UniversalControllerState::classify_device_name("Sony DualSense Wireless Controller"),
        GamepadPlatform::PlayStation
    );
    assert_eq!(
        UniversalControllerState::classify_device_name("Steam Deck Controller"),
        GamepadPlatform::SteamDeck
    );

    // Radial deadzone rejects drift and shapes full deflection cleanly.
    assert_eq!(state.shape_stick(Vec2::new(0.05, 0.05)), Vec2::ZERO);
    let full = state.shape_stick(Vec2::new(1.0, 0.0));
    assert!((full.x - 1.0).abs() < 1e-4);

    // Rumble queue clamps intensities.
    state.queue_rumble(RumbleRequest {
        gamepad_id: 0,
        low_freq: 1.5,
        high_freq: -0.2,
        duration_ms: 80,
    });
    let pulses = state.drain_rumble();
    assert_eq!(pulses.len(), 1);
    assert_eq!(pulses[0].low_freq, 1.0);
    assert_eq!(pulses[0].high_freq, 0.0);

    // 2D spatial focus grid navigation + bumper tab cycling.
    let mut nav = SpatialFocusNavigator::default();
    nav.tab_count = 3;
    nav.set_nodes(vec![
        SpatialNavNode {
            id: 1,
            rect_min: Vec2::new(0.0, 0.0),
            rect_max: Vec2::new(100.0, 50.0),
            tab_group: 0,
            enabled: true,
        },
        SpatialNavNode {
            id: 2,
            rect_min: Vec2::new(120.0, 0.0),
            rect_max: Vec2::new(220.0, 50.0),
            tab_group: 0,
            enabled: true,
        },
        SpatialNavNode {
            id: 3,
            rect_min: Vec2::new(0.0, 70.0),
            rect_max: Vec2::new(100.0, 120.0),
            tab_group: 1,
            enabled: true,
        },
    ]);
    assert_eq!(nav.focused_id, Some(1));
    assert_eq!(nav.move_focus(NavDirection::Right), Some(2));
    assert_eq!(nav.move_focus(NavDirection::Left), Some(1));
    assert_eq!(nav.move_focus(NavDirection::Down), Some(3));
    assert_eq!(nav.cycle_tab(1), 1);
    assert_eq!(nav.focused_id, Some(3));
}
