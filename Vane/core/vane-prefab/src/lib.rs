//! Nested prefabs, variant inheritance chains, override preservation, and cross-project
//! `CreatorShelf` (`vane-prefab`).

#![allow(clippy::doc_markdown)]

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Unique prefab or variant identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PrefabId(pub u64);

/// Dynamically typed Inspector property value stored on prefabs and instances.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum PropertyValue {
    /// 64-bit floating-point scalar.
    Float(f64),
    /// 64-bit signed integer.
    Int(i64),
    /// Boolean flag.
    Bool(bool),
    /// UTF-8 string.
    Str(String),
    /// 3D vector `[x, y, z]`.
    Vec3([f64; 3]),
}

/// Prefab or variant definition supporting arbitrary-depth `base_prefab` inheritance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PrefabNode {
    /// Unique identifier.
    pub id: PrefabId,
    /// Human-readable prefab name.
    pub name: String,
    /// Optional parent prefab this variant inherits from.
    pub base_prefab: Option<PrefabId>,
    /// Properties defined or overridden at this inheritance level.
    pub properties: BTreeMap<String, PropertyValue>,
    /// Child prefab IDs attached to this prefab.
    pub children: Vec<PrefabId>,
}

/// Live scene instance referencing a prefab/variant with sparse per-instance overrides.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PrefabInstance {
    /// Unique scene instance identifier.
    pub instance_id: u64,
    /// Leaf prefab/variant ID instantiated here.
    pub prefab_id: PrefabId,
    /// Sparse per-instance overrides preserved across base prefab edits.
    pub overrides: BTreeMap<String, PropertyValue>,
}

/// Errors returned by [`PrefabRegistry`].
#[derive(Debug, Error)]
pub enum PrefabError {
    /// Referenced prefab does not exist.
    #[error("unknown prefab id {}", .0.0)]
    UnknownPrefab(PrefabId),
    /// Referenced instance does not exist.
    #[error("unknown prefab instance {0}")]
    UnknownInstance(u64),
    /// Cycle detected in `base_prefab` inheritance chain.
    #[error("cycle detected in prefab inheritance at {}", .0.0)]
    InheritanceCycle(PrefabId),
}

/// Registry managing nested prefabs, variants, and sparse-override instances.
#[derive(Debug, Default)]
pub struct PrefabRegistry {
    prefabs: HashMap<PrefabId, PrefabNode>,
    instances: HashMap<u64, PrefabInstance>,
}

impl PrefabRegistry {
    /// Inserts or replaces a prefab definition.
    pub fn register_prefab(&mut self, node: PrefabNode) {
        self.prefabs.insert(node.id, node);
    }

    /// Updates a single property on a base or variant prefab (automatically reflected on all
    /// inheriting variants and instances that did not override that key).
    ///
    /// # Errors
    /// Returns [`PrefabError::UnknownPrefab`] if `id` is missing.
    pub fn set_prefab_property(
        &mut self,
        id: PrefabId,
        key: impl Into<String>,
        value: PropertyValue,
    ) -> Result<(), PrefabError> {
        let node = self
            .prefabs
            .get_mut(&id)
            .ok_or(PrefabError::UnknownPrefab(id))?;
        node.properties.insert(key.into(), value);
        Ok(())
    }

    /// Instantiates `prefab_id` into the scene with optional initial overrides.
    ///
    /// # Errors
    /// Returns [`PrefabError::UnknownPrefab`] if `prefab_id` is missing.
    pub fn spawn_instance(
        &mut self,
        instance_id: u64,
        prefab_id: PrefabId,
        overrides: BTreeMap<String, PropertyValue>,
    ) -> Result<(), PrefabError> {
        if !self.prefabs.contains_key(&prefab_id) {
            return Err(PrefabError::UnknownPrefab(prefab_id));
        }
        self.instances.insert(
            instance_id,
            PrefabInstance {
                instance_id,
                prefab_id,
                overrides,
            },
        );
        Ok(())
    }

    /// Resolves effective properties for `instance_id` by merging the full `base_prefab`
    /// chain root-to-leaf and applying sparse per-instance overrides last.
    ///
    /// # Errors
    /// Returns [`PrefabError`] on unknown IDs or inheritance cycles.
    pub fn resolve_instance_properties(
        &self,
        instance_id: u64,
    ) -> Result<BTreeMap<String, PropertyValue>, PrefabError> {
        let inst = self
            .instances
            .get(&instance_id)
            .ok_or(PrefabError::UnknownInstance(instance_id))?;

        let mut chain = Vec::new();
        let mut cursor = Some(inst.prefab_id);
        let mut visited = 0usize;
        while let Some(pid) = cursor {
            if visited > 64 {
                return Err(PrefabError::InheritanceCycle(pid));
            }
            let node = self
                .prefabs
                .get(&pid)
                .ok_or(PrefabError::UnknownPrefab(pid))?;
            chain.push(node);
            cursor = node.base_prefab;
            visited += 1;
        }

        let mut resolved = BTreeMap::new();
        for node in chain.into_iter().rev() {
            for (k, v) in &node.properties {
                resolved.insert(k.clone(), v.clone());
            }
        }
        for (k, v) in &inst.overrides {
            resolved.insert(k.clone(), v.clone());
        }
        Ok(resolved)
    }

    /// Returns total registered instances.
    pub fn instance_count(&self) -> usize {
        self.instances.len()
    }
}

/// Entry pinned to the cross-project persistent Creator Shelf.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShelfEntry {
    /// Immutable asset GUID string.
    pub guid: String,
    /// Human-readable label.
    pub display_name: String,
    /// Asset kind (`"prefab"`, `"material"`, `"script"`, `"audio"`).
    pub kind: String,
}

/// Persistent cross-project Creator Shelf serialized cleanly as JSON.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreatorShelf {
    /// Pinned favorite assets.
    pub entries: Vec<ShelfEntry>,
}

impl CreatorShelf {
    /// Pins an entry (deduplicating by `guid`).
    pub fn pin(&mut self, entry: ShelfEntry) {
        self.entries.retain(|e| e.guid != entry.guid);
        self.entries.push(entry);
    }

    /// Serializes shelf contents to pretty JSON.
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_owned())
    }
}
