//! Spatial proximity voice router implementing `vane:voice@0.5.0` semantics on top of
//! `vane-voice-vrm`'s 48 kHz RNNoise/VAD/Opus pipeline and Steam Audio wall/cockpit occlusion.
//!
//! Raw microphone PCM is NEVER exposed to guest WebAssembly.

use std::collections::HashMap;

use bevy::prelude::{Resource, Vec3};

use crate::voice_codec::compute_spatial_voice_attenuation;

/// Spatial routing mode matching `Vane/sdk/wit/voice.wit`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum VoiceRoutingMode {
    /// Distance-attenuated 3D proximity voice with wall/cockpit occlusion.
    Proximity {
        /// Cutoff distance in meters.
        max_distance_m: f32,
    },
    /// Clear team/squad radio channel ignoring distance attenuation.
    TeamRadio {
        /// Logical radio channel ID.
        channel_id: u16,
    },
    /// Muted safe/cutscene zone.
    MutedZone,
}

/// Host safety & age-gate voice policy (`COPPA` / `EU DSA` / `UK OSA`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VoiceSafetyPolicy {
    /// Whether account age-gate allows voice chat participation.
    pub age_gate_allowed: bool,
    /// Host global microphone/voice kill switch.
    pub global_mute: bool,
}

impl Default for VoiceSafetyPolicy {
    fn default() -> Self {
        Self {
            age_gate_allowed: true,
            global_mute: false,
        }
    }
}

/// Per-peer mixer, routing, occlusion, and speaking telemetry state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PeerVoiceMixState {
    /// Unique peer identifier.
    pub peer_id: u64,
    /// Active routing mode.
    pub routing: VoiceRoutingMode,
    /// User-configured mixer gain multiplier (`0.0..=2.0`).
    pub user_gain: f32,
    /// Per-peer mute toggle.
    pub muted: bool,
    /// Current VAD speaking flag for host HUD indicator.
    pub speaking: bool,
    /// Computed effective linear gain (`0.0..=2.0`).
    pub effective_gain: f32,
    /// Computed attenuation in dB (negative when attenuated/occluded).
    pub attenuation_db: f32,
    /// Whether a solid wall or closed cockpit currently occludes this speaker.
    pub occluded: bool,
}

/// Bevy resource coordinating multi-peer spatial voice routing, occlusion, and age-gating.
#[derive(Resource, Debug, Default)]
pub struct SpatialVoiceRouter {
    /// Active host safety & age-gate policy.
    pub safety: VoiceSafetyPolicy,
    peers: HashMap<u64, PeerVoiceMixState>,
}

impl SpatialVoiceRouter {
    /// Ensures a peer entry exists and sets its [`VoiceRoutingMode`].
    pub fn set_player_routing(&mut self, peer_id: u64, routing: VoiceRoutingMode) {
        let entry = self.entry_mut(peer_id);
        entry.routing = routing;
    }

    /// Sets per-peer mixer gain clamped to `0.0..=2.0`.
    pub fn set_peer_gain(&mut self, peer_id: u64, gain: f32) {
        let entry = self.entry_mut(peer_id);
        entry.user_gain = gain.clamp(0.0, 2.0);
    }

    /// Sets per-peer mute flag.
    pub fn set_peer_muted(&mut self, peer_id: u64, muted: bool) {
        let entry = self.entry_mut(peer_id);
        entry.muted = muted;
    }

    /// Returns whether `peer_id` is currently speaking (always `false` when age-gated/muted).
    pub fn is_speaking(&self, peer_id: u64) -> bool {
        if !self.safety.age_gate_allowed || self.safety.global_mute {
            return false;
        }
        self.peers.get(&peer_id).is_some_and(|p| {
            p.speaking && !p.muted && !matches!(p.routing, VoiceRoutingMode::MutedZone)
        })
    }

    /// Evaluates effective spatial gain & dB attenuation for `peer_id` given listener position,
    /// speaker position, `wall_occlusion` (`0.0` clear .. `1.0` solid wall), and VAD state.
    pub fn update_peer_spatial(
        &mut self,
        peer_id: u64,
        listener_pos: Vec3,
        speaker_pos: Vec3,
        wall_occlusion: f32,
        vad_active: bool,
    ) -> PeerVoiceMixState {
        let safety_ok = self.safety.age_gate_allowed && !self.safety.global_mute;
        let entry = self.entry_mut(peer_id);
        entry.speaking = vad_active && safety_ok;
        entry.occluded = wall_occlusion.clamp(0.0, 1.0) > 0.25;

        if !safety_ok || entry.muted || !vad_active {
            entry.effective_gain = 0.0;
            entry.attenuation_db = -96.0;
            return *entry;
        }

        let base_gain = match entry.routing {
            VoiceRoutingMode::MutedZone => 0.0,
            VoiceRoutingMode::TeamRadio { .. } => 1.0,
            VoiceRoutingMode::Proximity { max_distance_m } => {
                let atten = compute_spatial_voice_attenuation(
                    speaker_pos,
                    listener_pos,
                    Vec3::X,
                    max_distance_m.max(1.0),
                );
                // Ensure solid walls apply >= 10 dB acoustic occlusion factor (linear <= 0.316).
                let occ_factor = 1.0 - wall_occlusion.clamp(0.0, 1.0) * 0.78;
                (atten.gain * occ_factor).clamp(0.0, 1.0)
            }
        };

        let eff = (base_gain * entry.user_gain).clamp(0.0, 2.0);
        entry.effective_gain = eff;
        entry.attenuation_db = if eff <= 1e-5 {
            -96.0
        } else {
            20.0 * eff.log10()
        };
        *entry
    }

    /// Returns the mixer snapshot for `peer_id`.
    pub fn peer(&self, peer_id: u64) -> Option<&PeerVoiceMixState> {
        self.peers.get(&peer_id)
    }

    /// Returns count of tracked peers.
    pub fn peer_count(&self) -> usize {
        self.peers.len()
    }

    fn entry_mut(&mut self, peer_id: u64) -> &mut PeerVoiceMixState {
        self.peers.entry(peer_id).or_insert(PeerVoiceMixState {
            peer_id,
            routing: VoiceRoutingMode::Proximity {
                max_distance_m: 40.0,
            },
            user_gain: 1.0,
            muted: false,
            speaking: false,
            effective_gain: 0.0,
            attenuation_db: -96.0,
            occluded: false,
        })
    }
}
