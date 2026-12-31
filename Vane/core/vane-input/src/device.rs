//! Device profiles, gyro/touchpad/paddle telemetry, dynamic platform button glyphs,
//! radial deadzones, and dual-motor rumble requests.

use std::collections::VecDeque;

use bevy::prelude::{Resource, Vec2, Vec3};
use serde::{Deserialize, Serialize};

/// Detected active input device family driving dynamic UI button glyphs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum GamepadPlatform {
    /// Sony DualSense / DualShock.
    PlayStation,
    /// Microsoft Xbox Series / One.
    Xbox,
    /// Nintendo Switch Pro / Joy-Con.
    Nintendo,
    /// Valve Steam Deck.
    SteamDeck,
    /// Keyboard + Mouse (default desktop fallback).
    #[default]
    KeyboardMouse,
    /// Touchscreen overlay.
    Touch,
}

/// Active low-level controller backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ControllerBackendKind {
    /// Native SDL3 backend (`bevy_sdl_gamepad 0.1.0`).
    Sdl3Native,
    /// Browser/fallback `gilrs` backend (`bevy_gilrs 0.20.1`).
    GilrsFallback,
    /// Headless virtual backend for CI/tests.
    HeadlessVirtual,
}

/// Live analog, IMU gyro/accel, touchpad, and back-paddle telemetry snapshot.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct ControllerTelemetry {
    /// Left analog stick (`-1..=1`).
    pub left_stick: Vec2,
    /// Right analog stick (`-1..=1`).
    pub right_stick: Vec2,
    /// Left analog trigger (`0..=1`).
    pub left_trigger: f32,
    /// Right analog trigger (`0..=1`).
    pub right_trigger: f32,
    /// IMU gyroscope angular velocity in rad/s.
    pub gyro_rad_s: Vec3,
    /// IMU accelerometer in m/s^2.
    pub accel_m_s2: Vec3,
    /// Capacitive touchpad normalized position (`0..=1`), when touched.
    pub touchpad_pos: Option<Vec2>,
    /// Four rear paddle buttons (`[L4, R4, L5, R5]`).
    pub back_paddles: [bool; 4],
}

/// Dual-motor haptic rumble command queued for connected hardware.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RumbleRequest {
    /// Target gamepad index.
    pub gamepad_id: u32,
    /// Low-frequency motor strength (`0.0..=1.0`).
    pub low_freq: f32,
    /// High-frequency motor strength (`0.0..=1.0`).
    pub high_freq: f32,
    /// Duration in milliseconds.
    pub duration_ms: u32,
}

/// Bevy resource tracking active device hot-swaps, glyphs, deadzones, telemetry, and rumble queue.
#[derive(Resource, Debug)]
pub struct UniversalControllerState {
    /// Currently active input family driving UI prompts.
    pub active_platform: GamepadPlatform,
    /// Backend powering controller events.
    pub backend: ControllerBackendKind,
    /// Latest sensor/analog telemetry frame.
    pub telemetry: ControllerTelemetry,
    /// Inner radial deadzone (`0.0..=0.45`).
    pub deadzone: f32,
    /// Response curve exponent (`1.0` linear, `2.0` fine aim).
    pub response_curve: f32,
    /// Counter incremented on every live device hot-swap.
    pub hot_swap_count: u64,
    rumble_queue: VecDeque<RumbleRequest>,
}

impl Default for UniversalControllerState {
    fn default() -> Self {
        Self {
            active_platform: GamepadPlatform::KeyboardMouse,
            backend: ControllerBackendKind::HeadlessVirtual,
            telemetry: ControllerTelemetry::default(),
            deadzone: 0.12,
            response_curve: 1.35,
            hot_swap_count: 0,
            rumble_queue: VecDeque::new(),
        }
    }
}

impl UniversalControllerState {
    /// Constructs a controller state initialized with the given [`ControllerBackendKind`].
    pub fn with_backend(backend: ControllerBackendKind) -> Self {
        Self {
            backend,
            ..Self::default()
        }
    }

    /// Notifies the state machine of live input activity from `platform`, hot-swapping active
    /// button glyphs immediately when the device changes.
    pub fn on_device_activity(&mut self, platform: GamepadPlatform) {
        if self.active_platform != platform {
            self.active_platform = platform;
            self.hot_swap_count += 1;
        }
    }

