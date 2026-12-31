//! Typed Data Assets (`VaneDataAsset`), Input Action Maps & Contexts, symmetric 32-layer
//! `CollisionLayerMatrix`, `EntityTagRegistry`, and `AutoloadRegistry` (`vane-data-asset`).

#![allow(clippy::doc_markdown)]

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Typed field value stored inside a [`VaneDataAsset`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum DataFieldValue {
    /// Float field.
    Float(f64),
    /// Integer field.
    Int(i64),
    /// Boolean field.
    Bool(bool),
    /// String field.
    Str(String),
    /// String list.
    StrList(Vec<String>),
}

/// Inspector-editable Typed Data Asset serialized cleanly alongside project assets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VaneDataAsset {
    /// Stable logical asset identifier.
    pub id: String,
    /// Schema type name (e.g. `"WeaponStats"`, `"BiomePreset"`).
    pub type_name: String,
    /// Key-value field map.
    pub fields: BTreeMap<String, DataFieldValue>,
}

/// Errors produced by [`DataAssetRegistry`] schema checks.
#[derive(Debug, Error)]
pub enum DataAssetError {
    /// Asset missing required field declared by schema.
    #[error("data asset '{asset}' ({type_name}) missing required field '{field}'")]
    MissingRequiredField {
        /// Asset ID.
        asset: String,
        /// Schema type name.
        type_name: String,
        /// Missing field key.
        field: String,
    },
}

/// Registry storing typed schemas and validated [`VaneDataAsset`] instances.
#[derive(Debug, Default)]
pub struct DataAssetRegistry {
    schemas: HashMap<String, Vec<String>>,
    assets: HashMap<String, VaneDataAsset>,
}

impl DataAssetRegistry {
    /// Declares required field names for a schema `type_name`.
    pub fn register_schema(&mut self, type_name: impl Into<String>, required_fields: Vec<String>) {
        self.schemas.insert(type_name.into(), required_fields);
    }

    /// Validates and stores a [`VaneDataAsset`].
    ///
    /// # Errors
    /// Returns [`DataAssetError::MissingRequiredField`] if a registered schema field is absent.
    pub fn insert(&mut self, asset: VaneDataAsset) -> Result<(), DataAssetError> {
        if let Some(req) = self.schemas.get(&asset.type_name) {
            for field in req {
                if !asset.fields.contains_key(field) {
                    return Err(DataAssetError::MissingRequiredField {
                        asset: asset.id,
                        type_name: asset.type_name,
                        field: field.clone(),
                    });
                }
            }
        }
        self.assets.insert(asset.id.clone(), asset);
        Ok(())
    }

    /// Retrieves a stored asset by ID.
    pub fn get(&self, id: &str) -> Option<&VaneDataAsset> {
        self.assets.get(id)
    }
}

/// Input action context grouping bindings cleanly (`OnFoot`, `Vehicle`, `Menu`, etc.).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum InputContext {
    /// Character locomotion & combat.
    OnFoot,
    /// Ship/rover driving or flight.
    Vehicle,
    /// Pause/settings/hub UI.
    Menu,
    /// Game-defined custom context.
    Custom(String),
}

/// Hardware binding target inside an [`InputActionMap`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum InputBinding {
    /// Keyboard key name (e.g. `"Space"`).
    Key(String),
    /// Mouse button (e.g. `"Left"`).
    MouseButton(String),
    /// Gamepad button (e.g. `"South"`, `"R2"`).
    GamepadButton(String),
    /// Analog gamepad axis (e.g. `"LeftStickY"`).
    GamepadAxis(String),
    /// Gyroscope IMU axis.
    GyroAxis(String),
    /// Touch overlay region.
    TouchZone(String),
}

/// Visual Input Action Map & Context stack mapping KB+M, Gamepad, Gyro, and Touch.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct InputActionMap {
    bindings: BTreeMap<InputContext, BTreeMap<String, Vec<InputBinding>>>,
    context_stack: Vec<InputContext>,
}

impl InputActionMap {
    /// Pushes an active context onto the top of the stack.
    pub fn push_context(&mut self, ctx: InputContext) {
        self.context_stack.push(ctx);
    }

