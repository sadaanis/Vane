//! 5-Zone Dockable Studio Workspace (`egui_dock 0.21.1`) with curated presets,
//! Creator <-> Pro/AAA progressive disclosure toggle, and JSON layout persistence.

use bevy::prelude::*;
use bevy_egui::egui;
use egui_dock::{DockState, NodeIndex, Style};
use serde::{Deserialize, Serialize};
use vane_glass_wgpu::GlassSurfaceMode;
use vane_ui_theme::tokens;

use crate::StudioError;

/// Progressive complexity mode exposing either beginner-clean Creator tools or full Pro/AAA tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum StudioExperienceMode {
    /// Creator mode: uncluttered essentials (Hierarchy, Viewport, Inspector, Assets, Console).
    #[default]
    Creator,
    /// Pro/AAA mode: full shader/WESL authoring, profiler budgets, LUFS mixer, MCP audit & Net Lab.
    ProAaa,
}

/// Curated dockable workspace presets (including 8 Blender-style top-bar workspaces).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum StudioWorkspacePreset {
    /// Clean 5-zone creator workspace.
    #[default]
    Creator,
    /// Full Pro/AAA engineering layout with Shader, Profiler, Mixer, and MCP tabs docked.
    ProAaa,
    /// Balanced scene layout workspace.
    Layout,
    /// 3D Modeler (CSG/SDF) + Voronoi Physical Destruction workspace.
    Modeling,
    /// Terrain, Procedural Planets & PCG Scatter workspace.
    Terrain,
    /// Rigging, Animation Curves, Two-Bone IK & 2D Studio workspace.
    Animation,
    /// Look-Dev, HDR Scopes, GI Baker & Audio DSP/Foley Studio workspace.
    ShadingAudio,
    /// `VaneBit` (`.vbt`) Code IDE + `egui-snarl` Visual Node Script workspace.
    Scripting,
    /// Dedicated `Ctrl+F5` Multiplayer Lab + X-Ray / Causal Debug / Co-Edit workspace.
    MultiplayerLab,
    /// Focused Shader & Color Grading layout with Material Graph + WESL Editor docked.
    ShaderGrading,
    /// Deployment (`vane-deploy`), Migration Wizard & Sandboxed Plugin Host workspace.
    Deploy,
}

impl StudioWorkspacePreset {
    /// Streamlined 5 top-bar authoring workspaces.
    pub const ALL_WORKSPACES: [Self; 5] = [
        Self::Layout,
        Self::Modeling,
        Self::Terrain,
        Self::ShadingAudio,
        Self::Scripting,
    ];

    /// Short display label rendered in the top workspace switcher strip.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Creator => "Creator",
            Self::ProAaa | Self::Layout => "Scene",
            Self::Modeling => "Model",
            Self::Terrain => "World",
            Self::Animation => "Anim",
            Self::ShadingAudio | Self::ShaderGrading => "Look & Audio",
            Self::Scripting => "Code & Net",
            Self::MultiplayerLab => "Net Lab",
            Self::Deploy => "Deploy",
        }
    }

    /// Parses a CLI workspace slug (case-insensitive).
    #[must_use]
    pub fn from_slug(slug: &str) -> Option<Self> {
        match slug.trim().to_ascii_lowercase().as_str() {
            "creator" => Some(Self::Creator),
            "pro" | "proaaa" | "layout" => Some(Self::Layout),
            "modeling" | "modeler" => Some(Self::Modeling),
            "terrain" | "planet" | "world" => Some(Self::Terrain),
            "anim" | "animation" | "rig" | "2d" => Some(Self::Animation),
            "shading" | "audio" | "lookdev" | "shader" => Some(Self::ShadingAudio),
            "script" | "scripting" | "snarl" | "vanebit" => Some(Self::Scripting),
            "net" | "multiplayer" | "debug" | "coedit" => Some(Self::MultiplayerLab),
            "deploy" | "publish" | "migrate" | "plugins" => Some(Self::Deploy),
            _ => None,
        }
    }
}

