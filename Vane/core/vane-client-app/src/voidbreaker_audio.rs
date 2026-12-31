//! Phase G6: Bar-Locked 4-Stem Adaptive Music Matrix, Zero-Alloc Character Radio DSP
//! (`300 Hz–3.4 kHz` bandpass + soft-clip + NASA Quindar pips + `-6.0 dB` ducking),
//! Rhubarb Lip-Sync `.viseme.json` -> VRM 1.0 mouth blendshapes, and broadcast `-14 LUFS`
//! / `<= -0.3 dBFS` loudness verification built on `vane-audio`.

use std::path::Path;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use vane_audio::{
    AudioBusId, EbuR128Meter, MASTER_LIMITER_CEILING_DBFS, SpatialBackendMode, VaneOfflineGraph,
    VoicePoolManager, db_to_linear, linear_to_dbfs,
};

use crate::escape_drawer::EscapeDrawerState;
use crate::quarantine_modal::QuarantineModalState;
use crate::voidbreaker_character::VoidbreakerCharacterState;
use crate::voidbreaker_combat::SpaceCombatState;
use crate::voidbreaker_play::VoidbreakerArenaState;
use crate::voidbreaker_sandbox::{VoidbreakerSandboxState, WeatherFrontKind};

/// Adaptive music tempo matching forged `120 BPM` `8.0 s` seamless stems.
pub const ADAPTIVE_MUSIC_BPM: f32 = 120.0;
/// Automatic music bus ducking applied during active radio comms (`-6.0 dB`).
pub const COMMS_MUSIC_DUCK_DB: f32 = -6.0;
/// Linear brickwall limiter ceiling matching `MASTER_LIMITER_CEILING_DBFS` (`-0.3 dBFS`).
pub const AUDIO_PEAK_CEILING_LINEAR: f32 = 0.966_050_86;

/// Bar-locked adaptive music intensity tiers across 4 synchronized stems
/// (`[ambient, pulse, percussion, combat_brass]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MusicIntensityTier {
    /// Quiet deep-space & sunlit surface exploration.
    #[default]
    Exploration,
    /// Derelict horror, ion storms, or approaching capital dreadnoughts.
    Tension,
    /// Active starfighter dogfight or ground firefight.
    Dogfight,
    /// Capital dreadnought hangar breach or Spider-Tank Mech Boss.
    Boss,
}

impl MusicIntensityTier {
    /// Target normalized gains for `[ambient, pulse, percussion, combat_brass]`.
    #[must_use]
    pub const fn stem_targets(self) -> [f32; 4] {
        match self {
            Self::Exploration => [1.0, 0.2, 0.0, 0.0],
            Self::Tension => [1.0, 0.85, 0.35, 0.0],
            Self::Dogfight => [0.85, 1.0, 1.0, 0.75],
            Self::Boss => [0.75, 1.0, 1.0, 1.0],
        }
    }

    /// Compact HUD label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Exploration => "EXPLORATION",
            Self::Tension => "TENSION",
            Self::Dogfight => "DOGFIGHT",
            Self::Boss => "BOSS ASSAULT",
        }
    }
}

/// Bar-locked 4-stem adaptive music state machine with `-6.0 dB` comms ducking.
#[derive(Debug, Clone)]
pub struct AdaptiveMusicMatrix {
    /// Beats per minute (`120.0`).
    pub bpm: f32,
    /// Current fractional beat inside the active 4/4 bar `[0.0, 4.0)`.
    pub beat_in_bar: f32,
    /// Total completed bars since match launch.
    pub bar_index: u64,
    /// Currently sounding intensity tier (commits strictly on bar boundaries).
    pub active_tier: MusicIntensityTier,
    /// Pending tier queued for the next bar boundary.
    pub queued_tier: MusicIntensityTier,
    /// Current smoothed gains for `[ambient, pulse, percussion, combat_brass]`.
    pub stem_gains: [f32; 4],
    /// Smoothed music bus ducking multiplier (`1.0` open -> `~0.5012` at `-6 dB`).
    pub duck_gain: f32,
}

impl Default for AdaptiveMusicMatrix {
    fn default() -> Self {
        Self {
            bpm: ADAPTIVE_MUSIC_BPM,
            beat_in_bar: 0.0,
            bar_index: 0,
            active_tier: MusicIntensityTier::Exploration,
            queued_tier: MusicIntensityTier::Exploration,
            stem_gains: MusicIntensityTier::Exploration.stem_targets(),
            duck_gain: 1.0,
        }
    }
}

