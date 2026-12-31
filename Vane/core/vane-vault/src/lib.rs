//! Encrypted `.vanevault` container & Opt-In Offline Play (`vane-vault`, Phase 37).
//!
//! Encrypts offline save/world vaults in memory using `Argon2id` + `XChaCha20-Poly1305` AEAD so
//! plaintext vault bytes never touch disk.

use argon2::Argon2;
use chacha20poly1305::{
    XChaCha20Poly1305, XNonce,
    aead::{Aead, KeyInit},
};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Magic header prefix for `.vanevault` binary containers.
pub const VAULT_MAGIC: &[u8; 8] = b"VVAULT\x01\x00";

/// Errors produced by `.vanevault` sealing or opening.
#[derive(Debug, Error)]
pub enum VaultError {
    /// Header magic or minimum byte length check failed.
    #[error("invalid .vanevault header or truncated payload")]
    InvalidHeader,
    /// `Argon2id` key derivation failed.
    #[error("argon2id key derivation failed: {0}")]
    Kdf(String),
    /// AEAD authentication failed (wrong passphrase or tampered ciphertext).
    #[error("vault authentication failed (wrong key or tampered bytes)")]
    AuthenticationFailed,
}

/// Offline-play capability flags declared in a world's `vane-world.manifest.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct OfflineCapabilities {
    /// True when the world explicitly permits single-player offline execution.
    pub offline_play: bool,
    /// True when the world permits LAN mDNS P2P co-op without internet access.
    pub offline_lan_coop: bool,
}

/// Derives a 32-byte key from `passphrase` and `salt` via `Argon2id`.
fn derive_key(passphrase: &[u8], salt: &[u8; 16]) -> Result<[u8; 32], VaultError> {
    let mut key = [0u8; 32];
    Argon2::default()
        .hash_password_into(passphrase, salt, &mut key)
        .map_err(|e| VaultError::Kdf(e.to_string()))?;
    Ok(key)
}

/// Encrypts `plaintext` into a self-contained `.vanevault` byte buffer in memory.
///
/// Format: `VAULT_MAGIC (8 B) || salt (16 B) || xnonce (24 B) || ciphertext+tag`.
///
/// # Errors
/// Returns [`VaultError`] on KDF or encryption failure.
pub fn seal_vault(
    plaintext: &[u8],
    passphrase: &[u8],
    salt: [u8; 16],
    nonce: [u8; 24],
) -> Result<Vec<u8>, VaultError> {
    let key = derive_key(passphrase, &salt)?;
    let cipher = XChaCha20Poly1305::new((&key).into());
    let ciphertext = cipher
        .encrypt(&XNonce::from(nonce), plaintext)
        .map_err(|_| VaultError::AuthenticationFailed)?;

    let mut out = Vec::with_capacity(8 + 16 + 24 + ciphertext.len());
    out.extend_from_slice(VAULT_MAGIC);
    out.extend_from_slice(&salt);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

/// Decrypts and authenticates a `.vanevault` container strictly in memory.
///
/// # Errors
/// Returns [`VaultError::InvalidHeader`] or [`VaultError::AuthenticationFailed`].
pub fn open_vault(container: &[u8], passphrase: &[u8]) -> Result<Vec<u8>, VaultError> {
    if container.len() < 48 || &container[..8] != VAULT_MAGIC {
        return Err(VaultError::InvalidHeader);
    }
    let mut salt = [0u8; 16];
    salt.copy_from_slice(&container[8..24]);
    let mut nonce = [0u8; 24];
    nonce.copy_from_slice(&container[24..48]);
    let ct = &container[48..];

    let key = derive_key(passphrase, &salt)?;
    let cipher = XChaCha20Poly1305::new((&key).into());
    cipher
        .decrypt(&XNonce::from(nonce), ct)
        .map_err(|_| VaultError::AuthenticationFailed)
}
