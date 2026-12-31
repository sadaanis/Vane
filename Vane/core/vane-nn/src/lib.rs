//! Lane 1 deterministic batched neural policy inference (`vane:nn@0.5.0`) powered by pure-Rust
//! `tract-onnx 0.23.12` with BLAKE3 CAS verification and canonicalized floating-point outputs
//! guaranteeing bit-identical rollback hashes across ticks and clients.

#![allow(clippy::doc_markdown)]

use std::collections::HashMap;
use std::io::Cursor;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use tract_onnx::prelude::*;
use vane_protocol::AssetHash;

/// Selected execution backend for Lane 1 inference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum NnBackendKind {
    /// Default tick-safe deterministic CPU backend (`tract-onnx`).
    #[default]
    CpuTractDeterministic,
    /// Opt-in ONNX Runtime execution provider (non-rollback or pinned deterministic mode).
    OptInOrt,
    /// Client-only cosmetic `burn-wgpu` accelerator.
    ClientBurnWgpu,
}

/// Errors produced by CAS verification or `tract-onnx` inference.
#[derive(Debug, Error)]
pub enum NnError {
    /// Policy bytes did not match their declared BLAKE3 CAS hash.
    #[error("policy BLAKE3 mismatch: expected {expected}, got {actual}")]
    IntegrityMismatch {
        /// Expected hex digest.
        expected: String,
        /// Computed hex digest.
        actual: String,
    },
    /// Invalid batch shape or observation buffer length.
    #[error("invalid observation shape: expected {expected} floats, got {actual}")]
    InvalidShape {
        /// Expected `batch_size * obs_dim`.
        expected: usize,
        /// Actual slice length.
        actual: usize,
    },
    /// ONNX graph parse/optimize/run failure.
    #[error("tract-onnx error: {0}")]
    Onnx(String),
}

/// Verified, compiled deterministic ONNX policy ready for `< 2 ms` 64-agent batched ticks.
pub struct DeterministicOnnxPolicy {
    hash: AssetHash,
    obs_dim: usize,
    act_dim: usize,
    fixed_batch: usize,
    plan: std::sync::Arc<TypedRunnableModel>,
}

impl std::fmt::Debug for DeterministicOnnxPolicy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeterministicOnnxPolicy")
            .field("hash", &self.hash)
            .field("fixed_batch", &self.fixed_batch)
            .field("obs_dim", &self.obs_dim)
            .field("act_dim", &self.act_dim)
            .finish_non_exhaustive()
    }
}

impl DeterministicOnnxPolicy {
    /// Verifies `onnx_bytes` against `expected_hash` and compiles a fixed-batch `tract-onnx` plan.
    ///
    /// # Errors
    /// Returns [`NnError::IntegrityMismatch`] or [`NnError::Onnx`].
    pub fn load_verified(
        onnx_bytes: &[u8],
        expected_hash: AssetHash,
        batch_size: usize,
        obs_dim: usize,
        act_dim: usize,
    ) -> Result<Self, NnError> {
        let actual_hash = AssetHash::hash_bytes(onnx_bytes);
        if actual_hash != expected_hash {
            return Err(NnError::IntegrityMismatch {
                expected: expected_hash.to_string(),
                actual: actual_hash.to_string(),
            });
        }
        let mut reader = Cursor::new(onnx_bytes);
        let model = tract_onnx::onnx()
            .model_for_read(&mut reader)
            .map_err(|e| NnError::Onnx(format!("parse onnx: {e}")))?
            .with_input_fact(0, f32::fact([batch_size, obs_dim]).into())
            .map_err(|e| NnError::Onnx(format!("set input fact: {e}")))?
            .into_optimized()
            .map_err(|e| NnError::Onnx(format!("optimize onnx: {e}")))?
            .into_runnable()
            .map_err(|e| NnError::Onnx(format!("runnable onnx: {e}")))?;
        Ok(Self {
            hash: actual_hash,
            obs_dim,
            act_dim,
            fixed_batch: batch_size,
            plan: model,
        })
    }

    /// Returns the verified BLAKE3 content hash.
    pub const fn hash(&self) -> AssetHash {
        self.hash
    }

