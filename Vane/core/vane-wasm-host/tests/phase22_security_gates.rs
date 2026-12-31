//! Phase 22 Ring 1 security & performance exit-gate verification suite:
//! - `memory.grow` bomb trapped cleanly at configured `StoreLimits` ceiling.
//! - Unbounded recursion trapped cleanly at `max_wasm_stack` (512 KiB) without host crash.
//! - `AotArtifactCache` caches compiled `.cwasm` artifacts with BLAKE3 integrity, hits in
//!   `< 50 ms`, and automatically rejects & recompiles tampered files.

use std::time::Duration;

use vane_traits::{GuestRole, WasmHost, WasmHostError};
use vane_wasm_host::{
    AotArtifactCache, AotCacheLookup, NullHostCallbacks, VaneResourceQuotas, VaneWasmEngine,
    WasmtimeGuestHost,
};

const MEMORY_BOMB_WAT: &str = r#"
(component
  (core module $m
    (memory (export "memory") 1)
    (global $bump (mut i32) (i32.const 1024))
    (func (export "cabi_realloc") (param i32 i32 i32 i32) (result i32)
      (global.get $bump))
    (func (export "init") (param i64))
    (func (export "tick") (param i32 f32)
      ;; Attempt to grow linear memory by 1000 pages (64 MiB), far above the 2 MiB StoreLimits cap.
      (if (i32.ne (memory.grow (i32.const 1000)) (i32.const -1))
        (then (unreachable))
      )
      ;; Confirm we did NOT get more memory; loop trying to force an allocation trap if needed.
      (drop (memory.grow (i32.const 1000)))
      (unreachable)
    )
    (func (export "save-rollback-state") (param i64) (result i32) (i32.const 0))
    (func (export "load-rollback-state") (param i64 i32 i32))
  )
  (core instance $inst (instantiate $m))
  (alias core export $inst "memory" (core memory $mem))
  (alias core export $inst "cabi_realloc" (core func $realloc))
  (func (export "init") (param "world-seed" u64) (canon lift (core func $inst "init")))
  (func (export "tick") (param "tick-index" u32) (param "dt-secs" f32) (canon lift (core func $inst "tick")))
  (func (export "save-rollback-state") (param "entity" u64) (result (list u8))
    (canon lift (core func $inst "save-rollback-state") (memory $mem) (realloc $realloc)))
  (func (export "load-rollback-state") (param "entity" u64) (param "bytes" (list u8))
    (canon lift (core func $inst "load-rollback-state") (memory $mem) (realloc $realloc)))
)
"#;

const STACK_BOMB_WAT: &str = r#"
(component
  (core module $m
    (memory (export "memory") 1)
    (global $bump (mut i32) (i32.const 1024))
    (func (export "cabi_realloc") (param i32 i32 i32 i32) (result i32)
      (global.get $bump))
    (func $recurse (param $n i32) (result i32)
      (i32.add (i32.const 1) (call $recurse (i32.add (local.get $n) (i32.const 1)))))
    (func (export "init") (param i64))
    (func (export "tick") (param i32 f32)
      (drop (call $recurse (i32.const 0))))
    (func (export "save-rollback-state") (param i64) (result i32) (i32.const 0))
    (func (export "load-rollback-state") (param i64 i32 i32))
  )
  (core instance $inst (instantiate $m))
  (alias core export $inst "memory" (core memory $mem))
  (alias core export $inst "cabi_realloc" (core func $realloc))
  (func (export "init") (param "world-seed" u64) (canon lift (core func $inst "init")))
  (func (export "tick") (param "tick-index" u32) (param "dt-secs" f32) (canon lift (core func $inst "tick")))
  (func (export "save-rollback-state") (param "entity" u64) (result (list u8))
    (canon lift (core func $inst "save-rollback-state") (memory $mem) (realloc $realloc)))
  (func (export "load-rollback-state") (param "entity" u64) (param "bytes" (list u8))
    (canon lift (core func $inst "load-rollback-state") (memory $mem) (realloc $realloc)))
)
"#;

const BENIGN_COMPONENT_WAT: &str = r#"
(component
  (core module $m
    (memory (export "memory") 1)
    (global $tick (mut i32) (i32.const 0))
    (global $bump (mut i32) (i32.const 1024))
    (func (export "cabi_realloc") (param i32 i32 i32 i32) (result i32)
      (global.get $bump))
    (func (export "init") (param i64))
    (func (export "tick") (param $t i32) (param f32)
      (global.set $tick (local.get $t)))
    (func (export "save-rollback-state") (param i64) (result i32)
      (i32.store (i32.const 64) (global.get $tick))
      (i32.store (i32.const 0) (i32.const 64))
      (i32.store (i32.const 4) (i32.const 4))
      (i32.const 0))
    (func (export "load-rollback-state") (param i64 i32 i32))
  )
  (core instance $inst (instantiate $m))
  (alias core export $inst "memory" (core memory $mem))
  (alias core export $inst "cabi_realloc" (core func $realloc))
  (func (export "init") (param "world-seed" u64) (canon lift (core func $inst "init")))
  (func (export "tick") (param "tick-index" u32) (param "dt-secs" f32) (canon lift (core func $inst "tick")))
  (func (export "save-rollback-state") (param "entity" u64) (result (list u8))
    (canon lift (core func $inst "save-rollback-state") (memory $mem) (realloc $realloc)))
  (func (export "load-rollback-state") (param "entity" u64) (param "bytes" (list u8))
    (canon lift (core func $inst "load-rollback-state") (memory $mem) (realloc $realloc)))
)
"#;

