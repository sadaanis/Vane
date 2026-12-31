//! Reusable UI motion presets, Dual-Kawase frosted glass tokens, and `prefers-reduced-motion`.

use bevy::prelude::Resource;
use serde::{Deserialize, Serialize};

/// Standardized Project Vane UI animation presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MotionPreset {
    /// Subtle hover lift (`+2 px`).
    HoverLift,
    /// Tactile press compression (`0.97x`).
    PressCompress,
    /// Sliding drawer panel.
    SlideDrawer,
    /// Staggered card reveal in library/browser shelves.
    StaggerCard {
        /// Zero-based reveal index.
        index: usize,
    },
    /// Animated controller spatial focus ring.
    FocusRing,
}

/// Dual-Kawase frosted glass styling aligned with Project Vane slate `#121821` / teal `#14B8A6`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FrostedGlassStyle {
    /// Blur radius in logical pixels.
    pub blur_radius_px: f32,
    /// Slate surface tint (`RGBA 0..=1`).
    pub tint_rgba: [f32; 4],
    /// Hairline border opacity (`0..=1`).
    pub border_alpha: f32,
}

impl Default for FrostedGlassStyle {
    fn default() -> Self {
        Self {
            blur_radius_px: 14.0,
            tint_rgba: [0.071, 0.094, 0.129, 0.78], // #121821 @ 78%
            border_alpha: 0.22,
        }
    }
}

/// Global accessibility toggle honoring OS `prefers-reduced-motion`.
#[derive(Resource, Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReducedMotionConfig {
    /// When `true`, all springs snap instantaneously to target with zero animation frames.
    pub enabled: bool,
}
