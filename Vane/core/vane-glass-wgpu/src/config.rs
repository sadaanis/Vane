//! Shared persisted Liquid Glass surface mode & material configuration.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// User-togglable UI surface rendering mode shared across Vane Client Hub,
/// in-match overlays, and Vane VANTAGE Studio IDE.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum GlassSurfaceMode {
    /// True multi-pass `wgpu` refraction, chromatic dispersion, frosted blur, and rim lighting.
    #[default]
    LiquidGlass,
    /// Soft frosted translucency with reduced refraction distortion (lighter on integrated GPUs).
    Frosted,
    /// High-contrast opaque solid panels (`0.00 ms` glass GPU pass overhead).
    CrispSolid,
}

impl GlassSurfaceMode {
    /// Cycles `LiquidGlass -> Frosted -> CrispSolid -> LiquidGlass`.
    #[must_use]
    pub const fn cycle_next(self) -> Self {
        match self {
            Self::LiquidGlass => Self::Frosted,
            Self::Frosted => Self::CrispSolid,
            Self::CrispSolid => Self::LiquidGlass,
        }
    }

    /// Concise display label for toggle buttons and settings dropdowns.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::LiquidGlass => "Liquid Glass",
            Self::Frosted => "Frosted",
            Self::CrispSolid => "Crisp Solid",
        }
    }

    /// Returns `true` when backdrop refraction/blur passes should execute.
    #[must_use]
    pub const fn uses_gpu_glass(self) -> bool {
        !matches!(self, Self::CrispSolid)
    }
}

/// Complete persisted UI surface & appearance preferences (`~/.config/project-vane/ui_prefs.json`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "bevy-render", derive(bevy::prelude::Resource))]
pub struct GlassSurfaceConfig {
    /// Active surface mode (`LiquidGlass` / `Frosted` / `CrispSolid`).
    pub mode: GlassSurfaceMode,
    /// Optical refraction strength (`0.0..=1.5`).
    pub refraction: f32,
    /// Subtle RGB chromatic dispersion near curved glass bevels (`0.0..=1.0`).
    pub dispersion: f32,
    /// Backdrop frost blur radius in logical points (`0.0..=48.0`).
    pub frost_radius: f32,
    /// Surface tint opacity (`0.0..=1.0`).
    pub tint_opacity: f32,
    /// Global accessibility override forcing opaque solid panels regardless of `mode`.
    pub reduce_transparency_override: bool,
    /// Reduced motion preference disabling spring overshoot and ambient animations.
    pub reduce_motion: bool,
    /// UI zoom multiplier (`0.9..=1.5`).
    pub ui_scale: f32,
    /// Active BCP-47 locale tag (`"en-US"`, `"ar-AE"`, ...).
    pub locale: String,
    /// Dark appearance flag (Project Vane defaults to deep obsidian dark mode).
    pub dark_mode: bool,
}

impl Default for GlassSurfaceConfig {
    fn default() -> Self {
        Self {
            mode: GlassSurfaceMode::LiquidGlass,
            refraction: 0.72,
            dispersion: 0.35,
            frost_radius: 22.0,
            tint_opacity: 0.56,
            reduce_transparency_override: false,
            reduce_motion: false,
            ui_scale: 1.0,
            locale: "en-US".to_owned(),
            dark_mode: true,
        }
    }
}

impl GlassSurfaceConfig {
    /// Effective surface mode taking `reduce_transparency_override` into account.
    pub const fn effective_mode(&self) -> GlassSurfaceMode {
        if self.reduce_transparency_override {
            GlassSurfaceMode::CrispSolid
        } else {
            self.mode
        }
    }

    /// Returns `true` when the GPU refraction/blur pipeline should run this frame.
    pub const fn glass_pass_enabled(&self) -> bool {
        self.effective_mode().uses_gpu_glass()
    }

    /// Canonical user preferences path (`~/.config/project-vane/ui_prefs.json`).
    pub fn default_path() -> PathBuf {
        if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME")
            && !xdg.is_empty()
        {
            return PathBuf::from(xdg)
                .join("project-vane")
                .join("ui_prefs.json");
        }
        if let Ok(home) = std::env::var("HOME")
            && !home.is_empty()
        {
            return PathBuf::from(home)
                .join(".config")
                .join("project-vane")
                .join("ui_prefs.json");
        }
        std::env::temp_dir()
            .join("project-vane")
            .join("ui_prefs.json")
    }

    /// Loads preferences from disk, falling back cleanly to [`Self::default`].
    pub fn load_or_default() -> Self {
        let path = Self::default_path();
        Self::load_from_path(&path).unwrap_or_default()
    }

    /// Reads preferences from `path` if present and valid JSON.
    pub fn load_from_path(path: &std::path::Path) -> Option<Self> {
        let raw = fs::read_to_string(path).ok()?;
        serde_json::from_str(&raw).ok()
    }

    /// Atomically writes preferences to the canonical user config file.
    ///
    /// # Errors
    /// Returns an error string on directory creation or filesystem write failure.
    pub fn save(&self) -> Result<(), String> {
        self.save_to_path(&Self::default_path())
    }

    /// Atomically writes preferences to `path`.
    ///
    /// # Errors
    /// Returns an error string on directory creation or filesystem write failure.
    pub fn save_to_path(&self, path: &std::path::Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create config dir failed: {e}"))?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("serialize ui prefs failed: {e}"))?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, json).map_err(|e| format!("write tmp ui prefs failed: {e}"))?;
        fs::rename(&tmp, path).map_err(|e| format!("rename ui prefs failed: {e}"))?;
        Ok(())
    }
}
