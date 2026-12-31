//! Pluggable Lane 2 NPC Mind provider trait (`LocalStructuredProvider` + BYOK/local HTTP config).

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::NpcMindError;

/// Outbound conversational prompt submitted off-tick.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NpcPromptRequest {
    /// Target NPC entity identifier.
    pub npc_id: u64,
    /// Player utterance or world event summary.
    pub prompt: String,
    /// Maximum tokens requested.
    pub max_tokens: u32,
}

/// Pluggable provider returning raw JSON conforming to [`crate::NpcGrammarSchema`].
pub trait NpcMindProvider: Send + Sync {
    /// Generates a structured JSON reply for `req`.
    ///
    /// # Errors
    /// Returns [`NpcMindError`] if inference fails.
    fn generate_json(&self, req: &NpcPromptRequest) -> Result<(String, u32), NpcMindError>;
}

/// Deterministic offline structured provider usable with zero external API keys or GPU weights.
#[derive(Debug, Default, Clone, Copy)]
pub struct LocalStructuredProvider;

impl NpcMindProvider for LocalStructuredProvider {
    fn generate_json(&self, req: &NpcPromptRequest) -> Result<(String, u32), NpcMindError> {
        let lower = req.prompt.to_lowercase();
        let (intent, line) = if lower.contains("attack") || lower.contains("enemy") {
            (
                "warn",
                "Hostiles spotted on short-range radar. Raising shields.",
            )
        } else if lower.contains("trade") || lower.contains("buy") {
            ("trade", "Docking bay open. Inspecting salvage manifest.")
        } else if lower.contains("hello") || lower.contains("hi") {
            ("greet", "Clear skies, pilot. All systems nominal.")
        } else {
            ("idle", "Holding station and monitoring telemetry.")
        };
        let payload = json!({ "intent": intent, "dialogue": line }).to_string();
        let est_tokens = u32::try_from((req.prompt.len() + payload.len()) / 4)
            .unwrap_or(16)
            .max(8)
            .min(req.max_tokens.max(8));
        Ok((payload, est_tokens))
    }
}

/// Connection configuration for OpenAI-compatible local or BYOK HTTP reasoning backends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HttpMindProviderConfig {
    /// Base URL (e.g. `http://127.0.0.1:8080/v1/chat/completions`).
    pub endpoint_url: String,
    /// Model identifier.
    pub model_name: String,
    /// Per-request timeout in milliseconds.
    pub timeout_ms: u64,
}
