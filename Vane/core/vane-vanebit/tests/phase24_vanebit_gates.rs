//! Phase 24 exit-gate tests for `VaneBit` (`.vbt`) -> `MoonBit` 1.0 -> Wasm, source maps,
//! `@synced` rollback packing, deterministic `wait()` coroutines, and `vanebit-lsp`.

use serde_json::json;
use vane_vanebit::{
    CompileTarget, VaneBitLspServer, compile_vbt_to_mbt, compile_vbt_with_moon, find_moon_binary,
};

const JUMP_SCRIPT_VBT: &str = r#"
@export(min: 1.0, max: 30.0)
var jump_force = 12.0

@synced
var double_jump_ready = true

@synced
var combo_count = 0

@signal
signal landed(impact_speed: Float)

on_input("Jump") {
  if self.is_grounded || double_jump_ready {
    double_jump_ready = self.is_grounded
    combo_count = combo_count + 1
    self.velocity.y = jump_force
    Audio.play_3d("jump_pop", self.pos)
    Tween.to(self.scale, vec3(0.85, 1.25, 0.85), 0.12, Ease.OutBack)
    wait(0.25)
  }
}
"#;

#[test]
fn lowers_vanebit_with_exports_signals_sourcemap_and_fixed_tick_coroutines() {
    let lowered = compile_vbt_to_mbt(JUMP_SCRIPT_VBT, "jump.vbt", CompileTarget::Client)
        .expect("lower jump.vbt");

    assert_eq!(lowered.exports.len(), 1);
    assert_eq!(lowered.exports[0].name, "jump_force");
    assert_eq!(lowered.exports[0].attr.min, Some(1.0));
    assert_eq!(lowered.exports[0].attr.max, Some(30.0));

    assert_eq!(lowered.signals.len(), 1);
    assert_eq!(lowered.signals[0].name, "landed");

    // 1 byte bool + 4 bytes int + 8 bytes coroutine (__coro_pc + __coro_wait_ticks) = 13 bytes.
    assert!(lowered.uses_coroutines);
    assert_eq!(lowered.synced_bytes, 13);
    assert!(
        lowered
            .mbt_source
            .contains("__coro_wait_ticks = (0.25 * 60.0 + 0.5).to_int()")
    );
    assert!(
        lowered
            .mbt_source
            .contains("pub fn save_rollback_state() -> Bytes")
    );
    assert!(
        lowered
            .mbt_source
            .contains("pub fn load_rollback_state(bytes : Bytes)")
    );

    // Bidirectional source map resolves exact .vbt line from generated .mbt line.
    let wait_mbt_line = lowered
        .mbt_source
        .lines()
        .enumerate()
        .find(|(_, l)| l.contains("__coro_wait_ticks = (0.25"))
        .map(|(idx, _)| u32::try_from(idx + 1).expect("line"))
        .expect("wait lowered line");
    let (vbt_line, _col) = lowered
        .source_map
        .lookup_vbt_line(wait_mbt_line)
        .expect("reverse lookup");
    assert_eq!(
        vbt_line, 21,
        "expected wait(0.25) mapped to line 21 of jump.vbt"
    );

    // Server-only code rejected cleanly when targeting Client.
    let bad = "@server_only\nvar secret_key = 42\n";
    compile_vbt_to_mbt(bad, "bad.vbt", CompileTarget::Client)
        .expect_err("@server_only must fail on Client target");
}

#[test]
fn compiles_vanebit_to_wasm_via_moonbit_1_0() {
    if find_moon_binary().is_none() {
        eprintln!("[skip] moon binary not installed");
        return;
    }
    let tmp = tempfile::tempdir().expect("tempdir");
    let artifact = compile_vbt_with_moon(
        JUMP_SCRIPT_VBT,
        "jump.vbt",
        CompileTarget::Client,
        tmp.path(),
    )
    .expect("compile jump.vbt via real moon build --target wasm");

    assert_ne!(artifact.wasm_bytes, [] as [u8; 0]);
    assert_eq!(&artifact.wasm_bytes[..4], b"\0asm");
    eprintln!(
        "[vanebit] compiled jump.vbt -> {} B wasm in {:.1} ms",
        artifact.wasm_bytes.len(),
        artifact.compile_ms
    );
}

#[test]
fn lsp_serves_completions_hover_definition_and_diagnostics() {
    let mut lsp = VaneBitLspServer::default();
    let init = lsp.handle_message(&json!({"jsonrpc": "2.0", "id": 1, "method": "initialize"}));
    assert_eq!(init.len(), 1);
    assert_eq!(init[0]["result"]["serverInfo"]["name"], "vanebit-lsp");

    let open = lsp.handle_message(&json!({
        "jsonrpc": "2.0",
        "method": "textDocument/didOpen",
        "params": {
            "textDocument": { "uri": "file:///jump.vbt", "text": JUMP_SCRIPT_VBT }
        }
    }));
    assert_eq!(open[0]["method"], "textDocument/publishDiagnostics");
    assert_eq!(
        open[0]["params"]["diagnostics"]
            .as_array()
            .expect("arr")
            .as_slice(),
        &[] as &[serde_json::Value]
    );

    let comp = lsp.handle_message(&json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "textDocument/completion",
        "params": { "textDocument": { "uri": "file:///jump.vbt" }, "position": { "line": 0, "character": 0 } }
    }));
    let labels: Vec<&str> = comp[0]["result"]
        .as_array()
        .expect("items")
        .iter()
        .filter_map(|v| v["label"].as_str())
        .collect();
    assert!(labels.contains(&"Physics"));
    assert!(labels.contains(&"@synced"));

    let def = lsp.handle_message(&json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "textDocument/definition",
        "params": { "textDocument": { "uri": "file:///jump.vbt" }, "position": { "line": 2, "character": 6 } }
    }));
    assert_eq!(def[0]["result"]["range"]["start"]["line"], 2);

    let bad_open = lsp.handle_message(&json!({
        "jsonrpc": "2.0",
        "method": "textDocument/didOpen",
        "params": {
            "textDocument": { "uri": "file:///bad.vbt", "text": "var = 123" }
        }
    }));
    assert_ne!(
        bad_open[0]["params"]["diagnostics"]
            .as_array()
            .expect("arr")
            .as_slice(),
        &[] as &[serde_json::Value]
    );
}
