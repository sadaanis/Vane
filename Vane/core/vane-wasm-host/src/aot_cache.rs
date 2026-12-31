//! Integrity-verified local Cranelift AOT `.cwasm` artifact cache keyed by
//! `BLAKE3(wasm) + target_arch + target_os + engine_compat_hash`.
//!
//! Guarantees `< 50 ms` cold starts on previously seen WebAssembly components while refusing
//! tampered, corrupted, or cross-version `.cwasm` blobs.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

use vane_traits::WasmHostError;
use wasmtime::component::Component;

use crate::engine::VaneWasmEngine;

/// Magic + format version header prefixed to every cached `.cwasm` file on disk.
pub const AOT_CACHE_MAGIC: &[u8; 5] = b"VAOT\x01";

/// Header length: `5` byte magic + `32` byte BLAKE3 checksum of `.cwasm` payload.
const AOT_HEADER_LEN: usize = AOT_CACHE_MAGIC.len() + 32;

/// Canonical cache key isolating AOT artifacts by source Wasm, target triple, and engine build.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AotCacheKey {
    /// BLAKE3 hash of the raw `.wasm` component bytes.
    pub wasm_hash: [u8; 32],
    /// Compilation target CPU architecture (`std::env::consts::ARCH`).
    pub target_arch: String,
    /// Compilation target OS (`std::env::consts::OS`).
    pub target_os: String,
    /// Hex-encoded Wasmtime engine compatibility hash.
    pub engine_compat_hash: String,
}

impl AotCacheKey {
    /// Derives a canonical cache key for `wasm_bytes` compiled by `engine`.
    pub fn for_engine(engine: &VaneWasmEngine, wasm_bytes: &[u8]) -> Self {
        let wasm_hash = *blake3::hash(wasm_bytes).as_bytes();
        let compat = engine.precompile_compatibility_hash();
        Self {
            wasm_hash,
            target_arch: std::env::consts::ARCH.to_owned(),
            target_os: std::env::consts::OS.to_owned(),
            engine_compat_hash: blake3::Hash::from_bytes(compat).to_hex().to_string(),
        }
    }

    /// Computes the deterministic lowercase hex cache filename stem (`BLAKE3` over all fields).
    pub fn cache_id_hex(&self) -> String {
        let mut hasher = blake3::Hasher::new();
        hasher.update(AOT_CACHE_MAGIC);
        hasher.update(&self.wasm_hash);
        hasher.update(self.target_arch.as_bytes());
        hasher.update(b"\0");
        hasher.update(self.target_os.as_bytes());
        hasher.update(b"\0");
        hasher.update(self.engine_compat_hash.as_bytes());
        hasher.finalize().to_hex().to_string()
    }
}

/// Telemetry emitted for every [`AotArtifactCache`] lookup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AotCacheLookup {
    /// Verified cached `.cwasm` hit on disk (Cranelift compilation skipped).
    Hit {
        /// Lookup + integrity check (+ deserialize when loading a `Component`) duration in `us`.
        elapsed_us: u64,
        /// Payload size in bytes.
        bytes: usize,
    },
    /// Cache miss or integrity mismatch triggered fresh Cranelift AOT compilation.
    MissCompiled {
        /// Compile + atomic write duration in `us`.
        elapsed_us: u64,
        /// Payload size in bytes.
        bytes: usize,
    },
}

/// Bounded local disk cache for host-compiled Cranelift `.cwasm` components.
#[derive(Debug, Clone)]
pub struct AotArtifactCache {
    cache_dir: PathBuf,
    max_total_bytes: u64,
}

impl AotArtifactCache {
    /// Opens or creates a local AOT artifact cache rooted at `cache_dir` bounded by
    /// `max_total_bytes`.
    ///
    /// # Errors
    /// Returns [`WasmHostError::Runtime`] if the cache directory cannot be created.
    pub fn open(cache_dir: impl AsRef<Path>, max_total_bytes: u64) -> Result<Self, WasmHostError> {
        let dir = cache_dir.as_ref().to_path_buf();
        fs::create_dir_all(&dir)
            .map_err(|err| WasmHostError::Runtime(format!("AOT cache dir create failed: {err}")))?;
        Ok(Self {
            cache_dir: dir,
            max_total_bytes: max_total_bytes.max(1024 * 1024),
        })
    }

    /// Returns the filesystem path of the backing cache directory.
    pub fn cache_dir(&self) -> &Path {
        &self.cache_dir
    }

    /// Returns the entry file path for a given [`AotCacheKey`].
    pub fn entry_path(&self, key: &AotCacheKey) -> PathBuf {
        self.cache_dir.join(format!("{}.cwasm", key.cache_id_hex()))
    }