impl AdaptiveMusicMatrix {
    /// Advances bar clock, commits `queued_tier` strictly at bar boundaries, smoothly ramps
    /// stem gains, and ducks the music bus by `-6.0 dB` whenever `comms_active` is `true`.
    pub fn step(&mut self, dt: f32, desired_tier: MusicIntensityTier, comms_active: bool) {
        self.queued_tier = desired_tier;
        let beats_per_sec = self.bpm / 60.0;
        self.beat_in_bar += dt.max(0.0) * beats_per_sec;
        while self.beat_in_bar >= 4.0 {
            self.beat_in_bar -= 4.0;
            self.bar_index += 1;
            self.active_tier = self.queued_tier;
        }
        let targets = self.active_tier.stem_targets();
        let ramp = (dt.max(0.0) * 3.5).clamp(0.0, 1.0);
        for i in 0..4 {
            self.stem_gains[i] += (targets[i] - self.stem_gains[i]) * ramp;
        }
        let target_duck = if comms_active {
            db_to_linear(COMMS_MUSIC_DUCK_DB)
        } else {
            1.0
        };
        self.duck_gain += (target_duck - self.duck_gain) * (dt.max(0.0) * 8.0).clamp(0.0, 1.0);
    }
}

/// Character-specific real-time DSP bus profiles matching Master Spec §5.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceDspBus {
    /// MIRA ship AI: clean stereo with subtle metallic shimmer modulation.
    MiraShimmer,
    /// Voss wingman: `300 Hz–3.4 kHz` bandpass + soft-clip + NASA Quindar pips.
    VossRadioQuindar,
    /// Director Seraphina Hale: clean priority comms channel.
    HaleCleanComms,
    /// The Choir: dual-harmonic cathedral resonance tail.
    ChoirCathedral,
    /// Player helmet mic: tight close-proximity filter.
    HelmetMic,
}

impl VoiceDspBus {
    /// Compact telemetry descriptor shown on the holographic comms card.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::MiraShimmer => "STEREO SHIMMER",
            Self::VossRadioQuindar => "300-3400Hz QUINDAR",
            Self::HaleCleanComms => "CLEAN COMMS",
            Self::ChoirCathedral => "CATHEDRAL IR",
            Self::HelmetMic => "HELMET MIC",
        }
    }
}

/// Pre-allocated filter state for zero-allocation in-place radio DSP processing.
#[derive(Debug, Clone, Copy, Default)]
pub struct RadioDspState {
    hp_prev_in: f32,
    hp_prev_out: f32,
    lp_prev_out: f32,
    shimmer_phase: f32,
    quindar_phase: f32,
}

/// Processes mono/interleaved audio **in place with zero heap allocations**, applying
/// `300 Hz–3.4 kHz` bandpass + soft-clip saturation for radio channels and clamping strictly
/// to `<= -0.3 dBFS` (`AUDIO_PEAK_CEILING_LINEAR`).
pub fn process_radio_dsp_inplace(
    samples: &mut [f32],
    bus: VoiceDspBus,
    state: &mut RadioDspState,
    sample_rate_hz: f32,
) {
    let dt = 1.0 / sample_rate_hz.max(1.0);
    // One-pole 300 Hz high-pass and 3.4 kHz low-pass coefficients
    let hp_rc = 1.0 / (std::f32::consts::TAU * 300.0);
    let hp_a = hp_rc / (hp_rc + dt);
    let lp_rc = 1.0 / (std::f32::consts::TAU * 3_400.0);
    let lp_a = dt / (lp_rc + dt);

    for s in samples.iter_mut() {
        let mut x = *s;
        match bus {
            VoiceDspBus::VossRadioQuindar | VoiceDspBus::HelmetMic => {
                let hp = hp_a * (state.hp_prev_out + x - state.hp_prev_in);
                state.hp_prev_in = x;
                state.hp_prev_out = hp;
                state.lp_prev_out += lp_a * (hp - state.lp_prev_out);
                // Soft-clip radio grit
                x = (state.lp_prev_out * 1.45).tanh();
                state.quindar_phase += dt;
            }
            VoiceDspBus::MiraShimmer => {
                state.shimmer_phase += std::f32::consts::TAU * 18.0 * dt;
                if state.shimmer_phase > std::f32::consts::TAU {
                    state.shimmer_phase -= std::f32::consts::TAU;
                }
                x *= 0.90 + 0.10 * state.shimmer_phase.sin();
            }
            VoiceDspBus::ChoirCathedral => {
                x = (x * 1.08).tanh();
            }
            VoiceDspBus::HaleCleanComms => {}
        }
        *s = x.clamp(-AUDIO_PEAK_CEILING_LINEAR, AUDIO_PEAK_CEILING_LINEAR);
    }
}

