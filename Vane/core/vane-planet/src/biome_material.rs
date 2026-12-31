//! Stochastic Heitz & Neyret hex-tiling material contract across the 8 Poly Haven KTX2
//! planetary biome layers (`<= 128 MiB` VRAM array budget).

use glam::Vec2;
use vane_shader_guard::{ShaderSourceKind, validate_untrusted_shader};

use crate::{PlanetError, cubesphere::PlanetBiome};

/// Embedded WGSL source for stochastic hex-tiled planetary surface rendering.
pub const PLANET_HEX_BIOME_WGSL: &str = include_str!("shaders/planet_hex_biome.wgsl");

/// Canonical 8 Phase G0 baked 2K KTX2 biome layer names under `Vane/voidbreaker/assets/textures/biomes/`.
pub const BIOME_LAYER_NAMES: [&str; 8] = [
    "red_sand",
    "rock_face",
    "rock_face_03",
    "mud_cracked_dry_03",
    "rock_ground",
    "snow_floor",
    "rocky_terrain_03",
    "forrest_ground_03",
];

/// Validates `shaders/planet_hex_biome.wgsl` against `vane-shader-guard`.
///
/// # Errors
/// Returns [`PlanetError::ShaderGuard`] if WGSL validation or sample counting fails.
pub fn validate_planet_hex_biome_shader() -> Result<(), PlanetError> {
    validate_untrusted_shader(PLANET_HEX_BIOME_WGSL, ShaderSourceKind::Wgsl)
        .map(|_| ())
        .map_err(|err| PlanetError::ShaderGuard(format!("planet_hex_biome.wgsl: {err}")))
}

/// Maps a [`PlanetBiome`] + normalized elevation `[0, 1]` to a primary biome directory layer index.
#[must_use]
pub fn biome_layer_for_terrain(biome: PlanetBiome, elev_frac: f32) -> usize {
    match biome {
        PlanetBiome::AridCanyon => {
            if elev_frac < 0.35 {
                0 // red_sand
            } else if elev_frac < 0.70 {
                1 // rock_face
            } else {
                2 // rock_face_03
            }
        }
        PlanetBiome::OceanicArchipelago => {
            if elev_frac < 0.30 {
                0 // red_sand coastal shoals
            } else if elev_frac < 0.72 {
                7 // forrest_ground_03
            } else {
                6 // rocky_terrain_03
            }
        }
        PlanetBiome::VolcanicBasalt => {
            if elev_frac < 0.45 {
                3 // mud_cracked_dry_03
            } else {
                4 // rock_ground
            }
        }
        PlanetBiome::IceMoon => {
            if elev_frac < 0.75 {
                5 // snow_floor
            } else {
                6 // rocky_terrain_03
            }
        }
    }
}

/// CPU parity evaluator for Heitz & Neyret 3-tap triangular lattice weights (`sum(weights) == 1.0`).
#[must_use]
pub fn compute_hex_tile_weights(uv: Vec2) -> [(Vec2, f32); 3] {
    let sx = uv.x - 0.577_350_27 * uv.y;
    let sy = 1.154_700_5 * uv.y;
    let cell = Vec2::new(sx.floor(), sy.floor());
    let frac = Vec2::new(sx - cell.x, sy - cell.y);

    let w0 = (1.0 - frac.x - frac.y).clamp(0.0, 1.0);
    let w1 = frac.x.clamp(0.0, 1.0);
    let w2 = frac.y.clamp(0.0, 1.0);
    let sum = (w0 + w1 + w2).max(1e-5);

    let v1 = cell;
    let v2 = cell + Vec2::ONE;
    let v3 = cell + if frac.x > frac.y { Vec2::X } else { Vec2::Y };
    [
        (hash2_cpu(v1), w0 / sum),
        (hash2_cpu(v2), w1 / sum),
        (hash2_cpu(v3), w2 / sum),
    ]
}

fn hash2_cpu(p: Vec2) -> Vec2 {
    let a = (p.dot(Vec2::new(127.1, 311.7))).sin() * 43_758.547;
    let b = (p.dot(Vec2::new(269.5, 183.3))).sin() * 43_758.547;
    Vec2::new(a.fract().abs(), b.fract().abs())
}
