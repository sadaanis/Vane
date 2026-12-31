//! Deterministic Wasmtime 51.0+ WebAssembly Component Model host for Project Vane.
//!
//! Enforces:
//! - `cranelift_nan_canonicalization(true)` for cross-platform bit-identical floating-point math.
//! - Cranelift AOT `.cwasm` precompilation in production (`studio-dev-compiler` gated for Studio).
//! - Hard resource ceilings via `StoreLimitsBuilder` (`128 MiB`, `10_000` table elements, `16` instances).
//! - Wall-clock `1 ms` epoch interruption terminating infinite loops deterministically.
//! - Strict WIT capability separation (`Client` guest modules cannot link `vane:game/storage`).

pub mod aot_cache;
pub mod bindings;
pub mod callbacks;
pub mod cmd_buffer;
pub mod engine;
pub mod epoch;
pub mod limits;
pub mod runtime;
pub mod split_boundary;

pub use aot_cache::{AOT_CACHE_MAGIC, AotArtifactCache, AotCacheKey, AotCacheLookup};
pub use callbacks::{
    GuestHostCallbacks, NullHostCallbacks, StreamBudgetReading, WitCameraRigMode, WitCasEntry,
    WitCloudMode, WitLocomotionCmd, WitRayHit, WitUiFlexDirection, WitUiNodeDesc,
};
pub use cmd_buffer::{GuestAudioCommand, extract_audio_commands};
pub use engine::{CompilerTier, VaneWasmEngine};
pub use limits::{
    DEFAULT_MAX_INSTANCES, DEFAULT_MAX_MEMORIES, DEFAULT_MAX_MEMORY_BYTES,
    DEFAULT_MAX_TABLE_ELEMENTS, DEFAULT_MAX_TABLES, DEFAULT_MAX_WASM_STACK_BYTES,
    VaneResourceQuotas,
};
pub use runtime::WasmtimeGuestHost;
pub use split_boundary::{
    SERVER_ONLY_IMPORTS, SplitWorldBoundary, WIT_CLIENT_WORLD_05, WIT_SERVER_WORLD_05,
};