    /// Pops the top active context.
    pub fn pop_context(&mut self) -> Option<InputContext> {
        self.context_stack.pop()
    }

    /// Returns the active top-of-stack context.
    pub fn active_context(&self) -> Option<&InputContext> {
        self.context_stack.last()
    }

    /// Adds a hardware binding for `action` inside `ctx`.
    pub fn bind(&mut self, ctx: InputContext, action: impl Into<String>, binding: InputBinding) {
        self.bindings
            .entry(ctx)
            .or_default()
            .entry(action.into())
            .or_default()
            .push(binding);
    }

    /// Looks up all bindings for `action` under the currently active context.
    pub fn bindings_for_active(&self, action: &str) -> &[InputBinding] {
        self.active_context()
            .and_then(|ctx| self.bindings.get(ctx))
            .and_then(|m| m.get(action))
            .map_or(&[], Vec::as_slice)
    }
}

/// Symmetric 32-layer collision bitmask matrix editable via Studio checkboxes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollisionLayerMatrix {
    /// Named layers (`0..32`).
    pub layer_names: [String; 32],
    masks: [u32; 32],
}

impl Default for CollisionLayerMatrix {
    fn default() -> Self {
        Self {
            layer_names: std::array::from_fn(|i| format!("Layer {i}")),
            masks: [u32::MAX; 32],
        }
    }
}

impl CollisionLayerMatrix {
    /// Symmetrically enables or disables collisions between `a` and `b` (`0..32`).
    pub fn set_collides(&mut self, a: u8, b: u8, enabled: bool) {
        if a >= 32 || b >= 32 {
            return;
        }
        let (ia, ib) = (a as usize, b as usize);
        if enabled {
            self.masks[ia] |= 1u32 << b;
            self.masks[ib] |= 1u32 << a;
        } else {
            self.masks[ia] &= !(1u32 << b);
            self.masks[ib] &= !(1u32 << a);
        }
    }

    /// Returns whether layer `a` collides with layer `b`.
    pub fn collides(&self, a: u8, b: u8) -> bool {
        if a >= 32 || b >= 32 {
            return false;
        }
        (self.masks[a as usize] & (1u32 << b)) != 0
    }

    /// Returns the full 32-bit collision mask for `layer`.
    pub fn layer_mask(&self, layer: u8) -> u32 {
        if layer >= 32 {
            0
        } else {
            self.masks[layer as usize]
        }
    }
}

/// Lightweight entity tag index.
#[derive(Debug, Default)]
pub struct EntityTagRegistry {
    by_tag: HashMap<String, BTreeSet<u64>>,
}

impl EntityTagRegistry {
    /// Tags `entity_id` with `tag`.
    pub fn add_tag(&mut self, entity_id: u64, tag: impl Into<String>) {
        self.by_tag.entry(tag.into()).or_default().insert(entity_id);
    }

    /// Returns all entity IDs carrying `tag`.
    pub fn entities_with_tag(&self, tag: &str) -> Vec<u64> {
        self.by_tag
            .get(tag)
            .map_or_else(Vec::new, |s| s.iter().copied().collect())
    }
}

/// Global singleton / autoload declaration initialized in deterministic order (`GameManager`, etc.).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoloadEntry {
    /// Global name accessible from VaneBit scripts.
    pub singleton_name: String,
    /// Relative `.vbt` script path or asset GUID.
    pub script_ref: String,
    /// Deterministic startup order priority (lower runs first).
    pub order: i32,
}

/// Ordered registry of global autoload singletons.
#[derive(Debug, Default)]
pub struct AutoloadRegistry {
    entries: Vec<AutoloadEntry>,
}

impl AutoloadRegistry {
    /// Registers a singleton and keeps initialization order sorted deterministically.
    pub fn register(&mut self, entry: AutoloadEntry) {
        self.entries
            .retain(|e| e.singleton_name != entry.singleton_name);
        self.entries.push(entry);
        self.entries
            .sort_by_key(|e| (e.order, e.singleton_name.clone()));
    }

    /// Returns autoloads in deterministic startup order.
    pub fn ordered(&self) -> &[AutoloadEntry] {
        &self.entries
    }
}
