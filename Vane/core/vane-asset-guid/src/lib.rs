//! Immutable GUID Asset Reference Registry (`vane-asset-guid`).
//!
//! Moving or renaming assets updates only the path index while preserving every immutable
//! [`AssetGuid`], guaranteeing zero broken scene or prefab links and instant "Find References".

#![allow(clippy::doc_markdown)]

use std::collections::{BTreeSet, HashMap};
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use thiserror::Error;

static NEXT_GUID_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Immutable 128-bit asset identifier independent of filesystem paths.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct AssetGuid(pub [u8; 16]);

impl AssetGuid {
    /// Generates a deterministic-safe unique GUID (monotonic counter + seed).
    pub fn generate() -> Self {
        let seq = NEXT_GUID_COUNTER.fetch_add(1, Ordering::Relaxed);
        let mut bytes = [0u8; 16];
        bytes[0..8].copy_from_slice(&0x0195_0000_0000_0000_u64.wrapping_add(seq).to_be_bytes());
        bytes[6] = (bytes[6] & 0x0F) | 0x70; // UUIDv7 version nibble
        bytes[8] = 0x80; // RFC 4122 variant
        bytes[9..16].copy_from_slice(&seq.to_le_bytes()[..7]);
        Self(bytes)
    }
}

impl fmt::Display for AssetGuid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let b = &self.0;
        write!(
            f,
            "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
            b[0],
            b[1],
            b[2],
            b[3],
            b[4],
            b[5],
            b[6],
            b[7],
            b[8],
            b[9],
            b[10],
            b[11],
            b[12],
            b[13],
            b[14],
            b[15]
        )
    }
}

impl fmt::Debug for AssetGuid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "AssetGuid({self})")
    }
}

/// Metadata record associated with an immutable [`AssetGuid`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssetGuidRecord {
    /// Immutable asset identifier.
    pub guid: AssetGuid,
    /// Current project-relative file path (mutable via `rename_or_move`).
    pub relative_path: String,
    /// Logical asset category (`"texture"`, `"mesh"`, `"script"`, `"audio"`, `"prefab"`).
    pub asset_kind: String,
    /// Optional content BLAKE3 hex hash.
    pub blake3_hex: String,
}

/// Errors produced by [`AssetGuidRegistry`].
#[derive(Debug, Error)]
pub enum AssetGuidError {
    /// Requested asset path was not found in the registry.
    #[error("asset path not registered: {0}")]
    PathNotFound(String),
    /// Destination path already belongs to another asset.
    #[error("destination path already occupied: {0}")]
    PathOccupied(String),
}

/// Project-wide immutable GUID registry with O(1) reverse-reference tracking.
#[derive(Debug, Default)]
pub struct AssetGuidRegistry {
    by_guid: HashMap<AssetGuid, AssetGuidRecord>,
    by_path: HashMap<String, AssetGuid>,
    reverse_refs: HashMap<AssetGuid, BTreeSet<String>>,
}

impl AssetGuidRegistry {
    /// Registers a new asset and returns its immutable [`AssetGuid`].
    pub fn register(
        &mut self,
        relative_path: impl Into<String>,
        asset_kind: impl Into<String>,
        blake3_hex: impl Into<String>,
    ) -> AssetGuid {
        let path = relative_path.into();
        if let Some(&existing) = self.by_path.get(&path) {
            return existing;
        }
        let guid = AssetGuid::generate();
        self.by_path.insert(path.clone(), guid);
        self.by_guid.insert(
            guid,
            AssetGuidRecord {
                guid,
                relative_path: path,
                asset_kind: asset_kind.into(),
                blake3_hex: blake3_hex.into(),
            },
        );
        guid
    }

    /// Renames or moves an asset path while keeping its [`AssetGuid`] and all reverse references
    /// 100% intact.
    ///
    /// # Errors
    /// Returns [`AssetGuidError`] if `old_path` is missing or `new_path` already exists.
    pub fn rename_or_move(
        &mut self,
        old_path: &str,
        new_path: impl Into<String>,
    ) -> Result<AssetGuid, AssetGuidError> {
        let new_p = new_path.into();
        if self.by_path.contains_key(&new_p) {
            return Err(AssetGuidError::PathOccupied(new_p));
        }
        let guid = self
            .by_path
            .remove(old_path)
            .ok_or_else(|| AssetGuidError::PathNotFound(old_path.to_owned()))?;
        self.by_path.insert(new_p.clone(), guid);
        if let Some(rec) = self.by_guid.get_mut(&guid) {
            rec.relative_path = new_p;
        }
        Ok(guid)
    }

    /// Records that `owner` (scene, prefab, or material ID) references `guid`.
    pub fn register_reference(&mut self, owner: impl Into<String>, guid: AssetGuid) {
        self.reverse_refs
            .entry(guid)
            .or_default()
            .insert(owner.into());
    }

    /// Returns all scenes/prefabs/materials referencing `guid` ("Find References").
    pub fn find_references(&self, guid: AssetGuid) -> Vec<String> {
        self.reverse_refs
            .get(&guid)
            .map_or_else(Vec::new, |s| s.iter().cloned().collect())
    }

    /// Resolves the current file path for an immutable `guid`.
    pub fn path_for(&self, guid: AssetGuid) -> Option<&str> {
        self.by_guid.get(&guid).map(|r| r.relative_path.as_str())
    }

    /// Resolves the immutable `guid` for a project-relative `path`.
    pub fn guid_for(&self, path: &str) -> Option<AssetGuid> {
        self.by_path.get(path).copied()
    }
}
