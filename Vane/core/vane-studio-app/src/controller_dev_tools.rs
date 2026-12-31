//! Controller-First VANE VANTAGE Dev Tools (Phase 28).
//!
//! Includes:
//! - Live virtual controller telemetry pad (sticks, triggers, buttons, gyro).
//! - 1-click glyph preview switcher (`DualSense`, `Xbox`, `Switch`, `Steam Deck`, `KB+M`, `Touch`).
//! - Gamepad-only viewport camera orbit/pan & editor playtest action router.
//! - Haptic rumble curve editor & playback sampler.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

/// 1-click glyph preview profile shown inside Vane VANTAGE.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum GlyphPreviewProfile {
    /// `PlayStation` `DualSense` (`Cross / Circle / Square / Triangle`).
    DualSense,
    /// Xbox Wireless (`A / B / X / Y`).
    #[default]
    Xbox,
    /// Nintendo Switch Pro (`B / A / Y / X`).
    SwitchPro,
    /// Steam Deck (`A / B / X / Y + L4/R4/L5/R5`).
    SteamDeck,
    /// Keyboard + Mouse hints.
    KeyboardMouse,
    /// Mobile Touch virtual controls.
    Touch,
}

impl GlyphPreviewProfile {
    /// Returns the primary confirm glyph label for UI previews.
    pub const fn confirm_glyph(self) -> &'static str {
        match self {
            Self::DualSense => "Cross (×)",
            Self::Xbox | Self::SteamDeck => "A",
            Self::SwitchPro => "B",
            Self::KeyboardMouse => "Enter / Space",
            Self::Touch => "Tap",
        }
    }
}

/// Editable dual-motor haptic rumble curve sample point.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HapticKeyframe {
    /// Time offset in seconds.
    pub time_s: f32,
    /// Low-frequency (heavy) motor amplitude in `[0, 1]`.
    pub low_freq: f32,
    /// High-frequency (crisp) motor amplitude in `[0, 1]`.
    pub high_freq: f32,
}

/// Haptic rumble waveform editable directly in Vane VANTAGE.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct HapticCurve {
    /// Effect label (e.g. `"shield_impact"`).
    pub name: String,
    /// Ordered keyframes.
    pub keyframes: Vec<HapticKeyframe>,
}

impl HapticCurve {
    /// Evaluates `(low_freq, high_freq)` linearly at `time_s`.
    pub fn sample(&self, time_s: f32) -> (f32, f32) {
        let Some(first) = self.keyframes.first() else {
            return (0.0, 0.0);
        };
        if time_s <= first.time_s || self.keyframes.len() == 1 {
            return (first.low_freq, first.high_freq);
        }
        let Some(last) = self.keyframes.last() else {
            return (0.0, 0.0);
        };
        if time_s >= last.time_s {
            return (0.0, 0.0);
        }
        let idx = self
            .keyframes
            .partition_point(|k| k.time_s <= time_s)
            .saturating_sub(1);
        let a = self.keyframes[idx];
        let b = self.keyframes[idx + 1];
        let t = ((time_s - a.time_s) / (b.time_s - a.time_s).max(1e-5)).clamp(0.0, 1.0);
        (
            a.low_freq + (b.low_freq - a.low_freq) * t,
            a.high_freq + (b.high_freq - a.high_freq) * t,
        )
    }
}

/// Live virtual controller state enabling complete controller-only edit + playtest flows.
#[derive(Resource, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ControllerDevToolsState {
    /// Currently previewed glyph set.
    pub glyph_preview: GlyphPreviewProfile,
    /// Left thumbstick vector `[-1, 1]`.
    pub left_stick: [f32; 2],
    /// Right thumbstick vector `[-1, 1]`.
    pub right_stick: [f32; 2],
    /// Analog left/right trigger values `[0, 1]`.
    pub triggers: [f32; 2],
    /// Viewport orbit yaw/pitch driven by right stick (`radians`).
    pub orbit_yaw_pitch: [f32; 2],
    /// Selected entity offset driven by left stick (`m`).
    pub cursor_world_xz: [f32; 2],
    /// Whether virtual playtest mode was launched via controller (`Start / Menu`).
    pub playtest_active: bool,
    /// Currently loaded haptic waveform.
    pub active_haptic: HapticCurve,
    /// Last sampled `(low, high)` haptic playback intensity.
    pub last_haptic_output: (f32, f32),
}

impl Default for ControllerDevToolsState {
    fn default() -> Self {
        Self {
            glyph_preview: GlyphPreviewProfile::DualSense,
            left_stick: [0.0; 2],
            right_stick: [0.0; 2],
            triggers: [0.0; 2],
            orbit_yaw_pitch: [0.0; 2],
            cursor_world_xz: [0.0; 2],
            playtest_active: false,
            active_haptic: HapticCurve {
                name: "confirm_pulse".to_owned(),
                keyframes: vec![
                    HapticKeyframe {
                        time_s: 0.0,
                        low_freq: 0.4,
                        high_freq: 0.8,
                    },
                    HapticKeyframe {
                        time_s: 0.12,
                        low_freq: 0.0,
                        high_freq: 0.0,
                    },
                ],
            },
            last_haptic_output: (0.0, 0.0),
        }
    }
}

impl ControllerDevToolsState {
    /// Applies one virtual gamepad step to navigate the viewport, toggle playtest, and play haptics.
    pub fn apply_virtual_step(
        &mut self,
        left_stick: [f32; 2],
        right_stick: [f32; 2],
        toggle_playtest: bool,
        dt_s: f32,
    ) {
        self.left_stick = left_stick;
        self.right_stick = right_stick;
        self.cursor_world_xz[0] += left_stick[0] * dt_s * 5.0;
        self.cursor_world_xz[1] += left_stick[1] * dt_s * 5.0;
        self.orbit_yaw_pitch[0] += right_stick[0] * dt_s * 2.0;
        self.orbit_yaw_pitch[1] =
            (self.orbit_yaw_pitch[1] + right_stick[1] * dt_s * 2.0).clamp(-1.4, 1.4);
        if toggle_playtest {
            self.playtest_active = !self.playtest_active;
            self.last_haptic_output = self.active_haptic.sample(0.02);
        }
    }
}
