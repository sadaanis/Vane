//! Editor-only 1-Click Physical Destruction (`vane-fracture`).
//!
//! Uses `voronoid 0.0.2` to partition a wall/panel into deterministic Voronoi shards with
//! Glass/Wood/Concrete/Metal break thresholds, spawning colliding `oxijolt` rigid body clusters.

use glam::{DVec3, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use vane_physics::{
    BreakableConstraintSpec, PhysicsError, VaneBodyKind, VaneCollider, VanePhysicsBody,
    VanePhysicsWorld, VaneTransform, VaneVelocity,
};
use voronoid::{Algorithm2DGrid, BoundingBox, Cell2D, Tessellation};

/// Physical material preset governing shard density and break impulse.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FractureMaterial {
    /// Brittle low-impulse glass pane.
    Glass,
    /// Medium-strength timber planks.
    Wood,
    /// Heavy masonry concrete wall.
    Concrete,
    /// Ductile high-impulse sheet metal.
    Metal,
}

impl FractureMaterial {
    /// Bulk density (`kg/m^3`).
    pub const fn density_kg_m3(self) -> f32 {
        match self {
            Self::Glass => 2_500.0,
            Self::Wood => 650.0,
            Self::Concrete => 2_400.0,
            Self::Metal => 7_800.0,
        }
    }

    /// Break weld impulse threshold (`N*s`).
    pub const fn break_impulse_ns(self) -> f32 {
        match self {
            Self::Glass => 40.0,
            Self::Wood => 220.0,
            Self::Concrete => 750.0,
            Self::Metal => 1_800.0,
        }
    }
}

/// Single Voronoi shard descriptor generated from a destructible panel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FractureShard {
    /// Shard index inside the parent wall.
    pub index: usize,
    /// Shard centroid relative to panel center (`m`).
    pub local_center: Vec3,
    /// Conservative half-extents for collision (`m`).
    pub half_extents: Vec3,
    /// Shard mass (`kg`).
    pub mass_kg: f32,
    /// 2D polygon vertices of the Voronoi cell face (`m`).
    pub face_polygon: Vec<Vec2>,
}

/// Partitions a rectangular panel (`width × height × thickness`) into deterministic Voronoi shards.
pub fn fracture_panel_voronoi(
    width_m: f32,
    height_m: f32,
    thickness_m: f32,
    shard_count: usize,
    material: FractureMaterial,
    seed: u64,
) -> Vec<FractureShard> {
    let count = shard_count.clamp(2, 64);
    let mut generators = Vec::with_capacity(count * 2);
    let mut state = seed ^ 0xA5A5_5A5A_1234_5678;

    let mut next_unit = || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        #[allow(clippy::cast_possible_truncation)]
        let v = f64::from((state >> 32) as u32) / f64::from(u32::MAX);
        v
    };

    let hw = f64::from(width_m.max(0.1)) * 0.5;
    let hh = f64::from(height_m.max(0.1)) * 0.5;
    for _ in 0..count {
        generators.push((next_unit() - 0.5) * (hw * 1.9));
        generators.push((next_unit() - 0.5) * (hh * 1.9));
    }

    let bounds = BoundingBox::new([-hw, -hh], [hw, hh]);
    let algo = Algorithm2DGrid::new(4, 4, &bounds);
    let mut tess: Tessellation<2, Cell2D, Algorithm2DGrid> = Tessellation::new(bounds, algo);
    tess.set_generators(&generators);
    tess.calculate();

    let density = material.density_kg_m3();
    let half_z = (thickness_m * 0.5).max(0.02);
    let mut shards = Vec::with_capacity(tess.count_cells());

    for (index, cell) in tess.cells().into_iter().enumerate() {
        let raw = cell.vertices();
        let mut poly = Vec::with_capacity(raw.len() / 2);
        let mut min_v = Vec2::splat(f32::INFINITY);
        let mut max_v = Vec2::splat(f32::NEG_INFINITY);
        let mut sum = Vec2::ZERO;

        for pair in raw.as_chunks::<2>().0 {
            #[allow(clippy::cast_possible_truncation)]
            let p = Vec2::new(pair[0] as f32, pair[1] as f32);
            min_v = min_v.min(p);
            max_v = max_v.max(p);
            sum += p;
            poly.push(p);
        }
        if poly.is_empty() {
            continue;
        }
        #[allow(clippy::cast_precision_loss)]
        let center2 = sum / poly.len() as f32;
        let half2 = ((max_v - min_v) * 0.5).max(Vec2::splat(0.05));
        let vol = (half2.x * 2.0) * (half2.y * 2.0) * (half_z * 2.0);
        shards.push(FractureShard {
            index,
            local_center: Vec3::new(center2.x, center2.y, 0.0),
            half_extents: Vec3::new(half2.x, half2.y, half_z),
            mass_kg: (vol * density).max(0.5),
            face_polygon: poly,
        });
    }
    shards
}

/// Spawns generated shards as breakable welded `oxijolt` rigid bodies, returning `(body_ids, constraint_ids)`.
///
/// # Errors
/// Propagates any [`PhysicsError`].
pub fn spawn_fractured_cluster(
    world: &mut VanePhysicsWorld,
    shards: &[FractureShard],
    material: FractureMaterial,
    base_id: u64,
    origin: DVec3,
) -> Result<(Vec<u64>, Vec<u64>), PhysicsError> {
    let mut body_ids = Vec::with_capacity(shards.len());
    let mut constraint_ids = Vec::new();
    let break_imp = material.break_impulse_ns();

    for shard in shards {
        let id = base_id + shard.index as u64;
        let body = VanePhysicsBody {
            logical_id: id,
            kind: VaneBodyKind::Dynamic,
            collider: VaneCollider::Box {
                half_extents: shard.half_extents,
            },
            restitution: 0.15,
            friction: 0.65,
            linear_damping: 0.05,
            angular_damping: 0.05,
            gravity_factor: 1.0,
        };
        world.spawn_body_with_mass(
            &body,
            &VaneTransform::from_position(origin + shard.local_center.as_dvec3()),
            &VaneVelocity::default(),
            shard.mass_kg,
        )?;
        body_ids.push(id);
    }

    if let Some(&anchor) = body_ids.first() {
        for &other in body_ids.iter().skip(1) {
            let cid = base_id * 100 + other;
            world.create_breakable_fixed_constraint(
                cid,
                BreakableConstraintSpec {
                    logical_id_a: anchor,
                    logical_id_b: other,
                    break_impulse_linear: break_imp,
                    break_impulse_angular: break_imp * 0.75,
                },
            )?;
            constraint_ids.push(cid);
        }
    }

    Ok((body_ids, constraint_ids))
}
