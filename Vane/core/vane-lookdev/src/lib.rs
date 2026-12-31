//! Editor-only Look-Dev Wheel & `.cube` LUT Matcher (`vane-lookdev`).
//!
//! Computes an editable 3D `.cube` LUT from any RGB reference frame in well under 1 second via
//! per-channel mean/variance Reinhard color transfer matching.

use std::fmt::Write as _;

use glam::Vec3;
use serde::{Deserialize, Serialize};

/// Curated lighting & color-grading look preset for the live Look-Dev Wheel.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LookDevPreset {
    /// Preset identifier shown in the wheel UI.
    pub name: &'static str,
    /// Sun elevation angle in degrees.
    pub sun_elevation_deg: f32,
    /// Exposure offset in EV stops.
    pub exposure_ev: f32,
    /// Shadow lift tint (RGB).
    pub lift: [f32; 3],
    /// Midtone gamma tint (RGB).
    pub gamma: [f32; 3],
    /// Highlight gain tint (RGB).
    pub gain: [f32; 3],
    /// Global saturation multiplier.
    pub saturation: f32,
}

/// Built-in 6-slot lighting & grading preset wheel.
pub const LOOKDEV_WHEEL_PRESETS: [LookDevPreset; 6] = [
    LookDevPreset {
        name: "Neutral Aerospace",
        sun_elevation_deg: 42.0,
        exposure_ev: 0.0,
        lift: [1.0, 1.0, 1.0],
        gamma: [1.0, 1.0, 1.0],
        gain: [1.0, 1.0, 1.0],
        saturation: 1.0,
    },
    LookDevPreset {
        name: "Golden Hour",
        sun_elevation_deg: 11.0,
        exposure_ev: 0.15,
        lift: [0.98, 0.96, 1.02],
        gamma: [1.04, 1.0, 0.92],
        gain: [1.14, 0.98, 0.84],
        saturation: 1.08,
    },
    LookDevPreset {
        name: "Teal Orbital",
        sun_elevation_deg: 28.0,
        exposure_ev: -0.1,
        lift: [0.93, 1.0, 1.06],
        gamma: [0.96, 1.01, 1.03],
        gain: [1.05, 1.02, 0.98],
        saturation: 1.04,
    },
    LookDevPreset {
        name: "Volcanic Ember",
        sun_elevation_deg: 16.0,
        exposure_ev: -0.25,
        lift: [1.04, 0.94, 0.92],
        gamma: [1.08, 0.96, 0.9],
        gain: [1.18, 0.92, 0.8],
        saturation: 1.15,
    },
    LookDevPreset {
        name: "Arctic Overcast",
        sun_elevation_deg: 35.0,
        exposure_ev: 0.25,
        lift: [0.96, 0.99, 1.05],
        gamma: [0.97, 1.0, 1.04],
        gain: [0.96, 1.0, 1.06],
        saturation: 0.82,
    },
    LookDevPreset {
        name: "Noir Contrast",
        sun_elevation_deg: 20.0,
        exposure_ev: -0.35,
        lift: [0.9, 0.92, 0.95],
        gamma: [0.98, 0.98, 0.98],
        gain: [1.12, 1.1, 1.08],
        saturation: 0.35,
    },
];

/// Extracted linear RGB color statistics for a reference screenshot.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FrameColorStats {
    /// Per-channel mean in `[0, 1]`.
    pub mean: Vec3,
    /// Per-channel standard deviation in `[0.01, 1]`.
    pub std_dev: Vec3,
}

/// Computes mean and standard deviation over packed RGB8 pixels (`width * height * 3`).
pub fn compute_frame_stats(rgb8: &[u8]) -> FrameColorStats {
    let pixel_count = rgb8.len() / 3;
    if pixel_count == 0 {
        return FrameColorStats {
            mean: Vec3::splat(0.5),
            std_dev: Vec3::splat(0.2),
        };
    }
    let mut sum = Vec3::ZERO;
    for px in rgb8.as_chunks::<3>().0 {
        sum.x += f32::from(px[0]) / 255.0;
        sum.y += f32::from(px[1]) / 255.0;
        sum.z += f32::from(px[2]) / 255.0;
    }
    #[allow(clippy::cast_precision_loss)]
    let inv_n = 1.0 / pixel_count as f32;
    let mean = sum * inv_n;

    let mut var = Vec3::ZERO;
    for px in rgb8.as_chunks::<3>().0 {
        let c = Vec3::new(
            f32::from(px[0]) / 255.0,
            f32::from(px[1]) / 255.0,
            f32::from(px[2]) / 255.0,
        );
        let d = c - mean;
        var += d * d;
    }
    let std_dev = (var * inv_n).sqrt().max(Vec3::splat(0.02));
    FrameColorStats { mean, std_dev }
}

/// Generates a standard editable Adobe `.cube` 3D LUT matching a reference frame to a neutral
/// source grade (`lut_size` typically `17` or `33`).
pub fn extract_cube_lut_from_reference(
    title: &str,
    source_rgb8: &[u8],
    reference_rgb8: &[u8],
    lut_size: usize,
) -> String {
    let n = lut_size.clamp(2, 65);
    let src = compute_frame_stats(source_rgb8);
    let tgt = compute_frame_stats(reference_rgb8);
    let gain = tgt.std_dev / src.std_dev;

    let mut out = String::with_capacity(n * n * n * 28 + 128);
    let _ = writeln!(out, "TITLE \"{title}\"");
    let _ = writeln!(out, "LUT_3D_SIZE {n}");
    let _ = writeln!(out, "DOMAIN_MIN 0.0 0.0 0.0");
    let _ = writeln!(out, "DOMAIN_MAX 1.0 1.0 1.0");

    #[allow(clippy::cast_precision_loss)]
    let denom = (n - 1) as f32;
    for b in 0..n {
        for g in 0..n {
            for r in 0..n {
                #[allow(clippy::cast_precision_loss)]
                let color = Vec3::new(r as f32 / denom, g as f32 / denom, b as f32 / denom);
                let matched = ((color - src.mean) * gain + tgt.mean).clamp(Vec3::ZERO, Vec3::ONE);
                let _ = writeln!(out, "{:.6} {:.6} {:.6}", matched.x, matched.y, matched.z);
            }
        }
    }
    out
}