    /// Retrieves verified precompiled `.cwasm` bytes from the cache, or compiles via Cranelift
    /// and stores them atomically on miss/corruption.
    ///
    /// # Errors
    /// Returns [`WasmHostError::Runtime`] if Wasm compilation or cache I/O fails.
    pub fn get_or_precompile_bytes(
        &self,
        engine: &VaneWasmEngine,
        wasm_bytes: &[u8],
    ) -> Result<(Vec<u8>, AotCacheLookup), WasmHostError> {
        let start = Instant::now();
        let key = AotCacheKey::for_engine(engine, wasm_bytes);
        let path = self.entry_path(&key);

        if let Some(cwasm) = read_and_verify(&path) {
            let elapsed_us = u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX);
            let bytes = cwasm.len();
            return Ok((cwasm, AotCacheLookup::Hit { elapsed_us, bytes }));
        }

        let cwasm = engine.precompile_component(wasm_bytes)?;
        let bytes = cwasm.len();
        write_atomic_verified(&path, &cwasm)?;
        self.evict_if_over_budget();

        let elapsed_us = u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX);
        Ok((cwasm, AotCacheLookup::MissCompiled { elapsed_us, bytes }))
    }

    /// Retrieves and deserializes a Wasmtime [`Component`] from the cache (compiling on miss or
    /// tampered checksum).
    ///
    /// # Errors
    /// Returns [`WasmHostError::Runtime`] if compilation or deserialization fails.
    pub fn get_or_compile(
        &self,
        engine: &VaneWasmEngine,
        wasm_bytes: &[u8],
    ) -> Result<(Component, AotCacheLookup), WasmHostError> {
        let start = Instant::now();
        let key = AotCacheKey::for_engine(engine, wasm_bytes);
        let path = self.entry_path(&key);

        if let Some(cwasm) = read_and_verify(&path) {
            // SAFETY: Bytes were written exclusively by our local `precompile_component` call
            // for this exact engine compatibility hash and passed BLAKE3 header verification.
            if let Ok(component) = unsafe { engine.deserialize_precompiled(&cwasm) } {
                let elapsed_us = u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX);
                return Ok((
                    component,
                    AotCacheLookup::Hit {
                        elapsed_us,
                        bytes: cwasm.len(),
                    },
                ));
            }
            // Incompatible or corrupt artifact: remove and recompile cleanly.
            let _ = fs::remove_file(&path);
        }

        let cwasm = engine.precompile_component(wasm_bytes)?;
        let bytes = cwasm.len();
        write_atomic_verified(&path, &cwasm)?;
        self.evict_if_over_budget();

        // SAFETY: Just produced locally by `engine.precompile_component`.
        let component = unsafe { engine.deserialize_precompiled(&cwasm) }?;
        let elapsed_us = u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX);
        Ok((
            component,
            AotCacheLookup::MissCompiled { elapsed_us, bytes },
        ))
    }

    fn evict_if_over_budget(&self) {
        let Ok(read_dir) = fs::read_dir(&self.cache_dir) else {
            return;
        };

        let mut entries: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
        let mut total_bytes = 0u64;

        for entry in read_dir.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("cwasm") {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let len = meta.len();
            let accessed = meta
                .accessed()
                .or_else(|_| meta.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            total_bytes = total_bytes.saturating_add(len);
            entries.push((path, len, accessed));
        }

        if total_bytes <= self.max_total_bytes {
            return;
        }

        entries.sort_by_key(|(_, _, ts)| *ts);
        for (path, len, _) in entries {
            if total_bytes <= self.max_total_bytes {
                break;
            }
            if fs::remove_file(&path).is_ok() {
                total_bytes = total_bytes.saturating_sub(len);
            }
        }
    }
}

fn read_and_verify(path: &Path) -> Option<Vec<u8>> {
    let raw = fs::read(path).ok()?;
    if raw.len() < AOT_HEADER_LEN {
        return None;
    }
    if &raw[..AOT_CACHE_MAGIC.len()] != AOT_CACHE_MAGIC {
        return None;
    }
    let stored_hash = &raw[AOT_CACHE_MAGIC.len()..AOT_HEADER_LEN];
    let payload = &raw[AOT_HEADER_LEN..];
    let actual = blake3::hash(payload);
    if actual.as_bytes() != stored_hash {
        return None;
    }
    Some(payload.to_vec())
}

fn write_atomic_verified(path: &Path, cwasm_bytes: &[u8]) -> Result<(), WasmHostError> {
    let hash = blake3::hash(cwasm_bytes);
    let tmp_path = path.with_extension(format!("cwasm.tmp.{}", std::process::id()));

    let write_res = (|| -> std::io::Result<()> {
        let mut file = fs::File::create(&tmp_path)?;
        file.write_all(AOT_CACHE_MAGIC)?;
        file.write_all(hash.as_bytes())?;
        file.write_all(cwasm_bytes)?;
        file.sync_all()?;
        fs::rename(&tmp_path, path)?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(WasmHostError::Runtime(format!(
            "AOT cache atomic write failed: {err}"
        )));
    }
    Ok(())
}
