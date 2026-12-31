//! Startup CPU generator for Horizon Zero Dawn (Nubis)-style seamless 3D Perlin-Worley cloud textures.
//!
//! Generates:
//! - [`build_cloud_shape_3d_image`]: `64×64×64` `Rgba8Unorm` 3D texture (`R` = Perlin-Worley base,
//!   `GBA` = 3 octaves of inverted Worley cellular FBM).
//! - [`build_cloud_detail_3d_image`]: `32×32×32` `Rgba8Unorm` 3D high-frequency Worley erosion texture.

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use vane_planet::hash3_u32;

fn wrap_idx(i: i32, period: i32) -> i32 {
    i.rem_euclid(period)
}

#[expect(
    clippy::cast_precision_loss,
    reason = "Small periodic Perlin lattice (<= 16)"
)]
fn tileable_perlin_3d(seed: u32, p: Vec3, period: i32) -> f32 {
    let pf = p * (period as f32);
    let fl = pf.floor();
    let fr = pf - fl;
    let u = fr * fr * fr * (fr * (fr * 6.0 - 15.0) + 10.0);
    #[expect(clippy::cast_possible_truncation, reason = "Grid indices fit i32")]
    let (xi, yi, zi) = (fl.x as i32, fl.y as i32, fl.z as i32);

    let grad_dot = |cx: i32, cy: i32, cz: i32, dx: f32, dy: f32, dz: f32| -> f32 {
        let h = hash3_u32(
            seed,
            0x9E37_79B9,
            wrap_idx(cx, period),
            wrap_idx(cy, period),
            wrap_idx(cz, period),
        );
        let gx = match h & 7 {
            0 | 2 | 4 | 6 => 1.0_f32,
            1 | 3 | 5 | 7 => -1.0_f32,
            _ => 0.0_f32,
        };
        let gy = match (h >> 3) & 7 {
            0 | 1 | 4 | 5 => 1.0_f32,
            2 | 3 | 6 | 7 => -1.0_f32,
            _ => 0.0_f32,
        };
        let gz = if (h & 64) == 0 { 1.0_f32 } else { -1.0_f32 };
        gx * dx + gy * dy + gz * dz
    };

    let c000 = grad_dot(xi, yi, zi, fr.x, fr.y, fr.z);
    let c100 = grad_dot(xi + 1, yi, zi, fr.x - 1.0, fr.y, fr.z);
    let c010 = grad_dot(xi, yi + 1, zi, fr.x, fr.y - 1.0, fr.z);
    let c110 = grad_dot(xi + 1, yi + 1, zi, fr.x - 1.0, fr.y - 1.0, fr.z);
    let c001 = grad_dot(xi, yi, zi + 1, fr.x, fr.y, fr.z - 1.0);
    let c101 = grad_dot(xi + 1, yi, zi + 1, fr.x - 1.0, fr.y, fr.z - 1.0);
    let c011 = grad_dot(xi, yi + 1, zi + 1, fr.x, fr.y - 1.0, fr.z - 1.0);
    let c111 = grad_dot(xi + 1, yi + 1, zi + 1, fr.x - 1.0, fr.y - 1.0, fr.z - 1.0);

    let x00 = c000 + (c100 - c000) * u.x;
    let x10 = c010 + (c110 - c010) * u.x;
    let x01 = c001 + (c101 - c001) * u.x;
    let x11 = c011 + (c111 - c011) * u.x;
    let y0 = x00 + (x10 - x00) * u.y;
    let y1 = x01 + (x11 - x01) * u.y;
    let val = y0 + (y1 - y0) * u.z;
    (val * 0.5 + 0.5).clamp(0.0, 1.0)
}

#[expect(
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "Small periodic Worley lookup tables (<= 12^3 cells)"
)]
fn build_worley_points(seed: u32, period: i32) -> Vec<Vec3> {
    let p_usize = period as usize;
    let mut pts = Vec::with_capacity(p_usize * p_usize * p_usize);
    for z in 0..period {
        for y in 0..period {
            for x in 0..period {
                let h = hash3_u32(seed, 0xA5A5_1337, x, y, z);
                let jx = (h & 0xFF) as f32 / 255.0;
                let jy = ((h >> 8) & 0xFF) as f32 / 255.0;
                let jz = ((h >> 16) & 0xFF) as f32 / 255.0;
                pts.push(Vec3::new(jx, jy, jz));
            }
        }
    }
    pts
}

