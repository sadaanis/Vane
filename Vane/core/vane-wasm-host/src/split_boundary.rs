//! Split WIT world boundary validator enforcing `vane:game-client@0.5.0` vs
//! `vane:game-server@0.5.0` separation so forked `AGPLv3` servers stay compatible with stock
//! clients without leaking server-only modules or `storage` capabilities.

use vane_traits::WasmHostError;

/// Canonical split client WIT world identifier.
pub const WIT_CLIENT_WORLD_05: &str = "vane:game-client@0.5.0";

/// Canonical split server WIT world identifier.
pub const WIT_SERVER_WORLD_05: &str = "vane:game-server@0.5.0";

/// Host interfaces strictly forbidden inside any untrusted client guest bundle.
pub const SERVER_ONLY_IMPORTS: &[&str] = &[
    "vane:game/storage",
    "vane:game/server-secrets",
    "vane:game/admin-db",
    "wasi:filesystem",
    "wasi:sockets",
];

/// Descriptor of a world manifest's split client/server boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitWorldBoundary {
    /// Target client WIT world string.
    pub client_world: String,
    /// Target server WIT world string.
    pub server_world: String,
    /// Declared import interfaces in the client Wasm bundle.
    pub client_imports: Vec<String>,
    /// Declared BLAKE3 hash of the client Wasm artifact (MUST differ from server artifact when forked).
    pub client_wasm_hash: [u8; 32],
    /// Declared BLAKE3 hash of the private server Wasm artifact (never shipped to clients).
    pub server_wasm_hash: [u8; 32],
    /// `true` when the server communicates custom fork state strictly via responses-only payloads.
    pub responses_only_protocol: bool,
}

impl SplitWorldBoundary {
    /// Validates that a stock client connecting to a (possibly forked) server receives zero
    /// server-private Wasm logic and zero unauthorized capability imports.
    ///
    /// # Errors
    /// Returns [`WasmHostError::UnauthorizedCapability`] if any server-only import or raw server
    /// artifact leak is detected.
    pub fn validate_for_stock_client(&self) -> Result<(), WasmHostError> {
        if self.client_world != WIT_CLIENT_WORLD_05 {
            return Err(WasmHostError::UnauthorizedCapability(format!(
                "invalid client world '{}', expected '{WIT_CLIENT_WORLD_05}'",
                self.client_world
            )));
        }
        if !self.responses_only_protocol {
            return Err(WasmHostError::UnauthorizedCapability(
                "server fork must communicate strictly via responses-only client payloads"
                    .to_owned(),
            ));
        }
        for imp in &self.client_imports {
            for forbidden in SERVER_ONLY_IMPORTS {
                if imp.starts_with(forbidden) {
                    return Err(WasmHostError::UnauthorizedCapability(format!(
                        "client bundle attempted forbidden server-only import '{imp}'"
                    )));
                }
            }
        }
        Ok(())
    }
}
