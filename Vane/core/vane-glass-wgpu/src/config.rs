//! Shared persisted Liquid Glass surface mode, color theme, and overlay HUD configuration.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// User-selectable color accent theme shared across Vane Client, VANTAGE, and the in-game overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AccentTheme {
    /// Clean monochrome silver-white accent inspired by native desktop OS chrome.
    #[default]
    Slate,
    /// Crisp cobalt blue accent (`#3B82F6`).
    Cobalt,
    /// Warm anodized amber accent (`#F59E0B`).
    Amber,
    /// High-contrast crimson accent (`#EF4444`).
    Crimson,
    /// Deep iris violet accent (`#8B5CF6`).
    Violet,
    /// Classic jade teal accent (`#14B8A6`).
    Jade,
}

impl AccentTheme {
    /// All available themes in display order.
    pub const ALL: [Self; 6] = [
        Self::Slate,
        Self::Cobalt,
        Self::Amber,
        Self::Crimson,
        Self::Violet,
        Self::Jade,
    ];

    /// Short display label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Slate => "Slate",
            Self::Cobalt => "Cobalt",
            Self::Amber => "Amber",
            Self::Crimson => "Crimson",
            Self::Violet => "Violet",
            Self::Jade => "Jade",
        }
    }

    /// Parses a CLI theme slug (case-insensitive).
    #[must_use]
    pub fn from_slug(slug: &str) -> Option<Self> {
        match slug.trim().to_ascii_lowercase().as_str() {
            "slate" | "mono" | "silver" | "neutral" => Some(Self::Slate),
            "cobalt" | "blue" => Some(Self::Cobalt),
            "amber" | "gold" | "orange" => Some(Self::Amber),
            "crimson" | "red" => Some(Self::Crimson),
            "violet" | "purple" => Some(Self::Violet),
            "jade" | "teal" | "green" => Some(Self::Jade),
            _ => None,
        }
    }

    /// Primary accent RGB8.
    #[must_use]
    pub const fn primary_rgb(self) -> [u8; 3] {
        match self {
            Self::Slate => [226, 232, 240],
            Self::Cobalt => [59, 130, 246],
            Self::Amber => [245, 158, 11],
            Self::Crimson => [239, 68, 68],
            Self::Violet => [139, 92, 246],
            Self::Jade => [20, 184, 166],
        }
    }

    /// Hover/active accent RGB8.
    #[must_use]
    pub const fn hover_rgb(self) -> [u8; 3] {
        match self {
            Self::Slate => [248, 250, 252],
            Self::Cobalt => [96, 165, 250],
            Self::Amber => [251, 191, 36],
            Self::Crimson => [248, 113, 113],
            Self::Violet => [167, 139, 250],
            Self::Jade => [45, 212, 191],
        }
    }

    /// Primary accent packed as `0x00RR_GGBB`.
    #[must_use]
    pub const fn primary_u32(self) -> u32 {
        let [r, g, b] = self.primary_rgb();
        ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
    }

    /// Subtle dual ambient orb hues for the general desktop Liquid Glass backdrop.
    #[must_use]
    pub const fn backdrop_orbs(self) -> ([u8; 3], [u8; 3]) {
        match self {
            Self::Slate => ([71, 85, 105], [51, 65, 85]),
            Self::Cobalt => ([37, 99, 235], [14, 116, 144]),
            Self::Amber => ([180, 83, 9], [120, 53, 15]),
            Self::Crimson => ([185, 28, 28], [136, 19, 55]),
            Self::Violet => ([109, 40, 217], [67, 56, 202]),
            Self::Jade => ([15, 118, 110], [14, 116, 144]),
        }
    }

    /// True when foreground text on top of a filled primary button should be dark.
    #[must_use]
    pub const fn uses_dark_on_accent(self) -> bool {
        matches!(self, Self::Slate | Self::Amber | Self::Jade)
    }
}

/// Persistent corner performance telemetry overlay mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum StatsHudMode {
    /// Disabled (zero corner HUD).
    #[default]
    Off,
    /// Minimal `60 FPS` corner readout.
    FpsOnly,
    /// Compact `FPS · ms · 1% Low · ent` readout.
    FullTelemetry,
}

impl StatsHudMode {
    /// Display label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::FpsOnly => "FPS",
            Self::FullTelemetry => "Full Stats",
        }
    }

    /// Parses a CLI slug (`off`, `fps`, `full`).
    #[must_use]
    pub fn from_slug(slug: &str) -> Option<Self> {
        match slug.trim().to_ascii_lowercase().as_str() {
            "off" | "none" => Some(Self::Off),
            "fps" | "fpsonly" => Some(Self::FpsOnly),
            "full" | "stats" | "telemetry" => Some(Self::FullTelemetry),
            _ => None,
        }
    }
}

/// User-togglable UI surface rendering mode shared across Vane Client,
/// in-game overlays, and VANTAGE Studio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum GlassSurfaceMode {
    /// True multi-pass `wgpu` refraction, chromatic dispersion, mip blur, and Fresnel specular rim.
    #[default]
    LiquidGlass,
    /// Legacy alias kept for serde backwards-compatibility with older `ui_prefs.json` files.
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

    /// Binary toggle (`LiquidGlass <-> CrispSolid`).
    #[must_use]
    pub const fn toggled(self) -> Self {
        if self.uses_gpu_glass() {
            Self::CrispSolid
        } else {
            Self::LiquidGlass
        }
    }

    /// Concise display label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::LiquidGlass | Self::Frosted => "Liquid Glass",
            Self::CrispSolid => "Solid",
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
    /// Active surface mode (`LiquidGlass` / `CrispSolid`).
    pub mode: GlassSurfaceMode,
    /// Active color accent theme (`Slate` default).
    #[serde(default)]
    pub accent_theme: AccentTheme,
    /// Persistent in-game FPS / telemetry corner overlay mode.
    #[serde(default)]
    pub stats_hud_mode: StatsHudMode,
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
    /// Dark appearance flag.
    pub dark_mode: bool,
}

impl Default for GlassSurfaceConfig {
    fn default() -> Self {
        Self {
            mode: GlassSurfaceMode::LiquidGlass,
            accent_theme: AccentTheme::Slate,
            stats_hud_mode: StatsHudMode::Off,
            refraction: 0.95,
            dispersion: 0.35,
            frost_radius: 14.0,
            tint_opacity: 0.24,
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

    /// True when Liquid Glass is active.
    pub const fn is_glass_enabled(&self) -> bool {
        self.effective_mode().uses_gpu_glass()
    }

    /// Sets binary Liquid Glass ON (`LiquidGlass`) or OFF (`CrispSolid`).
    pub const fn set_glass_enabled(&mut self, enabled: bool) {
        self.mode = if enabled {
            GlassSurfaceMode::LiquidGlass
        } else {
            GlassSurfaceMode::CrispSolid
        };
        if enabled {
            self.reduce_transparency_override = false;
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
