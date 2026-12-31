//! Procedural Impact Foley Synthesizer & Beat-Synced Adaptive Music Matrix (Phase 44).
//!
//! Strictly zero heap allocations inside the real-time synthesis path.

use serde::{Deserialize, Serialize};

/// Surface material acoustics tag governing impact foley brightness and decay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FoleyMaterial {
    /// Metallic clang / high resonant overtones.
    Metal,
    /// Hollow wooden thud / warm mid resonance.
    Wood,
    /// Brittle glass shatter / sharp high-frequency burst.
    Glass,
    /// Dense stone/concrete low-end impact.
    Concrete,
}

impl FoleyMaterial {
    /// Base resonant pitch in Hz.
    pub const fn base_freq_hz(self) -> f32 {
        match self {
            Self::Metal => 520.0,
            Self::Wood => 190.0,
            Self::Glass => 1_180.0,
            Self::Concrete => 110.0,
        }
    }

    /// Exponential amplitude decay rate (`1/s`).
    pub const fn decay_rate(self) -> f32 {
        match self {
            Self::Metal => 9.0,
            Self::Wood => 22.0,
            Self::Glass => 14.0,
            Self::Concrete => 18.0,
        }
    }
}

/// Zero-allocation procedural impact foley synthesizer writing directly into `out_pcm`.
pub fn synthesize_impact_foley(
    material: FoleyMaterial,
    velocity_mps: f32,
    mass_kg: f32,
    sample_rate_hz: f32,
    out_pcm: &mut [f32],
) {
    let gain = (velocity_mps.abs() * mass_kg.max(0.1).sqrt() * 0.08).clamp(0.0, 0.95);
    let freq = material.base_freq_hz() / (1.0 + mass_kg.max(0.1).log10().max(0.0) * 0.25);
    let decay = material.decay_rate();
    let sr = sample_rate_hz.max(8_000.0);
    let inv_sr = 1.0 / sr;
    let two_pi = std::f32::consts::TAU;

    for (i, sample) in out_pcm.iter_mut().enumerate() {
        #[allow(clippy::cast_precision_loss)]
        let t = i as f32 * inv_sr;
        let env = (-decay * t).exp();
        let body = (two_pi * freq * t).sin() + 0.35 * (two_pi * freq * 2.41 * t).sin();
        *sample = (*sample + body * env * gain).clamp(-1.0, 1.0);
    }
}

/// Musical intensity state for the bar/beat-locked Adaptive Music Matrix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum MusicIntensityState {
    /// Ambient atmospheric bed.
    #[default]
    Explore,
    /// Rising pulse / rhythmic ostinato.
    Tension,
    /// Full combat percussion & bass stems.
    Combat,
    /// Maximum orchestration for boss encounters.
    Boss,
}

/// Bar-quantized adaptive music transition scheduler.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AdaptiveMusicMatrix {
    /// Tempo in beats per minute.
    pub bpm: f32,
    /// Beats per musical bar (typically `4`).
    pub beats_per_bar: u32,
    /// Currently sounding intensity stem set.
    pub current: MusicIntensityState,
    /// Pending target intensity queued for the next bar boundary.
    pub pending: Option<MusicIntensityState>,
}

impl AdaptiveMusicMatrix {
    /// Creates a new matrix at `bpm` in `Explore` state.
    pub const fn new(bpm: f32, beats_per_bar: u32) -> Self {
        Self {
            bpm,
            beats_per_bar,
            current: MusicIntensityState::Explore,
            pending: None,
        }
    }

    /// Queues a transition to occur strictly on the next musical bar boundary.
    pub const fn queue_transition(&mut self, target: MusicIntensityState) {
        self.pending = Some(target);
    }

    /// Evaluates whether `beat_index` lands on a bar downbeat and commits any pending stem swap.
    pub const fn tick_beat(&mut self, beat_index: u64) -> bool {
        let bar = if self.beats_per_bar == 0 {
            4
        } else {
            self.beats_per_bar as u64
        };
        if beat_index.is_multiple_of(bar)
            && let Some(next) = self.pending.take()
        {
            self.current = next;
            return true;
        }
        false
    }
}
