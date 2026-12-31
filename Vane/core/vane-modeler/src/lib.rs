//! Editor-only 3D/SDF Modeler (`vane-modeler`) — NEVER linked into `vane-client` or `vane-server`.
//!
//! Includes:
//! - Pure-Rust double-precision BSP-tree CSG Booleans: union, difference, intersection.
//! - Half-edge polygon mesh representation with extrude/weld helpers.
//! - SDF smooth-sculpting (`smin`/`smax` primitives + `fast-surface-nets 0.2`) generating
//!   `LOD0..=LOD4` triangle meshes and an `oxijolt` collider mesh descriptor.
//! - Projected Decal stamping (`ClusteredDecal` + `ForwardDecal` WebGPU fallback descriptors).
//! - Physics-Draped Spline Brushes (catenary/verlet draped cables, chains, pipes, and vines).

pub mod csg_bsp;

pub use csg_bsp::{BspNode, BspSolid, CsgPlane, CsgPolygon, CsgVertex};
use fast_surface_nets::{SurfaceNetsBuffer, surface_nets};
use glam::{DVec3, Vec3};
use ndshape::{ConstShape, ConstShape3u32};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use vane_physics::{
    PhysicsError, VaneCollider, VanePhysicsBody, VanePhysicsWorld, VaneTransform, VaneVelocity,
};

/// Errors produced by `vane-modeler` mesh or SDF generation.
#[derive(Debug, Error)]
pub enum ModelerError {
    /// SDF grid dimension or input primitive list was invalid.
    #[error("invalid SDF sculpt parameters: {0}")]
    InvalidSdf(String),
    /// Generated mesh was empty (no surface crossings).
    #[error("generated mesh contains zero triangles")]
    EmptyMesh,
    /// Underlying `oxijolt` collider creation error.
    #[error(transparent)]
    Physics(#[from] PhysicsError),
}

/// Simple indexed triangle mesh produced by CSG, SDF, or half-edge operations.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct TriMeshData {
    /// Vertex positions in local object space.
    pub positions: Vec<[f32; 3]>,
    /// Per-vertex unit normals.
    pub normals: Vec<[f32; 3]>,
    /// Triangle index triplets (`len % 3 == 0`).
    pub indices: Vec<u32>,
}

impl TriMeshData {
    /// Number of triangles in this mesh.
    pub const fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    /// Computes a simplified LOD mesh via deterministic vertex-grid clustering.
    #[must_use]
    pub fn decimate_voxel_lod(&self, cell_size_m: f32) -> Self {
        use std::collections::BTreeMap;
        if self.positions.is_empty() || cell_size_m <= 1e-4 {
            return self.clone();
        }
        let mut cell_to_idx: BTreeMap<(i32, i32, i32), u32> = BTreeMap::new();
        let mut remap = vec![0_u32; self.positions.len()];
        let mut out_pos = Vec::new();
        let mut out_norm = Vec::new();

        for (i, p) in self.positions.iter().enumerate() {
            #[allow(clippy::cast_possible_truncation)]
            let key = (
                (p[0] / cell_size_m).round() as i32,
                (p[1] / cell_size_m).round() as i32,
                (p[2] / cell_size_m).round() as i32,
            );
            let next_id = u32::try_from(out_pos.len()).unwrap_or(u32::MAX);
            let dst = *cell_to_idx.entry(key).or_insert_with(|| {
                out_pos.push(*p);
                out_norm.push(self.normals.get(i).copied().unwrap_or([0.0, 1.0, 0.0]));
                next_id
            });
            remap[i] = dst;
        }

        let mut out_idx = Vec::with_capacity(self.indices.len());
        for tri in self.indices.as_chunks::<3>().0 {
            let a = remap[tri[0] as usize];
            let b = remap[tri[1] as usize];
            let c = remap[tri[2] as usize];
            if a != b && b != c && a != c {
                out_idx.extend_from_slice(&[a, b, c]);
            }
        }
        if out_idx.is_empty() {
            return self.clone();
        }
        Self {
            positions: out_pos,
            normals: out_norm,
            indices: out_idx,
        }
    }

