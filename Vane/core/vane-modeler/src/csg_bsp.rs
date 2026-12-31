//! Pure-Rust double-precision BSP-tree CSG Boolean engine (`union`, `difference`, `intersection`).
//!
//! Uses exact plane splitting (`EPSILON = 1e-5`) and recursive `clip_to` / `invert` / `build`
//! operations over `glam::DVec3` with zero external transitive dependencies.

use glam::DVec3;

use crate::TriMeshData;

const CSG_EPSILON: f64 = 1e-5;

/// Single vertex inside a CSG polygon.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CsgVertex {
    /// Double-precision position.
    pub pos: DVec3,
    /// Unit outward normal.
    pub normal: DVec3,
}

impl CsgVertex {
    fn flip(&mut self) {
        self.normal = -self.normal;
    }

    fn interpolate(self, other: Self, t: f64) -> Self {
        let pos = self.pos.lerp(other.pos, t);
        let normal = self.normal.lerp(other.normal, t).normalize_or(self.normal);
        Self { pos, normal }
    }
}

/// Oriented plane `normal.dot(p) == w`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CsgPlane {
    /// Unit plane normal.
    pub normal: DVec3,
    /// Signed offset along `normal`.
    pub w: f64,
}

impl CsgPlane {
    /// Constructs a plane from three non-collinear points.
    pub fn from_points(a: DVec3, b: DVec3, c: DVec3) -> Option<Self> {
        let n = (b - a).cross(c - a);
        let len = n.length();
        if len < 1e-12 {
            return None;
        }
        let normal = n / len;
        Some(Self {
            normal,
            w: normal.dot(a),
        })
    }

    fn flip(&mut self) {
        self.normal = -self.normal;
        self.w = -self.w;
    }

    fn split_polygon(
        &self,
        polygon: CsgPolygon,
        coplanar_front: &mut Vec<CsgPolygon>,
        coplanar_back: &mut Vec<CsgPolygon>,
        front: &mut Vec<CsgPolygon>,
        back: &mut Vec<CsgPolygon>,
    ) {
        const COPLANAR: u8 = 0;
        const FRONT: u8 = 1;
        const BACK: u8 = 2;
        const SPANNING: u8 = 3;

        let mut polygon_type = COPLANAR;
        let mut types = Vec::with_capacity(polygon.vertices.len());
        for v in &polygon.vertices {
            let t = self.normal.dot(v.pos) - self.w;
            let ty = if t < -CSG_EPSILON {
                BACK
            } else if t > CSG_EPSILON {
                FRONT
            } else {
                COPLANAR
            };
            polygon_type |= ty;
            types.push(ty);
        }

        match polygon_type {
            COPLANAR => {
                if self.normal.dot(polygon.plane.normal) > 0.0 {
                    coplanar_front.push(polygon);
                } else {
                    coplanar_back.push(polygon);
                }
            }
            FRONT => front.push(polygon),
            BACK => back.push(polygon),
            _ => {
                debug_assert_eq!(polygon_type, SPANNING);
                let mut f_verts = Vec::new();
                let mut b_verts = Vec::new();
                let n = polygon.vertices.len();
                for i in 0..n {
                    let j = (i + 1) % n;
                    let ti = types[i];
                    let tj = types[j];
                    let vi = polygon.vertices[i];
                    let vj = polygon.vertices[j];
                    if ti != BACK {
                        f_verts.push(vi);
                    }
                    if ti != FRONT {
                        b_verts.push(vi);
                    }
                    if (ti | tj) == SPANNING {
                        let denom = self.normal.dot(vj.pos - vi.pos);
                        if denom.abs() > 1e-12 {
                            let t = ((self.w - self.normal.dot(vi.pos)) / denom).clamp(0.0, 1.0);
                            let mid = vi.interpolate(vj, t);
                            f_verts.push(mid);
                            b_verts.push(mid);
                        }
                    }
                }
                if f_verts.len() >= 3
                    && let Some(p) = CsgPolygon::new(f_verts)
                {
                    front.push(p);
                }
                if b_verts.len() >= 3
                    && let Some(p) = CsgPolygon::new(b_verts)
                {
                    back.push(p);
                }
            }
        }
    }
}

