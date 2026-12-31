//! `"Why?"` Causal Debugger (`vane-causal-debug`, Phase 38).
//!
//! Records deterministic causal edges explaining *which* script, physics contact, or event changed
//! an entity property on a specific simulation tick.

use serde::{Deserialize, Serialize};

/// Single recorded state-mutation event linked to its upstream cause.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CausalEvent {
    /// Monotonic event sequence ID.
    pub event_id: u64,
    /// Optional upstream causal event ID.
    pub caused_by: Option<u64>,
    /// Fixed simulation tick.
    pub tick: u32,
    /// Target entity ID.
    pub entity_id: u64,
    /// Mutated property name (e.g. `"hp"`, `"velocity.y"`).
    pub property: String,
    /// Human-readable source label (e.g. `"missile_hit"`, `"player.vbt:42"`).
    pub source_label: String,
}

/// Append-only causal provenance ring enabling instant `"Why did this happen?"` walks.
#[derive(Debug, Default)]
pub struct CausalTraceLog {
    events: Vec<CausalEvent>,
    next_id: u64,
}

impl CausalTraceLog {
    /// Records one mutation event and returns its assigned `event_id`.
    pub fn record(
        &mut self,
        caused_by: Option<u64>,
        tick: u32,
        entity_id: u64,
        property: impl Into<String>,
        source_label: impl Into<String>,
    ) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        self.events.push(CausalEvent {
            event_id: id,
            caused_by,
            tick,
            entity_id,
            property: property.into(),
            source_label: source_label.into(),
        });
        id
    }

    /// Walks backwards from `event_id` returning the full causal chain root-first.
    pub fn explain_chain(&self, mut event_id: u64) -> Vec<&CausalEvent> {
        let mut chain = Vec::new();
        while let Some(ev) = self.events.iter().find(|e| e.event_id == event_id) {
            chain.push(ev);
            match ev.caused_by {
                Some(parent) if parent != event_id => event_id = parent,
                _ => break,
            }
        }
        chain.reverse();
        chain
    }
}