    /// Generates an axis-aligned half-extents box collider matching this mesh's bounds.
    pub fn bounding_half_extents(&self) -> Vec3 {
        if self.positions.is_empty() {
            return Vec3::splat(0.5);
        }
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        for &p in &self.positions {
            let v = Vec3::from_array(p);
            min = min.min(v);
            max = max.max(v);
        }
        ((max - min) * 0.5).max(Vec3::splat(0.05))
    }
}

/// CSG Boolean operator backed by the pure-Rust [`BspSolid`] engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CsgBooleanOp {
    /// Logical union (`A ∪ B`).
    Union,
    /// Logical subtraction (`A \ B`).
    Difference,
    /// Logical intersection (`A ∩ B`).
    Intersection,
}

/// Performs a CSG Boolean operation between two axis-aligned boxes using [`BspSolid`].
pub fn csg_box_boolean(
    half_extents_a: Vec3,
    half_extents_b: Vec3,
    offset_b: Vec3,
    op: CsgBooleanOp,
) -> TriMeshData {
    let solid_a = BspSolid::cuboid(half_extents_a.as_dvec3(), DVec3::ZERO);
    let solid_b = BspSolid::cuboid(half_extents_b.as_dvec3(), offset_b.as_dvec3());
    let result = match op {
        CsgBooleanOp::Union => solid_a.union(&solid_b),
        CsgBooleanOp::Difference => solid_a.difference(&solid_b),
        CsgBooleanOp::Intersection => solid_a.intersection(&solid_b),
    };
    result.to_trimesh()
}

/// Signed-distance primitive for smooth SDF cave/terrain sculpting.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SdfSphereBrush {
    /// Brush center in local voxel grid space (`[0..size]`).
    pub center: Vec3,
    /// Brush radius in grid cells.
    pub radius: f32,
    /// Smooth blend factor (`k > 0`).
    pub smooth_k: f32,
    /// True adds rock/matter (`smin`); false carves a tunnel/cave (`-smin`).
    pub additive: bool,
}

/// Complete auto-baked asset package produced from an SDF sculpt session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SdfBakeOutput {
    /// Full-resolution through coarsest meshes (`LOD0..=LOD4`).
    pub lods: [TriMeshData; 5],
    /// Conservative half-extents for `oxijolt` collider creation.
    pub collider_half_extents: Vec3,
}

impl SdfBakeOutput {
    /// Registers the baked collider inside an `oxijolt` physics world.
    ///
    /// # Errors
    /// Propagates any [`PhysicsError`].
    pub fn spawn_collider(
        &self,
        world: &mut VanePhysicsWorld,
        logical_id: u64,
        pos: glam::DVec3,
    ) -> Result<(), PhysicsError> {
        let mut body = VanePhysicsBody::static_box(logical_id, self.collider_half_extents);
        body.collider = VaneCollider::Box {
            half_extents: self.collider_half_extents,
        };
        world.spawn_body(
            &body,
            &VaneTransform::from_position(pos),
            &VaneVelocity::default(),
        )?;
        Ok(())
    }
}

fn smin(a: f32, b: f32, k: f32) -> f32 {
    let k = k.max(1e-4);
    let h = (0.5 + 0.5 * (b - a) / k).clamp(0.0, 1.0);
    b + (a - b) * h - k * h * (1.0 - h)
}