/// Identifiers for every dockable tab inside the Vane VANTAGE IDE.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StudioTab {
    /// Dual Scene Hierarchy / `128 m` spatial cell tree.
    Hierarchy,
    /// Primary 3D Viewport + live performance budget pill.
    Viewport,
    /// Context-sensitive property & HDR grading Inspector.
    Inspector,
    /// Node-based Material Graph -> `WESL` compiler.
    MaterialGraph,
    /// Live `WESL` / `WGSL` editor with `vane-shader-guard` diagnostics.
    WeslEditor,
    /// Project Asset Browser & `blake3` CAS previewer.
    Assets,
    /// Console ring buffer + Bevy `FallbackErrorHandler` fault isolation viewer.
    Console,
    /// Live Frame Profiler & VRAM/draw-call budget monitor.
    Profiler,
    /// Multi-bus Audio Mixer & EBU R128 integrated `LUFS` meter.
    AudioMixer,
    /// Embedded Vane MCP Server Audit & atomic Undo log.
    McpAudit,
    /// `Ctrl+F5` Multiplayer Lab & deterministic Rollback Frame Scrubber.
    MultiplayerLab,
    /// 4-step Ed25519 signing & CAS Publish Wizard.
    PublishWizard,
    /// `vane-modeler` CSG Boolean & SDF Sculpt -> LODs panel.
    Modeler,
    /// `vane-fracture` 1-click Voronoi physical destruction panel.
    Fracture,
    /// `vane-terrain`, `vane-planet` & `vane-pcg` scatter/spline panel.
    TerrainPlanet,
    /// `vane-rig`, `vane-anim-studio`, `vane-2d-studio` & `vane-sequencer` panel.
    Anim2d,
    /// `vane-lookdev` HDR scopes & `vane-gi-baker` shader/bake panel.
    LookdevGi,
    /// Full Audio DSP & Foley Studio (`firewheel` buses, EQ curve, adaptive pad).
    AudioDsp,
    /// Live `VaneBit` (`.vbt`) -> `MoonBit` 1.0 IDE panel.
    VaneBitIde,
    /// Interactive `egui-snarl 0.12` visual node script graph.
    NodeScript,
    /// `vane-xray`, `vane-causal-debug`, `vane-coedit`, `vane-feel` & controller tools.
    DebugCoedit,
    /// `vane-deploy`, `vane-migrate` & `vane-plugin-host` ecosystem panel.
    DeployEcosystem,
}

impl StudioTab {
    /// Display title rendered inside `egui_dock` tab headers.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Hierarchy => "Hierarchy",
            Self::Viewport => "Viewport",
            Self::Inspector => "Inspector",
            Self::MaterialGraph => "Material Graph",
            Self::WeslEditor => "WESL Editor",
            Self::Assets => "Assets",
            Self::Console => "Console",
            Self::Profiler => "Profiler",
            Self::AudioMixer => "Audio Mixer",
            Self::McpAudit => "Vane MCP",
            Self::MultiplayerLab => "Multiplayer Lab",
            Self::PublishWizard => "Publish",
            Self::Modeler => "3D Modeler",
            Self::Fracture => "Fracture",
            Self::TerrainPlanet => "Terrain & PCG",
            Self::Anim2d => "Rig & 2D",
            Self::LookdevGi => "Look-Dev & GI",
            Self::AudioDsp => "Audio DSP",
            Self::VaneBitIde => "VaneBit IDE",
            Self::NodeScript => "Node Script",
            Self::DebugCoedit => "X-Ray & Feel",
            Self::DeployEcosystem => "Deploy & Migrate",
        }
    }
}

/// Persistent Studio layout & progressive mode state resource.
#[derive(Resource, Debug, Clone)]
pub struct StudioLayoutState {
    /// Active progressive complexity mode (`Creator` vs `ProAaa`).
    pub mode: StudioExperienceMode,
    /// Currently selected layout preset.
    pub active_preset: StudioWorkspacePreset,
    /// Live `egui_dock` 5-zone tree state.
    pub dock_state: DockState<StudioTab>,
}

impl Default for StudioLayoutState {
    fn default() -> Self {
        Self::from_preset(StudioWorkspacePreset::Layout)
    }
}

