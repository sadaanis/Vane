//! Ring 5 Ed25519-signed global asset revocation enforcer (`/v1/revocations`).
//!
//! Verifies signed [`SignedRevocationFeed`] updates against trusted Control Plane Ed25519
//! public keys, rejects forged signatures and sequence rollbacks, and blocks revoked BLAKE3
//! content hashes network-wide within `< 5 s`.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use bevy::prelude::Resource;
use ed25519_dalek::VerifyingKey;
use vane_protocol::{AssetHash, AuthError, RevocationReason, SignedRevocationFeed};

/// Default client polling interval for `/v1/revocations` (`2 s` so revocations propagate `< 5 s`).
pub const DEFAULT_REVOCATION_POLL_INTERVAL: Duration = Duration::from_secs(2);

/// Host-owned revocation state enforced before mounting or executing any untrusted asset/script.
#[derive(Resource, Debug, Default)]
pub struct RevocationEnforcer {
    trusted_keys: HashMap<u32, VerifyingKey>,
    revoked: HashMap<AssetHash, RevocationReason>,
    revoked_set: HashSet<AssetHash>,
    current_sequence: u64,
    rejected_updates: u64,
    last_updated: Option<Instant>,
}

impl RevocationEnforcer {
    /// Creates an empty enforcer pre-loaded with a single trusted Control Plane root key (`kid`).
    pub fn with_trusted_key(kid: u32, key: VerifyingKey) -> Self {
        let mut enforcer = Self::default();
        enforcer.add_trusted_key(kid, key);
        enforcer
    }

    /// Registers a trusted Ed25519 Control Plane root public key for rotation ID `kid`.
    pub fn add_trusted_key(&mut self, kid: u32, key: VerifyingKey) {
        self.trusted_keys.insert(kid, key);
    }

    /// Verifies and applies a signed [`SignedRevocationFeed`] update.
    ///
    /// Rejects unknown `kid`, invalid Ed25519 signatures, and stale/replayed `sequence` numbers
    /// lower than the currently accepted sequence.
    ///
    /// # Errors
    /// Returns [`AuthError`] if verification fails.
    pub fn apply_signed_feed(&mut self, feed: &SignedRevocationFeed) -> Result<usize, AuthError> {
        let Some(key) = self.trusted_keys.get(&feed.kid) else {
            self.rejected_updates += 1;
            return Err(AuthError::InvalidKey(format!(
                "unknown revocation key id: {}",
                feed.kid
            )));
        };
        if let Err(err) = feed.verify(key) {
            self.rejected_updates += 1;
            return Err(err);
        }
        if feed.payload.sequence < self.current_sequence {
            self.rejected_updates += 1;
            return Err(AuthError::Unauthorized(format!(
                "revocation sequence rollback: {} < {}",
                feed.payload.sequence, self.current_sequence
            )));
        }

        self.revoked.clear();
        self.revoked_set.clear();
        for entry in &feed.payload.entries {
            self.revoked.insert(entry.hash, entry.reason);
            self.revoked_set.insert(entry.hash);
        }
        self.current_sequence = feed.payload.sequence;
        self.last_updated = Some(Instant::now());
        Ok(self.revoked.len())
    }

    /// Returns `true` if `hash` is currently revoked and MUST NOT be loaded or executed.
    pub fn is_revoked(&self, hash: &AssetHash) -> bool {
        self.revoked_set.contains(hash)
    }

    /// Returns the revocation reason for `hash`, if revoked.
    pub fn revocation_reason(&self, hash: &AssetHash) -> Option<RevocationReason> {
        self.revoked.get(hash).copied()
    }

    /// Returns the current accepted feed sequence counter.
    pub const fn current_sequence(&self) -> u64 {
        self.current_sequence
    }

    /// Returns the count of forged or stale revocation updates rejected.
    pub const fn rejected_updates(&self) -> u64 {
        self.rejected_updates
    }

    /// Returns total number of currently revoked hashes.
    pub fn revoked_count(&self) -> usize {
        self.revoked_set.len()
    }
}
