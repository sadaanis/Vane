//! Bounded off-tick async queue enforcing hard concurrency and token-bucket quotas so Lane 2
//! prompt floods NEVER stall the 60 Hz simulation loop.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use crate::NpcMindError;
use crate::provider::{NpcMindProvider, NpcPromptRequest};
use crate::schema::{NpcGrammarSchema, NpcMindDecision};

/// Hard rate, concurrency, and token quota ceilings for Lane 2 NPC reasoning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NpcQuotaConfig {
    /// Maximum concurrent in-flight reasoning jobs.
    pub max_in_flight: usize,
    /// Maximum requests accepted per refill window.
    pub max_requests_per_window: u32,
    /// Maximum estimated tokens allowed per refill window.
    pub max_tokens_per_window: u32,
}

impl Default for NpcQuotaConfig {
    fn default() -> Self {
        Self {
            max_in_flight: 8,
            max_requests_per_window: 16,
            max_tokens_per_window: 2_048,
        }
    }
}

/// Non-blocking handle connecting the 60 Hz simulation tick to background Lane 2 NPC reasoning.
pub struct AsyncNpcMindQueue {
    quota: NpcQuotaConfig,
    schema: NpcGrammarSchema,
    provider: Arc<dyn NpcMindProvider>,
    requests_remaining: u32,
    tokens_remaining: u32,
    in_flight: Arc<Mutex<usize>>,
    completed: Arc<Mutex<VecDeque<Result<NpcMindDecision, NpcMindError>>>>,
    quota_rejections: u64,
}

impl AsyncNpcMindQueue {
    /// Constructs a new bounded off-tick queue backed by `provider`.
    pub fn new(
        quota: NpcQuotaConfig,
        schema: NpcGrammarSchema,
        provider: Arc<dyn NpcMindProvider>,
    ) -> Self {
        Self {
            quota,
            schema,
            provider,
            requests_remaining: quota.max_requests_per_window,
            tokens_remaining: quota.max_tokens_per_window,
            in_flight: Arc::new(Mutex::new(0)),
            completed: Arc::new(Mutex::new(VecDeque::new())),
            quota_rejections: 0,
        }
    }

    /// Resets the window token & request quota budget.
    pub fn refill_window(&mut self) {
        self.requests_remaining = self.quota.max_requests_per_window;
        self.tokens_remaining = self.quota.max_tokens_per_window;
    }

    /// Non-blocking enqueue strictly enforcing concurrency, request, and token quotas.
    ///
    /// # Errors
    /// Returns [`NpcMindError::QuotaExceeded`] immediately if any quota ceiling is reached.
    pub fn try_enqueue(&mut self, req: NpcPromptRequest) -> Result<(), NpcMindError> {
        let mut inflight = self
            .in_flight
            .lock()
            .map_err(|_| NpcMindError::Provider("lock poisoned".to_owned()))?;
        if *inflight >= self.quota.max_in_flight
            || self.requests_remaining == 0
            || self.tokens_remaining < req.max_tokens
        {
            self.quota_rejections += 1;
            return Err(NpcMindError::QuotaExceeded);
        }
        *inflight += 1;
        drop(inflight);
        self.requests_remaining -= 1;
        self.tokens_remaining -= req.max_tokens;

        let provider = Arc::clone(&self.provider);
        let schema = self.schema.clone();
        let in_flight_ref = Arc::clone(&self.in_flight);
        let completed_ref = Arc::clone(&self.completed);

        std::thread::spawn(move || {
            let outcome = provider
                .generate_json(&req)
                .and_then(|(raw, tokens)| schema.validate_and_parse(req.npc_id, &raw, tokens));
            if let Ok(mut q) = completed_ref.lock() {
                q.push_back(outcome);
            }
            if let Ok(mut c) = in_flight_ref.lock() {
                *c = c.saturating_sub(1);
            }
        });
        Ok(())
    }

    /// Non-blocking drain of completed validated decisions on the main 60 Hz tick.
    pub fn poll_completed(&self) -> Vec<Result<NpcMindDecision, NpcMindError>> {
        let Ok(mut q) = self.completed.lock() else {
            return Vec::new();
        };
        q.drain(..).collect()
    }

    /// Remaining request count in current window.
    pub const fn requests_remaining(&self) -> u32 {
        self.requests_remaining
    }

    /// Total prompt flood requests cleanly rejected by quota enforcement.
    pub const fn quota_rejections(&self) -> u64 {
        self.quota_rejections
    }
}
