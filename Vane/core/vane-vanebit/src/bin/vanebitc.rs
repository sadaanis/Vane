//! `vanebitc` CLI compiler (`check`, `lower`, `build`) for `VaneBit` (`.vbt`) scripts.

use std::fs;
use std::path::Path;

use vane_vanebit::{
    CompileTarget, check_vbt_diagnostics, compile_vbt_to_mbt, compile_vbt_with_moon,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let Some(cmd) = args.get(1).map(String::as_str) else {
        eprintln!("usage: vanebitc <check|lower|build> <script.vbt> [--client|--server]");
        std::process::exit(2);
    };
    let Some(path) = args.get(2) else {
        eprintln!("missing input .vbt file");
        std::process::exit(2);
    };
    let target = if args.iter().any(|a| a == "--server") {
        CompileTarget::Server
    } else {
        CompileTarget::Client
    };

    let src = fs::read_to_string(path)?;
    match cmd {
        "check" => {
            let diags = check_vbt_diagnostics(&src);
            if diags.is_empty() {
                println!("ok: {path}");
                Ok(())
            } else {
                for d in diags {
                    eprintln!("{path}:{}:{}: {}", d.line, d.col, d.message);
                }
                std::process::exit(1);
            }
        }
        "lower" => {
            let lowered = compile_vbt_to_mbt(&src, path, target)?;
            println!("{}", lowered.mbt_source);
            Ok(())
        }
        "build" => {
            let out_dir = Path::new(".").join(".vanebit-build");
            let artifact = compile_vbt_with_moon(&src, path, target, &out_dir)?;
            println!(
                "built {} bytes wasm in {:.1} ms (synced={} B, exports={})",
                artifact.wasm_bytes.len(),
                artifact.compile_ms,
                artifact.lowered.synced_bytes,
                artifact.lowered.exports.len()
            );
            Ok(())
        }
        other => {
            eprintln!("unknown subcommand: {other}");
            std::process::exit(2);
        }
    }
}
