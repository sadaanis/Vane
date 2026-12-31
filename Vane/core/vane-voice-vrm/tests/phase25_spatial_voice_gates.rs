//! Phase 25 exit-gate tests for `vane:voice@0.5.0`:
//! - 8 concurrent spatial voice peers run through `VoiceFrameProcessor` (`RNNoise` + VAD) ->
//!   `VoicePacketCodec` (48 kHz Opus 20 ms) -> `SpatialVoiceRouter` in `< 80 ms`.
//! - Solid wall occlusion attenuates proximity gain by `>= 10 dB`.
//! - Age-gate lock (`age_gate_allowed = false`) blocks voice output completely.
//! - `Vane/sdk/wit/voice.wit` exposes ZERO raw microphone PCM capture APIs to Wasm.

use std::path::PathBuf;
use std::time::Instant;

use bevy::prelude::Vec3;
use vane_voice_vrm::{
    RNNOISE_FRAME_SAMPLES, SpatialVoiceAttenuation, SpatialVoiceRouter, VOICE_PACKET_SAMPLES,
    VoiceFrameProcessor, VoiceGateConfig, VoicePacketCodec, VoiceRoutingMode,
};

#[test]
fn eight_player_spatial_voice_pipeline_latency_occlusion_and_age_gate() {
    let mut router = SpatialVoiceRouter::default();
    let mut processors: Vec<VoiceFrameProcessor> = (0..8)
        .map(|_| VoiceFrameProcessor::new(VoiceGateConfig::default()))
        .collect();
    let mut codecs: Vec<VoicePacketCodec> = (0..8)
        .map(|_| VoicePacketCodec::new().expect("opus codec"))
        .collect();

    // Pre-generate 20 ms voiced 48 kHz sine test frame.
    let pcm: Vec<f32> = (0..VOICE_PACKET_SAMPLES)
        .map(|i| {
            #[allow(clippy::cast_precision_loss)]
            let t = (i as f32) * 0.04;
            t.sin() * 0.45
        })
        .collect();

    let t0 = Instant::now();
    for peer_id in 0..8_u64 {
        let idx = usize::try_from(peer_id).expect("idx");
        let mut denoised = Vec::with_capacity(VOICE_PACKET_SAMPLES);
        denoised.extend_from_slice(
            &processors[idx]
                .process_10ms_frame(&pcm[..RNNOISE_FRAME_SAMPLES])
                .denoised_pcm,
        );
        denoised.extend_from_slice(
            &processors[idx]
                .process_10ms_frame(&pcm[RNNOISE_FRAME_SAMPLES..])
                .denoised_pcm,
        );
        let dgram = codecs[idx]
            .encode_20ms_datagram(peer_id, 1, 20, &denoised)
            .expect("encode opus");
        let decoded = codecs[idx]
            .decode_spatial_20ms(
                &dgram,
                SpatialVoiceAttenuation {
                    gain: 1.0,
                    stereo_pan: 0.0,
                },
            )
            .expect("decode opus");
        assert_eq!(decoded.len(), VOICE_PACKET_SAMPLES);

        let mode = match peer_id {
            0..=3 => VoiceRoutingMode::Proximity {
                max_distance_m: 40.0,
            },
            4..=6 => VoiceRoutingMode::TeamRadio { channel_id: 1 },
            _ => VoiceRoutingMode::MutedZone,
        };
        router.set_player_routing(peer_id, mode);

        let occlusion = if peer_id == 1 { 1.0 } else { 0.0 };
        let dist_x = if peer_id == 1 || peer_id == 0 {
            6.0
        } else {
            10.0
        };
        let _ = router.update_peer_spatial(
            peer_id,
            Vec3::ZERO,
            Vec3::new(dist_x, 0.0, 0.0),
            occlusion,
            true,
        );
    }
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    assert!(
        elapsed_ms < 80.0,
        "8-player spatial voice pipeline exceeded 80 ms budget: {elapsed_ms:.2} ms"
    );

    // Wall occlusion check: peer 1 (occluded) vs peer 0 (clear) at identical 6 m distance.
    let clear = router.peer(0).expect("peer 0");
    let occluded = router.peer(1).expect("peer 1");
    let diff_db = clear.attenuation_db - occluded.attenuation_db;
    assert!(occluded.occluded);
    assert!(
        diff_db >= 10.0,
        "solid wall occlusion must attenuate >= 10 dB, got {diff_db:.2} dB"
    );

    // Team radio bypasses distance attenuation; muted zone is silent.
    let radio = router.peer(4).expect("peer 4 radio");
    assert!((radio.effective_gain - 1.0).abs() < 1e-4);
    let muted_zone = router.peer(7).expect("peer 7 muted");
    assert_eq!(muted_zone.effective_gain, 0.0);
    assert!(!router.is_speaking(7));

    // Age-gate disables voice cleanly across all peers.
    router.safety.age_gate_allowed = false;
    let gated = router.update_peer_spatial(4, Vec3::ZERO, Vec3::ZERO, 0.0, true);
    assert_eq!(gated.effective_gain, 0.0);
    assert!(!router.is_speaking(4));
}

#[test]
fn voice_wit_exposes_zero_raw_mic_pcm_to_wasm() {
    let wit_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../sdk/wit/voice.wit");
    let src = std::fs::read_to_string(&wit_path).expect("read voice.wit");
    assert!(src.contains("package vane:voice@0.5.0;"));
    assert!(!src.contains("read-pcm"));
    assert!(!src.contains("capture-mic"));
    assert!(!src.contains("raw-samples"));
}
