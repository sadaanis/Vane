//! Traversable planetary SDF cave chunks and `< 4 ms` 16³ Multi-Tool voxel carving
//! built on `ndshape` + `fast-surface-nets` (MIT/Apache-2.0).

use fast_surface_nets::{SurfaceNetsBuffer, surface_nets};
use glam::Vec3;
use ndshape::{ConstShape, ConstShape3u32};

use crate::cubesphere::hash3_u32;

/// Padded `16^3` interior + 1-voxel boundary skirt shape (`18^3 = 5,832` SDF samples per chunk).
pub type CaveChunkShape = ConstShape3u32<18, 18, 18>;

/// Total scalar voxel count per padded cave chunk (`18^3 = 5,832`).
pub const CAVE_CHUNK_VOXELS: usize = 18 * 18 * 18;

/// Triangle mesh geometry extracted from a [`CaveSdfChunk`] via `fast-surface-nets`.
#[derive(Debug, Clone, Default)]
pub struct CaveMeshData {
    /// Chunk-local vertex positions in meters.
    pub positions: Vec<[f32; 3]>,
    /// Unit outward vertex normals.
    pub normals: Vec<[f32; 3]>,
    /// Triangle index list (`positions.len()` indexed).
    pub indices: Vec<u32>,
}

/// Deterministic `16^3` (padded to `18^3`) planetary cave & overhang SDF volume chunk.
#[derive(Clone)]
pub struct CaveSdfChunk {
    /// Planet seed for deterministic tunnel network synthesis.
    pub planet_seed: u64,
    /// Discrete integer chunk coordinates in planetary local space.
    pub chunk_coord: [i32; 3],
    /// Side length of one voxel cell in meters (default `1.0 m`).
    pub voxel_size_m: f32,
    /// Signed distance samples (`< 0.0` = solid rock, `> 0.0` = carved open cavern/tunnel).
    pub sdf: Vec<f32>,
    /// Reusable `SurfaceNetsBuffer` to keep remesh allocations minimal.
    scratch: SurfaceNetsBuffer,
}

impl CaveSdfChunk {
    /// Generates a deterministic planetary worm-tunnel cave SDF chunk for `(planet_seed, chunk_coord)`.
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn generate(planet_seed: u64, chunk_coord: [i32; 3], voxel_size_m: f32) -> Self {
        let mut chunk = Self {
            planet_seed,
            chunk_coord,
            voxel_size_m: voxel_size_m.max(0.25),
            sdf: vec![-2.5; CAVE_CHUNK_VOXELS],
            scratch: SurfaceNetsBuffer::default(),
        };
        #[allow(clippy::cast_possible_truncation)]
        let (seed_lo, seed_hi) = (planet_seed as u32, (planet_seed >> 32) as u32);
        let h = hash3_u32(
            seed_lo,
            seed_hi,
            chunk_coord[0],
            chunk_coord[1],
            chunk_coord[2],
        );
        // Deterministic curving cave gallery spine running through the chunk interior.
        let phase = ((h & 0xFF) as f32 / 255.0) * std::f32::consts::TAU;
        let radius_base = 2.6 + (((h >> 8) & 0x3F) as f32 / 63.0) * 1.8;

        for z in 0..18_u32 {
            for y in 0..18_u32 {
                for x in 0..18_u32 {
                    let fx = x as f32 * chunk.voxel_size_m;
                    let fy = y as f32 * chunk.voxel_size_m;
                    let fz = z as f32 * chunk.voxel_size_m;
                    let tunnel_y = 9.0 * chunk.voxel_size_m + (fz * 0.28 + phase).sin() * 2.2;
                    let tunnel_x = 9.0 * chunk.voxel_size_m + (fz * 0.22 - phase).cos() * 2.4;
                    let dist_to_axis = ((fx - tunnel_x).powi(2) + (fy - tunnel_y).powi(2)).sqrt();
                    let signed_dist = radius_base - dist_to_axis;
                    let idx = CaveChunkShape::linearize([x, y, z]) as usize;
                    chunk.sdf[idx] = signed_dist.clamp(-6.0, 6.0);
                }
            }
        }
        chunk
    }

    /// Carves a spherical void (Multi-Tool Mining Laser excavation) into this chunk in chunk-local meters.
    #[allow(clippy::cast_precision_loss)]
    pub fn carve_sphere(&mut self, local_pos: Vec3, radius_m: f32) {
        let r = radius_m.max(0.25);
        for z in 0..18_u32 {
            for y in 0..18_u32 {
                for x in 0..18_u32 {
                    let p = Vec3::new(x as f32, y as f32, z as f32) * self.voxel_size_m;
                    let carve_sd = r - p.distance(local_pos);
                    let idx = CaveChunkShape::linearize([x, y, z]) as usize;
                    self.sdf[idx] = self.sdf[idx].max(carve_sd).clamp(-6.0, 6.0);
                }
            }
        }
    }

    /// Extracts an isosurface triangle mesh (`sdf == 0.0`) using `fast-surface-nets`.
    pub fn extract_mesh(&mut self) -> CaveMeshData {
        surface_nets(
            &self.sdf,
            &CaveChunkShape {},
            [0, 0, 0],
            [17, 17, 17],
            &mut self.scratch,
        );
        let positions = self
            .scratch
            .positions
            .iter()
            .map(|p| {
                [
                    p[0] * self.voxel_size_m,
                    p[1] * self.voxel_size_m,
                    p[2] * self.voxel_size_m,
                ]
            })
            .collect();
        let normals = self
            .scratch
            .normals
            .iter()
            .map(|n| {
                let v = Vec3::from_array(*n).normalize_or(Vec3::Y);
                v.to_array()
            })
            .collect();
        CaveMeshData {
            positions,
            normals,
            indices: self.scratch.indices.clone(),
        }
    }
}