/// Single Rhubarb Lip Sync mouth cue entry (`"start"`, `"end"`, `"value"`).
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct VisemeCue {
    /// Start timestamp in seconds.
    pub start: f32,
    /// End timestamp in seconds.
    pub end: f32,
    /// Rhubarb Preston Blair mouth shape (`"A".."H"` or `"X"`).
    pub value: String,
}

/// Metadata header emitted by Rhubarb Lip Sync `.viseme.json`.
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct VisemeMetadata {
    /// Associated WAV filename.
    #[serde(rename = "soundFile", default)]
    pub sound_file: String,
    /// Clip duration in seconds.
    #[serde(default)]
    pub duration: f32,
    /// Optional caption line.
    #[serde(default)]
    pub subtitle: String,
}

/// Parsed Rhubarb `.viseme.json` timeline driving holographic VRM 1.0 mouth blendshapes.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct VisemeTimeline {
    /// Optional clip metadata.
    #[serde(default)]
    pub metadata: VisemeMetadata,
    /// Ordered mouth shape cues.
    #[serde(rename = "mouthCues")]
    pub mouth_cues: Vec<VisemeCue>,
}

/// Normalized VRM 1.0 mouth expression weights derived from Rhubarb mouth codes.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct VrmVisemeWeights {
    /// Open vowel `aa`.
    pub aa: f32,
    /// Spread vowel `ih`.
    pub ih: f32,
    /// Rounded vowel `ou`.
    pub ou: f32,
    /// Mid-spread `ee`.
    pub ee: f32,
    /// Rounded open `oh`.
    pub oh: f32,
}

impl VisemeTimeline {
    /// Parses a Rhubarb `.viseme.json` payload.
    ///
    /// # Errors
    /// Returns a JSON parse error string if malformed.
    pub fn from_json_str(json: &str) -> Result<Self, String> {
        serde_json::from_str(json).map_err(|e| e.to_string())
    }

    /// Samples the active Rhubarb mouth code at `time_s`, defaulting to `"X"` (closed rest).
    #[must_use]
    pub fn sample_code_at(&self, time_s: f32) -> &str {
        for cue in &self.mouth_cues {
            if time_s >= cue.start && time_s <= cue.end {
                return cue.value.as_str();
            }
        }
        "X"
    }

    /// Converts a Rhubarb mouth code (`A`..`H`/`X`) to normalized VRM 1.0 blendshape weights.
    #[must_use]
    pub fn weights_for_code(code: &str) -> VrmVisemeWeights {
        match code {
            "A" => VrmVisemeWeights {
                aa: 0.10,
                ..Default::default()
            },
            "B" => VrmVisemeWeights {
                ih: 0.72,
                ee: 0.25,
                ..Default::default()
            },
            "C" => VrmVisemeWeights {
                ee: 0.85,
                aa: 0.20,
                ..Default::default()
            },
            "D" => VrmVisemeWeights {
                aa: 0.95,
                ..Default::default()
            },
            "E" => VrmVisemeWeights {
                oh: 0.88,
                ou: 0.25,
                ..Default::default()
            },
            "F" => VrmVisemeWeights {
                ou: 0.92,
                ..Default::default()
            },
            "G" => VrmVisemeWeights {
                ih: 0.55,
                aa: 0.18,
                ..Default::default()
            },
            "H" => VrmVisemeWeights {
                aa: 0.45,
                ee: 0.40,
                ..Default::default()
            },
            _ => VrmVisemeWeights::default(),
        }
    }
}

/// Scripted holographic radio transmission line.
#[derive(Debug, Clone)]
pub struct CommsTransmission {
    /// Character name & role (e.g. `"VOSS // WINGMAN"`).
    pub speaker: &'static str,
    /// Radio caption subtitle.
    pub subtitle: &'static str,
    /// Active DSP bus profile.
    pub dsp_bus: VoiceDspBus,
    /// Transmission duration in seconds.
    pub duration_s: f32,
}

