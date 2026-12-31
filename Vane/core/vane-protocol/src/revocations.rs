//! Ed25519-signed global asset revocation feed (`/v1/revocations`) for Ring 5 containment.
//!
//! Malicious Wasm modules, TDR-inducing shaders, decompression bombs, or DMCA-removed blobs are
//! published by BLAKE3 [`AssetHash`] with a strictly monotonic `sequence` counter and verified
//! offline by clients in microseconds.

use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};

use crate::AssetHash;
use crate::biscuit::{AuthError, decode_hex_64, encode_hex};

/// Reason an asset or script hash was revoked network-wide.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RevocationReason {
    /// Guest Wasm module abused sandbox or platform policy.
    MaliciousWasm,
    /// Shader caused GPU driver hang (TDR) or bypassed cost gates.
    GpuTdrShader,
    /// Asset triggered decompression bomb or malformed-header crash.
    AssetBomb,
    /// Takedown notice under DMCA / copyright policy.
    Dmca,
    /// General trust & safety policy violation.
    PolicyViolation,
}

/// Single revoked BLAKE3 content hash inside a [`RevocationFeedPayload`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevocationEntry {
    /// Revoked BLAKE3 content hash.
    pub hash: AssetHash,
    /// Categorized revocation reason.
    pub reason: RevocationReason,
    /// Unix epoch timestamp (seconds) when revocation took effect.
    pub revoked_at_unix: u64,
    /// Concise human-readable reason note (safe for client audit logs).
    pub note: String,
}

/// Unsigned revocation feed body signed by the Control Plane's active Ed25519 root key.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevocationFeedPayload {
    /// Strictly monotonically increasing sequence number preventing rollback attacks.
    pub sequence: u64,
    /// Feed generation Unix epoch timestamp (seconds).
    pub issued_at_unix: u64,
    /// Complete set of active revoked BLAKE3 hashes.
    pub entries: Vec<RevocationEntry>,
}

/// Ed25519-signed revocation feed served at `GET /v1/revocations`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedRevocationFeed {
    /// Key rotation identifier matching `/.well-known/vane-keys.json`.
    pub kid: u32,
    /// Canonical revocation payload.
    pub payload: RevocationFeedPayload,
    /// Lowercase 128-hex-char Ed25519 signature over canonical CBOR encoding of `payload`.
    pub signature_hex: String,
}

impl SignedRevocationFeed {
    /// Signs `payload` using the Control Plane's active Ed25519 [`SigningKey`].
    ///
    /// # Errors
    /// Returns [`AuthError::Encoding`] if CBOR serialization fails.
    pub fn sign(
        kid: u32,
        payload: RevocationFeedPayload,
        signing_key: &SigningKey,
    ) -> Result<Self, AuthError> {
        let mut buf = Vec::with_capacity(256);
        ciborium::into_writer(&payload, &mut buf)
            .map_err(|e| AuthError::Encoding(format!("cbor encode revocations: {e}")))?;
        let sig = signing_key.sign(&buf);
        Ok(Self {
            kid,
            payload,
            signature_hex: encode_hex(&sig.to_bytes()),
        })
    }

    /// Verifies the Ed25519 signature against the trusted Control Plane [`VerifyingKey`].
    ///
    /// # Errors
    /// Returns [`AuthError::InvalidSignature`] or [`AuthError::Encoding`].
    pub fn verify(&self, verifying_key: &VerifyingKey) -> Result<(), AuthError> {
        let sig_bytes = decode_hex_64(&self.signature_hex)?;
        let sig = Signature::from_bytes(&sig_bytes);
        let mut buf = Vec::with_capacity(256);
        ciborium::into_writer(&self.payload, &mut buf)
            .map_err(|e| AuthError::Encoding(format!("cbor encode revocations: {e}")))?;
        verifying_key.verify(&buf, &sig).map_err(|_| {
            AuthError::InvalidSignature("revocation feed signature mismatch".to_owned())
        })
    }

    /// Computes a stable quoted HTTP `ETag` over this signed feed.
    ///
    /// # Errors
    /// Returns [`AuthError::Encoding`] on serialization failure.
    pub fn etag(&self) -> Result<String, AuthError> {
        let mut buf = Vec::with_capacity(256);
        ciborium::into_writer(self, &mut buf)
            .map_err(|e| AuthError::Encoding(format!("cbor encode revocations etag: {e}")))?;
        let hash = AssetHash::hash_bytes(&buf);
        let hex = hash.to_string();
        Ok(format!("\"{}\"", &hex[..16]))
    }
}
