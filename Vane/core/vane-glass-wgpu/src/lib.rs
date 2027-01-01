//! Unified custom `wgpu 30` Apple-style Liquid Glass Engine (`vane-glass-wgpu`).
//!
//! Provides:
//! - [`GlassSurfaceMode`], [`AccentTheme`], [`StatsHudMode`], and [`GlassSurfaceConfig`]:
//!   shared persisted UI preferences (`~/.config/project-vane/ui_prefs.json`).
//! - [`GlassRegionSpec`] & [`VaneGlassSurfaceQueue`]: per-frame glass geometry collector.
//! - [`VaneGlassRenderPlugin`] (feature `bevy-render`): ported MIT `heonny/egui-glass` WGSL
//!   continuous-corner SDF refraction, RGB chromatic dispersion, 13-tap Jimenez mip-blur pyramid,
//!   and Fresnel specular bevel pass inside Bevy `0.20.1`'s `Core3d` schedule (`0.00 ms` bypass
//!   when Liquid Glass is disabled).

pub mod config;
pub mod scene;

#[cfg(feature = "bevy-render")]
pub mod bevy_node;

pub use config::{AccentTheme, GlassSurfaceConfig, GlassSurfaceMode, StatsHudMode};
pub use scene::{GlassRegionSpec, VaneGlassSurfaceQueue};

#[cfg(feature = "bevy-render")]
pub use bevy_node::{ExtractedGlassSource, VaneGlassRenderPlugin, VaneGlassRenderSystems};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surface_mode_toggles_and_disables_gpu_pass_in_solid() {
        assert_eq!(
            GlassSurfaceMode::LiquidGlass.toggled(),
            GlassSurfaceMode::CrispSolid
        );
        assert_eq!(
            GlassSurfaceMode::CrispSolid.toggled(),
            GlassSurfaceMode::LiquidGlass
        );
        assert!(GlassSurfaceMode::LiquidGlass.uses_gpu_glass());
        assert!(!GlassSurfaceMode::CrispSolid.uses_gpu_glass());
    }

    #[test]
    fn accent_theme_and_stats_mode_roundtrip() {
        for t in AccentTheme::ALL {
            assert_eq!(AccentTheme::from_slug(t.label()), Some(t));
        }
        assert_eq!(StatsHudMode::from_slug("fps"), Some(StatsHudMode::FpsOnly));
        assert_eq!(
            StatsHudMode::from_slug("full"),
            Some(StatsHudMode::FullTelemetry)
        );
    }

    #[test]
    fn config_persists_and_honors_reduce_transparency_override() {
        let dir = std::env::temp_dir().join("vane_glass_wgpu_test");
        let path = dir.join("ui_prefs.json");
        let mut cfg = GlassSurfaceConfig {
            mode: GlassSurfaceMode::LiquidGlass,
            accent_theme: AccentTheme::Cobalt,
            stats_hud_mode: StatsHudMode::FullTelemetry,
            frost_radius: 18.0,
            reduce_transparency_override: true,
            ..Default::default()
        };
        assert_eq!(cfg.effective_mode(), GlassSurfaceMode::CrispSolid);
        assert!(!cfg.glass_pass_enabled());

        cfg.reduce_transparency_override = false;
        cfg.save_to_path(&path).expect("save ui prefs");
        let loaded = GlassSurfaceConfig::load_from_path(&path).expect("load ui prefs");
        assert_eq!(loaded, cfg);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn surface_queue_skips_degenerate_rects() {
        let mut q = VaneGlassSurfaceQueue::default();
        q.begin_frame(1.0);
        q.push(GlassRegionSpec::panel(1, [0.0, 0.0, 1.0, 50.0], 12.0, 0));
        assert!(q.is_empty());
        q.push(GlassRegionSpec::panel(
            2,
            [10.0, 10.0, 260.0, 600.0],
            18.0,
            0,
        ));
        assert_eq!(q.regions.len(), 1);
    }
}
