//! Source-mapped DWARF breakpoint mapper & sub-500 ms `VaneBit` (`.vbt`) hot-reload bridge
//! for `CodeLLDB` and Vane VANTAGE inline debugging.

use std::path::Path;
use std::time::Instant;

use bevy::prelude::Resource;
use vane_vanebit::{CompileTarget, MoonBuildArtifact, VbtSourceMap, compile_vbt_with_moon};

/// Maps `.vbt` breakpoint lines <-> lowered `.mbt` lines for `CodeLLDB` / inline debugging.
#[derive(Resource, Debug, Default)]
pub struct VbtBreakpointMapper {
    source_map: Option<VbtSourceMap>,
    /// Last hot-reload compile time in milliseconds (target `< 500 ms`).
    pub last_hot_reload_ms: f64,
}

impl VbtBreakpointMapper {
    /// Installs the latest [`VbtSourceMap`] emitted by `vanebitc`.
    pub fn set_source_map(&mut self, sm: VbtSourceMap) {
        self.source_map = Some(sm);
    }

    /// Translates a `.vbt` breakpoint line into the corresponding lowered `.mbt` line.
    pub fn vbt_to_mbt_line(&self, vbt_line: u32) -> Option<u32> {
        self.source_map.as_ref()?.lookup_mbt_line(vbt_line)
    }

    /// Translates a Wasm/MoonBit DWARF stack-frame line back to `(vbt_line, vbt_col)`.
    pub fn mbt_to_vbt_line(&self, mbt_line: u32) -> Option<(u32, u32)> {
        self.source_map.as_ref()?.lookup_vbt_line(mbt_line)
    }

    /// Compiles and hot-reloads a `.vbt` script via `MoonBit` 1.0, refreshing the active source map.
    ///
    /// # Errors
    /// Returns a diagnostic string if parsing, lowering, or `moon build` fails.
    pub fn hot_reload_vanebit_script(
        &mut self,
        source: &str,
        filename: &str,
        target: CompileTarget,
        work_dir: &Path,
    ) -> Result<MoonBuildArtifact, String> {
        let t0 = Instant::now();
        let artifact =
            compile_vbt_with_moon(source, filename, target, work_dir).map_err(|e| e.to_string())?;
        self.last_hot_reload_ms = t0.elapsed().as_secs_f64() * 1000.0;
        self.source_map = Some(artifact.lowered.source_map.clone());
        Ok(artifact)
    }
}