#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Periodic grid coordinates wrap tightly into 0..period"
)]
fn sample_worley_inv(pts: &[Vec3], p: Vec3, period: i32) -> f32 {
    let pf = p * (period as f32);
    let fl = pf.floor();
    let fr = pf - fl;
    let (xi, yi, zi) = (fl.x as i32, fl.y as i32, fl.z as i32);
    let p_usize = period as usize;
    let mut min_d2 = 4.0_f32;
    for dz in -1..=1_i32 {
        let wz = wrap_idx(zi + dz, period) as usize;
        for dy in -1..=1_i32 {
            let wy = wrap_idx(yi + dy, period) as usize;
            let row_off = (wz * p_usize + wy) * p_usize;
            for dx in -1..=1_i32 {
                let wx = wrap_idx(xi + dx, period) as usize;
                let pt = pts[row_off + wx] + Vec3::new(dx as f32, dy as f32, dz as f32);
                let d2 = (pt - fr).length_squared();
                if d2 < min_d2 {
                    min_d2 = d2;
                }
            }
        }
    }
    (1.0 - min_d2.sqrt().min(1.0)).clamp(0.0, 1.0)
}

fn repeat_linear_sampler() -> ImageSampler {
    ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        address_mode_w: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        ..default()
    })
}

/// Generates a `64×64×64` `Rgba8Unorm` seamless 3D Perlin-Worley + Worley FBM base cloud shape texture.
#[must_use]
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Fixed 64^3 3D RGBA8 voxel bake"
)]
pub fn build_cloud_shape_3d_image() -> Image {
    const DIM: u32 = 64;
    let pts4 = build_worley_points(0x1104, 4);
    let pts8 = build_worley_points(0x2208, 8);
    let pts12 = build_worley_points(0x3312, 12);

    let mut data = vec![0_u8; (DIM * DIM * DIM * 4) as usize];
    for z in 0..DIM {
        for y in 0..DIM {
            for x in 0..DIM {
                let p = Vec3::new(x as f32, y as f32, z as f32) / (DIM as f32);
                let perlin = tileable_perlin_3d(0x4411, p, 4) * 0.62
                    + tileable_perlin_3d(0x5522, p, 8) * 0.28
                    + tileable_perlin_3d(0x6633, p, 16) * 0.10;
                let w4 = sample_worley_inv(&pts4, p, 4);
                let w8 = sample_worley_inv(&pts8, p, 8);
                let w12 = sample_worley_inv(&pts12, p, 12);

                // Perlin-Worley blend keeps soft cumulus gradients on outside + billowy domes
                let pw = (perlin * 0.58 + w4 * 0.52 - 0.12).clamp(0.0, 1.0);
                let idx = (((z * DIM + y) * DIM + x) * 4) as usize;
                data[idx] = (pw * 255.0) as u8;
                data[idx + 1] = (w4 * 255.0) as u8;
                data[idx + 2] = (w8 * 255.0) as u8;
                data[idx + 3] = (w12 * 255.0) as u8;
            }
        }
    }

    let mut img = Image::new(
        Extent3d {
            width: DIM,
            height: DIM,
            depth_or_array_layers: DIM,
        },
        TextureDimension::D3,
        data,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::default(),
    );
    img.sampler = repeat_linear_sampler();
    img
}

/// Generates a `32×32×32` `Rgba8Unorm` seamless 3D high-frequency Worley cloud edge erosion texture.
#[must_use]
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Fixed 32^3 3D RGBA8 voxel bake"
)]
pub fn build_cloud_detail_3d_image() -> Image {
    const DIM: u32 = 32;
    let pts4 = build_worley_points(0x7704, 4);
    let pts8 = build_worley_points(0x8808, 8);
    let pts12 = build_worley_points(0x9912, 12);

    let mut data = vec![0_u8; (DIM * DIM * DIM * 4) as usize];
    for z in 0..DIM {
        for y in 0..DIM {
            for x in 0..DIM {
                let p = Vec3::new(x as f32, y as f32, z as f32) / (DIM as f32);
                let w4 = sample_worley_inv(&pts4, p, 4);
                let w8 = sample_worley_inv(&pts8, p, 8);
                let w12 = sample_worley_inv(&pts12, p, 12);
                let idx = (((z * DIM + y) * DIM + x) * 4) as usize;
                data[idx] = (w4 * 255.0) as u8;
                data[idx + 1] = (w8 * 255.0) as u8;
                data[idx + 2] = (w12 * 255.0) as u8;
                data[idx + 3] = 255;
            }
        }
    }

    let mut img = Image::new(
        Extent3d {
            width: DIM,
            height: DIM,
            depth_or_array_layers: DIM,
        },
        TextureDimension::D3,
        data,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::default(),
    );
    img.sampler = repeat_linear_sampler();
    img
}
