//! Phase 23 Ring 3 PSO cache & `ShaderRuntimeChecks::checked()` exit-gate tests:
//! - Decodes real `Vane/voidbreaker/assets/pso_manifest.bin` cleanly.
//! - Warms 50 distinct compute shader variants using `ShaderRuntimeChecks::checked()`,
//!   persists/reloads driver `PipelineCache` when supported, and asserts zero `> 16 ms`
//!   post-warmup hitch on subsequent lookups.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;

use vane_render::{PsoCacheManager, PsoManifest, PsoManifestEntry, checked_shader_runtime_checks};

#[test]
fn decodes_real_voidbreaker_pso_manifest() {
    let manifest_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../voidbreaker/assets/pso_manifest.bin");
    let raw = std::fs::read(&manifest_path).expect("read voidbreaker pso_manifest.bin");
    let manifest = PsoManifest::decode_binary(&raw).expect("decode VPSO manifest");
    assert!(
        !manifest.entries.is_empty(),
        "voidbreaker pso_manifest.bin must contain entries"
    );
    let reencoded = manifest.encode_binary();
    let roundtrip = PsoManifest::decode_binary(&reencoded).expect("roundtrip VPSO decode");
    assert_eq!(manifest, roundtrip);
}

#[test]
fn warms_50_materials_with_checked_runtime_and_zero_post_warmup_hitch() {
    let checks = checked_shader_runtime_checks();
    assert!(checks.bounds_checks, "bounds checks must remain enabled");

    let instance = wgpu::Instance::default();
    let adapter = pollster_block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::LowPower,
        force_fallback_adapter: false,
        compatible_surface: None,
        ..Default::default()
    }))
    .or_else(|_| {
        pollster_block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            force_fallback_adapter: true,
            compatible_surface: None,
            ..Default::default()
        }))
    });

    let Ok(adapter) = adapter else {
        eprintln!("[skip] no Vulkan/software wgpu adapter available in this environment");
        return;
    };

    let features = if adapter.features().contains(wgpu::Features::PIPELINE_CACHE) {
        wgpu::Features::PIPELINE_CACHE
    } else {
        wgpu::Features::empty()
    };

    let (device, _queue) = pollster_block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("vane_phase23_pso_test"),
        required_features: features,
        required_limits: wgpu::Limits::downlevel_defaults(),
        ..Default::default()
    }))
    .expect("create wgpu device");

    let mut entries = Vec::with_capacity(50);
    let mut sources = HashMap::with_capacity(50);
    for i in 0..50_u32 {
        let name = format!("mat_{i:02}.wgsl");
        let wgsl = format!(
            "@compute @workgroup_size(1) fn main() {{ var x: f32 = {i}.0; let _y = x * 0.5 + 1.0; }}"
        );
        let hash = *blake3::hash(wgsl.as_bytes()).as_bytes();
        entries.push(PsoManifestEntry {
            name: name.clone(),
            blake3_hash: hash,
            stage_mask: 0x04,
        });
        sources.insert(name, wgsl);
    }
    let manifest = PsoManifest { entries };

    let cache_dir = std::env::temp_dir().join(format!("vane-pso-test-{}", std::process::id()));
    let cache_file = cache_dir.join(PsoCacheManager::cache_filename(&adapter.get_info()));

    let mut mgr = PsoCacheManager::default();
    let driver_cache = mgr.load_driver_cache(&device, &cache_file);

    // Cold async static validation pass must succeed for all 50 shaders.
    let bg_jobs: Vec<(String, String)> = sources
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let bg_handle = PsoCacheManager::spawn_background_validator(bg_jobs);
    let (ok_count, err_count) = bg_handle.join();
    assert_eq!(ok_count, 50);
    assert_eq!(err_count, 0);

    // Warmup compiles all 50 variants into memory + driver PipelineCache.
    let report1 = mgr
        .warmup_from_manifest(&device, driver_cache.as_ref(), &manifest, &sources)
        .expect("warmup 50 materials");
    assert_eq!(report1.compiled_count, 50);

    if let Some(ref dc) = driver_cache {
        PsoCacheManager::save_driver_cache(dc, &cache_file).expect("persist pipeline cache");
    }

    // Simulated 50-material flythrough post-warmup: ZERO > 16 ms compile spikes!
    let t_fly = Instant::now();
    let report2 = mgr
        .warmup_from_manifest(&device, driver_cache.as_ref(), &manifest, &sources)
        .expect("post-warmup flythrough pass");
    let fly_ms = t_fly.elapsed().as_secs_f64() * 1000.0;
    mgr.record_frame_compile_ms(fly_ms);

    assert_eq!(report2.compiled_count, 0);
    assert_eq!(report2.cache_hits, 50);
    assert!(
        mgr.max_frame_compile_ms() < 16.0,
        "post-warmup 50-material flythrough hitched: {:.2} ms",
        mgr.max_frame_compile_ms()
    );

    let _ = std::fs::remove_dir_all(&cache_dir);
}

fn pollster_block_on<F: std::future::Future>(fut: F) -> F::Output {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("tokio test rt");
    rt.block_on(fut)
}