impl StudioLayoutState {
    /// Constructs a 5-zone dockable layout from a curated [`StudioWorkspacePreset`].
    #[allow(clippy::too_many_lines)]
    pub fn from_preset(preset: StudioWorkspacePreset) -> Self {
        let mut dock_state = DockState::new(match preset {
            StudioWorkspacePreset::Creator
            | StudioWorkspacePreset::Layout
            | StudioWorkspacePreset::Modeling
            | StudioWorkspacePreset::Terrain
            | StudioWorkspacePreset::Animation => {
                vec![StudioTab::Viewport]
            }
            StudioWorkspacePreset::ProAaa | StudioWorkspacePreset::ShadingAudio => {
                vec![StudioTab::Viewport, StudioTab::MaterialGraph]
            }
            StudioWorkspacePreset::Scripting => {
                vec![StudioTab::NodeScript, StudioTab::Viewport]
            }
            StudioWorkspacePreset::MultiplayerLab => {
                vec![StudioTab::Viewport, StudioTab::MultiplayerLab]
            }
            StudioWorkspacePreset::ShaderGrading => {
                vec![
                    StudioTab::Viewport,
                    StudioTab::MaterialGraph,
                    StudioTab::WeslEditor,
                ]
            }
            StudioWorkspacePreset::Deploy => {
                vec![StudioTab::DeployEcosystem, StudioTab::Viewport]
            }
        });

        let surface = dock_state.main_surface_mut();
        // Split 1: Left zone (Hierarchy), ~17% width.
        let [center_right, _left] =
            surface.split_left(NodeIndex::root(), 0.17, vec![StudioTab::Hierarchy]);

        // Split 2: Right zone (~27% of remaining width for authoring inspectors).
        let right_tabs = match preset {
            StudioWorkspacePreset::Creator => vec![StudioTab::Inspector, StudioTab::PublishWizard],
            StudioWorkspacePreset::ProAaa | StudioWorkspacePreset::Layout => vec![
                StudioTab::Inspector,
                StudioTab::Modeler,
                StudioTab::LookdevGi,
                StudioTab::PublishWizard,
            ],
            StudioWorkspacePreset::Modeling => {
                vec![
                    StudioTab::Modeler,
                    StudioTab::Fracture,
                    StudioTab::Inspector,
                ]
            }
            StudioWorkspacePreset::Terrain => {
                vec![StudioTab::TerrainPlanet, StudioTab::Inspector]
            }
            StudioWorkspacePreset::Animation => {
                vec![StudioTab::Anim2d, StudioTab::Inspector]
            }
            StudioWorkspacePreset::ShadingAudio | StudioWorkspacePreset::ShaderGrading => vec![
                StudioTab::LookdevGi,
                StudioTab::WeslEditor,
                StudioTab::Inspector,
            ],
            StudioWorkspacePreset::Scripting => {
                vec![StudioTab::VaneBitIde, StudioTab::Inspector]
            }
            StudioWorkspacePreset::MultiplayerLab => {
                vec![
                    StudioTab::DebugCoedit,
                    StudioTab::Inspector,
                    StudioTab::McpAudit,
                ]
            }
            StudioWorkspacePreset::Deploy => {
                vec![StudioTab::PublishWizard, StudioTab::Inspector]
            }
        };
        let right_frac = if matches!(preset, StudioWorkspacePreset::Scripting) {
            0.58
        } else {
            0.72
        };
        let [center_bottom, _right] = surface.split_right(center_right, right_frac, right_tabs);

        // Split 3: Bottom drawer across center.
        let bottom_tabs = match preset {
            StudioWorkspacePreset::Creator => vec![StudioTab::Assets, StudioTab::Console],
            StudioWorkspacePreset::ProAaa | StudioWorkspacePreset::Layout => vec![
                StudioTab::Assets,
                StudioTab::Console,
                StudioTab::Profiler,
                StudioTab::AudioDsp,
                StudioTab::McpAudit,
                StudioTab::MultiplayerLab,
            ],
            StudioWorkspacePreset::Modeling | StudioWorkspacePreset::Terrain => {
                vec![StudioTab::Assets, StudioTab::Console, StudioTab::Profiler]
            }
            StudioWorkspacePreset::Animation => {
                vec![StudioTab::Assets, StudioTab::Console, StudioTab::AudioDsp]
            }
            StudioWorkspacePreset::ShadingAudio => {
                vec![
                    StudioTab::AudioDsp,
                    StudioTab::AudioMixer,
                    StudioTab::Profiler,
                ]
            }
            StudioWorkspacePreset::Scripting => {
                vec![
                    StudioTab::Console,
                    StudioTab::MultiplayerLab,
                    StudioTab::Assets,
                    StudioTab::McpAudit,
                ]
            }
            StudioWorkspacePreset::MultiplayerLab => {
                vec![
                    StudioTab::MultiplayerLab,
                    StudioTab::Console,
                    StudioTab::Profiler,
                    StudioTab::McpAudit,
                ]
            }
            StudioWorkspacePreset::ShaderGrading | StudioWorkspacePreset::Deploy => {
                vec![StudioTab::Console, StudioTab::Profiler, StudioTab::Assets]
            }
        };
        let center_frac = if matches!(preset, StudioWorkspacePreset::ShadingAudio) {
            0.58
        } else {
            0.70
        };
        let [_center, _bottom] = surface.split_below(center_bottom, center_frac, bottom_tabs);

        let mode = match preset {
            StudioWorkspacePreset::Creator => StudioExperienceMode::Creator,
            _ => StudioExperienceMode::ProAaa,
        };

        Self {
            mode,
            active_preset: preset,
            dock_state,
        }
    }

