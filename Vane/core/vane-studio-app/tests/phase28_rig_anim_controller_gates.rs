//! Phase 28 exit-gate tests:
//! - Rigged 4-wheel suspension vehicle spawns and drives live in `oxijolt`.
//! - Live motion-capture path smooths via RDP into editable cubic Bezier curves.
//! - Complete controller-only edit + playtest flow runs with glyph preview + haptic playback.

use glam::{DVec3, Vec3};
use vane_anim::{BoneTransform, SkeletonDef};
use vane_anim_studio::{
    MotionSample, bake_physics_to_clip, smooth_motion_path_to_clip, solve_two_bone_ik,
};
use vane_physics::{VanePhysicsConfig, VanePhysicsWorld};
use vane_rig::{RigArchetype, VehicleRigSpec, build_auto_rig, generate_vrm_retarget_map};
use vane_studio_app::{ControllerDevToolsState, GlyphPreviewProfile};

#[test]
fn auto_rig_retarget_and_oxijolt_vehicle_suspension_drive_live() {
    let biped = build_auto_rig(RigArchetype::Biped, 1.8);
    let target: SkeletonDef = build_auto_rig(RigArchetype::Biped, 1.6);
    assert!(biped.find_bone("hips").is_some());
    let retarget = generate_vrm_retarget_map(&biped, &target);
    assert_eq!(retarget.bone_map.len(), biped.bones.len());

    let src_pose: Vec<BoneTransform> = biped.bones.iter().map(|b| b.bind_local).collect();
    let dst_pose = retarget.retarget_pose(&biped, &src_pose, &target);
    assert_eq!(dst_pose.len(), target.bones.len());

    let quad = build_auto_rig(RigArchetype::Quadruped, 1.2);
    assert!(quad.find_bone("front_left_paw").is_some());

    // Live oxijolt suspension rig
    let mut world = VanePhysicsWorld::new(VanePhysicsConfig::default()).expect("physics world");
    let rover = VehicleRigSpec::default_rover();
    let (chassis_id, wheel_ids) = rover
        .spawn_in_oxijolt(&mut world, 500, DVec3::new(0.0, 2.0, 0.0))
        .expect("spawn rigged rover");
    assert_eq!(wheel_ids.len(), 4);
    assert!(rover.suspension_force_n(0, 0.15, 0.0) > 1_000.0);
    assert!((rover.drivers[0].evaluate(0.2) - 0.2).abs() < 1e-5);

    let _ = world.step_fixed(1.0 / 60.0).expect("step");
    assert!(world.read_kinematics(chassis_id).is_ok());
}

#[test]
fn ik_motion_path_smoothing_physics_bake_and_controller_only_flow() {
    let ik = solve_two_bone_ik(
        Vec3::ZERO,
        Vec3::new(0.0, 1.2, 0.0),
        Vec3::new(0.0, 0.6, 1.0),
        0.75,
        0.75,
    );
    assert!((ik.end_pos.distance(Vec3::new(0.0, 1.2, 0.0))).abs() < 1e-3);

    // Build a dense 60-sample noisy path and smooth it into far fewer Bezier keyframes.
    let samples: Vec<MotionSample> = (0..60)
        .map(|i| {
            #[allow(clippy::cast_precision_loss)]
            let t = i as f32 / 60.0;
            let wave = (t * std::f32::consts::PI).sin() * 2.0;
            MotionSample {
                time_s: t,
                position: Vec3::new(t * 5.0, wave, 0.0),
            }
        })
        .collect();
    let clip = smooth_motion_path_to_clip("mocap_arc", "hips", &samples, 0.08);
    assert!(clip.bone_tracks[0].translation[1].keys.len() < samples.len());
    assert!(clip.bone_tracks[0].translation[1].sample(0.5) > 1.5);

    let baked = bake_physics_to_clip("phys_fall", "root", &samples[..10]);
    assert_eq!(baked.bone_tracks[0].translation[0].keys.len(), 10);

    // Controller-first edit + playtest workflow with glyph preview + haptic curve playback.
    let mut ctrl = ControllerDevToolsState {
        glyph_preview: GlyphPreviewProfile::SwitchPro,
        ..Default::default()
    };
    assert_eq!(ctrl.glyph_preview.confirm_glyph(), "B");

    ctrl.apply_virtual_step([1.0, 0.0], [0.5, -0.2], true, 0.5);
    assert!(ctrl.cursor_world_xz[0] > 2.0);
    assert!(ctrl.orbit_yaw_pitch[0] > 0.4);
    assert!(ctrl.playtest_active);
    assert!(ctrl.last_haptic_output.0 > 0.1);
}
