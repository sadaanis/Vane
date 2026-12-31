//! Editor-only 2D Studio (`vane-2d-studio`).
//!
//! Includes:
//! - Pixel + tangent-space normal map sprite canvas.
//! - Vector shape layer representation compatible with `bevy_vello 0.15.0`.
//! - 4-neighbor Wang/bitmask auto-tiler (`0..=15`) for crisp 2D terrain edges.

use glam::Vec2;
use serde::{Deserialize, Serialize};

/// Editable RGBA8 pixel + tangent-space normal sprite canvas.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PixelNormalCanvas {
    /// Canvas width in pixels.
    pub width: u32,
    /// Canvas height in pixels.
    pub height: u32,
    /// Packed RGBA8 albedo pixels (`width * height * 4`).
    pub albedo_rgba: Vec<u8>,
    /// Packed RGB8 tangent-space normals (`[128, 128, 255]` neutral).
    pub normal_rgb: Vec<u8>,
}

impl PixelNormalCanvas {
    /// Allocates a transparent canvas with neutral `+Z` normals.
    pub fn new(width: u32, height: u32) -> Self {
        let pixels = (width as usize) * (height as usize);
        let mut normal_rgb = Vec::with_capacity(pixels * 3);
        for _ in 0..pixels {
            normal_rgb.extend_from_slice(&[128, 128, 255]);
        }
        Self {
            width,
            height,
            albedo_rgba: vec![0; pixels * 4],
            normal_rgb,
        }
    }

    /// Paints one albedo pixel and optional tangent normal pixel.
    pub fn set_pixel(&mut self, x: u32, y: u32, rgba: [u8; 4], normal: Option<[u8; 3]>) {
        if x >= self.width || y >= self.height {
            return;
        }
        let idx = (y as usize) * (self.width as usize) + (x as usize);
        self.albedo_rgba[idx * 4..idx * 4 + 4].copy_from_slice(&rgba);
        if let Some(n) = normal {
            self.normal_rgb[idx * 3..idx * 3 + 3].copy_from_slice(&n);
        }
    }
}

/// Vector primitive authored for GPU rendering via `bevy_vello`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VectorShapeLayer {
    /// Layer identifier.
    pub name: String,
    /// Closed polyline/path control points in canvas space.
    pub points: Vec<Vec2>,
    /// Fill RGBA color in `[0, 1]`.
    pub fill_rgba: [f32; 4],
    /// Optional stroke width (`px`).
    pub stroke_width: f32,
}

/// Returns `true` if `bevy_vello` vector plugin symbol is linked cleanly for Studio vector scenes.
pub const fn vello_runtime_available() -> bool {
    let _ = std::mem::size_of::<bevy_vello::VelloPlugin>();
    true
}

/// Computes a 4-neighbor cardinal bitmask (`N=1, E=2, S=4, W=8`) for auto-tiling cell `(x, y)`.
pub fn autotile_bitmask(
    solid_grid: &[bool],
    width: usize,
    height: usize,
    x: usize,
    y: usize,
) -> u8 {
    let is_solid = |nx: isize, ny: isize| -> bool {
        if nx < 0 || ny < 0 {
            return false;
        }
        let (ux, uy) = (nx.cast_unsigned(), ny.cast_unsigned());
        ux < width && uy < height && solid_grid[uy * width + ux]
    };
    let ix = x.cast_signed();
    let iy = y.cast_signed();
    let mut mask = 0_u8;
    if is_solid(ix, iy - 1) {
        mask |= 1;
    }
    if is_solid(ix + 1, iy) {
        mask |= 2;
    }
    if is_solid(ix, iy + 1) {
        mask |= 4;
    }
    if is_solid(ix - 1, iy) {
        mask |= 8;
    }
    mask
}