    /// Returns the dynamic button glyph string for a logical UI/gameplay action.
    pub fn glyph_for(&self, action: &str) -> &'static str {
        match (self.active_platform, action) {
            (GamepadPlatform::PlayStation, "confirm") => "Cross",
            (GamepadPlatform::PlayStation, "cancel") => "Circle",
            (GamepadPlatform::PlayStation, "action_left") => "Square",
            (GamepadPlatform::PlayStation, "action_top") => "Triangle",
            (GamepadPlatform::PlayStation | GamepadPlatform::SteamDeck, "fire") => "R2",
            (GamepadPlatform::PlayStation | GamepadPlatform::SteamDeck, "aim") => "L2",
            (
                GamepadPlatform::Xbox | GamepadPlatform::Nintendo | GamepadPlatform::SteamDeck,
                "confirm",
            ) => "A",
            (
                GamepadPlatform::Xbox | GamepadPlatform::Nintendo | GamepadPlatform::SteamDeck,
                "cancel",
            ) => "B",
            (GamepadPlatform::Xbox, "action_left") | (GamepadPlatform::Nintendo, "action_top") => {
                "X"
            }
            (GamepadPlatform::Xbox, "action_top") | (GamepadPlatform::Nintendo, "action_left") => {
                "Y"
            }
            (GamepadPlatform::Xbox, "fire") => "RT",
            (GamepadPlatform::Xbox, "aim") => "LT",
            (GamepadPlatform::Nintendo, "fire") => "ZR",
            (GamepadPlatform::Nintendo, "aim") => "ZL",
            (GamepadPlatform::SteamDeck, "paddle_l") => "L4",
            (GamepadPlatform::SteamDeck, "paddle_r") => "R4",
            (GamepadPlatform::Touch, "confirm") => "Tap",
            (GamepadPlatform::Touch, "cancel") => "Back",
            (GamepadPlatform::KeyboardMouse, "confirm") => "Enter",
            (GamepadPlatform::KeyboardMouse, "cancel") => "Esc",
            (GamepadPlatform::KeyboardMouse, "fire") => "LMB",
            (GamepadPlatform::KeyboardMouse, "aim") => "RMB",
            _ => "?",
        }
    }

    /// Applies radial deadzone + exponential sensitivity curve to an analog stick reading.
    pub fn shape_stick(&self, raw: Vec2) -> Vec2 {
        let len = raw.length();
        let dz = self.deadzone.clamp(0.0, 0.45);
        if len <= dz {
            return Vec2::ZERO;
        }
        let norm = ((len - dz) / (1.0 - dz)).clamp(0.0, 1.0);
        let curved = norm.powf(self.response_curve.clamp(0.5, 4.0));
        raw.normalize_or_zero() * curved
    }

    /// Enqueues a dual-motor haptic rumble pulse.
    pub fn queue_rumble(&mut self, req: RumbleRequest) {
        if self.rumble_queue.len() >= 64 {
            self.rumble_queue.pop_front();
        }
        self.rumble_queue.push_back(RumbleRequest {
            low_freq: req.low_freq.clamp(0.0, 1.0),
            high_freq: req.high_freq.clamp(0.0, 1.0),
            ..req
        });
    }

    /// Drains queued rumble pulses for hardware dispatch.
    pub fn drain_rumble(&mut self) -> Vec<RumbleRequest> {
        self.rumble_queue.drain(..).collect()
    }

    /// Maps vendor/product names reported by SDL3/OS into a [`GamepadPlatform`].
    pub fn classify_device_name(name: &str) -> GamepadPlatform {
        let lower = name.to_lowercase();
        if lower.contains("dualsense")
            || lower.contains("dualshock")
            || lower.contains("playstation")
            || lower.contains("sony")
        {
            GamepadPlatform::PlayStation
        } else if lower.contains("steam deck") || lower.contains("neptune") {
            GamepadPlatform::SteamDeck
        } else if lower.contains("switch")
            || lower.contains("nintendo")
            || lower.contains("joy-con")
        {
            GamepadPlatform::Nintendo
        } else {
            GamepadPlatform::Xbox
        }
    }
}