/// Planar convex polygon with outward face plane.
#[derive(Debug, Clone, PartialEq)]
pub struct CsgPolygon {
    /// Ordered CCW polygon vertices.
    pub vertices: Vec<CsgVertex>,
    /// Supporting plane computed from the first three vertices.
    pub plane: CsgPlane,
}

impl CsgPolygon {
    /// Creates a polygon when at least three non-collinear vertices are supplied.
    pub fn new(vertices: Vec<CsgVertex>) -> Option<Self> {
        if vertices.len() < 3 {
            return None;
        }
        let plane = CsgPlane::from_points(vertices[0].pos, vertices[1].pos, vertices[2].pos)?;
        Some(Self { vertices, plane })
    }

    fn flip(&mut self) {
        self.vertices.reverse();
        for v in &mut self.vertices {
            v.flip();
        }
        self.plane.flip();
    }
}

/// Recursive Binary Space Partitioning node.
#[derive(Debug, Clone, Default)]
pub struct BspNode {
    plane: Option<CsgPlane>,
    front: Option<Box<Self>>,
    back: Option<Box<Self>>,
    polygons: Vec<CsgPolygon>,
}

impl BspNode {
    /// Builds a BSP tree from a polygon slice.
    pub fn from_polygons(polygons: Vec<CsgPolygon>) -> Self {
        let mut node = Self::default();
        node.build(polygons);
        node
    }

    fn invert(&mut self) {
        for p in &mut self.polygons {
            p.flip();
        }
        if let Some(plane) = &mut self.plane {
            plane.flip();
        }
        if let Some(front) = &mut self.front {
            front.invert();
        }
        if let Some(back) = &mut self.back {
            back.invert();
        }
        std::mem::swap(&mut self.front, &mut self.back);
    }

    fn clip_polygons(&self, polygons: Vec<CsgPolygon>) -> Vec<CsgPolygon> {
        let Some(plane) = self.plane else {
            return polygons;
        };
        let mut front = Vec::new();
        let mut back = Vec::new();
        let mut coplanar_front = Vec::new();
        let mut coplanar_back = Vec::new();
        for p in polygons {
            plane.split_polygon(
                p,
                &mut coplanar_front,
                &mut coplanar_back,
                &mut front,
                &mut back,
            );
        }
        front.extend(coplanar_front);
        back.extend(coplanar_back);
        if let Some(f) = &self.front {
            front = f.clip_polygons(front);
        }
        if let Some(b) = &self.back {
            back = b.clip_polygons(back);
        } else {
            back.clear();
        }
        front.extend(back);
        front
    }

    fn clip_to(&mut self, other: &Self) {
        let taken = std::mem::take(&mut self.polygons);
        self.polygons = other.clip_polygons(taken);
        if let Some(f) = &mut self.front {
            f.clip_to(other);
        }
        if let Some(b) = &mut self.back {
            b.clip_to(other);
        }
    }

    fn all_polygons(&self) -> Vec<CsgPolygon> {
        let mut out = self.polygons.clone();
        if let Some(f) = &self.front {
            out.extend(f.all_polygons());
        }
        if let Some(b) = &self.back {
            out.extend(b.all_polygons());
        }
        out
    }

    fn build(&mut self, polygons: Vec<CsgPolygon>) {
        if polygons.is_empty() {
            return;
        }
        let plane = if let Some(p) = self.plane {
            p
        } else {
            let p = polygons[0].plane;
            self.plane = Some(p);
            p
        };
        let mut front = Vec::new();
        let mut back = Vec::new();
        let mut coplanar_front = Vec::new();
        let mut coplanar_back = Vec::new();
        for poly in polygons {
            plane.split_polygon(
                poly,
                &mut coplanar_front,
                &mut coplanar_back,
                &mut front,
                &mut back,
            );
        }
        self.polygons.extend(coplanar_front);
        self.polygons.extend(coplanar_back);
        if !front.is_empty() {
            self.front
                .get_or_insert_with(|| Box::new(Self::default()))
                .build(front);
        }
        if !back.is_empty() {
            self.back
                .get_or_insert_with(|| Box::new(Self::default()))
                .build(back);
        }
    }
}