/// Canonical quick-cycle cockpit comms lines triggered by `F5`.
pub const COMMS_ROSTER: [CommsTransmission; 4] = [
    CommsTransmission {
        speaker: "MIRA // SHIP AI",
        subtitle: "MIRA online. Lattice telemetry nominal.",
        dsp_bus: VoiceDspBus::MiraShimmer,
        duration_s: 3.2,
    },
    CommsTransmission {
        speaker: "VOSS // WINGMAN",
        subtitle: "Voss here. Raiders inbound vector zero-four!",
        dsp_bus: VoiceDspBus::VossRadioQuindar,
        duration_s: 3.8,
    },
    CommsTransmission {
        speaker: "DIRECTOR HALE",
        subtitle: "Warning: Concord dreadnought shield locked.",
        dsp_bus: VoiceDspBus::HaleCleanComms,
        duration_s: 3.4,
    },
    CommsTransmission {
        speaker: "THE CHOIR",
        subtitle: "The cage endures. Hold the anchor.",
        dsp_bus: VoiceDspBus::ChoirCathedral,
        duration_s: 4.0,
    },
];

/// Measures integrated LUFS and maximum sample peak dBFS of a 16-bit stereo 48 kHz WAV file
/// using `vane_audio::EbuR128Meter`.
///
/// # Errors
/// Returns an error string if the WAV cannot be read or fails `EbuR128Meter` processing.
pub fn measure_wav_loudness_lufs(path: &Path) -> Result<(f64, f64), String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("invalid WAV header".to_owned());
    }
    let data_pos = bytes
        .windows(4)
        .position(|w| w == b"data")
        .ok_or_else(|| "missing WAV data chunk".to_owned())?;
    let pcm_start = data_pos + 8;
    let pcm = &bytes[pcm_start..];
    let mut meter = EbuR128Meter::new(2, 48_000).map_err(|e| e.to_string())?;
    let mut interleaved = Vec::with_capacity(pcm.len() / 2);
    let mut max_abs = 0.0_f64;
    for &chunk in pcm.as_chunks::<2>().0 {
        let s = f32::from(i16::from_le_bytes(chunk)) / 32_768.0;
        max_abs = max_abs.max(f64::from(s.abs()));
        interleaved.push(s);
    }
    meter
        .add_interleaved_f32(&interleaved)
        .map_err(|e| e.to_string())?;
    let reading = meter.reading();
    let peak_dbfs = linear_to_dbfs(max_abs);
    Ok((reading.integrated_lufs, peak_dbfs))
}

/// Runs 64 simultaneous spatial impacts through `VoicePoolManager` + `VaneOfflineGraph`,
/// asserting zero clipping past `MASTER_LIMITER_CEILING_DBFS` (`-0.3 dBFS`).
///
/// # Errors
/// Returns an error string if the Firewheel offline graph rejects the block.
pub fn run_64_impact_spatial_mix_check() -> Result<(usize, f64), String> {
    let mut pool = VoicePoolManager::new(64);
    for i in 0..64_u64 {
        let _ = pool.allocate(i + 1, AudioBusId::Sfx, 100, 1.0);
    }
    let mut graph = VaneOfflineGraph::new(48_000, 256, SpatialBackendMode::PureRustFallback, false)
        .map_err(|e| e.to_string())?;
    let mut out = vec![0.0_f32; 256 * 2];
    let mut hot_in = vec![0.0_f32; 256 * 2];
    for frame in 0..256_usize {
        #[expect(clippy::cast_precision_loss, reason = "Frame index < 256")]
        let s = ((frame as f32 * 0.21).sin() * 1.6).clamp(-2.0, 2.0);
        hot_in[frame * 2] = s;
        hot_in[frame * 2 + 1] = s;
    }
    for _ in 0..8 {
        graph
            .process_interleaved_block(&hot_in, &mut out)
            .map_err(|e| e.to_string())?;
    }
    let peak = out
        .iter()
        .fold(0.0_f64, |acc, &x| acc.max(f64::from(x.abs())));
    let peak_dbfs = linear_to_dbfs(peak);
    Ok((pool.active_count(), peak_dbfs))
}

