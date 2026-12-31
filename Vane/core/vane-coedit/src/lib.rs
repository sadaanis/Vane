//! Editor-only Vane Co-Edit (`vane-coedit`) built on `loro 1.21.4` CRDTs.
//!
//! Features:
//! - Multi-editor concurrent scene/prefab edits over `iroh` binary update frames.
//! - Live peer 3D cursors, camera frustums, and 3D annotation pins.
//! - Per-user isolated Undo stacks that revert only the local peer's own mutations.
//! - Role-Based Access Control (`Owner`, `Editor`, `Viewer`).

use std::collections::BTreeMap;

use glam::{Quat, Vec3};
use loro::{ExportMode, LoroDoc, LoroMap};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Permission level assigned to a peer inside a Co-Edit session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CoEditRole {
    /// Full session authority including RBAC changes and publishing.
    Owner,
    /// Can mutate scene properties, spawn prefabs, and place pins.
    Editor,
    /// Read-only observer (can move cursor/frustum, cannot mutate scene).
    Viewer,
}

/// Ephemeral presence telemetry broadcast for one connected Co-Edit peer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PeerPresence {
    /// Unique peer identifier.
    pub peer_id: String,
    /// Display name shown above the 3D cursor.
    pub display_name: String,
    /// Assigned RBAC role.
    pub role: CoEditRole,
    /// World-space 3D cursor position.
    pub cursor_world: Vec3,
    /// Camera eye position for frustum visualization.
    pub camera_pos: Vec3,
    /// Camera orientation for frustum visualization.
    pub camera_rot: Quat,
}

/// Persistent 3D review annotation pin placed in the viewport.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnnotationPin3d {
    /// Unique pin identifier.
    pub id: String,
    /// Author peer ID.
    pub author: String,
    /// World-space position of the pin.
    pub position: Vec3,
    /// Note text shown on hover/select.
    pub note: String,
}

/// Errors returned by Co-Edit mutation or sync calls.
#[derive(Debug, Error)]
pub enum CoEditError {
    /// Peer lacks permission to mutate the shared CRDT scene.
    #[error("permission denied: peer '{peer_id}' has read-only Viewer role")]
    PermissionDenied {
        /// Peer that attempted the write.
        peer_id: String,
    },
    /// Underlying `loro` CRDT encode/import failure.
    #[error("loro CRDT error: {0}")]
    Loro(String),
}

#[derive(Debug, Clone)]
struct LocalUndoEntry {
    key: String,
    previous_value: Option<String>,
}

/// One peer's replicated CRDT Co-Edit workspace session.
pub struct CoEditSession {
    /// Local peer ID.
    pub peer_id: String,
    /// Local peer RBAC role.
    pub role: CoEditRole,
    doc: LoroDoc,
    local_undo: Vec<LocalUndoEntry>,
    /// Live peer presence map.
    pub peers: BTreeMap<String, PeerPresence>,
    /// Shared 3D annotation pins.
    pub pins: BTreeMap<String, AnnotationPin3d>,
}

impl CoEditSession {
    /// Creates a new Co-Edit session with deterministic numeric peer ID derived from `peer_id`.
    pub fn new(peer_id: impl Into<String>, peer_numeric_id: u64, role: CoEditRole) -> Self {
        let doc = LoroDoc::new();
        let _ = doc.set_peer_id(peer_numeric_id);
        Self {
            peer_id: peer_id.into(),
            role,
            doc,
            local_undo: Vec::new(),
            peers: BTreeMap::new(),
            pins: BTreeMap::new(),
        }
    }

    /// Writes a scene/prefab property keyed by `key`, enforcing RBAC and pushing local Undo.
    ///
    /// # Errors
    /// Returns [`CoEditError::PermissionDenied`] for `Viewer` peers.
    pub fn set_property(&mut self, key: &str, value: &str) -> Result<Vec<u8>, CoEditError> {
        if self.role == CoEditRole::Viewer {
            return Err(CoEditError::PermissionDenied {
                peer_id: self.peer_id.clone(),
            });
        }
        let previous = self.get_property(key);
        let map: LoroMap = self.doc.get_map("scene");
        map.insert(key, value)
            .map_err(|e| CoEditError::Loro(e.to_string()))?;
        self.doc.commit();
        self.local_undo.push(LocalUndoEntry {
            key: key.to_owned(),
            previous_value: previous,
        });
        self.export_snapshot()
    }

    /// Reads the current converged string value for `key`.
    pub fn get_property(&self, key: &str) -> Option<String> {
        let map: LoroMap = self.doc.get_map("scene");
        map.get(key)
            .and_then(|v| v.into_value().ok())
            .and_then(|v| v.into_string().ok())
            .map(|s| s.to_string())
    }

    /// Undoes ONLY the local peer's most recent property write without reverting peer edits.
    ///
    /// # Errors
    /// Propagates [`CoEditError`] if the update cannot be encoded.
    pub fn undo_local(&mut self) -> Result<Option<Vec<u8>>, CoEditError> {
        let Some(entry) = self.local_undo.pop() else {
            return Ok(None);
        };
        let map: LoroMap = self.doc.get_map("scene");
        match entry.previous_value {
            Some(prev) => {
                map.insert(&entry.key, prev)
                    .map_err(|e| CoEditError::Loro(e.to_string()))?;
            }
            None => {
                map.delete(&entry.key)
                    .map_err(|e| CoEditError::Loro(e.to_string()))?;
            }
        }
        self.doc.commit();
        Ok(Some(self.export_snapshot()?))
    }

    /// Exports a full `loro` CRDT snapshot suitable for transmission over `iroh`.
    ///
    /// # Errors
    /// Returns [`CoEditError::Loro`] on serialization failure.
    pub fn export_snapshot(&self) -> Result<Vec<u8>, CoEditError> {
        self.doc
            .export(ExportMode::Snapshot)
            .map_err(|e| CoEditError::Loro(e.to_string()))
    }

    /// Imports a remote peer's CRDT snapshot update frame.
    ///
    /// # Errors
    /// Returns [`CoEditError::Loro`] on corrupted update bytes.
    pub fn apply_remote_snapshot(&mut self, bytes: &[u8]) -> Result<(), CoEditError> {
        self.doc
            .import(bytes)
            .map(|_| ())
            .map_err(|e| CoEditError::Loro(e.to_string()))
    }

    /// Updates a peer's 3D cursor and camera frustum presence.
    pub fn update_presence(&mut self, presence: PeerPresence) {
        self.peers.insert(presence.peer_id.clone(), presence);
    }

    /// Adds a 3D annotation pin if this peer has write permission.
    ///
    /// # Errors
    /// Returns [`CoEditError::PermissionDenied`] for `Viewer` peers.
    pub fn add_pin(&mut self, pin: AnnotationPin3d) -> Result<(), CoEditError> {
        if self.role == CoEditRole::Viewer {
            return Err(CoEditError::PermissionDenied {
                peer_id: self.peer_id.clone(),
            });
        }
        self.pins.insert(pin.id.clone(), pin);
        Ok(())
    }

    /// Returns a deterministic JSON map of every key/value in the converged scene map.
    pub fn scene_state_map(&self) -> BTreeMap<String, String> {
        let map: LoroMap = self.doc.get_map("scene");
        let mut out = BTreeMap::new();
        map.for_each(|k, v| {
            if let Ok(val) = v.into_value()
                && let Ok(s) = val.into_string()
            {
                out.insert(k.to_owned(), s.to_string());
            }
        });
        out
    }
}
