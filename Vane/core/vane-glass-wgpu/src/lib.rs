//! Unified custom `wgpu 30` Apple-style Liquid Glass Engine (`vane-glass-wgpu`).
//!
//! Provides:
//! - [`GlassSurfaceMode`] & [`GlassSurfaceConfig`]: shared persisted toggle (`LiquidGlass` /
//!   `Frosted` / `CrispSolid`) used by both the `rust-glass 0.5.1` Client Hub and Bevy 3D apps.
//! - [`GlassRegionSpec`] & [`VaneGlassSurfaceQueue`]: per-frame glass geometry collector.
//! - [`VaneGlassRenderPlugin`] (feature `bevy-render`): real embedded `liquid-rust 0.2.6` pass
//!   inside Bevy `0.20.1`'s `Core3d` schedule that refracts the live 3D framebuffer beneath
//!   Vane VANTAGE panels and in-match Client overlays (`0.00 ms` bypass in `CrispSolid` mode).

pub mod config;
pub mod scene;

#[cfg(feature = "bevy-render")]
pub mod bevy_node;

pub use config::{GlassSurfaceConfig, GlassSurfaceMode};
pub use scene::{GlassRegionSpec, VaneGlassSurfaceQueue};

#[cfg(feature = "bevy-render")]
pub use bevy_node::{ExtractedGlassSource, VaneGlassRenderPlugin, VaneGlassRenderSystems};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surface_mode_cycles_and_disables_gpu_pass_in_solid() {
        assert_eq!(
            GlassSurfaceMode::LiquidGlass.cycle_next(),
            GlassSurfaceMode::Frosted
        );
        assert_eq!(
            GlassSurfaceMode::Frosted.cycle_next(),
            GlassSurfaceMode::CrispSolid
        );
        assert_eq!(
            GlassSurfaceMode::CrispSolid.cycle_next(),
            GlassSurfaceMode::LiquidGlass
        );
        assert!(GlassSurfaceMode::LiquidGlass.uses_gpu_glass());
        assert!(GlassSurfaceMode::Frosted.uses_gpu_glass());
        assert!(!GlassSurfaceMode::CrispSolid.uses_gpu_glass());
    }

    #[test]
    fn config_persists_and_honors_reduce_transparency_override() {
        let dir = std::env::temp_dir().join("vane_glass_wgpu_test");
        let path = dir.join("ui_prefs.json");
        let mut cfg = GlassSurfaceConfig {
            mode: GlassSurfaceMode::LiquidGlass,
            frost_radius: 28.0,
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
