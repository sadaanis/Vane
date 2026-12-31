// Project Vane Stochastic Hex-Tiling 8-Layer Planet Biome PBR Fragment Shader.
// Based on Heitz & Neyret (2018) triangular simplex lattice UV de-tiling + analytic ring shadows.
// Bounded to <= 6 static texture taps for `vane-shader-guard` compliance on Intel Arc 130V.

struct PlanetHexBiomeUniforms {
    sun_dir: vec4<f32>,
    planet_center: vec4<f32>,
    ring_normal: vec4<f32>,
    ring_inner_r: f32,
    ring_outer_r: f32,
    tile_scale: f32,
    biome_layer_id: u32,
}

@group(0) @binding(0) var<uniform> u_biome: PlanetHexBiomeUniforms;
@group(0) @binding(1) var biome_albedo_array: texture_2d_array<f32>;
@group(0) @binding(2) var biome_sampler: sampler;

struct BiomeVertexIn {
    @location(0) world_pos: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) splat_weights: vec4<f32>,
}

fn hash2(p: vec2<f32>) -> vec2<f32> {
    let q = vec2<f32>(
        dot(p, vec2<f32>(127.1, 311.7)),
        dot(p, vec2<f32>(269.5, 183.3)),
    );
    return fract(sin(q) * 43758.5453123);
}

fn eval_ring_shadow(world_pos: vec3<f32>) -> f32 {
    let denom = dot(u_biome.ring_normal.xyz, u_biome.sun_dir.xyz);
    if (abs(denom) < 0.0001 || u_biome.ring_outer_r <= u_biome.ring_inner_r) {
        return 1.0;
    }
    let rel = world_pos - u_biome.planet_center.xyz;
    let t = -dot(rel, u_biome.ring_normal.xyz) / denom;
    if (t <= 0.0) {
        return 1.0;
    }
    let hit_r = length(rel + u_biome.sun_dir.xyz * t);
    if (hit_r < u_biome.ring_inner_r || hit_r > u_biome.ring_outer_r) {
        return 1.0;
    }
    let u = clamp((hit_r - u_biome.ring_inner_r) / (u_biome.ring_outer_r - u_biome.ring_inner_r), 0.0, 1.0);
    return clamp(1.0 - 0.65 * abs(sin(u * 26.0)), 0.25, 1.0);
}

@fragment
fn fs_main(in: BiomeVertexIn) -> @location(0) vec4<f32> {
    // Heitz & Neyret triangle lattice skew for stochastic UV de-tiling
    let uv_scaled = in.uv * u_biome.tile_scale;
    let skewed = mat2x2<f32>(1.0, 0.0, -0.57735027, 1.15470054) * uv_scaled;
    let vx_id = floor(skewed);
    let f = fract(skewed);

    let bar = vec3<f32>(1.0 - f.x - f.y, f.x, f.y);
    var v1 = vx_id;
    var v2 = vx_id + vec2<f32>(1.0, 1.0);
    var v3 = vx_id + select(vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), f.x > f.y);
    var w = vec3<f32>(
        clamp(bar.x, 0.0, 1.0),
        clamp(bar.y, 0.0, 1.0),
        clamp(bar.z, 0.0, 1.0),
    );
    let w_sum = max(w.x + w.y + w.z, 0.0001);
    w = w / w_sum;

    let layer_idx = i32(min(u_biome.biome_layer_id, 7u));
    let dx = dpdx(uv_scaled);
    let dy = dpdy(uv_scaled);
    let c1 = textureSampleGrad(biome_albedo_array, biome_sampler, uv_scaled + hash2(v1), layer_idx, dx, dy).rgb;
    let c2 = textureSampleGrad(biome_albedo_array, biome_sampler, uv_scaled + hash2(v2), layer_idx, dx, dy).rgb;
    let c3 = textureSampleGrad(biome_albedo_array, biome_sampler, uv_scaled + hash2(v3), layer_idx, dx, dy).rgb;
    let albedo = c1 * w.x + c2 * w.y + c3 * w.z;

    let n = normalize(in.world_normal);
    let sun = normalize(u_biome.sun_dir.xyz);
    let ring_shadow = eval_ring_shadow(in.world_pos);
    let ndotl = max(dot(n, sun), 0.03) * ring_shadow;
    let strata = mix(0.88, 1.12, clamp(in.splat_weights.x + in.splat_weights.z * 0.5, 0.0, 1.0));
    return vec4<f32>(albedo * strata * ndotl, 1.0);
}
