//! Interactive CAD Orbit / Pan / Zoom + Right-Click WASD Fly camera for the live 3D Studio
//! Viewport. Strictly ignores pointer drags that begin over docked `egui` panels.

use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::scene_world::{StudioSceneBridge, StudioViewportCamera};
use crate::viewport::{CameraNavMode, StudioViewportState};

/// Drives the 3D Studio camera from mouse & keyboard inputs when hovering the viewport rect.
pub fn drive_studio_viewport_camera(
    time: Res<Time>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    bridge: Res<StudioSceneBridge>,
    mut vp: ResMut<StudioViewportState>,
    mut cam_q: Query<&mut Transform, With<StudioViewportCamera>>,
) {
    let Ok(mut cam_tf) = cam_q.single_mut() else {
        return;
    };

    let inside_viewport = if let (Ok(win), Some([x, y, w, h])) =
        (window_q.single(), bridge.viewport_rect_pts)
        && let Some(pos) = win.cursor_position()
    {
        pos.x >= x && pos.x <= x + w && pos.y >= y && pos.y <= y + h
    } else {
        false
    };

    let delta = motion.delta;
    if inside_viewport {
        if buttons.pressed(MouseButton::Middle)
            || (buttons.pressed(MouseButton::Left) && keys.pressed(KeyCode::AltLeft))
        {
            vp.nav_mode = CameraNavMode::Orbit;
            vp.yaw_rad -= delta.x * 0.0065;
            vp.pitch_rad = (vp.pitch_rad - delta.y * 0.0065).clamp(-1.42, 1.42);
        }
        if buttons.pressed(MouseButton::Right) {
            vp.nav_mode = CameraNavMode::FlyWasd;
            vp.yaw_rad -= delta.x * 0.0055;
            vp.pitch_rad = (vp.pitch_rad - delta.y * 0.0055).clamp(-1.42, 1.42);
            let rot = Quat::from_euler(EulerRot::YXZ, vp.yaw_rad, vp.pitch_rad, 0.0);
            let mut move_dir = Vec3::ZERO;
            if keys.pressed(KeyCode::KeyW) {
                move_dir += rot * Vec3::NEG_Z;
            }
            if keys.pressed(KeyCode::KeyS) {
                move_dir += rot * Vec3::Z;
            }
            if keys.pressed(KeyCode::KeyA) {
                move_dir += rot * Vec3::NEG_X;
            }
            if keys.pressed(KeyCode::KeyD) {
                move_dir += rot * Vec3::X;
            }
            if keys.pressed(KeyCode::KeyE) {
                move_dir += Vec3::Y;
            }
            if keys.pressed(KeyCode::KeyQ) {
                move_dir -= Vec3::Y;
            }
            if move_dir.length_squared() > 0.0 {
                let step = vp.fly_speed_mps * time.delta_secs();
                vp.focus_point_m += move_dir.normalize() * step;
            }
        } else {
            vp.nav_mode = CameraNavMode::Orbit;
        }
        if scroll.delta.y.abs() > 0.001 {
            vp.orbit_distance_m = (vp.orbit_distance_m - scroll.delta.y * 1.4).clamp(2.5, 160.0);
        }
    }

    // Recompute smooth camera transform from orbit state.
    let rot = Quat::from_euler(EulerRot::YXZ, vp.yaw_rad, vp.pitch_rad, 0.0);
    let cam_pos = vp.focus_point_m + rot * Vec3::new(0.0, 0.0, vp.orbit_distance_m);
    cam_tf.translation = cam_pos;
    cam_tf.look_at(vp.focus_point_m, Vec3::Y);
    vp.camera_pos_m = cam_pos;
}