    /// Returns `(fixed_batch, obs_dim, act_dim)`.
    pub const fn dims(&self) -> (usize, usize, usize) {
        (self.fixed_batch, self.obs_dim, self.act_dim)
    }

    /// Runs deterministic batched inference over `observations` (`[fixed_batch, obs_dim]`) and
    /// canonicalizes `-0.0` / `NaN` values for cross-platform bit-identical rollback hashes.
    ///
    /// # Errors
    /// Returns [`NnError::InvalidShape`] or [`NnError::Onnx`].
    pub fn infer_batch(&self, observations: &[f32]) -> Result<Vec<f32>, NnError> {
        let expected = self.fixed_batch * self.obs_dim;
        if observations.len() != expected {
            return Err(NnError::InvalidShape {
                expected,
                actual: observations.len(),
            });
        }
        let input = tract_ndarray::Array2::from_shape_vec(
            (self.fixed_batch, self.obs_dim),
            observations.to_vec(),
        )
        .map_err(|e| NnError::Onnx(format!("shape input: {e}")))?
        .into_tensor();

        let outputs = self
            .plan
            .run(tvec!(input.into()))
            .map_err(|e| NnError::Onnx(format!("run batch: {e}")))?;
        let view = outputs[0]
            .to_plain_array_view::<f32>()
            .map_err(|e| NnError::Onnx(format!("output view: {e}")))?;

        let mut out = Vec::with_capacity(self.fixed_batch * self.act_dim);
        for &v in view {
            out.push(canonicalize_f32(v));
        }
        Ok(out)
    }
}

/// Canonicalizes `NaN` to quiet `0.0` and `-0.0` to `+0.0` for bit-identical rollback hashes.
#[inline]
pub const fn canonicalize_f32(v: f32) -> f32 {
    if v.is_nan() || v == 0.0 { 0.0 } else { v }
}

/// Computes a deterministic BLAKE3 digest over a batch of canonicalized neural policy outputs.
pub fn rollback_state_hash(outputs: &[f32]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    for &v in outputs {
        hasher.update(&canonicalize_f32(v).to_le_bytes());
    }
    *hasher.finalize().as_bytes()
}

/// In-memory CAS policy cache keyed by verified BLAKE3 [`AssetHash`].
#[derive(Default)]
pub struct CasPolicyRegistry {
    backend: NnBackendKind,
    policies: HashMap<AssetHash, DeterministicOnnxPolicy>,
}

impl CasPolicyRegistry {
    /// Returns the active [`NnBackendKind`].
    pub const fn backend(&self) -> NnBackendKind {
        self.backend
    }

    /// Inserts or reuses a BLAKE3-verified policy blob.
    ///
    /// # Errors
    /// Returns [`NnError`] if hash verification or ONNX compilation fails.
    pub fn load_or_get(
        &mut self,
        expected_hash: AssetHash,
        onnx_bytes: &[u8],
        batch_size: usize,
        obs_dim: usize,
        act_dim: usize,
    ) -> Result<&DeterministicOnnxPolicy, NnError> {
        if let std::collections::hash_map::Entry::Vacant(slot) = self.policies.entry(expected_hash)
        {
            let policy = DeterministicOnnxPolicy::load_verified(
                onnx_bytes,
                expected_hash,
                batch_size,
                obs_dim,
                act_dim,
            )?;
            slot.insert(policy);
        }
        Ok(&self.policies[&expected_hash])
    }
}

