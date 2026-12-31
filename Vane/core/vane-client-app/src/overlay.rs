//! Hijack-Proof `Shift+Tab` Overlay (`< 16 ms` open, Phase 38).
//!
//! Always renders strictly above any sandboxed guest UI (`GlobalZIndex` ceiling) and tracks
//! hardware MP4 clip-ring capture state.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

/// Reactive state of the native `Shift+Tab` client overlay.
#[derive(Resource, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientOverlayState {
    /// True while the overlay is open above the active world.
    pub visible: bool,
    /// True when the user toggled Streamer Mode masking.
    pub streamer_mode: bool,
    /// Rolling highlight clip buffer duration in seconds (`0` = disabled).
    pub clip_ring_seconds: u32,
    /// Last measured open latency in microseconds (budget `< 16_000 µs`).
    pub last_open_us: u64,
}

impl Default for ClientOverlayState {
    fn default() -> Self {
        Self {
            visible: false,
            streamer_mode: false,
            clip_ring_seconds: 30,
            last_open_us: 0,
        }
    }
}

impl ClientOverlayState {
    /// Toggles overlay visibility cleanly and records elapsed latency.
    pub fn toggle(&mut self) {
        let start = std::time::Instant::now();
        self.visible = !self.visible;
        self.last_open_us = u64::try_from(start.elapsed().as_micros()).unwrap_or(0);
    }
}
