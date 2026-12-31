//! Ring 3 `wgpu::PipelineCache` persistence, `ShaderRuntimeChecks::checked()` module creation,
//! `VPSO` binary `pso_manifest.bin` codec, and asynchronous background PSO warmup (`vane-render`).
//!
//! Eliminates cold first-explosion / first-material shader compilation hitches (`> 16 ms`) on
//! Vulkan and DX12 while preserving strict runtime bounds checking.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::mpsc;
use std::thread;
use std::time::Instant;

use bevy::prelude::Resource;
use serde::{Deserialize, Serialize};
use vane_shader_guard::{ShaderSourceKind, validate_untrusted_shader};

use crate::RenderError;

/// Binary header magic shared with `Vane/voidbreaker/assets/pso_manifest.bin`.
pub const PSO_MANIFEST_MAGIC: &[u8; 4] = b"VPSO";

/// Current wire version of the `VPSO` manifest format.
pub const PSO_MANIFEST_VERSION: u32 = 1;

/// Single content-addressed shader pipeline entry stored inside `pso_manifest.bin`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PsoManifestEntry {
    /// Shader asset filename or logical key (e.g. `"voidbreaker_clouds.wesl"`).
    pub name: String,
    /// BLAKE3 digest of the shader source bytes.
    pub blake3_hash: [u8; 32],
    /// Bitmask of shader stages used by this pipeline (`0x01`=vert, `0x02`=frag, `0x04`=comp).
    pub stage_mask: u8,
}

/// Binary PSO pre-cache manifest (`pso_manifest.bin`) wire-compatible with `VPSO` v1.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PsoManifest {
    /// Ordered list of pipeline shader entries to pre-warm.
    pub entries: Vec<PsoManifestEntry>,
}

impl PsoManifest {
    /// Encodes this manifest into the deterministic `VPSO` binary format.
    pub fn encode_binary(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(12 + self.entries.len() * 64);
        out.extend_from_slice(PSO_MANIFEST_MAGIC);
        out.extend_from_slice(&PSO_MANIFEST_VERSION.to_le_bytes());
        let count = u32::try_from(self.entries.len()).unwrap_or(u32::MAX);
        out.extend_from_slice(&count.to_le_bytes());
        for entry in &self.entries {
            let name_bytes = entry.name.as_bytes();
            let name_len = u16::try_from(name_bytes.len()).unwrap_or(u16::MAX);
            out.extend_from_slice(&name_len.to_le_bytes());
            out.extend_from_slice(&name_bytes[..name_len as usize]);
            out.extend_from_slice(&entry.blake3_hash);
            out.push(entry.stage_mask);
        }
        out
    }

    /// Decodes a `VPSO` v1 binary manifest (`pso_manifest.bin`).
    ///
    /// # Errors
    /// Returns [`RenderError::Gpu`] if magic, version, UTF-8 name, or length checks fail.
    pub fn decode_binary(bytes: &[u8]) -> Result<Self, RenderError> {
        if bytes.len() < 12 {
            return Err(RenderError::Gpu("pso_manifest.bin truncated".to_owned()));
        }
        if &bytes[..4] != PSO_MANIFEST_MAGIC {
            return Err(RenderError::Gpu(
                "invalid pso_manifest.bin magic".to_owned(),
            ));
        }
        let version = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
        if version != PSO_MANIFEST_VERSION {
            return Err(RenderError::Gpu(format!(
                "unsupported pso_manifest.bin version: {version}"
            )));
        }
        let count = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
        let mut offset = 12usize;
        let mut entries = Vec::with_capacity(count.min(4096));

        for _ in 0..count {
            if offset + 2 > bytes.len() {
                return Err(RenderError::Gpu(
                    "pso_manifest.bin entry length truncated".to_owned(),
                ));
            }
            let name_len = u16::from_le_bytes([bytes[offset], bytes[offset + 1]]) as usize;
            offset += 2;
            if offset + name_len + 33 > bytes.len() {
                return Err(RenderError::Gpu(
                    "pso_manifest.bin entry body truncated".to_owned(),
                ));
            }
            let name = std::str::from_utf8(&bytes[offset..offset + name_len])
                .map_err(|e| RenderError::Gpu(format!("pso_manifest.bin utf-8 error: {e}")))?
                .to_owned();
            offset += name_len;
            let mut blake3_hash = [0u8; 32];
            blake3_hash.copy_from_slice(&bytes[offset..offset + 32]);
            offset += 32;
            let stage_mask = bytes[offset];
            offset += 1;
            entries.push(PsoManifestEntry {
                name,
                blake3_hash,
                stage_mask,
            });
        }
        Ok(Self { entries })
    }
}

