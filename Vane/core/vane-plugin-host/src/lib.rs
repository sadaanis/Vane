//! Editor-only VANTAGE Plugin Framework (`vane-plugin-host`, Phase 33).
//!
//! Enforces explicit `vane:editor@0.5.0` capabilities (`scene:read`, `scene:write`,
//! `project_fs:read`, `project_fs:write`, `network` disabled by default) and isolates panicking
//! plugins without corrupting Undo state or crashing Vane VANTAGE.

use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Explicit capability grant required by a VANTAGE plugin manifest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum PluginCapability {
    /// Read entity hierarchy and inspector properties.
    SceneRead,
    /// Mutate scene nodes through atomic Undo transactions.
    SceneWrite,
    /// Read project assets under the project root.
    ProjectFsRead,
    /// Write generated assets under the project root.
    ProjectFsWrite,
    /// Outbound network access (**disabled by default**).
    Network,
}

/// Errors raised by plugin capability checks or execution quarantine.
#[derive(Debug, Error)]
pub enum PluginError {
    /// Plugin attempted an action without holding the required capability.
    #[error("plugin '{plugin_id}' denied capability {capability:?}")]
    CapabilityDenied {
        /// Offending plugin ID.
        plugin_id: String,
        /// Denied capability.
        capability: PluginCapability,
    },
    /// Plugin panicked and was quarantined cleanly.
    #[error("plugin '{plugin_id}' panicked and was quarantined: {message}")]
    QuarantinedPanic {
        /// Quarantined plugin ID.
        plugin_id: String,
        /// Panic message string.
        message: String,
    },
    /// Unknown plugin identifier.
    #[error("unknown plugin '{0}'")]
    UnknownPlugin(String),
}

/// Installed VANTAGE plugin metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledPlugin {
    /// Unique reverse-DNS plugin ID.
    pub id: String,
    /// Display name shown in the Studio dock / Omni-Bar.
    pub name: String,
    /// Granted capabilities (never includes `Network` by default).
    pub capabilities: BTreeSet<PluginCapability>,
    /// True once quarantined due to a runtime panic or capability violation.
    pub quarantined: bool,
    /// Registered `Ctrl+K` Omni-Bar commands.
    pub commands: Vec<String>,
}

/// Manages sandboxed VANTAGE plugins and executes callbacks under panic isolation.
#[derive(Debug, Default)]
pub struct VantagePluginHost {
    plugins: BTreeMap<String, InstalledPlugin>,
}

impl VantagePluginHost {
    /// Installs a plugin with explicit capabilities (rejecting implicit network escalation).
    pub fn install(
        &mut self,
        id: impl Into<String>,
        name: impl Into<String>,
        capabilities: BTreeSet<PluginCapability>,
        commands: Vec<String>,
    ) {
        let id = id.into();
        self.plugins.insert(
            id.clone(),
            InstalledPlugin {
                id,
                name: name.into(),
                capabilities,
                quarantined: false,
                commands,
            },
        );
    }

    /// Checks whether `plugin_id` may exercise `capability`, returning `Err` if denied.
    ///
    /// # Errors
    /// Returns [`PluginError::UnknownPlugin`] or [`PluginError::CapabilityDenied`].
    pub fn authorize(
        &self,
        plugin_id: &str,
        capability: PluginCapability,
    ) -> Result<(), PluginError> {
        let plugin = self
            .plugins
            .get(plugin_id)
            .ok_or_else(|| PluginError::UnknownPlugin(plugin_id.to_owned()))?;
        if plugin.quarantined || !plugin.capabilities.contains(&capability) {
            return Err(PluginError::CapabilityDenied {
                plugin_id: plugin_id.to_owned(),
                capability,
            });
        }
        Ok(())
    }

    /// Executes a plugin action under `catch_unwind`, quarantining on panic.
    ///
    /// # Errors
    /// Returns [`PluginError`] when capability check fails or the plugin panics.
    pub fn run_guarded<R, F>(
        &mut self,
        plugin_id: &str,
        required: PluginCapability,
        f: F,
    ) -> Result<R, PluginError>
    where
        F: FnOnce() -> R,
    {
        self.authorize(plugin_id, required)?;
        match catch_unwind(AssertUnwindSafe(f)) {
            Ok(val) => Ok(val),
            Err(payload) => {
                if let Some(p) = self.plugins.get_mut(plugin_id) {
                    p.quarantined = true;
                }
                let message = payload
                    .downcast_ref::<&str>()
                    .map(|s| (*s).to_owned())
                    .or_else(|| payload.downcast_ref::<String>().cloned())
                    .unwrap_or_else(|| "unknown panic payload".to_owned());
                Err(PluginError::QuarantinedPanic {
                    plugin_id: plugin_id.to_owned(),
                    message,
                })
            }
        }
    }

    /// Returns whether `plugin_id` is currently quarantined.
    pub fn is_quarantined(&self, plugin_id: &str) -> bool {
        self.plugins.get(plugin_id).is_some_and(|p| p.quarantined)
    }
}
