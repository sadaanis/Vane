// Project Vane Raymarched Rayleigh + Mie + Ozone Transmittance & SkyView LUT Shader.
// Inspired by sebh-atmosphere-wgpu (MIT) with statically bounded loops (16 primary x 8 sun steps)
// for `vane-shader-guard` compliance on Intel Arc 130V (Mesa ANV).

struct AtmosphereLutUniforms {
    width: u32,
    height: u32,
    surface_radius_m: f32,
    atmosphere_top_m: f32,
    rayleigh_scale: f32,
    mie_scale: f32,
    ozone_scale: f32,
    _pad0: f32,
    sun_dir: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u_atmo: AtmosphereLutUniforms;
@group(0) @binding(1) var<storage, read_write> out_lut: array<vec4<f32>>;

fn ray_sphere_exit(origin: vec3<f32>, dir: vec3<f32>, radius: f32) -> f32 {
    let b = dot(origin, dir);
    let c = dot(origin, origin) - radius * radius;
    let disc = max(b * b - c, 0.0);
    return max(-b + sqrt(disc), 0.0);
}

fn eval_optical_density(alt_m: f32, thickness_m: f32) -> vec3<f32> {
    let h_norm = clamp(alt_m / max(thickness_m, 1.0), 0.0, 1.0);
    let d_rayleigh = exp(-h_norm * 5.2);
    let d_mie = exp(-h_norm * 14.0);
    let d_ozone = max(0.0, 1.0 - abs(h_norm - 0.38) * 3.8);
    return vec3<f32>(d_rayleigh, d_mie, d_ozone);
}

fn mie_phase_cs(cos_theta: f32, g: f32) -> f32 {
    let g2 = g * g;
    let denom = max(1.0 + g2 - 2.0 * g * cos_theta, 0.04);
    return (3.0 * (1.0 - g2) * (1.0 + cos_theta * cos_theta))
        / (25.132741 * (2.0 + g2) * pow(denom, 1.5));
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= u_atmo.width || gid.y >= u_atmo.height) {
        return;
    }

    // u = azimuth around sun/horizon, v = elevation from nadir (-1) to zenith (+1)
    let u = (f32(gid.x) + 0.5) / f32(u_atmo.width);
    let v = (f32(gid.y) + 0.5) / f32(u_atmo.height);
    let cos_zenith = clamp(v * 2.0 - 1.0, -0.99, 0.999);
    let sin_zenith = sqrt(max(1.0 - cos_zenith * cos_zenith, 0.0));
    let az = (u - 0.5) * 6.2831853;
    let ray_dir = normalize(vec3<f32>(sin_zenith * sin(az), cos_zenith, sin_zenith * cos(az)));

    let thickness_m = max(u_atmo.atmosphere_top_m - u_atmo.surface_radius_m, 500.0);
    // Evaluate from near-surface observer (5% atmosphere altitude) for crisp horizon gradient
    let origin = vec3<f32>(0.0, u_atmo.surface_radius_m + thickness_m * 0.02, 0.0);
    let max_dist = min(ray_sphere_exit(origin, ray_dir, u_atmo.atmosphere_top_m), thickness_m * 14.0);
    let step_len = max_dist / 16.0;

    let beta_r = vec3<f32>(5.8e-5, 1.35e-4, 3.31e-4) * u_atmo.rayleigh_scale * (8000.0 / thickness_m);
    let beta_m = vec3<f32>(2.1e-5, 2.1e-5, 2.1e-5) * u_atmo.mie_scale * (8000.0 / thickness_m);
    let beta_oz = vec3<f32>(6.5e-6, 1.88e-5, 8.5e-7) * u_atmo.ozone_scale * (8000.0 / thickness_m);

    let sun_n = normalize(u_atmo.sun_dir.xyz);
    let cos_sun = dot(ray_dir, sun_n);
    let phase_r = 0.059683 * (1.0 + cos_sun * cos_sun);
    let phase_m = mie_phase_cs(cos_sun, 0.76);

    var od_view = vec3<f32>(0.0);
    var sky_radiance = vec3<f32>(0.0);

    for (var i = 0u; i < 16u; i += 1u) {
        let t = (f32(i) + 0.5) * step_len;
        let sample_p = origin + ray_dir * t;
        let alt_m = length(sample_p) - u_atmo.surface_radius_m;
        if (alt_m >= 0.0) {
            let dens = eval_optical_density(alt_m, thickness_m);
            od_view += dens * step_len;

            let sun_exit = min(ray_sphere_exit(sample_p, sun_n, u_atmo.atmosphere_top_m), thickness_m * 10.0);
            let sun_step = sun_exit / 8.0;
            var od_sun = vec3<f32>(0.0);
            for (var j = 0u; j < 8u; j += 1u) {
                let sp = sample_p + sun_n * ((f32(j) + 0.5) * sun_step);
                let salt = max(length(sp) - u_atmo.surface_radius_m, 0.0);
                od_sun += eval_optical_density(salt, thickness_m) * sun_step;
            }

            let tau_view = beta_r * od_view.x + beta_m * 1.1 * od_view.y + beta_oz * od_view.z;
            let tau_sun = beta_r * od_sun.x + beta_m * 1.1 * od_sun.y + beta_oz * od_sun.z;
            let trans = exp(-(tau_view + tau_sun));
            let scatter = beta_r * (dens.x * phase_r) + beta_m * (dens.y * phase_m);
            // Approximate isotropic multiple-scattering floor for twilight & limb richness
            let ms_floor = beta_r * (dens.x * 0.035);
            sky_radiance += trans * (scatter + ms_floor) * step_len * 14.0;
        }
    }

    let total_tau = beta_r * od_view.x + beta_m * 1.1 * od_view.y + beta_oz * od_view.z;
    let total_trans = dot(exp(-total_tau), vec3<f32>(0.2126, 0.7152, 0.0722));
    let out_idx = gid.y * u_atmo.width + gid.x;
    if (out_idx < arrayLength(&out_lut)) {
        out_lut[out_idx] = vec4<f32>(sky_radiance, clamp(total_trans, 0.0, 1.0));
    }
}