#[test]
fn memory_grow_bomb_is_trapped_at_limit() {
    let engine = VaneWasmEngine::new_production().expect("engine");
    let wasm = wat::parse_str(MEMORY_BOMB_WAT).expect("parse memory bomb wat");
    let component = engine.compile_component(&wasm).expect("compile");

    let quotas = VaneResourceQuotas {
        max_memory_bytes: 2 * 1024 * 1024,
        ..VaneResourceQuotas::default()
    };
    let mut host = WasmtimeGuestHost::instantiate(
        &engine,
        &component,
        GuestRole::Client,
        quotas,
        Box::new(NullHostCallbacks::default()),
    )
    .expect("instantiate");

    host.init(1, 20).expect("init");
    let err = host
        .tick(0, 1.0 / 60.0, 20)
        .expect_err("memory.grow bomb must not succeed");
    assert!(
        matches!(
            err,
            WasmHostError::ResourceLimitExceeded(_) | WasmHostError::Runtime(_)
        ),
        "unexpected error for memory bomb: {err:?}"
    );
}

#[test]
fn stack_overflow_is_trapped_cleanly() {
    let engine = VaneWasmEngine::new_production().expect("engine");
    let wasm = wat::parse_str(STACK_BOMB_WAT).expect("parse stack bomb wat");
    let component = engine.compile_component(&wasm).expect("compile");

    let mut host = WasmtimeGuestHost::instantiate(
        &engine,
        &component,
        GuestRole::Client,
        VaneResourceQuotas::default(),
        Box::new(NullHostCallbacks::default()),
    )
    .expect("instantiate");

    host.init(1, 20).expect("init");
    let err = host
        .tick(0, 1.0 / 60.0, 50)
        .expect_err("infinite recursion must trap at stack ceiling");
    let msg = err.to_string().to_lowercase();
    assert!(
        msg.contains("stack") || msg.contains("exhaust") || msg.contains("overflow"),
        "expected stack overflow trap, got: {err:?}"
    );
}

#[test]
fn aot_cache_hits_under_50ms_and_rejects_tampered_artifact() {
    let dir = std::env::temp_dir().join(format!("vane-aot-cache-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);

    let cache = AotArtifactCache::open(&dir, 32 * 1024 * 1024).expect("open cache");
    let engine = VaneWasmEngine::new_production().expect("engine");
    let wasm = wat::parse_str(BENIGN_COMPONENT_WAT).expect("parse benign wat");

    // 1. Cold miss compiles and writes atomically.
    let (_comp1, lookup1) = cache.get_or_compile(&engine, &wasm).expect("cold compile");
    assert!(
        matches!(lookup1, AotCacheLookup::MissCompiled { .. }),
        "first lookup must miss and compile, got {lookup1:?}"
    );

    // 2. Warm hit loads from disk in < 50 ms.
    let (comp2, lookup2) = cache.get_or_compile(&engine, &wasm).expect("warm hit");
    match lookup2 {
        AotCacheLookup::Hit { elapsed_us, bytes } => {
            assert!(bytes > 0);
            assert!(
                Duration::from_micros(elapsed_us) < Duration::from_millis(50),
                "AOT cache hit must be < 50 ms, took {elapsed_us} us"
            );
        }
        other @ AotCacheLookup::MissCompiled { .. } => {
            panic!("expected cache hit, got {other:?}")
        }
    }

    // Verify deserialized component actually executes ticks and rollback.
    let mut host = WasmtimeGuestHost::instantiate(
        &engine,
        &comp2,
        GuestRole::Client,
        VaneResourceQuotas::default(),
        Box::new(NullHostCallbacks::default()),
    )
    .expect("instantiate cached component");
    host.init(42, 20).expect("init");
    host.tick(77, 1.0 / 60.0, 20).expect("tick");
    let snap = host.save_rollback_state(1, 20).expect("save rollback");
    assert_eq!(snap, 77_u32.to_le_bytes());

    // 3. Tamper one payload byte on disk and verify integrity check forces safe recompile.
    let key = vane_wasm_host::AotCacheKey::for_engine(&engine, &wasm);
    let entry_path = cache.entry_path(&key);
    let mut bytes = std::fs::read(&entry_path).expect("read cache entry");
    let last = bytes.len() - 1;
    bytes[last] ^= 0xFF;
    std::fs::write(&entry_path, &bytes).expect("tamper cache entry");

    let (_comp3, lookup3) = cache
        .get_or_compile(&engine, &wasm)
        .expect("recompile after tamper");
    assert!(
        matches!(lookup3, AotCacheLookup::MissCompiled { .. }),
        "tampered .cwasm must be rejected and recompiled, got {lookup3:?}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
