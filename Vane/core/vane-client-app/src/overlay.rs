//! Hijack-Proof `Shift+Tab` Refractive Overlay state (`< 16 ms` open).
//!
//! Always renders strictly above any sandboxed guest UI (`GlobalZIndex` ceiling) with 6 focused
//! tabs: **Session**, **Messages**, **Voice**, **Stats**, **Clips**, and **Settings** (where
//! **Color Theme** and **Liquid Glass** ON/OFF live).

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

/// Active tab inside the `Shift+Tab` in-game overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum OverlayTab {
    /// Resume, Pause, Leave, session info & party invite copy.
    #[default]
    Session,
    /// End-to-end encrypted direct messages (`vane-social`) & party roster.
    Messages,
    /// Spatial voice chat controls, mute/deafen, PTT/VAD, and participant levels.
    Voice,
    /// Persistent corner FPS / Full Stats HUD toggle & live diagnostics.
    Stats,
    /// Instant clip ring buffer and screenshot capture.
    Clips,
    /// Audio, FOV, sensitivity, Streamer Mode, **Color Theme**, and **Liquid Glass** ON/OFF.
    Settings,
}

impl OverlayTab {
    /// All 6 overlay tabs in display order.
    pub const ALL: [Self; 6] = [
        Self::Session,
        Self::Messages,
        Self::Voice,
        Self::Stats,
        Self::Clips,
        Self::Settings,
    ];

    /// Short tab label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Session => "Session",
            Self::Messages => "Messages",
            Self::Voice => "Voice",
            Self::Stats => "Stats",
            Self::Clips => "Clips",
            Self::Settings => "Settings",
        }
    }

    /// Parses a CLI tab slug (case-insensitive).
    #[must_use]
    pub fn from_slug(slug: &str) -> Option<Self> {
        match slug.trim().to_ascii_lowercase().as_str() {
            "session" | "home" => Some(Self::Session),
            "messages" | "msg" | "dm" | "chat" | "social" => Some(Self::Messages),
            "voice" | "vc" | "audio" => Some(Self::Voice),
            "stats" | "fps" | "perf" => Some(Self::Stats),
            "clips" | "media" | "capture" => Some(Self::Clips),
            "settings" | "appearance" | "options" => Some(Self::Settings),
            _ => None,
        }
    }
}

/// One voice channel participant displayed inside the overlay Voice tab.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VoiceParticipant {
    /// Display handle.
    pub name: String,
    /// True when the participant is muted locally or remotely.
    pub muted: bool,
    /// True when actively transmitting speech.
    pub speaking: bool,
    /// Per-participant volume gain (`0.0..=2.0`).
    pub volume: f32,
}

/// Voice chat controls stored inside the in-game overlay.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "Independent user voice toggles bound directly to overlay UI checkboxes/buttons"
)]
pub struct VoiceOverlayState {
    /// Local microphone muted.
    pub mic_muted: bool,
    /// Local headset deafened.
    pub deafened: bool,
    /// `true` = Push-To-Talk, `false` = Voice Activity Detection.
    pub push_to_talk: bool,
    /// 3D spatialized voice via Steam Audio HRTF.
    pub spatial_voice: bool,
    /// Input mic gain (`0.0..=2.0`).
    pub mic_gain: f32,
    /// Output voice chat gain (`0.0..=2.0`).
    pub output_gain: f32,
    /// Connected participants (empty when solo).
    pub participants: Vec<VoiceParticipant>,
}

impl Default for VoiceOverlayState {
    fn default() -> Self {
        Self {
            mic_muted: false,
            deafened: false,
            push_to_talk: false,
            spatial_voice: true,
            mic_gain: 1.0,
            output_gain: 1.0,
            participants: vec![VoiceParticipant {
                name: "You".to_owned(),
                muted: false,
                speaking: false,
                volume: 1.0,
            }],
        }
    }
}

/// One sealed/verified E2EE DM entry shown in the overlay Messages tab.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlayDmEntry {
    /// Sender display handle.
    pub sender: String,
    /// Decrypted plaintext.
    pub plaintext: String,
    /// Sealed AEAD ciphertext length in bytes.
    pub ciphertext_bytes: usize,
}

/// Reactive state of the native `Shift+Tab` client overlay.
#[derive(Resource, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClientOverlayState {
    /// True while the overlay is open above the active world.
    pub visible: bool,
    /// Active overlay tab.
    pub active_tab: OverlayTab,
    /// True when the user toggled Streamer Mode masking.
    pub streamer_mode: bool,
    /// Rolling highlight clip buffer duration in seconds (`0` = disabled).
    pub clip_ring_seconds: u32,
    /// Total saved highlight clips in the current session.
    pub saved_clips: u32,
    /// Total screenshots taken in the current session.
    pub saved_screenshots: u32,
    /// Last measured open latency in microseconds (budget `< 16_000 µs`).
    pub last_open_us: u64,
    /// Voice chat settings and participant roster.
    pub voice: VoiceOverlayState,
    /// Draft message typed inside the Messages tab.
    pub dm_draft: String,
    /// Verified E2EE messages sent in this session.
    pub dm_log: Vec<OverlayDmEntry>,
    /// Master volume (`0..=100`).
    pub master_volume: f32,
    /// Music volume (`0..=100`).
    pub music_volume: f32,
    /// Field of view in degrees (`60..=115`).
    pub fov_deg: f32,
    /// Look sensitivity multiplier (`0.2..=3.0`).
    pub mouse_sensitivity: f32,
    /// Optional transient feedback string inside the overlay footer.
    pub status_notice: Option<String>,
}

impl Default for ClientOverlayState {
    fn default() -> Self {
        Self {
            visible: false,
            active_tab: OverlayTab::Session,
            streamer_mode: false,
            clip_ring_seconds: 30,
            saved_clips: 0,
            saved_screenshots: 0,
            last_open_us: 0,
            voice: VoiceOverlayState::default(),
            dm_draft: String::new(),
            dm_log: Vec::new(),
            master_volume: 85.0,
            music_volume: 70.0,
            fov_deg: 82.0,
            mouse_sensitivity: 1.0,
            status_notice: None,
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
