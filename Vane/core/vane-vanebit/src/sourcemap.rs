//! Bidirectional 1:1 source map linking generated MoonBit 1.0 (`.mbt`) lines back to exact
//! VaneBit (`.vbt`) lines/columns for DWARF debugging and LSP diagnostics.

use serde::{Deserialize, Serialize};

/// Single statement/expression source mapping entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceMapEntry {
    /// 1-based line in original `.vbt` file.
    pub vbt_line: u32,
    /// 1-based column in original `.vbt` file.
    pub vbt_col: u32,
    /// 1-based line in lowered `.mbt` file.
    pub mbt_line: u32,
    /// 1-based column in lowered `.mbt` file.
    pub mbt_col: u32,
}

/// Complete bidirectional source map emitted by `vanebitc`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VbtSourceMap {
    /// Original `.vbt` filename.
    pub source_file: String,
    /// Generated `.mbt` filename.
    pub generated_file: String,
    /// Ordered mapping entries.
    pub entries: Vec<SourceMapEntry>,
}

impl VbtSourceMap {
    /// Creates an empty source map between `source_file` and `generated_file`.
    pub fn new(source_file: impl Into<String>, generated_file: impl Into<String>) -> Self {
        Self {
            source_file: source_file.into(),
            generated_file: generated_file.into(),
            entries: Vec::new(),
        }
    }

    /// Records a mapping from `(vbt_line, vbt_col)` to `(mbt_line, mbt_col)`.
    pub fn record(&mut self, vbt_line: u32, vbt_col: u32, mbt_line: u32, mbt_col: u32) {
        self.entries.push(SourceMapEntry {
            vbt_line,
            vbt_col,
            mbt_line,
            mbt_col,
        });
    }

    /// Resolves a MoonBit line (e.g. from a Wasmtime DWARF backtrace) back to `(vbt_line, vbt_col)`.
    pub fn lookup_vbt_line(&self, mbt_line: u32) -> Option<(u32, u32)> {
        self.entries
            .iter()
            .filter(|e| e.mbt_line <= mbt_line)
            .max_by_key(|e| e.mbt_line)
            .map(|e| (e.vbt_line, e.vbt_col))
    }

    /// Resolves a VaneBit breakpoint line to its generated MoonBit line.
    pub fn lookup_mbt_line(&self, vbt_line: u32) -> Option<u32> {
        self.entries
            .iter()
            .find(|e| e.vbt_line >= vbt_line)
            .map(|e| e.mbt_line)
    }

    /// Emits a compact Source Map v3 JSON document.
    pub fn to_sourcemap_v3_json(&self) -> String {
        let mappings = serde_json::to_string(&self.entries).unwrap_or_else(|_| "[]".to_owned());
        format!(
            "{{\"version\":3,\"file\":{},\"sources\":[{}],\"vaneEntries\":{mappings}}}",
            serde_json::to_string(&self.generated_file).unwrap_or_else(|_| "\"\"".to_owned()),
            serde_json::to_string(&self.source_file).unwrap_or_else(|_| "\"\"".to_owned()),
        )
    }
}
