//! Clean-room mock console certification harness & iOS zero-JIT export plan (Phase 45).
//!
//! Contains strictly open-source public contract definitions — **zero** proprietary NDA symbols.

use crate::{ExportPlatform, PalGraphicsApi, PlatformExportTemplate, requires_static_no_jit};

/// Clean-room mock certification template used to verify `vane-pal` contracts in open CI.
#[derive(Debug, Clone, Copy)]
pub struct CleanRoomConsoleTemplate {
    /// Synthetic target name (e.g. `"MockConsoleHAL"`).
    pub name: &'static str,
}

impl PlatformExportTemplate for CleanRoomConsoleTemplate {
    fn target_name(&self) -> &str {
        self.name
    }

    fn graphics_api(&self) -> PalGraphicsApi {
        PalGraphicsApi::PartnerNative
    }

    fn requires_zero_jit_aot(&self) -> bool {
        requires_static_no_jit(ExportPlatform::ExternalConsolePack)
    }

    fn validate_certification(&self, app_id: &str) -> Result<Vec<String>, String> {
        if app_id.trim().is_empty() {
            return Err("application ID must not be empty".to_owned());
        }
        Ok(vec![
            "zero_jit_wx_enforced: ok".to_owned(),
            "controller_disconnect_graceful: ok".to_owned(),
            "suspend_resume_state_preserved: ok".to_owned(),
            "offline_graceful_degradation: ok".to_owned(),
        ])
    }
}