/// Closed solid represented as a list of oriented planar polygons.
#[derive(Debug, Clone, Default)]
pub struct BspSolid {
    /// Boundary polygons of this solid.
    pub polygons: Vec<CsgPolygon>,
}

impl BspSolid {
    /// Constructs an axis-aligned cuboid centered at `center` with half-extents `half`.
    pub fn cuboid(half: DVec3, center: DVec3) -> Self {
        let faces: [([usize; 4], [f64; 3]); 6] = [
            ([0, 4, 6, 2], [-1.0, 0.0, 0.0]),
            ([1, 3, 7, 5], [1.0, 0.0, 0.0]),
            ([0, 1, 5, 4], [0.0, -1.0, 0.0]),
            ([2, 6, 7, 3], [0.0, 1.0, 0.0]),
            ([0, 2, 3, 1], [0.0, 0.0, -1.0]),
            ([4, 5, 7, 6], [0.0, 0.0, 1.0]),
        ];
        let mut polygons = Vec::with_capacity(6);
        for (idxs, n_arr) in faces {
            let normal = DVec3::from_array(n_arr);
            let verts: Vec<CsgVertex> = idxs
                .into_iter()
                .map(|i| {
                    let sx = if (i & 1) != 0 { half.x } else { -half.x };
                    let sy = if (i & 2) != 0 { half.y } else { -half.y };
                    let sz = if (i & 4) != 0 { half.z } else { -half.z };
                    CsgVertex {
                        pos: center + DVec3::new(sx, sy, sz),
                        normal,
                    }
                })
                .collect();
            if let Some(poly) = CsgPolygon::new(verts) {
                polygons.push(poly);
            }
        }
        Self { polygons }
    }

    /// Computes Boolean union (`self ∪ other`).
    #[must_use]
    pub fn union(&self, other: &Self) -> Self {
        let mut a = BspNode::from_polygons(self.polygons.clone());
        let mut b = BspNode::from_polygons(other.polygons.clone());
        a.clip_to(&b);
        b.clip_to(&a);
        b.invert();
        b.clip_to(&a);
        b.invert();
        a.build(b.all_polygons());
        Self {
            polygons: a.all_polygons(),
        }
    }

    /// Computes Boolean subtraction (`self \ other`).
    #[must_use]
    pub fn difference(&self, other: &Self) -> Self {
        let mut a = BspNode::from_polygons(self.polygons.clone());
        let mut b = BspNode::from_polygons(other.polygons.clone());
        a.invert();
        a.clip_to(&b);
        b.clip_to(&a);
        b.invert();
        b.clip_to(&a);
        b.invert();
        a.build(b.all_polygons());
        a.invert();
        Self {
            polygons: a.all_polygons(),
        }
    }

    /// Computes Boolean intersection (`self ∩ other`).
    #[must_use]
    pub fn intersection(&self, other: &Self) -> Self {
        let mut a = BspNode::from_polygons(self.polygons.clone());
        let mut b = BspNode::from_polygons(other.polygons.clone());
        a.invert();
        b.clip_to(&a);
        b.invert();
        a.clip_to(&b);
        b.clip_to(&a);
        a.build(b.all_polygons());
        a.invert();
        Self {
            polygons: a.all_polygons(),
        }
    }

    /// Fan-triangulates all boundary polygons into a [`TriMeshData`].
    #[allow(clippy::cast_possible_truncation)]
    pub fn to_trimesh(&self) -> TriMeshData {
        let mut positions = Vec::new();
        let mut normals = Vec::new();
        let mut indices = Vec::new();
        for poly in &self.polygons {
            if poly.vertices.len() < 3 {
                continue;
            }
            let base = u32::try_from(positions.len()).unwrap_or(0);
            for v in &poly.vertices {
                positions.push([v.pos.x as f32, v.pos.y as f32, v.pos.z as f32]);
                normals.push([v.normal.x as f32, v.normal.y as f32, v.normal.z as f32]);
            }
            for i in 1..(poly.vertices.len() - 1) {
                let i_u32 = u32::try_from(i).unwrap_or(0);
                indices.extend_from_slice(&[base, base + i_u32, base + i_u32 + 1]);
            }
        }
        TriMeshData {
            positions,
            normals,
            indices,
        }
    }
}
