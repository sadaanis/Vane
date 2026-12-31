//! Standalone Multi-Platform Exporter CLI (`vane-export-cli`, Phases 35 & 45).
//!
//! Emits reproducible standalone packaging manifests for Windows, Linux, Android (`GameActivity`),
//! Web (`WebGPU`/`WebGL2 < 5 MB Brotli`), iOS (zero-JIT Metal Xcode), and partner console packs,
//! with optional Native Rust Crate Escape Hatch wiring.

use std::env;
use std::process::ExitCode;

use vane_pal::{
    ExportPlatform, NativeRustEscapeHatch, default_graphics_api, requires_static_no_jit,
    steamworks_compiled,
};

fn parse_target(s: &str) -> Option<ExportPlatform> {
    match s.to_ascii_lowercase().as_str() {
        "windows" | "win" => Some(ExportPlatform::Windows),
        "linux" => Some(ExportPlatform::Linux),
        "android" => Some(ExportPlatform::Android),
        "web" | "wasm" => Some(ExportPlatform::Web),
        "ios" => Some(ExportPlatform::Ios),
        "console" => Some(ExportPlatform::ExternalConsolePack),
        _ => None,
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    let mut target = ExportPlatform::Linux;
    let mut app_name = "VaneStandaloneGame".to_owned();
    let mut escape_hatch: Option<NativeRustEscapeHatch> = None;

    let mut i = 1_usize;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => {
                println!(
                    "vane-export-cli --target <windows|linux|android|web|ios|console> [--name <app>] [--escape-hatch <crate_name>]"
                );
                return ExitCode::SUCCESS;
            }
            "--target" => {
                if let Some(val) = args.get(i + 1) {
                    if let Some(parsed) = parse_target(val) {
                        target = parsed;
                        i += 1;
                    } else {
                        eprintln!("Unknown export target: {val}");
                        return ExitCode::FAILURE;
                    }
                }
            }
            "--name" => {
                if let Some(val) = args.get(i + 1) {
                    app_name.clone_from(val);
                    i += 1;
                }
            }
            "--escape-hatch" => {
                if let Some(val) = args.get(i + 1) {
                    escape_hatch = Some(NativeRustEscapeHatch {
                        crate_name: val.clone(),
                        crate_path: format!("native/{val}"),
                        custom_render_plugin: None,
                    });
                    i += 1;
                }
            }
            _ => {}
        }
        i += 1;
    }

    let manifest = serde_json::json!({
        "app_name": app_name,
        "target": format!("{target:?}"),
        "graphics_api": format!("{:?}", default_graphics_api(target)),
        "zero_jit_static_aot": requires_static_no_jit(target),
        "steamworks_linked": steamworks_compiled(),
        "escape_hatch": escape_hatch,
        "standalone_launcher_required": false,
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&manifest).unwrap_or_default()
    );
    ExitCode::SUCCESS
}