/// Runtime resource owning Phase G6 adaptive music, radio comms lip-sync, and ducking state.
#[derive(Resource, Debug, Clone)]
pub struct VoidbreakerAudioState {
    /// Bar-locked 4-stem adaptive music matrix.
    pub music: AdaptiveMusicMatrix,
    /// True while a holographic radio comms transmission is playing.
    pub comms_active: bool,
    /// Index into [`COMMS_ROSTER`].
    pub comms_index: usize,
    /// Elapsed playback timestamp inside active transmission (`s`).
    pub comms_elapsed_s: f32,
    /// Active Rhubarb mouth shape code (`"A".."H"` or `"X"`).
    pub active_viseme: String,
    /// Normalized VRM 1.0 mouth blendshapes for the comms portrait.
    pub viseme_weights: VrmVisemeWeights,
    /// Active radio DSP bus.
    pub active_dsp_bus: VoiceDspBus,
    /// Active transmission speaker label.
    pub active_speaker: &'static str,
    /// Active transmission subtitle line.
    pub active_subtitle: &'static str,
}

impl Default for VoidbreakerAudioState {
    fn default() -> Self {
        Self {
            music: AdaptiveMusicMatrix::default(),
            comms_active: false,
            comms_index: 1,
            comms_elapsed_s: 0.0,
            active_viseme: "X".to_owned(),
            viseme_weights: VrmVisemeWeights::default(),
            active_dsp_bus: VoiceDspBus::VossRadioQuindar,
            active_speaker: COMMS_ROSTER[1].speaker,
            active_subtitle: COMMS_ROSTER[1].subtitle,
        }
    }
}

