//! Per-frame Liquid Glass panel geometry queue extracted into Bevy's `RenderWorld`.

use serde::{Deserialize, Serialize};

/// Single rounded-rectangle Liquid Glass surface drawn over the live 3D framebuffer.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GlassRegionSpec {
    /// Stable widget/panel identifier used for spring animation continuity.
    pub id: u64,
    /// Bounding rectangle in logical UI points `[x, y, width, height]`.
    pub rect_pts: [f32; 4],
    /// Continuous squircle corner radius in logical points.
    pub corner_radius: f32,
    /// Layer index (`0` = primary chrome, `1+` = floating popovers/drawers/modals).
    pub z_layer: i32,
    /// True when pointer hover/press lens feedback should be applied.
    pub interactive: bool,
    /// Optional RGBA tint override in `[0, 1]`.
    pub tint: Option<[f32; 4]>,
    /// Optional fused SDF container group (panels in the same group blend smoothly).
    pub container_group: Option<u32>,
}

impl GlassRegionSpec {
    /// Convenience constructor for standard non-interactive glass chrome panels.
    pub const fn panel(id: u64, rect_pts: [f32; 4], corner_radius: f32, z_layer: i32) -> Self {
        Self {
            id,
            rect_pts,
            corner_radius,
            z_layer,
            interactive: false,
            tint: None,
            container_group: None,
        }
    }
}

/// Frame-cleared queue of active Liquid Glass regions to refract over the 3D scene.
#[derive(Debug, Clone, Default)]
#[cfg_attr(feature = "bevy-render", derive(bevy::prelude::Resource))]
pub struct VaneGlassSurfaceQueue {
    /// Ordered regions collected during the UI layout pass.
    pub regions: Vec<GlassRegionSpec>,
    /// Logical-to-physical DPI scale factor for the active window.
    pub scale_factor: f32,
    /// Optional pointer position in logical UI points for interactive specular sheen.
    pub pointer_pos_pts: Option<[f32; 2]>,
    /// True while primary pointer button is pressed.
    pub pointer_down: bool,
}

impl VaneGlassSurfaceQueue {
    /// Clears previous frame regions and updates DPI scale.
    pub fn begin_frame(&mut self, scale_factor: f32) {
        self.regions.clear();
        self.scale_factor = scale_factor.max(0.5);
    }

    /// Registers one glass region if it has positive width and height.
    pub fn push(&mut self, spec: GlassRegionSpec) {
        if spec.rect_pts[2] > 2.0 && spec.rect_pts[3] > 2.0 {
            self.regions.push(spec);
        }
    }

    /// Returns `true` if no glass regions are queued this frame.
    pub const fn is_empty(&self) -> bool {
        self.regions.is_empty()
    }
}