/// Returns Project Vane's mandatory Ring 3 runtime shader bounds-check configuration.
pub const fn checked_shader_runtime_checks() -> wgpu::ShaderRuntimeChecks {
    wgpu::ShaderRuntimeChecks::checked()
}

/// Validates an untrusted shader via `vane-shader-guard` and compiles it into a `wgpu::ShaderModule`
/// with mandatory [`wgpu::ShaderRuntimeChecks::checked()`] bounds checks enabled.
///
/// # Errors
/// Returns [`RenderError::ShaderGuard`] if static IR validation or OOB checking rejects the shader.
pub fn create_checked_shader_module(
    device: &wgpu::Device,
    label: Option<&str>,
    wgsl: &str,
) -> Result<wgpu::ShaderModule, RenderError> {
    validate_untrusted_shader(wgsl, ShaderSourceKind::Wgsl)
        .map_err(|err| RenderError::ShaderGuard(err.to_string()))?;

    let desc = wgpu::ShaderModuleDescriptor {
        label,
        source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(wgsl)),
    };
    // SAFETY: `wgsl` just passed full Naga IR validation, loop bounds, static OOB checking,
    // and fragment sampling limits, and we explicitly enforce `ShaderRuntimeChecks::checked()`.
    let module =
        unsafe { device.create_shader_module_trusted(desc, checked_shader_runtime_checks()) };
    Ok(module)
}

/// Telemetry emitted after warming pipelines from a [`PsoManifest`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PsoWarmupReport {
    /// Number of pipelines freshly compiled during warmup.
    pub compiled_count: usize,
    /// Number of pipelines skipped because they were already warm in memory.
    pub cache_hits: usize,
    /// Whether the adapter supports persistent `wgpu::PipelineCache` blobs.
    pub pipeline_cache_supported: bool,
    /// Total elapsed warmup time in milliseconds.
    pub total_warmup_ms: f64,
    /// Maximum single-pipeline compile duration observed in milliseconds.
    pub max_compile_ms: f64,
}

/// Bevy resource managing persistent `wgpu::PipelineCache` blobs and warmed shader pipeline keys.
#[derive(Resource, Debug, Default)]
pub struct PsoCacheManager {
    warmed_hashes: HashSet<[u8; 32]>,
    compiled_count: usize,
    cache_hits: usize,
    total_warmup_ms: f64,
    max_frame_compile_ms: f64,
    pipeline_cache_supported: bool,
}

impl PsoCacheManager {
    /// Computes a deterministic cache filename keyed by adapter vendor/device/driver/backend.
    pub fn cache_filename(info: &wgpu::AdapterInfo) -> String {
        let mut h = blake3::Hasher::new();
        h.update(&info.vendor.to_le_bytes());
        h.update(&info.device.to_le_bytes());
        h.update(info.driver.as_bytes());
        h.update(info.driver_info.as_bytes());
        h.update(format!("{:?}", info.backend).as_bytes());
        format!("vane-pso-{}.bin", &h.finalize().to_hex()[..24])
    }

    /// Loads an existing driver `wgpu::PipelineCache` blob from disk if supported by `device`.
    pub fn load_driver_cache(
        &mut self,
        device: &wgpu::Device,
        path: &Path,
    ) -> Option<wgpu::PipelineCache> {
        let supported = device.features().contains(wgpu::Features::PIPELINE_CACHE);
        self.pipeline_cache_supported = supported;
        if !supported {
            return None;
        }
        let disk_bytes = fs::read(path).ok();
        let desc = wgpu::PipelineCacheDescriptor {
            label: Some("vane_pso_pipeline_cache"),
            data: disk_bytes.as_deref(),
            fallback: true,
        };
        // SAFETY: `fallback: true` guarantees safe rejection of stale/corrupt blobs and
        // `path` is strictly local to this user's adapter-keyed cache directory.
        let cache = unsafe { device.create_pipeline_cache(&desc) };
        Some(cache)
    }

