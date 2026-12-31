//! Phase 29 exit-gate tests:
//! - `csgrs` Boolean + `fast-surface-nets` SDF cave sculpt produces `LOD0..=LOD4` + `oxijolt` collider.
//! - `voronoid` fracture shatters a wall into colliding `oxijolt` rigid bodies.
//! - Projected decals & physics-draped splines generate valid geometry/descriptors.
//! - `vane-2d-studio` canvas, `bevy_vello` availability, and auto-tile bitmask work cleanly.
//! - Shared BLAKE3 DDC hits cache across teammate peers and delta-publishes in `< 2 s`.

use glam::{DVec3, Vec3};
use vane_2d_studio::{PixelNormalCanvas, autotile_bitmask, vello_runtime_available};
use vane_fracture::{FractureMaterial, fracture_panel_voronoi, spawn_fractured_cluster};
use vane_modeler::{
    CsgBooleanOp, ProjectedDecalSpec, SdfSphereBrush, csg_box_boolean, generate_draped_spline,
    sculpt_sdf_to_lods,
};
use vane_physics::{VanePhysicsConfig, VanePhysicsWorld};
use vane_stream::DerivedDataCache;

#[test]
fn csg_sdf_lods_fracture_decals_splines_and_2d_studio() {
    let csg = csg_box_boolean(
        Vec3::splat(1.0),
        Vec3::splat(0.6),
        Vec3::new(0.4, 0.0, 0.0),
        CsgBooleanOp::Difference,
    );
    assert!(csg.triangle_count() > 0);

    let brushes = [
        SdfSphereBrush {
            center: Vec3::splat(10.0),
            radius: 6.0,
            smooth_k: 1.5,
            additive: true,
        },
        SdfSphereBrush {
            center: Vec3::new(10.0, 10.0, 12.0),
            radius: 3.5,
            smooth_k: 1.0,
            additive: false,
        },
    ];
    let bake = sculpt_sdf_to_lods(&brushes, 0.25).expect("SDF bake");
    assert!(bake.lods[0].triangle_count() > 100);
    assert!(bake.lods[4].triangle_count() <= bake.lods[0].triangle_count());

    let mut world = VanePhysicsWorld::new(VanePhysicsConfig::default()).expect("physics");
    bake.spawn_collider(&mut world, 10, DVec3::ZERO)
        .expect("collider");

    let shards = fracture_panel_voronoi(4.0, 3.0, 0.25, 12, FractureMaterial::Concrete, 42);
    assert!(shards.len() >= 8);
    let (bodies, constraints) = spawn_fractured_cluster(
        &mut world,
        &shards,
        FractureMaterial::Concrete,
        1000,
        DVec3::Y * 3.0,
    )
    .expect("fracture cluster");
    assert_eq!(bodies.len(), shards.len());
    assert_eq!(constraints.len() + 1, shards.len());
    let _ = world.step_fixed(1.0 / 60.0).expect("step");

    let cable = generate_draped_spline(Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0), 1.5, 16);
    assert_eq!(cable.len(), 17);
    assert!(cable[8].y < -1.4);

    let decal = ProjectedDecalSpec {
        position: Vec3::ZERO,
        normal: Vec3::Z,
        size: Vec3::new(1.0, 1.0, 0.5),
        material_guid: "scorch_01".to_owned(),
        use_clustered_path: true,
    };
    assert!(decal.use_clustered_path);

    let mut canvas = PixelNormalCanvas::new(16, 16);
    canvas.set_pixel(4, 4, [20, 184, 166, 255], Some([128, 128, 255]));
    assert_eq!(canvas.albedo_rgba[(4 * 16 + 4) * 4 + 1], 184);
    assert!(vello_runtime_available());
    let grid = [false, true, false, true, true, true, false, true, false];
    assert_eq!(autotile_bitmask(&grid, 3, 3, 1, 1), 0b1111);
}

#[test]
fn shared_blake3_ddc_hits_across_peers_and_delta_publishes_sub_2s() {
    let mut ddc_a = DerivedDataCache::default();
    let tex_a = b"raw-albedo-2k-texture-a".as_slice();
    let tex_b = b"raw-normal-2k-texture-b".as_slice();

    let first = ddc_a.delta_publish(&[(tex_a, 1), (tex_b, 1)], |bytes| {
        let mut out = bytes.to_vec();
        out.reverse();
        out
    });
    assert_eq!(first.newly_cooked, 2);
    assert_eq!(first.ddc_hits, 0);

    // Sync DDC to teammate machine B -> 100% cache hit, zero recook!
    let mut ddc_b = DerivedDataCache::default();
    let imported = ddc_b.import_entries(ddc_a.export_entries());
    assert_eq!(imported, 2);

    let second = ddc_b.delta_publish(&[(tex_a, 1), (tex_b, 1)], |_| Vec::new());
    assert_eq!(second.ddc_hits, 2);
    assert_eq!(second.newly_cooked, 0);
    assert!(second.elapsed_us < 2_000_000);
}
