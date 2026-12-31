//! Platform Abstraction Layer (`vane-pal`, Phases 35 & 45).
//!
//! Defines zero-NDA, clean-room traits for desktop, mobile, web, and partner-supplied console
//! export template packs (`ID@Xbox` GDK, `PlayStation` Partners Prospero/AGC). Zero proprietary
//! console symbols exist anywhere in this public crate.

pub mod console_cert;

pub use console_cert::CleanRoomConsoleTemplate;
use serde::{Deserialize, Serialize};

/// Standalone export target supported by `vane-export-cli`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ExportPlatform {
    /// Windows `x86_64` (`.exe` / MSI / Velopack).
    Windows,
    /// Linux `x86_64` / `aarch64` (`AppImage` / Flatpak / native tarball).
    Linux,
    /// Android (`GameActivity` `.apk` / `.aab` with auto touch controls).
    Android,
    /// Slim static WebGL2 / WebGPU bundle (`< 5 MB` Brotli target).
    Web,
    /// Apple iOS (zero-JIT static native AOT + Metal Xcode project).
    Ios,
    /// External NDA-gated console partner template plugin (never bundled publicly).
    ExternalConsolePack,
}

/// Graphics backend automatically selected for each standalone target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PalGraphicsApi {
    /// Vulkan 1.3/1.4 (`Linux`, `Android`).
    Vulkan,
    /// Direct3D 12 (`Windows`).
    Dx12,
    /// Apple Metal (`iOS`, `macOS`).
    Metal,
    /// WebGPU with WebGL2 fallback (`Web`).
    WebGpuWebGl2,
    /// Provided externally by a licensed console export template pack.
    PartnerNative,
}

/// Storefront / billing integration mode wired during standalone export.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StorefrontProvider {
    /// Standalone DRM-free direct distribution.
    Direct,
    /// Steam (`steamworks 0.13.1` opt-in Cargo feature).
    Steam,
    /// Google Play Billing (`Android`).
    GooglePlay,
    /// Apple App Store `StoreKit` (`iOS`).
    AppStore,
}

/// Descriptor for the explicit **Native Rust Crate Escape Hatch** available to standalone
/// commercial studios needing raw SIMD or custom render passes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativeRustEscapeHatch {
    /// Crate name linked directly into the standalone binary.
    pub crate_name: String,
    /// Relative workspace path.
    pub crate_path: String,
    /// Optional custom render-pass entry symbol.
    pub custom_render_plugin: Option<String>,
}

/// Clean-room console/platform template plugin contract (Phase 45).
///
/// External partner packs implement this trait out-of-tree under their own NDA without leaking
/// proprietary SDK symbols into public Project Vane repositories.
pub trait PlatformExportTemplate: Send + Sync {
    /// Display name of the target pack.
    fn target_name(&self) -> &str;
    /// Default graphics API exposed by the target pack.
    fn graphics_api(&self) -> PalGraphicsApi;
    /// Returns `true` when the platform forbids runtime Wasm JIT (`W^X` -> static AOT/`pulley64`).
    fn requires_zero_jit_aot(&self) -> bool;
    /// Validates packaging readiness and returns certification check notes.
    ///
    /// # Errors
    /// Returns a human-readable certification diagnostic when a required check fails.
    fn validate_certification(&self, app_id: &str) -> Result<Vec<String>, String>;
}

/// Returns the default graphics API for `platform`.
pub const fn default_graphics_api(platform: ExportPlatform) -> PalGraphicsApi {
    match platform {
        ExportPlatform::Linux | ExportPlatform::Android => PalGraphicsApi::Vulkan,
        ExportPlatform::Windows => PalGraphicsApi::Dx12,
        ExportPlatform::Ios => PalGraphicsApi::Metal,
        ExportPlatform::Web => PalGraphicsApi::WebGpuWebGl2,
        ExportPlatform::ExternalConsolePack => PalGraphicsApi::PartnerNative,
    }
}

/// Returns whether `platform` enforces zero-JIT (`W^X`) static native AOT or `pulley64`.
pub const fn requires_static_no_jit(platform: ExportPlatform) -> bool {
    matches!(
        platform,
        ExportPlatform::Ios | ExportPlatform::ExternalConsolePack
    )
}

/// Returns `true` if the opt-in `steamworks 0.13.1` feature is compiled in.
pub const fn steamworks_compiled() -> bool {
    #[cfg(feature = "steam")]
    {
        let _ = std::mem::size_of::<steamworks::AppId>();
        true
    }
    #[cfg(not(feature = "steam"))]
    {
        false
    }
}
