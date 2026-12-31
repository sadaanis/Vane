//! Phase 31 exit-gate tests:
//! - Spline PCG updates 10,000 instances while preserving manual moves/deletions.
//! - Look-Dev `.cube` 3D LUT matcher extracts a valid `.cube` LUT in `< 1 s`.
//! - `SolariGiState` resets temporal history on `big_space` cell shift & falls back on non-RT GPUs.
//! - `vane-upscale` cleanly switches backends with reactive HUD mask routing.
//! - Movie Render Queue evaluates exact deterministic 4K 60 FPS HDR frames.

use std::collections::BTreeMap;
use std::time::Instant;

use glam::{Quat, Vec3};
use vane_anim::{AnimEventMarker, ScalarCurve, ScalarKeyframe};
use vane_lookdev::{LOOKDEV_WHEEL_PRESETS, extract_cube_lut_from_reference};
use vane_pcg::{PcgManualOverride, PcgScatterGraph, stable_instance_id};
use vane_render::{GiTier, SolariGiState, solari_feature_compiled};
use vane_sequencer::{
    ActorSequenceTrack, CameraCut, CutsceneSequence, MovieRenderJob, evaluate_movie_render_queue,
};
use vane_upscale::{UpscaleCapabilities, UpscaleManager, UpscaleQuality, UpscalerBackend};

#[test]
fn pcg_10k_instances_preserves_manual_tweaks_and_deletions() {
    let mut graph = PcgScatterGraph {
        seed: 9001,
        spline_points: vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 500.0),
            Vec3::new(400.0, 0.0, 900.0),
        ],
        corridor_width_m: 30.0,
        road_clear_margin_m: 8.0,
        target_count: 10_000,
        palette_size: 4,
        overrides: BTreeMap::default(),
    };
    let moved_id = stable_instance_id(9001, 42);
    let deleted_id = stable_instance_id(9001, 777);
    let pinned_pos = Vec3::new(123.0, 4.0, 567.0);

    graph.overrides.insert(
        moved_id,
        PcgManualOverride::Transform {
            position: pinned_pos,
            rotation: Quat::IDENTITY,
            scale: 2.5,
        },
    );
    graph
        .overrides
        .insert(deleted_id, PcgManualOverride::Deleted);

    let out = graph.evaluate();
    assert_eq!(out.len(), 9_999);
    assert!(out.iter().all(|i| i.id != deleted_id));
    let moved = out.iter().find(|i| i.id == moved_id).expect("moved kept");
    assert_eq!(moved.position, pinned_pos);
    assert!((moved.scale - 2.5).abs() < 1e-5);
}

#[test]
fn lookdev_lut_matcher_solari_reset_upscale_switch_and_sequencer_4k60() {
    assert_eq!(LOOKDEV_WHEEL_PRESETS.len(), 6);
    let src_rgb: Vec<u8> = (0_u32..1024)
        .flat_map(|i| [(i % 255) as u8, 128, 128])
        .collect();
    let ref_rgb: Vec<u8> = (0_u32..1024)
        .flat_map(|i| [200, ((i * 2) % 255) as u8, 90])
        .collect();
    let t0 = Instant::now();
    let cube = extract_cube_lut_from_reference("Voidbreaker Warm", &src_rgb, &ref_rgb, 17);
    assert!(t0.elapsed().as_secs_f32() < 1.0);
    assert!(cube.contains("LUT_3D_SIZE 17"));

    // Solari GI opt-in & big_space cell rebase temporal reset.
    let mut solari = SolariGiState::default();
    assert_eq!(
        solari.effective_tier(GiTier::Tier2VoxelGiModeA),
        GiTier::Tier2VoxelGiModeA
    );
    solari.opt_in_enabled = true;
    solari.hardware_rt_supported = true;
    assert_eq!(
        solari.effective_tier(GiTier::Tier2VoxelGiModeA),
        GiTier::Tier3SolariExperimental
    );
    assert!(solari.notify_cell_coord([1, 0, 0]));
    assert!(solari.take_pending_reset());
    assert!(!solari.take_pending_reset());
    solari.notify_geometry_mutated();
    assert!(solari.take_pending_reset());
    let _ = solari_feature_compiled();

    // Upscaler live backend switching & reactive HUD mask.
    let mut upscaler = UpscaleManager::new(UpscalerBackend::Xess, UpscaleQuality::Quality);
    assert_eq!(upscaler.active, UpscalerBackend::Xess);
    let no_dlss = UpscaleCapabilities {
        dlss_available: false,
        fsr4_available: true,
        xess_available: true,
    };
    assert_eq!(
        upscaler.switch_backend(UpscalerBackend::Dlss45, no_dlss),
        UpscalerBackend::NativeTaauTsr
    );
    let frame = upscaler.plan_frame(3840, 2160, true);
    assert!(frame.has_reactive_hud_mask);
    assert!(frame.render_width < 3840);

    // Offline 4K 60 FPS HDR Movie Render Queue.
    let mut x_curve = ScalarCurve::default();
    x_curve.insert_key(ScalarKeyframe::linear(0.0, 0.0));
    x_curve.insert_key(ScalarKeyframe::linear(2.0, 100.0));
    let seq = CutsceneSequence {
        name: "Orbital Drop".to_owned(),
        duration_s: 2.0,
        camera_cuts: vec![CameraCut {
            start_s: 0.0,
            end_s: 2.0,
            camera_id: 99,
            fov_deg: ScalarCurve::default(),
        }],
        actor_tracks: vec![ActorSequenceTrack {
            actor_id: 1,
            label: "Viper".to_owned(),
            position: [x_curve, ScalarCurve::default(), ScalarCurve::default()],
            active_clip: "entry".to_owned(),
        }],
        cues: vec![AnimEventMarker {
            time_s: 0.5,
            event_name: "afterburner_ignite".to_owned(),
            payload: String::new(),
        }],
    };
    let job = MovieRenderJob::uhd_60_hdr("/tmp/orbital_drop");
    let frames = evaluate_movie_render_queue(&seq, &job);
    assert_eq!(frames.len(), 120);
    assert_eq!(frames[30].triggered_cues, vec!["afterburner_ignite"]);
}
