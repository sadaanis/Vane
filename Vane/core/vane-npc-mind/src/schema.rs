//! Grammar-constrained JSON schema validation for Lane 2 NPC Mind outputs.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::NpcMindError;

/// Validated, structured NPC decision safe to consume on the gameplay thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NpcMindDecision {
    /// Logical NPC entity identifier.
    pub npc_id: u64,
    /// Constrained intent tag drawn from `allowed_intents`.
    pub intent: String,
    /// Sanitized dialogue line (`<= max_dialogue_chars`).
    pub dialogue: String,
    /// Estimated token cost billed against quota.
    pub tokens_used: u32,
}

/// Strict grammar schema constraining LLM/provider JSON output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NpcGrammarSchema {
    /// Whitelisted intent enum values (e.g. `["greet", "warn", "trade", "idle"]`).
    pub allowed_intents: Vec<String>,
    /// Maximum dialogue string length in Unicode chars.
    pub max_dialogue_chars: usize,
}

impl Default for NpcGrammarSchema {
    fn default() -> Self {
        Self {
            allowed_intents: vec![
                "greet".to_owned(),
                "warn".to_owned(),
                "trade".to_owned(),
                "defend".to_owned(),
                "idle".to_owned(),
            ],
            max_dialogue_chars: 280,
        }
    }
}

impl NpcGrammarSchema {
    /// Parses and validates raw JSON returned by a conversational provider.
    ///
    /// # Errors
    /// Returns [`NpcMindError::SchemaViolation`] if JSON syntax, required keys, or intent enum
    /// constraints fail.
    pub fn validate_and_parse(
        &self,
        npc_id: u64,
        raw_json: &str,
        tokens_used: u32,
    ) -> Result<NpcMindDecision, NpcMindError> {
        let val: Value = serde_json::from_str(raw_json)
            .map_err(|e| NpcMindError::SchemaViolation(format!("invalid JSON: {e}")))?;
        let obj = val
            .as_object()
            .ok_or_else(|| NpcMindError::SchemaViolation("expected JSON object".to_owned()))?;
        let intent = obj
            .get("intent")
            .and_then(Value::as_str)
            .ok_or_else(|| NpcMindError::SchemaViolation("missing string 'intent'".to_owned()))?;
        if !self.allowed_intents.iter().any(|a| a == intent) {
            return Err(NpcMindError::SchemaViolation(format!(
                "intent '{intent}' not in allowed grammar"
            )));
        }
        let dialogue = obj
            .get("dialogue")
            .and_then(Value::as_str)
            .ok_or_else(|| NpcMindError::SchemaViolation("missing string 'dialogue'".to_owned()))?;
        let truncated: String = dialogue.chars().take(self.max_dialogue_chars).collect();
        Ok(NpcMindDecision {
            npc_id,
            intent: intent.to_owned(),
            dialogue: truncated,
            tokens_used,
        })
    }
}