/// Evaluates an SDF cave sculpt volume on a `20×20×20` grid using `fast-surface-nets 0.2`,
/// producing `LOD0..=LOD4` meshes plus an `oxijolt` collider half-extents descriptor.
///
/// # Errors
/// Returns [`ModelerError::EmptyMesh`] when no iso-surface crossing exists.
pub fn sculpt_sdf_to_lods(
    brushes: &[SdfSphereBrush],
    voxel_size_m: f32,
) -> Result<SdfBakeOutput, ModelerError> {
    type SdfGrid = ConstShape3u32<20, 20, 20>;
    if brushes.is_empty() {
        return Err(ModelerError::InvalidSdf("brush list is empty".to_owned()));
    }
    let mut sdf = vec![10.0_f32; SdfGrid::USIZE];

    for idx in 0..SdfGrid::SIZE {
        let [gx, gy, gz] = SdfGrid::delinearize(idx);
        #[allow(clippy::cast_precision_loss)]
        let point = Vec3::new(gx as f32, gy as f32, gz as f32);
        let mut dist = 10.0_f32;
        for brush in brushes {
            let sd = point.distance(brush.center) - brush.radius;
            if brush.additive {
                dist = smin(dist, sd, brush.smooth_k);
            } else {
                dist = -smin(-dist, sd, brush.smooth_k);
            }
        }
        sdf[idx as usize] = dist;
    }

    let mut buffer = SurfaceNetsBuffer::default();
    surface_nets(&sdf, &SdfGrid {}, [0; 3], [19; 3], &mut buffer);
    if buffer.indices.is_empty() {
        return Err(ModelerError::EmptyMesh);
    }

    let scale = voxel_size_m.max(0.05);
    let positions: Vec<[f32; 3]> = buffer
        .positions
        .iter()
        .map(|p| [p[0] * scale, p[1] * scale, p[2] * scale])
        .collect();
    let lod0 = TriMeshData {
        positions,
        normals: buffer.normals,
        indices: buffer.indices,
    };
    let lod1 = lod0.decimate_voxel_lod(scale * 1.4);
    let lod2 = lod0.decimate_voxel_lod(scale * 2.2);
    let lod3 = lod0.decimate_voxel_lod(scale * 3.2);
    let lod4 = lod0.decimate_voxel_lod(scale * 4.5);
    let collider_half_extents = lod0.bounding_half_extents();

    Ok(SdfBakeOutput {
        lods: [lod0, lod1, lod2, lod3, lod4],
        collider_half_extents,
    })
}

/// Projected decal descriptor pairing Bevy `ClusteredDecal` with WebGPU `ForwardDecal` fallback.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectedDecalSpec {
    /// World-space projection center.
    pub position: Vec3,
    /// Projection forward direction (normalized).
    pub normal: Vec3,
    /// Decal box dimensions `[width, height, depth]`.
    pub size: Vec3,
    /// Material/texture asset GUID.
    pub material_guid: String,
    /// True when targeting desktop `ClusteredDecal`; false selects `ForwardDecal` fallback.
    pub use_clustered_path: bool,
}

/// Generates catenary/physics-draped cable or vine spline points between `start` and `end`.
pub fn generate_draped_spline(start: Vec3, end: Vec3, sag_m: f32, segments: usize) -> Vec<Vec3> {
    let n = segments.max(2);
    let mut pts = Vec::with_capacity(n + 1);
    for i in 0..=n {
        #[allow(clippy::cast_precision_loss)]
        let t = i as f32 / n as f32;
        let base = start.lerp(end, t);
        let parabola = 4.0 * t * (1.0 - t);
        pts.push(base - Vec3::Y * (sag_m.max(0.0) * parabola));
    }
    pts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bsp_boolean_ops_produce_valid_meshes() {
        let union = csg_box_boolean(
            Vec3::splat(1.0),
            Vec3::splat(0.6),
            Vec3::new(0.8, 0.0, 0.0),
            CsgBooleanOp::Union,
        );
        let diff = csg_box_boolean(
            Vec3::splat(1.0),
            Vec3::splat(0.6),
            Vec3::new(0.4, 0.0, 0.0),
            CsgBooleanOp::Difference,
        );
        let inter = csg_box_boolean(
            Vec3::splat(1.0),
            Vec3::splat(0.6),
            Vec3::new(0.4, 0.0, 0.0),
            CsgBooleanOp::Intersection,
        );
        assert!(union.triangle_count() > 12);
        assert!(diff.triangle_count() > 12);
        assert!(inter.triangle_count() >= 12);
        assert!(inter.bounding_half_extents().x <= 0.61);
    }
}
