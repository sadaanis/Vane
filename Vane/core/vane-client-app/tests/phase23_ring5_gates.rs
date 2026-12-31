//! Phase 23 Ring 5 exit-gate tests:
//! - Spoofed guest `GlobalZIndex(i32::MAX)` is clamped strictly below `HOST_OVERLAY_Z_BASE`.
//! - `IpPrivacyMode::RelayOnly` strips direct IP socket addresses from `iroh::EndpointAddr`.
//! - `RevocationEnforcer` blocks revoked BLAKE3 hashes from signed `/v1/revocations` feeds and
//!   rejects forged signatures or sequence rollbacks.

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use bevy::prelude::*;
use ed25519_dalek::SigningKey;
use iroh::{EndpointAddr, SecretKey, TransportAddr};
use vane_client_app::{
    GuestUiElement, GuestUiLayerRegistry, HOST_OVERLAY_Z_BASE, RevocationEnforcer,
    VaneClientUiPlugin,
};
use vane_net::{IpPrivacyMode, sanitize_peer_addr_for_privacy};
use vane_protocol::{
    AssetHash, MAX_GUEST_UI_Z_ORDER, RevocationEntry, RevocationFeedPayload, RevocationReason,
    SignedRevocationFeed,
};

#[test]
fn spoofed_guest_global_z_index_clamped_below_host_overlay() {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        VaneClientUiPlugin {
            headless: true,
            startup_deep_link: None,
            open_overlay: false,
        },
    ));

    let spoofed = app
        .world_mut()
        .spawn((GuestUiElement, GlobalZIndex(i32::MAX)))
        .id();
    let neg_spoofed = app
        .world_mut()
        .spawn((GuestUiElement, GlobalZIndex(i32::MIN)))
        .id();

    app.update();

    let z_pos = app.world().get::<GlobalZIndex>(spoofed).expect("z_pos").0;
    let z_neg = app
        .world()
        .get::<GlobalZIndex>(neg_spoofed)
        .expect("z_neg")
        .0;
    assert_eq!(z_pos, MAX_GUEST_UI_Z_ORDER);
    assert_eq!(z_neg, -MAX_GUEST_UI_Z_ORDER);
    assert!(z_pos < HOST_OVERLAY_Z_BASE);

    let reg = app.world().resource::<GuestUiLayerRegistry>();
    assert_eq!(reg.clamped_attempts, 2);
}

#[test]
fn relay_only_privacy_strips_all_direct_ip_addrs() {
    let id = SecretKey::from_bytes(&[7u8; 32]).public();
    let relay_url: iroh::RelayUrl = "https://relay.vane.sadaani.com".parse().expect("relay url");
    let mut addrs = BTreeSet::new();
    addrs.insert(TransportAddr::Ip(SocketAddr::new(
        IpAddr::V4(Ipv4Addr::new(203, 0, 113, 42)),
        4433,
    )));
    addrs.insert(TransportAddr::Relay(relay_url.clone()));

    let full = EndpointAddr { id, addrs };
    let masked = sanitize_peer_addr_for_privacy(full.clone(), IpPrivacyMode::RelayOnly);
    assert_eq!(masked.id, id);
    assert!(
        masked.ip_addrs().next().is_none(),
        "RelayOnly mode must strip all direct IP socket addresses"
    );
    assert!(masked.addrs.contains(&TransportAddr::Relay(relay_url)));

    let direct = sanitize_peer_addr_for_privacy(full, IpPrivacyMode::DirectAllowed);
    assert_eq!(direct.ip_addrs().count(), 1);
}

#[test]
fn revocation_enforcer_accepts_signed_feed_and_rejects_forgery_and_rollback() {
    let signing_key = SigningKey::from_bytes(&[42u8; 32]);
    let verifying_key = signing_key.verifying_key();
    let mut enforcer = RevocationEnforcer::with_trusted_key(1, verifying_key);

    let bad_hash = AssetHash::hash_bytes(b"malicious-shader-blob");
    let feed_v2 = SignedRevocationFeed::sign(
        1,
        RevocationFeedPayload {
            sequence: 2,
            issued_at_unix: 1_700_000_002,
            entries: vec![RevocationEntry {
                hash: bad_hash,
                reason: RevocationReason::GpuTdrShader,
                revoked_at_unix: 1_700_000_002,
                note: "TDR loop".to_owned(),
            }],
        },
        &signing_key,
    )
    .expect("sign feed v2");

    let count = enforcer
        .apply_signed_feed(&feed_v2)
        .expect("accept valid v2");
    assert_eq!(count, 1);
    assert!(enforcer.is_revoked(&bad_hash));
    assert_eq!(
        enforcer.revocation_reason(&bad_hash),
        Some(RevocationReason::GpuTdrShader)
    );

    // Forged signature must be rejected.
    let mut forged = feed_v2.clone();
    forged.payload.sequence = 3;
    forged.payload.entries.clear();
    enforcer
        .apply_signed_feed(&forged)
        .expect_err("forged revocation feed must fail signature verification");
    assert!(enforcer.is_revoked(&bad_hash));

    // Sequence rollback must be rejected.
    let stale_v1 = SignedRevocationFeed::sign(
        1,
        RevocationFeedPayload {
            sequence: 1,
            issued_at_unix: 1_700_000_001,
            entries: Vec::new(),
        },
        &signing_key,
    )
    .expect("sign stale v1");
    enforcer
        .apply_signed_feed(&stale_v1)
        .expect_err("stale revocation sequence must be rejected");
    assert!(enforcer.is_revoked(&bad_hash));
    assert_eq!(enforcer.rejected_updates(), 2);
}
