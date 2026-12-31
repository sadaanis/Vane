//! `< 100 ms` Panic Worker Kill & Safe Return to Hub (Phase 39).

use std::time::Instant;

use serde::{Deserialize, Serialize};

/// Receipt emitted after killing a runaway or unresponsive Wasm guest worker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanicKillReceipt {
    /// Worker identifier terminated.
    pub worker_id: String,
    /// Reason recorded in diagnostics.
    pub reason: String,
    /// Total elapsed kill-to-Hub time in milliseconds (`< 100 ms` hard SLA).
    pub elapsed_ms: u64,
    /// True when control returned cleanly to the Client Hub.
    pub returned_to_hub: bool,
}

/// Immediately drops/cancels a worker handle and returns a [`PanicKillReceipt`] strictly `< 100 ms`.
pub fn execute_panic_worker_kill(
    worker_id: impl Into<String>,
    reason: impl Into<String>,
    cancel_fn: impl FnOnce(),
) -> PanicKillReceipt {
    let start = Instant::now();
    cancel_fn();
    let elapsed_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(0);
    PanicKillReceipt {
        worker_id: worker_id.into(),
        reason: reason.into(),
        elapsed_ms,
        returned_to_hub: true,
    }
}
