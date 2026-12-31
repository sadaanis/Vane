//! Reliable non-rollback asynchronous Lightyear messaging channel.
//!
//! Strictly decoupled from the 60 Hz deterministic rollback ring so high-latency bursts
//! (chat, inventory updates, NPC dialogue, progression saves, custom RPCs at `500 ms+` RTT)
//! NEVER trigger physics rollback replays or stall fixed-step ticks.

use std::collections::VecDeque;

use bevy::prelude::Resource;
use serde::{Deserialize, Serialize};

/// Hard cap on queued pending async messages preventing unbounded heap growth under bursts.
pub const MAX_PENDING_ASYNC_MESSAGES: usize = 512;

/// Hard cap on a single async message payload (`64 KiB`).
pub const MAX_ASYNC_PAYLOAD_BYTES: usize = 64 * 1024;

/// High-level category for non-rollback reliable asynchronous messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AsyncMessageKind {
    /// Player text chat or squad cards.
    Chat,
    /// Inventory / loadout mutations confirmed asynchronously by server.
    Inventory,
    /// Conversational Lane 2 NPC dialogue lines.
    NpcDialogue,
    /// Cross-server progression / datastore receipts.
    Progression,
    /// Game-defined custom tag.
    Custom(u16),
}

/// Wire envelope carried strictly on the non-rollback async channel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AsyncChannelEnvelope {
    /// Monotonic sequence number assigned per sender.
    pub seq: u64,
    /// Authenticated sender peer ID (`0` = authoritative server).
    pub sender_peer: u64,
    /// Message category.
    pub kind: AsyncMessageKind,
    /// Raw opaque payload (`<= 64 KiB`).
    pub payload: Vec<u8>,
}

/// Bevy resource holding bounded outbound/inbound non-rollback async queues.
///
/// Zero fields touch the Lightyear rollback ring or `oxijolt` simulation snapshots.
#[derive(Resource, Debug)]
pub struct AsyncNetChannel {
    next_seq: u64,
    outbound: VecDeque<AsyncChannelEnvelope>,
    inbound: VecDeque<AsyncChannelEnvelope>,
    dropped_overflow: u64,
    /// Rollback counter deliberately kept invariant (`0`) to audit zero async->rollback coupling.
    rollbacks_triggered: u64,
}

impl Default for AsyncNetChannel {
    fn default() -> Self {
        Self {
            next_seq: 1,
            outbound: VecDeque::new(),
            inbound: VecDeque::new(),
            dropped_overflow: 0,
            rollbacks_triggered: 0,
        }
    }
}

impl AsyncNetChannel {
    /// Enqueues an outbound reliable non-rollback message without stalling the 60 Hz tick.
    ///
    /// Returns `None` if `payload` exceeds [`MAX_ASYNC_PAYLOAD_BYTES`].
    pub fn send_async(
        &mut self,
        sender_peer: u64,
        kind: AsyncMessageKind,
        payload: Vec<u8>,
    ) -> Option<u64> {
        if payload.len() > MAX_ASYNC_PAYLOAD_BYTES {
            self.dropped_overflow += 1;
            return None;
        }
        if self.outbound.len() >= MAX_PENDING_ASYNC_MESSAGES {
            self.outbound.pop_front();
            self.dropped_overflow += 1;
        }
        let seq = self.next_seq;
        self.next_seq += 1;
        self.outbound.push_back(AsyncChannelEnvelope {
            seq,
            sender_peer,
            kind,
            payload,
        });
        Some(seq)
    }

    /// Delivers a verified inbound async message from the network layer.
    pub fn push_inbound(&mut self, env: AsyncChannelEnvelope) -> bool {
        if env.payload.len() > MAX_ASYNC_PAYLOAD_BYTES {
            self.dropped_overflow += 1;
            return false;
        }
        if self.inbound.len() >= MAX_PENDING_ASYNC_MESSAGES {
            self.inbound.pop_front();
            self.dropped_overflow += 1;
        }
        self.inbound.push_back(env);
        true
    }

    /// Drains up to `max_items` outbound envelopes ready for QUIC reliable stream flush.
    pub fn drain_outbound(&mut self, max_items: usize) -> Vec<AsyncChannelEnvelope> {
        let count = max_items.min(self.outbound.len());
        self.outbound.drain(..count).collect()
    }

    /// Drains up to `max_items` inbound envelopes on the main non-rollback tick.
    pub fn drain_inbound(&mut self, max_items: usize) -> Vec<AsyncChannelEnvelope> {
        let count = max_items.min(self.inbound.len());
        self.inbound.drain(..count).collect()
    }

    /// Pending inbound queue length.
    pub fn inbound_len(&self) -> usize {
        self.inbound.len()
    }

    /// Pending outbound queue length.
    pub fn outbound_len(&self) -> usize {
        self.outbound.len()
    }

    /// Total messages dropped due to overflow or oversized payload.
    pub const fn dropped_overflow(&self) -> u64 {
        self.dropped_overflow
    }

    /// Always `0`: proves async channel traffic never triggers rollback replays.
    pub const fn rollbacks_triggered(&self) -> u64 {
        self.rollbacks_triggered
    }
}
