//! Phase 26 Lane 1 exit-gate tests:
//! - Genuine `tract-onnx 0.23.12` 64-agent batch executes in `< 2.0 ms` (warmed).
//! - Tampered BLAKE3 CAS weights are rejected.
//! - 1,000 deterministic ticks produce bit-identical BLAKE3 rollback hashes across two runs.

use std::time::Instant;

use vane_nn::{CasPolicyRegistry, NnError, build_test_linear_onnx_model, rollback_state_hash};
use vane_protocol::AssetHash;

#[test]
fn sixty_four_agent_tract_onnx_batch_and_1000_tick_determinism() {
    const BATCH: usize = 64;
    const OBS: usize = 16;
    const ACT: usize = 6;

    let model_bytes = build_test_linear_onnx_model(OBS, ACT);
    let expected_hash = AssetHash::hash_bytes(&model_bytes);

    let mut reg = CasPolicyRegistry::default();

    // Tampered weights must be rejected by BLAKE3 verification.
    let mut bad_bytes = model_bytes.clone();
    bad_bytes[0] ^= 0xFF;
    let tamper_err = reg
        .load_or_get(expected_hash, &bad_bytes, BATCH, OBS, ACT)
        .expect_err("tampered policy bytes must be rejected");
    assert!(matches!(tamper_err, NnError::IntegrityMismatch { .. }));

    let policy = reg
        .load_or_get(expected_hash, &model_bytes, BATCH, OBS, ACT)
        .expect("load verified ONNX policy");

    let mut obs = vec![0.0_f32; BATCH * OBS];
    for (i, v) in obs.iter_mut().enumerate() {
        #[allow(clippy::cast_precision_loss)]
        {
            *v = ((i % 29) as f32 - 14.0) * 0.07;
        }
    }

    // Warm up allocator / plan cache.
    let _ = policy.infer_batch(&obs).expect("warmup 1");
    let _ = policy.infer_batch(&obs).expect("warmup 2");

    let t0 = Instant::now();
    let sample_out = policy.infer_batch(&obs).expect("timed 64-agent batch");
    let batch_ms = t0.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(sample_out.len(), BATCH * ACT);
    eprintln!("[vane-nn] 64-agent tract-onnx batch took {batch_ms:.3} ms");
    assert!(
        batch_ms < 2.0,
        "64-agent tract-onnx batch exceeded 2.0 ms budget: {batch_ms:.3} ms"
    );

    // 1,000-tick deterministic rollback hash parity across two independent runs.
    let run_1000 = || -> [u8; 32] {
        let mut h = blake3::Hasher::new();
        let mut state = obs.clone();
        for tick in 0..1000_u32 {
            let out = policy.infer_batch(&state).expect("tick infer");
            h.update(&rollback_state_hash(&out));
            // Deterministic feedback step simulating physics/rollback progression.
            let idx = (tick as usize) % state.len();
            state[idx] = out[(tick as usize) % out.len()];
        }
        *h.finalize().as_bytes()
    };

    let hash_a = run_1000();
    let hash_b = run_1000();
    assert_eq!(
        hash_a, hash_b,
        "1,000-tick tract-onnx rollback hashes MUST be bit-identical"
    );
}