/// Builds a genuine minimal valid ONNX `ModelProto` (`MatMul` + `Add` + `Tanh`) in pure Rust
/// for deterministic tests and Voidbreaker baseline pilot policies without external weight files.
#[allow(clippy::too_many_lines)]
pub fn build_test_linear_onnx_model(obs_dim: usize, act_dim: usize) -> Vec<u8> {
    fn enc_varint(mut v: u64, out: &mut Vec<u8>) {
        loop {
            let mut b = u8::try_from(v & 0x7F).unwrap_or(0);
            v >>= 7;
            if v != 0 {
                b |= 0x80;
            }
            out.push(b);
            if v == 0 {
                break;
            }
        }
    }
    fn enc_tag(field: u64, wire: u64, out: &mut Vec<u8>) {
        enc_varint((field << 3) | wire, out);
    }
    fn enc_bytes(field: u64, data: &[u8], out: &mut Vec<u8>) {
        enc_tag(field, 2, out);
        enc_varint(data.len() as u64, out);
        out.extend_from_slice(data);
    }
    fn enc_str(field: u64, s: &str, out: &mut Vec<u8>) {
        enc_bytes(field, s.as_bytes(), out);
    }
    fn enc_int(field: u64, v: u64, out: &mut Vec<u8>) {
        enc_tag(field, 0, out);
        enc_varint(v, out);
    }
    fn enc_tensor_f32(name: &str, dims: &[usize], vals: &[f32]) -> Vec<u8> {
        let mut t = Vec::new();
        for &d in dims {
            enc_int(1, d as u64, &mut t); // dims
        }
        enc_int(2, 1, &mut t); // data_type = FLOAT (1)
        let mut raw = Vec::with_capacity(vals.len() * 4);
        for &v in vals {
            raw.extend_from_slice(&v.to_le_bytes());
        }
        enc_str(8, name, &mut t); // name
        enc_bytes(9, &raw, &mut t); // raw_data
        t
    }
    fn enc_value_info(name: &str, batch_sym: Option<usize>, dim: usize) -> Vec<u8> {
        let mut d0 = Vec::new();
        if let Some(b) = batch_sym {
            enc_int(1, b as u64, &mut d0);
        } else {
            enc_str(2, "N", &mut d0);
        }
        let mut d1 = Vec::new();
        enc_int(1, dim as u64, &mut d1);

        let mut shape = Vec::new();
        enc_bytes(1, &d0, &mut shape);
        enc_bytes(1, &d1, &mut shape);

        let mut tt = Vec::new();
        enc_int(1, 1, &mut tt); // elem_type = FLOAT
        enc_bytes(2, &shape, &mut tt);

        let mut tp = Vec::new();
        enc_bytes(1, &tt, &mut tp); // tensor_type

        let mut vi = Vec::new();
        enc_str(1, name, &mut vi);
        enc_bytes(2, &tp, &mut vi);
        vi
    }
    fn enc_node(op: &str, inputs: &[&str], outputs: &[&str]) -> Vec<u8> {
        let mut n = Vec::new();
        for &i in inputs {
            enc_str(1, i, &mut n);
        }
        for &o in outputs {
            enc_str(2, o, &mut n);
        }
        enc_str(4, op, &mut n);
        n
    }

    let mut w_vals = Vec::with_capacity(obs_dim * act_dim);
    for r in 0..obs_dim {
        #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
        for c in 0..act_dim {
            let seed = i32::try_from((r * 31 + c * 17 + 7) % 19).unwrap_or(0) - 9;
            #[allow(clippy::cast_precision_loss)]
            w_vals.push((seed as f32) * 0.05);
        }
    }
    let b_vals = vec![0.01_f32; act_dim];

    let mut graph = Vec::new();
    enc_bytes(1, &enc_node("MatMul", &["obs", "W"], &["mm"]), &mut graph);
    enc_bytes(1, &enc_node("Add", &["mm", "B"], &["lin"]), &mut graph);
    enc_bytes(1, &enc_node("Tanh", &["lin"], &["act"]), &mut graph);
    enc_str(2, "vane_policy_graph", &mut graph);
    enc_bytes(
        5,
        &enc_tensor_f32("W", &[obs_dim, act_dim], &w_vals),
        &mut graph,
    );
    enc_bytes(5, &enc_tensor_f32("B", &[act_dim], &b_vals), &mut graph);
    enc_bytes(11, &enc_value_info("obs", None, obs_dim), &mut graph);
    enc_bytes(12, &enc_value_info("act", None, act_dim), &mut graph);

    let mut opset = Vec::new();
    enc_str(1, "", &mut opset);
    enc_int(2, 13, &mut opset);

    let mut model = Vec::new();
    enc_int(1, 7, &mut model); // ir_version = 7
    enc_str(2, "project-vane", &mut model);
    enc_bytes(7, &graph, &mut model);
    enc_bytes(8, &opset, &mut model);
    model
}