    /// Persists driver `wgpu::PipelineCache` data atomically to disk.
    ///
    /// # Errors
    /// Returns [`RenderError::Gpu`] if writing the cache file fails.
    pub fn save_driver_cache(cache: &wgpu::PipelineCache, path: &Path) -> Result<(), RenderError> {
        let Some(data) = cache.get_data() else {
            return Ok(());
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| RenderError::Gpu(format!("create pso cache dir: {e}")))?;
        }
        let tmp = path.with_extension(format!("tmp.{}", std::process::id()));
        fs::write(&tmp, &data)
            .map_err(|e| RenderError::Gpu(format!("write pso cache tmp: {e}")))?;
        fs::rename(&tmp, path).map_err(|e| RenderError::Gpu(format!("rename pso cache: {e}")))?;
        Ok(())
    }

    /// Synchronously warms every compute shader present in `manifest` and `shader_sources`,
    /// recording telemetry and storing driver PSOs into `driver_cache` when provided.
    ///
    /// # Errors
    /// Returns [`RenderError`] if shader validation fails.
    pub fn warmup_from_manifest(
        &mut self,
        device: &wgpu::Device,
        driver_cache: Option<&wgpu::PipelineCache>,
        manifest: &PsoManifest,
        shader_sources: &HashMap<String, String>,
    ) -> Result<PsoWarmupReport, RenderError> {
        let start_all = Instant::now();
        let mut compiled_now = 0usize;
        let mut hits_now = 0usize;
        let mut max_single_ms = 0.0f64;
        self.pipeline_cache_supported = device.features().contains(wgpu::Features::PIPELINE_CACHE);

        for entry in &manifest.entries {
            if self.warmed_hashes.contains(&entry.blake3_hash) {
                hits_now += 1;
                self.cache_hits += 1;
                continue;
            }
            let Some(wgsl) = shader_sources.get(&entry.name) else {
                continue;
            };

            let t0 = Instant::now();
            let module = create_checked_shader_module(device, Some(&entry.name), wgsl)?;
            if entry.stage_mask & 0x04 != 0 {
                let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some(&entry.name),
                    bind_group_layouts: &[],
                    immediate_size: 0,
                });
                let _pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some(&entry.name),
                    layout: Some(&layout),
                    module: &module,
                    entry_point: Some("main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    cache: driver_cache,
                });
            }
            let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
            max_single_ms = max_single_ms.max(elapsed_ms);
            self.warmed_hashes.insert(entry.blake3_hash);
            compiled_now += 1;
            self.compiled_count += 1;
        }

        let total_ms = start_all.elapsed().as_secs_f64() * 1000.0;
        self.total_warmup_ms += total_ms;
        Ok(PsoWarmupReport {
            compiled_count: compiled_now,
            cache_hits: hits_now,
            pipeline_cache_supported: self.pipeline_cache_supported,
            total_warmup_ms: total_ms,
            max_compile_ms: max_single_ms,
        })
    }

    /// Returns whether a shader hash has already been pre-warmed.
    pub fn is_warm(&self, blake3_hash: &[u8; 32]) -> bool {
        self.warmed_hashes.contains(blake3_hash)
    }

    /// Records the compile duration (in ms) observed during a rendered frame.
    pub fn record_frame_compile_ms(&mut self, ms: f64) {
        self.max_frame_compile_ms = self.max_frame_compile_ms.max(ms);
    }

    /// Returns worst-case per-frame compile hitch observed post-warmup (target `<= 16.0 ms`).
    pub const fn max_frame_compile_ms(&self) -> f64 {
        self.max_frame_compile_ms
    }

    /// Total number of pipelines compiled across warmup passes.
    pub const fn compiled_count(&self) -> usize {
        self.compiled_count
    }

    /// Total number of warm cache hits across warmup passes.
    pub const fn cache_hits(&self) -> usize {
        self.cache_hits
    }

    /// Spawns a non-blocking background warmup worker thread validating shaders ahead of use so
    /// the main render loop never stalls on shader parsing or static Ring 3 checks.
    pub fn spawn_background_validator(jobs: Vec<(String, String)>) -> PsoBackgroundWarmupHandle {
        let (tx, rx) = mpsc::channel();
        let join = thread::Builder::new()
            .name("vane-pso-warmup".to_owned())
            .spawn(move || {
                let mut ok = 0usize;
                let mut err_count = 0usize;
                for (name, wgsl) in jobs {
                    let res = validate_untrusted_shader(&wgsl, ShaderSourceKind::Wgsl);
                    if res.is_ok() {
                        ok += 1;
                    } else {
                        err_count += 1;
                    }
                    let _ = tx.send((
                        name,
                        res.map(|r| *r.shader_hash.as_bytes())
                            .map_err(|e| e.to_string()),
                    ));
                }
                (ok, err_count)
            })
            .ok();
        PsoBackgroundWarmupHandle { rx, join }
    }
}

/// Handle to an asynchronous background shader-validation / PSO warmup worker thread.
pub struct PsoBackgroundWarmupHandle {
    rx: mpsc::Receiver<(String, Result<[u8; 32], String>)>,
    join: Option<thread::JoinHandle<(usize, usize)>>,
}

impl PsoBackgroundWarmupHandle {
    /// Non-blocking drain of completed background validation results.
    pub fn poll_completed(&self) -> Vec<(String, Result<[u8; 32], String>)> {
        let mut out = Vec::new();
        while let Ok(item) = self.rx.try_recv() {
            out.push(item);
        }
        out
    }

    /// Joins the background thread and returns `(validated_ok, failed_count)`.
    pub fn join(mut self) -> (usize, usize) {
        self.join
            .take()
            .and_then(|h| h.join().ok())
            .unwrap_or((0, 0))
    }
}