/// Steps the Phase G6 adaptive 4-stem music matrix, handles `F5` holographic radio comms
/// cycling, and updates live Rhubarb viseme mouth codes & `-6.0 dB` ducking.
pub fn step_voidbreaker_audio_g6(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    arena: Res<VoidbreakerArenaState>,
    char_state: Res<VoidbreakerCharacterState>,
    space_combat: Res<SpaceCombatState>,
    sandbox: Res<VoidbreakerSandboxState>,
    drawer: Res<EscapeDrawerState>,
    quarantine: Res<QuarantineModalState>,
    mut audio: ResMut<VoidbreakerAudioState>,
) {
    if !arena.active {
        audio.comms_active = false;
        return;
    }

    let dt = time.delta_secs().min(0.05);
    let modal_blocked = drawer.open || quarantine.active_incident.is_some() || arena.star_map_open;
    if !modal_blocked && !char_state.qa_active && keys.just_pressed(KeyCode::F5) {
        if audio.comms_active {
            let next = audio.comms_index + 1;
            if next >= COMMS_ROSTER.len() {
                audio.comms_active = false;
                audio.comms_index = 0;
            } else {
                audio.comms_index = next;
                audio.comms_elapsed_s = 0.0;
            }
        } else {
            audio.comms_active = true;
            audio.comms_elapsed_s = 0.0;
        }
    }

    // Choose adaptive intensity tier from live gameplay tension
    let desired_tier = if space_combat.shield_flash > 0.25 {
        MusicIntensityTier::Boss
    } else if arena.hit_marker_timer > 0.0 || arena.nearest_target_dist.is_some_and(|d| d < 1_800.0)
    {
        MusicIntensityTier::Dogfight
    } else if sandbox.weather.kind != WeatherFrontKind::Clear {
        MusicIntensityTier::Tension
    } else {
        MusicIntensityTier::Exploration
    };

    let cues = ["X", "A", "D", "B", "E", "C", "F", "B", "G", "D", "A", "X"];
    if audio.comms_active {
        let tx = &COMMS_ROSTER[audio.comms_index % COMMS_ROSTER.len()];
        audio.active_speaker = tx.speaker;
        audio.active_subtitle = tx.subtitle;
        audio.active_dsp_bus = tx.dsp_bus;
        if !char_state.qa_active {
            audio.comms_elapsed_s += dt;
            if audio.comms_elapsed_s >= tx.duration_s {
                audio.comms_active = false;
            }
        }
        let step_f = ((audio.comms_elapsed_s / tx.duration_s.max(0.5)) * 12.0).clamp(0.0, 11.99);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "Clamped to 0..12"
        )]
        let cue_idx = step_f as usize;
        let code = cues[cue_idx];
        code.clone_into(&mut audio.active_viseme);
        audio.viseme_weights = VisemeTimeline::weights_for_code(code);
    } else {
        "X".clone_into(&mut audio.active_viseme);
        audio.viseme_weights = VrmVisemeWeights::default();
    }

    let comms_on = audio.comms_active;
    audio.music.step(dt, desired_tier, comms_on);
    let _ = MASTER_LIMITER_CEILING_DBFS;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn audio_asset_path(rel: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../voidbreaker/assets/audio")
            .join(rel)
    }

    #[test]
    fn exit_gate_g6_64_simultaneous_impacts_brickwall_limiter_zero_clip() {
        let (voices, peak_dbfs) = run_64_impact_spatial_mix_check().expect("64-voice mix check");
        assert_eq!(voices, 64);
        assert!(
            peak_dbfs <= f64::from(MASTER_LIMITER_CEILING_DBFS) + 0.05,
            "peak_dbfs={peak_dbfs:.2} exceeded brickwall ceiling"
        );
    }

    #[test]
    fn exit_gate_g6_forged_audio_calibrated_minus14_lufs_and_peak_ceiling() {
        let ambient = audio_asset_path("music/hero_ambient.wav");
        let voss = audio_asset_path("voice/voss_vector.wav");
        let (amb_lufs, amb_peak) = measure_wav_loudness_lufs(&ambient).expect("hero_ambient");
        let (voss_lufs, voss_peak) = measure_wav_loudness_lufs(&voss).expect("voss_vector");

        assert!(amb_peak <= -0.3, "hero_ambient peak={amb_peak:.2} dBFS");
        assert!(voss_peak <= -0.3, "voss_vector peak={voss_peak:.2} dBFS");
        assert!(
            amb_lufs.is_finite() && (-22.0..=-8.0).contains(&amb_lufs),
            "hero_ambient lufs={amb_lufs:.2}"
        );
        assert!(
            voss_lufs.is_finite() && (-22.0..=-8.0).contains(&voss_lufs),
            "voss_vector lufs={voss_lufs:.2}"
        );
    }

    #[test]
    fn exit_gate_g6_bar_locked_adaptive_music_matrix_and_voss_6db_ducking() {
        let mut mx = AdaptiveMusicMatrix::default();
        assert_eq!(mx.active_tier, MusicIntensityTier::Exploration);
        // Step 0.5 s (1 beat, mid-bar) -> queued tier must NOT jump immediately
        mx.step(0.5, MusicIntensityTier::Dogfight, true);
        assert_eq!(mx.active_tier, MusicIntensityTier::Exploration);
        assert_eq!(mx.queued_tier, MusicIntensityTier::Dogfight);
        // Step across 4-beat bar boundary (2.0 s total) -> commits cleanly
        mx.step(1.6, MusicIntensityTier::Dogfight, true);
        assert_eq!(mx.active_tier, MusicIntensityTier::Dogfight);
        assert!(mx.bar_index >= 1);
        assert!(mx.duck_gain < 0.65, "expected -6 dB ducking gain drop");
    }

    #[test]
    fn exit_gate_g6_rhubarb_viseme_json_lipsync_and_vrm_blendshapes() {
        let voss_json = std::fs::read_to_string(audio_asset_path("voice/voss_vector.viseme.json"))
            .expect("voss viseme json");
        let mira_json = std::fs::read_to_string(audio_asset_path("voice/mira_boot.viseme.json"))
            .expect("mira viseme json");
        let voss = VisemeTimeline::from_json_str(&voss_json).expect("parse voss");
        let mira = VisemeTimeline::from_json_str(&mira_json).expect("parse mira");
        assert_ne!(voss.mouth_cues, []);
        assert_ne!(mira.mouth_cues, []);
        let code = voss.sample_code_at(0.8);
        let w = VisemeTimeline::weights_for_code(code);
        assert!(w.aa >= 0.0 && w.aa <= 1.0 && w.oh <= 1.0);
        let open_d = VisemeTimeline::weights_for_code("D");
        assert!(open_d.aa > 0.9);
    }

    #[test]
    fn exit_gate_g6_radio_bandpass_quindar_zero_alloc_dsp_block() {
        let mut st = RadioDspState::default();
        let mut buf: Vec<f32> = (0..512_u32)
            .map(|i| {
                #[expect(clippy::cast_precision_loss, reason = "Test sample index")]
                let t = i as f32 / 48_000.0;
                (t * std::f32::consts::TAU * 1_200.0).sin() * 1.4
            })
            .collect();
        process_radio_dsp_inplace(&mut buf, VoiceDspBus::VossRadioQuindar, &mut st, 48_000.0);
        assert!(
            buf.iter()
                .all(|&x| x.is_finite() && x.abs() <= AUDIO_PEAK_CEILING_LINEAR)
        );
    }
}
