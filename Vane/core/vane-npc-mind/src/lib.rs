//! Lane 2 off-tick asynchronous conversational NPC reasoning (`vane:npc-mind@0.5.0`).

pub mod provider;
pub mod queue;
pub mod schema;

use thiserror::Error;

pub use provider::{
    HttpMindProviderConfig, LocalStructuredProvider, NpcMindProvider, NpcPromptRequest,
};
pub use queue::{AsyncNpcMindQueue, NpcQuotaConfig};
pub use schema::{NpcGrammarSchema, NpcMindDecision};

/// Errors produced by Lane 2 NPC reasoning, schema enforcement, or quotas.
#[derive(Debug, Error)]
pub enum NpcMindError {
    /// Rate, concurrency, or token budget exhausted (prevents 60 Hz tick starvation).
    #[error("npc-mind quota exceeded")]
    QuotaExceeded,
    /// Provider output violated grammar-constrained JSON schema.
    #[error("npc-mind schema violation: {0}")]
    SchemaViolation(String),
    /// Provider transport or execution error.
    #[error("npc-mind provider error: {0}")]
    Provider(String),
}