    /// Switches between [`StudioExperienceMode::Creator`] and [`StudioExperienceMode::ProAaa`]
    /// while preserving a coherent curated layout.
    pub fn set_experience_mode(&mut self, mode: StudioExperienceMode) {
        self.mode = mode;
        let preset = match mode {
            StudioExperienceMode::Creator => StudioWorkspacePreset::Creator,
            StudioExperienceMode::ProAaa => StudioWorkspacePreset::ProAaa,
        };
        *self = Self::from_preset(preset);
    }

    /// Returns all tabs currently docked anywhere across all surfaces.
    pub fn docked_tabs(&self) -> Vec<StudioTab> {
        self.dock_state
            .iter_all_tabs()
            .map(|(_, tab)| *tab)
            .collect()
    }

    /// Serializes `dock_state` to canonical pretty JSON for disk persistence.
    ///
    /// # Errors
    /// Returns [`StudioError::LayoutSerialization`] if `serde_json` fails.
    pub fn serialize_layout_json(&self) -> Result<String, StudioError> {
        let mut normalized = self.dock_state.clone();
        for surface in normalized.iter_surfaces_mut() {
            if let Some(tree) = surface.node_tree_mut() {
                for node in tree.iter_mut() {
                    node.set_rect(egui::Rect::ZERO);
                    if let egui_dock::Node::Leaf(leaf) = node {
                        leaf.viewport = egui::Rect::ZERO;
                    }
                }
            }
        }
        serde_json::to_string_pretty(&normalized)
            .map_err(|err| StudioError::LayoutSerialization(err.to_string()))
    }

    /// Restores `dock_state` from JSON previously saved via [`Self::serialize_layout_json`].
    ///
    /// # Errors
    /// Returns [`StudioError::LayoutSerialization`] if the JSON is malformed.
    pub fn deserialize_layout_json(&mut self, json: &str) -> Result<(), StudioError> {
        let parsed: DockState<StudioTab> = serde_json::from_str(json)
            .map_err(|err| StudioError::LayoutSerialization(err.to_string()))?;
        self.dock_state = parsed;
        Ok(())
    }
}

/// Builds a solid `egui_dock::Style` styled with `vane-ui-theme` tokens.
pub fn studio_dock_style(egui_style: &egui::Style) -> Style {
    studio_dock_style_for_mode(egui_style, GlassSurfaceMode::CrispSolid)
}

/// Builds a crisp opaque solid `egui_dock::Style` for docked IDE panels using the active accent.
/// Docked panels stay high-contrast solid even when Liquid Glass is ON — only floating viewport
/// chrome (toolbar pills, command palette, theme popover) uses GPU refraction.
pub fn studio_dock_style_for_mode(egui_style: &egui::Style, _mode: GlassSurfaceMode) -> Style {
    studio_dock_style_for_theme(egui_style, vane_glass_wgpu::AccentTheme::Slate)
}

/// Builds a crisp opaque solid `egui_dock::Style` tinted with `theme`.
pub fn studio_dock_style_for_theme(
    egui_style: &egui::Style,
    theme: vane_glass_wgpu::AccentTheme,
) -> Style {
    let mut style = Style::from_egui(egui_style);
    let accent = tokens::accent_color(theme);
    let accent_h = tokens::accent_hover(theme);
    let bar_bg = egui::Color32::from_rgb(17, 21, 28);
    let tab_active = egui::Color32::from_rgb(24, 30, 40);
    let tab_inactive = egui::Color32::from_rgb(14, 17, 23);
    let body_bg = egui::Color32::from_rgb(20, 25, 34);
    let border = egui::Color32::from_rgb(36, 43, 56);

    style.main_surface_border_stroke = egui::Stroke::new(1.0, border);
    style.tab_bar.bg_fill = bar_bg;
    style.tab_bar.hline_color = border;
    style.tab.active.bg_fill = tab_active;
    style.tab.active.text_color = tokens::COLOR_TEXT_PRIMARY;
    style.tab.inactive.bg_fill = tab_inactive;
    style.tab.inactive.text_color = tokens::COLOR_TEXT_MUTED;
    style.tab.focused.bg_fill = tab_active;
    style.tab.focused.text_color = accent;
    style.tab.tab_body.bg_fill = body_bg;
    style.separator.color_idle = border;
    style.separator.color_hovered = accent;
    style.separator.color_dragged = accent_h;
    style
}
