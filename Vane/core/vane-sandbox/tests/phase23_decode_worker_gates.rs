//! Phase 23 Ring 4 disposable OS-jailed Asset Decode Worker exit-gate tests:
//! - Genuine `<= 50 KiB` Zstd decompression bomb expanding to `>= 256 MiB` is aborted cleanly
//!   inside the isolated child worker with zero host memory impact.
//! - Subsequent valid Zstd & GLB header decodes succeed cleanly.

use std::io::Write;
use std::path::Path;

use vane_sandbox::{AssetDecodeKind, DecodeAssetReq, JailedDecodeWorker, SandboxError};

#[test]
fn zstd_bomb_is_aborted_inside_jailed_decode_worker() {
    let worker_bin = Path::new(env!("CARGO_BIN_EXE_vane_sandbox_worker_probe"));

    // Build a genuine 256 MiB stream of zeros compressed by Zstd into ~10 KiB.
    let mut bomb = Vec::new();
    {
        let mut enc = zstd::stream::Encoder::new(&mut bomb, 3).expect("zstd enc");
        let zeros = vec![0u8; 1024 * 1024];
        for _ in 0..256 {
            enc.write_all(&zeros).expect("write zeros");
        }
        enc.finish().expect("finish zstd bomb");
    }
    assert!(
        bomb.len() < 50 * 1024,
        "test fixture bomb should be < 50 KiB, got {} B",
        bomb.len()
    );

    let err = JailedDecodeWorker::decode_isolated(
        worker_bin,
        &DecodeAssetReq {
            kind: AssetDecodeKind::ZstdBlob,
            payload: bomb,
            max_output_bytes: 16 * 1024 * 1024,
            max_expansion_ratio: 100,
        },
    )
    .expect_err("zstd bomb must be aborted by jailed decode worker");

    assert!(
        matches!(err, SandboxError::DecodeRejected(ref m) if m.contains("DecompressionBomb")),
        "expected DecompressionBomb rejection, got {err:?}"
    );

    // Valid small Zstd payload decodes cleanly in a fresh disposable worker.
    let sample = b"project-vane-ring4-decode-ok";
    let packed = zstd::stream::encode_all(sample.as_slice(), 1).expect("encode valid zstd");
    let decoded = JailedDecodeWorker::decode_isolated(
        worker_bin,
        &DecodeAssetReq {
            kind: AssetDecodeKind::ZstdBlob,
            payload: packed,
            max_output_bytes: 1024 * 1024,
            max_expansion_ratio: 100,
        },
    )
    .expect("valid zstd decode must succeed");
    assert_eq!(decoded, sample);

    // Valid GLB v2 header passes; malformed magic is rejected cleanly.
    let mut glb = vec![0u8; 24];
    glb[0..4].copy_from_slice(b"glTF");
    glb[4..8].copy_from_slice(&2_u32.to_le_bytes());
    glb[8..12].copy_from_slice(&24_u32.to_le_bytes());
    JailedDecodeWorker::decode_isolated(
        worker_bin,
        &DecodeAssetReq {
            kind: AssetDecodeKind::GlbHeader,
            payload: glb,
            max_output_bytes: 1024 * 1024,
            max_expansion_ratio: 100,
        },
    )
    .expect("valid glb header must pass");

    let bad_glb = b"NOT_A_GLB_HEADER_1234567".to_vec();
    let glb_err = JailedDecodeWorker::decode_isolated(
        worker_bin,
        &DecodeAssetReq {
            kind: AssetDecodeKind::GlbHeader,
            payload: bad_glb,
            max_output_bytes: 1024 * 1024,
            max_expansion_ratio: 100,
        },
    )
    .expect_err("bad glb header must be rejected");
    assert!(matches!(glb_err, SandboxError::DecodeRejected(_)));
}
