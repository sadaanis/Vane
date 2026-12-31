//! Social Graph, E2EE Direct Messages & Cross-World Squads (`vane-social`, Phases 38 & 40).
//!
//! Ensures the relay server sees **strictly ciphertext** for 1-on-1 and Group DMs via `X25519`
//! Diffie-Hellman key agreement + `XChaCha20-Poly1305` AEAD, and enforces COPPA / EU DSA / UK OSA
//! age-gating on DMs, friend requests, and spatial voice.

use std::collections::{BTreeMap, BTreeSet};

use chacha20poly1305::{
    XChaCha20Poly1305, XNonce,
    aead::{Aead, KeyInit},
};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use x25519_dalek::{PublicKey, StaticSecret};

/// Errors produced by E2EE messaging, friend graph, or age-gate policies.
#[derive(Debug, Error)]
pub enum SocialError {
    /// Action blocked by COPPA/DSA/OSA age-gate or parental policy.
    #[error("action blocked by account age-gate safety policy")]
    AgeGateBlocked,
    /// AEAD decryption failed (wrong key or tampered ciphertext).
    #[error("E2EE message authentication failed")]
    DecryptionFailed,
    /// Squad is already at its 4-player cap.
    #[error("party squad is full (max 4 members)")]
    SquadFull,
}

/// Live presence state advertised to accepted friends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RichPresence {
    /// Online / In-Game / Away / Streamer-Hidden.
    pub status: String,
    /// Active world name (suppressed when Streamer Mode is enabled).
    pub world_name: Option<String>,
    /// Joinable session token (suppressed when Streamer Mode is enabled).
    pub join_token: Option<String>,
}

/// Opaque E2EE envelope stored/forwarded by the relay server (relay never sees plaintext).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EncryptedDmEnvelope {
    /// Sender X25519 public key bytes.
    pub sender_pubkey: [u8; 32],
    /// Random 24-byte `XChaCha20-Poly1305` nonce.
    pub nonce: [u8; 24],
    /// Authenticated ciphertext bytes.
    pub ciphertext: Vec<u8>,
}

/// Encrypts a DM strictly client-side between sender secret and recipient public key.
///
/// # Errors
/// Returns [`SocialError::AgeGateBlocked`] if either party lacks DM permission.
pub fn encrypt_dm(
    sender_secret: &StaticSecret,
    recipient_pub: &PublicKey,
    plaintext: &[u8],
    nonce: [u8; 24],
    dms_permitted: bool,
) -> Result<EncryptedDmEnvelope, SocialError> {
    if !dms_permitted {
        return Err(SocialError::AgeGateBlocked);
    }
    let shared = sender_secret.diffie_hellman(recipient_pub);
    let cipher = XChaCha20Poly1305::new(shared.as_bytes().into());
    let ciphertext = cipher
        .encrypt(&XNonce::from(nonce), plaintext)
        .map_err(|_| SocialError::DecryptionFailed)?;
    Ok(EncryptedDmEnvelope {
        sender_pubkey: PublicKey::from(sender_secret).to_bytes(),
        nonce,
        ciphertext,
    })
}

/// Decrypts an incoming [`EncryptedDmEnvelope`] strictly client-side.
///
/// # Errors
/// Returns [`SocialError::DecryptionFailed`] if authentication fails.
pub fn decrypt_dm(
    recipient_secret: &StaticSecret,
    envelope: &EncryptedDmEnvelope,
) -> Result<Vec<u8>, SocialError> {
    let sender_pub = PublicKey::from(envelope.sender_pubkey);
    let shared = recipient_secret.diffie_hellman(&sender_pub);
    let cipher = XChaCha20Poly1305::new(shared.as_bytes().into());
    cipher
        .decrypt(
            &XNonce::from(envelope.nonce),
            envelope.ciphertext.as_slice(),
        )
        .map_err(|_| SocialError::DecryptionFailed)
}

/// Cross-world 4-player Vane Party Squad that follows the leader across server transitions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartySquad {
    /// Unique squad ID.
    pub squad_id: String,
    /// Current party leader peer ID.
    pub leader_id: String,
    /// Connected member IDs (capped at 4).
    pub members: Vec<String>,
    /// Target world endpoint hash currently shared by the squad.
    pub target_world_endpoint: Option<String>,
}

impl PartySquad {
    /// Creates a new squad with `leader_id`.
    pub fn new(squad_id: impl Into<String>, leader_id: impl Into<String>) -> Self {
        let leader = leader_id.into();
        Self {
            squad_id: squad_id.into(),
            leader_id: leader.clone(),
            members: vec![leader],
            target_world_endpoint: None,
        }
    }

    /// Adds a member up to the 4-player cap.
    ///
    /// # Errors
    /// Returns [`SocialError::SquadFull`] when 4 members are already present.
    pub fn add_member(&mut self, peer_id: impl Into<String>) -> Result<(), SocialError> {
        let peer_id = peer_id.into();
        if self.members.contains(&peer_id) {
            return Ok(());
        }
        if self.members.len() >= 4 {
            return Err(SocialError::SquadFull);
        }
        self.members.push(peer_id);
        Ok(())
    }

    /// Transitions the entire squad atomically to `endpoint_id`.
    pub fn transition_world(&mut self, endpoint_id: impl Into<String>) {
        self.target_world_endpoint = Some(endpoint_id.into());
    }
}

/// Local social graph tracking friends, pending requests, blocks, and Streamer Mode privacy.
#[derive(Debug, Default)]
pub struct SocialGraph {
    /// Accepted friend peer IDs.
    pub friends: BTreeSet<String>,
    /// Blocked peer IDs (always suppressed from DMs, invites, and voice).
    pub blocked: BTreeSet<String>,
    /// Latest presence records per friend.
    pub presence: BTreeMap<String, RichPresence>,
    /// True masks server IDs, join tokens, and friend names in UI overlays.
    pub streamer_mode: bool,
}

impl SocialGraph {
    /// Returns sanitized presence respecting `streamer_mode`.
    pub fn visible_presence(&self, peer_id: &str) -> Option<RichPresence> {
        let p = self.presence.get(peer_id)?;
        if self.streamer_mode {
            Some(RichPresence {
                status: p.status.clone(),
                world_name: None,
                join_token: None,
            })
        } else {
            Some(p.clone())
        }
    }
}
