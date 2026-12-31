//! End-to-end VaneBit compiler driver invoking the installed MoonBit 1.0 toolchain
//! (`moon build --target wasm`).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use crate::VaneBitError;
use crate::lexer::VbtDiagnostic;
use crate::lower::{CompileTarget, LoweredModule, lower_to_moonbit};
use crate::parser::parse_vbt;

/// Compiled Wasm artifact + lowered MoonBit source + bidirectional source map.
#[derive(Debug, Clone)]
pub struct MoonBuildArtifact {
    /// Lowered MoonBit module, exports, signals, and source map.
    pub lowered: LoweredModule,
    /// Raw WebAssembly bytes produced by `moon build --target wasm`.
    pub wasm_bytes: Vec<u8>,
    /// BLAKE3 digest of `wasm_bytes`.
    pub wasm_blake3: [u8; 32],
    /// Total compile wall time in milliseconds.
    pub compile_ms: f64,
}

/// Parses and lowers a `.vbt` source string into deterministic MoonBit 1.0 without invoking `moon`.
///
/// # Errors
/// Returns [`VaneBitError::Diagnostics`] or [`VaneBitError::Lower`] on syntax or target violations.
pub fn compile_vbt_to_mbt(
    source: &str,
    filename: &str,
    target: CompileTarget,
) -> Result<LoweredModule, VaneBitError> {
    let (program, diags) = parse_vbt(source);
    let has_errors = diags.iter().any(|d| d.severity == 1);
    if has_errors {
        return Err(VaneBitError::Diagnostics(diags));
    }
    lower_to_moonbit(&program, filename, target).map_err(VaneBitError::Lower)
}

/// Locates the `moon` CLI executable (`PATH` or `$HOME/.moon/bin/moon`).
pub fn find_moon_binary() -> Option<PathBuf> {
    if let Ok(output) = Command::new("which").arg("moon").output()
        && output.status.success()
    {
        let p = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        if !p.is_empty() {
            return Some(PathBuf::from(p));
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let candidate = PathBuf::from(home).join(".moon").join("bin").join("moon");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Parses, lowers, and compiles a `.vbt` script all the way to `.wasm` via MoonBit 1.0.
///
/// # Errors
/// Returns [`VaneBitError`] on parse errors, target violations, missing `moon`, or `moon` failure.
pub fn compile_vbt_with_moon(
    source: &str,
    filename: &str,
    target: CompileTarget,
    work_dir: &Path,
) -> Result<MoonBuildArtifact, VaneBitError> {
    let start = Instant::now();
    let lowered = compile_vbt_to_mbt(source, filename, target)?;

    let moon_bin = find_moon_binary().ok_or_else(|| {
        VaneBitError::Toolchain("moon binary not found in PATH or ~/.moon/bin".to_owned())
    })?;

    let src_dir = work_dir.join("src");
    fs::create_dir_all(&src_dir).map_err(|e| VaneBitError::Io(format!("create src dir: {e}")))?;

    fs::write(
        work_dir.join("moon.mod"),
        "name = \"vane/script\"\npreferred_target = \"wasm\"\n",
    )
    .map_err(|e| VaneBitError::Io(format!("write moon.mod: {e}")))?;

    fs::write(
        src_dir.join("moon.pkg"),
        "warnings = \"-2-15-44\"\n\npkgtype(kind: \"foreign_library\")\n\noptions(\n  link: {\n    \"wasm\": {\n      \"export-memory-name\": \"memory\",\n      \"heap-start-address\": 16,\n    },\n  },\n)\n",
    )
    .map_err(|e| VaneBitError::Io(format!("write src/moon.pkg: {e}")))?;

    let mbt_name = Path::new(filename)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("script");
    fs::write(src_dir.join(format!("{mbt_name}.mbt")), &lowered.mbt_source)
        .map_err(|e| VaneBitError::Io(format!("write lowered .mbt: {e}")))?;

    fs::write(
        src_dir.join(format!("{mbt_name}.vbt.map.json")),
        lowered.source_map.to_sourcemap_v3_json(),
    )
    .map_err(|e| VaneBitError::Io(format!("write sourcemap: {e}")))?;

    let output = Command::new(&moon_bin)
        .args(["build", "--target", "wasm"])
        .current_dir(work_dir)
        .output()
        .map_err(|e| VaneBitError::Toolchain(format!("invoke moon build: {e}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(VaneBitError::Toolchain(format!(
            "moon build failed ({}): {stdout}{stderr}",
            output.status
        )));
    }

    let wasm_path = find_built_wasm(&work_dir.join("_build")).ok_or_else(|| {
        VaneBitError::Toolchain("no .wasm artifact produced under _build".to_owned())
    })?;
    let wasm_bytes =
        fs::read(&wasm_path).map_err(|e| VaneBitError::Io(format!("read wasm output: {e}")))?;
    let wasm_blake3 = *blake3::hash(&wasm_bytes).as_bytes();
    let compile_ms = start.elapsed().as_secs_f64() * 1000.0;

    Ok(MoonBuildArtifact {
        lowered,
        wasm_bytes,
        wasm_blake3,
        compile_ms,
    })
}

fn find_built_wasm(dir: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            if let Some(found) = find_built_wasm(&p) {
                return Some(found);
            }
        } else if p.extension().and_then(|e| e.to_str()) == Some("wasm") {
            return Some(p);
        }
    }
    None
}

/// Validates a `.vbt` document and returns diagnostics without lowering.
pub fn check_vbt_diagnostics(source: &str) -> Vec<VbtDiagnostic> {
    parse_vbt(source).1
}
