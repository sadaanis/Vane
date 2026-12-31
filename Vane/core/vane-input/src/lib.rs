//! Universal Controller Stack (`vane-input`):

#![allow(clippy::doc_markdown)]
//! - Native SDL3 (`bevy_sdl_gamepad 0.1.0`) for DualSense, DualShock, Xbox, Switch Pro, and Steam
//!   Deck gyro, touchpad, back paddles, and dual-motor rumble.
//! - WebAssembly fallback (`bevy_gilrs 0.20.1`).
//! - Hot-swappable dynamic button glyphs, radial deadzones, 100% spatial focus navigation, and
//!   on-screen keyboard state.

pub mod device;
pub mod spatial_nav;

use bevy::prelude::*;

pub use device::{
    ControllerBackendKind, ControllerTelemetry, GamepadPlatform, RumbleRequest,
    UniversalControllerState,
};
pub use spatial_nav::{NavDirection, OnScreenKeyboardState, SpatialFocusNavigator, SpatialNavNode};

/// Bevy plugin wiring universal controller state, spatial navigation, and SDL3/`gilrs` backend.
#[derive(Debug, Clone, Copy, Default)]
pub struct VaneInputPlugin {
    /// When `true`, skips native hardware SDL3 initialization (ideal for headless CI/tests).
    pub headless: bool,
}

impl Plugin for VaneInputPlugin {
    fn build(&self, app: &mut App) {
        let backend = if self.headless {
            ControllerBackendKind::HeadlessVirtual
        } else {
            #[cfg(not(target_arch = "wasm32"))]
            {
                ControllerBackendKind::Sdl3Native
            }
            #[cfg(target_arch = "wasm32")]
            {
                ControllerBackendKind::GilrsFallback
            }
        };

        app.insert_resource(UniversalControllerState::with_backend(backend))
            .init_resource::<SpatialFocusNavigator>();

        if !self.headless {
            #[cfg(not(target_arch = "wasm32"))]
            app.add_plugins(bevy_sdl_gamepad::SdlGamepadPlugin::default());
            #[cfg(target_arch = "wasm32")]
            app.add_plugins(bevy_gilrs::GilrsPlugin);
        }
    }
}
