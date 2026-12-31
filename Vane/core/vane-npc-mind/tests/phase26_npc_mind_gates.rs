//! Phase 26 Lane 2 exit-gate tests for `AsyncNpcMindQueue` quotas and grammar validation.

use std::sync::Arc;
use std::time::{Duration, Instant};

use vane_npc_mind::{
    AsyncNpcMindQueue, LocalStructuredProvider, NpcGrammarSchema, NpcMindError, NpcPromptRequest,
    NpcQuotaConfig,
};

#[test]
fn prompt_flood_hits_quota_cleanly_with_zero_60hz_stall_and_validates_schema() {
    let schema = NpcGrammarSchema::default();
    let bad = schema.validate_and_parse(1, "{\"intent\":\"hack_host\",\"dialogue\":\"nope\"}", 10);
    assert!(matches!(bad, Err(NpcMindError::SchemaViolation(_))));
    let corrupt = schema.validate_and_parse(1, "not json", 10);
    assert!(matches!(corrupt, Err(NpcMindError::SchemaViolation(_))));

    let quota = NpcQuotaConfig {
        max_in_flight: 4,
        max_requests_per_window: 8,
        max_tokens_per_window: 1024,
    };
    let mut queue = AsyncNpcMindQueue::new(quota, schema, Arc::new(LocalStructuredProvider));

    let t0 = Instant::now();
    let mut accepted = 0usize;
    let mut rejected = 0usize;
    for i in 0..200_u64 {
        let res = queue.try_enqueue(NpcPromptRequest {
            npc_id: i,
            prompt: "enemy ahead, raise shields!".to_owned(),
            max_tokens: 64,
        });
        match res {
            Ok(()) => accepted += 1,
            Err(NpcMindError::QuotaExceeded) => rejected += 1,
            Err(other) => panic!("unexpected error: {other:?}"),
        }
    }
    let flood_ms = t0.elapsed().as_secs_f64() * 1000.0;
    assert!((1..=8).contains(&accepted));
    assert!(rejected >= 192);
    assert_eq!(
        usize::try_from(queue.quota_rejections()).expect("fit"),
        rejected
    );
    assert!(
        flood_ms < 16.0,
        "200-request prompt flood stalled tick thread: {flood_ms:.2} ms"
    );

    let deadline = Instant::now() + Duration::from_secs(2);
    let mut decisions = Vec::new();
    while decisions.len() < accepted && Instant::now() < deadline {
        for item in queue.poll_completed() {
            decisions.push(item.expect("valid schema decision"));
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(decisions.len(), accepted);
    assert!(decisions.iter().all(|d| d.intent == "warn"));
}
