//! Shared Vane VANTAGE Progressive 5-Zone Studio IDE (`bevy_egui 0.43.1` + `egui_dock 0.21.1`).
//!
//! Displays **VANTAGE** (*Vane Authoritative Native Transport & Asset Graphics Engine*) while
//! sharing `vane-core` rendering, `oxijolt` physics, `Lightyear`/`iroh` networking, `Wasmtime`,
//! terrain, and volumetrics without duplicating logic across Linux and Windows entrypoints.

pub mod assets_panel;
pub mod audio_mixer_ui;
pub mod checkpoints;
pub mod command_bar;
pub mod console;
pub mod controller_dev_tools;
pub mod desync_detector;
pub mod dwarf_debug;
pub mod gizmos;
pub mod hardware_sim;
pub mod hierarchy;
pub mod hot_reload;
pub mod inspector;
pub mod layout;
pub mod material_graph;
pub mod mcp_panel;
pub mod multiplayer_lab;
pub mod panels;
pub mod panic_proof;
pub mod profiler;
pub mod publish_wizard;
pub mod release_auditor;
pub mod scene_world;
pub mod undo_stack;
pub mod viewport;
pub mod viewport_camera;
pub mod wesl_editor;

use std::path::PathBuf;

use bevy::diagnostic::{EntityCountDiagnosticsPlugin, FrameTimeDiagnosticsPlugin};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::window::WindowResolution;
use bevy_egui::{EguiContexts, EguiPlugin, EguiPrimaryContextPass, egui};
use egui_dock::{DockArea, TabViewer};
use thiserror::Error;
use vane_glass_wgpu::{
    AccentTheme, GlassRegionSpec, GlassSurfaceConfig, GlassSurfaceMode, VaneGlassRenderPlugin,
    VaneGlassRenderSystems, VaneGlassSurfaceQueue,
};
use vane_traits::WasmHostError;
use vane_ui_theme::tokens;

pub use vane_2d_studio;
pub use vane_anim;
pub use vane_anim_studio;
pub use vane_architect;
pub use vane_asset_guid;
pub use vane_causal_debug;
pub use vane_client_app::VaneClientConfig;
pub use vane_coedit;
pub use vane_data_asset;
pub use vane_deploy;
pub use vane_feel;
pub use vane_fracture;
pub use vane_i18n;
pub use vane_lookdev;
pub use vane_migrate;
pub use vane_modeler;
pub use vane_node_script;
pub use vane_pal;
pub use vane_pcg;
pub use vane_plugin_host;
pub use vane_prefab;
pub use vane_replay;
pub use vane_repro;
pub use vane_rig;
pub use vane_sequencer;
pub use vane_server_app::SupervisorConfig;
pub use vane_social;
pub use vane_upscale;
pub use vane_vault;
pub use vane_xray;

pub use assets_panel::{StudioAssetEntry, StudioAssetKind, StudioAssetsState};
pub use audio_mixer_ui::{AudioBusStrip, StudioAudioMixerState, VANE_TARGET_LUFS};
pub use checkpoints::{CheckpointEntityState, PlaytestCheckpoint, PlaytestCheckpointStore};
pub use command_bar::{COMMAND_BAR_HEIGHT_PX, StudioCommandBarState, StudioPlayState};
pub use console::{
    ConsoleEntry, ConsoleSeverity, StudioConsoleLog, drain_fallback_errors_system,
    install_studio_error_handler, studio_fallback_error_handler,
};
pub use controller_dev_tools::{
    ControllerDevToolsState, GlyphPreviewProfile, HapticCurve, HapticKeyframe,
};
pub use desync_detector::{DesyncDetector, DesyncReport, SimSystemFn};
pub use dwarf_debug::VbtBreakpointMapper;
pub use gizmos::{GizmoMode, GizmoSpace, StudioGizmoState, draw_axis_gizmo};
pub use hardware_sim::{HardwareTierSimulator, SimulatedHardwareTier};
pub use hierarchy::{HierarchyEntityNode, HierarchyViewMode, StudioHierarchyState};
pub use hot_reload::{HotReloadManager, HotReloadMetrics};
pub use inspector::{StudioInspectorState, apply_entity_position_edit};
pub use layout::{
    StudioExperienceMode, StudioLayoutState, StudioTab, StudioWorkspacePreset, studio_dock_style,
    studio_dock_style_for_mode,
};
pub use material_graph::{MaterialGraphDoc, MaterialLink, MaterialNode, MaterialNodeKind};
pub use mcp_panel::{McpAuditRecord, StudioMcpAuditState};
pub use multiplayer_lab::{
    MultiplayerLabSession, NetEmulationProfile, RollbackScrubber, RollbackTickFrame,
};
pub use panic_proof::{CrdtUndoJournal, PanicProofEditorHost, QuarantinedScriptPanic};
pub use profiler::StudioProfilerState;
pub use publish_wizard::{PublishStep, PublishWizardState, VANE_CAS_UPLOAD_ENDPOINT};
pub use release_auditor::{ReleaseAuditReport, run_baseline_release_audit};
pub use scene_world::StudioSceneBridge;
pub use undo_stack::{StudioUndoStack, UndoEntry, UndoTransaction};
pub use viewport::{CameraNavMode, StudioViewportState, ViewportVisMode};
pub use wesl_editor::{StudioWeslEditorState, WeslDiagnostic};

/// Errors raised across Vane VANTAGE Studio subsystems.
#[derive(Debug, Error)]
pub enum StudioError {
    /// Failed to serialize or deserialize dock layout JSON.
    #[error("layout serialization error: {0}")]
    LayoutSerialization(String),
    /// Generated Material Graph or inline WESL/WGSL shader failed `vane-shader-guard`.
    #[error("shader validation failed: {0}")]
    ShaderValidation(String),
    /// `notify` filesystem watcher failed.
    #[error("file watcher error: {0}")]
    FileWatch(String),
    /// Underlying Wasmtime hot-reload or guest runtime error.
    #[error("wasm hot-reload error: {0}")]
    WasmHost(#[from] WasmHostError),
    /// Ed25519 manifest signing or Publish Wizard preflight failure.
    #[error("publish wizard error: {0}")]
    Publish(String),
}

/// Parsed CLI options for native Vane VANTAGE launchers.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StudioCliConfig {
    /// Optional path to a `.vane` project workspace directory.
    pub project_dir: Option<PathBuf>,
    /// True when `--headless-smoke` is requested (boots IDE ECS + exits cleanly for CI).
    pub headless_smoke: bool,
    /// Optional starting workspace preset (`--workspace layout|modeling|terrain|...`).
    pub workspace: Option<StudioWorkspacePreset>,
    /// Optional initial glass rendering override (`--glass glass|frosted|solid`).
    pub glass_mode: Option<GlassSurfaceMode>,
    /// Optional initial color theme override (`--theme slate|cobalt|amber|crimson|violet|jade`).
    pub accent_theme: Option<AccentTheme>,
    /// Open the Appearance & Theme popover on startup (`--open-settings`).
    pub open_settings: bool,
}

/// Parses standard Studio CLI flags (`--project <dir>`, `--headless-smoke`, `--workspace <name>`,
/// `--glass <glass|solid>`, `--theme <name>`, `--open-settings`).
pub fn parse_studio_cli_args<I>(args: I) -> StudioCliConfig
where
    I: IntoIterator<Item = String>,
{
    let mut cfg = StudioCliConfig::default();
    let mut iter = args.into_iter().skip(1);
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--project" => {
                if let Some(dir) = iter.next() {
                    cfg.project_dir = Some(PathBuf::from(dir));
                }
            }
            "--workspace" => {
                if let Some(name) = iter.next() {
                    cfg.workspace = StudioWorkspacePreset::from_slug(&name);
                }
            }
            "--glass" => {
                if let Some(mode) = iter.next() {
                    cfg.glass_mode = match mode.trim().to_ascii_lowercase().as_str() {
                        "glass" | "liquid" | "liquidglass" | "on" => {
                            Some(GlassSurfaceMode::LiquidGlass)
                        }
                        "frosted" | "frost" => Some(GlassSurfaceMode::Frosted),
                        "solid" | "crispsolid" | "off" => Some(GlassSurfaceMode::CrispSolid),
                        _ => None,
                    };
                }
            }
            "--theme" => {
                if let Some(name) = iter.next() {
                    cfg.accent_theme = AccentTheme::from_slug(&name);
                }
            }
            "--open-settings" => cfg.open_settings = true,
            "--headless-smoke" => cfg.headless_smoke = true,
            _ => {}
        }
    }
    cfg
}

/// Core Bevy `0.20.1` Studio IDE plugin registering resources, fault isolation (`FallbackErrorHandler`),
/// live 3D studio scene systems (when windowed), and the dockable `egui_dock` workspace.
#[derive(Debug, Default, Clone, Copy)]
pub struct VaneStudioAppPlugin;

impl Plugin for VaneStudioAppPlugin {
    fn build(&self, app: &mut App) {
        install_studio_error_handler(app);
        app.init_resource::<StudioCommandBarState>()
            .init_resource::<StudioLayoutState>()
            .insert_resource(StudioHierarchyState::seeded_default())
            .init_resource::<StudioViewportState>()
            .init_resource::<StudioGizmoState>()
            .init_resource::<StudioInspectorState>()
            .init_resource::<MaterialGraphDoc>()
            .init_resource::<StudioWeslEditorState>()
            .init_resource::<StudioAssetsState>()
            .init_resource::<StudioProfilerState>()
            .init_resource::<StudioAudioMixerState>()
            .init_resource::<StudioMcpAuditState>()
            .init_resource::<MultiplayerLabSession>()
            .init_resource::<PublishWizardState>()
            .init_resource::<StudioUndoStack>()
            .init_resource::<PlaytestCheckpointStore>()
            .init_resource::<DesyncDetector>()
            .init_resource::<PanicProofEditorHost>()
            .init_resource::<CrdtUndoJournal>()
            .init_resource::<VbtBreakpointMapper>()
            .init_resource::<ControllerDevToolsState>()
            .init_resource::<HardwareTierSimulator>()
            .init_resource::<panels::modeler_panel::ModelerPanelState>()
            .init_resource::<panels::fracture_panel::FracturePanelState>()
            .init_resource::<panels::terrain_planet_panel::TerrainPlanetPanelState>()
            .init_resource::<panels::anim_2d_panel::Anim2dPanelState>()
            .init_resource::<panels::shading_audio_panel::ShadingAudioPanelState>()
            .init_resource::<panels::scripting_nodes_panel::ScriptingNodesPanelState>()
            .init_resource::<panels::debug_coedit_panel::DebugCoeditPanelState>()
            .init_resource::<panels::deploy_ecosystem_panel::DeployEcosystemPanelState>()
            .insert_resource(StudioSceneBridge::seeded_default());

        if !app.world().contains_resource::<GlassSurfaceConfig>() {
            app.insert_resource(GlassSurfaceConfig::load_or_default());
        }
        if !app.world().contains_resource::<VaneGlassSurfaceQueue>() {
            app.init_resource::<VaneGlassSurfaceQueue>();
        }

        if app.is_plugin_added::<EguiPlugin>() {
            app.add_systems(Startup, scene_world::spawn_studio_3d_scene)
                .add_systems(
                    Update,
                    (
                        scene_world::sync_studio_scene_bridge,
                        scene_world::step_studio_fracture_shards,
                        scene_world::draw_studio_viewport_gizmos,
                        viewport_camera::drive_studio_viewport_camera,
                        scene_world::update_real_studio_diagnostics,
                    ),
                )
                .add_systems(EguiPrimaryContextPass, studio_ui_system);
        }
    }
}

struct StudioDockViewer<'a> {
    hierarchy: &'a mut StudioHierarchyState,
    viewport: &'a mut StudioViewportState,
    gizmos: &'a mut StudioGizmoState,
    inspector: &'a mut StudioInspectorState,
    material_graph: &'a mut MaterialGraphDoc,
    wesl_editor: &'a mut StudioWeslEditorState,
    assets: &'a mut StudioAssetsState,
    console: &'a StudioConsoleLog,
    profiler: &'a StudioProfilerState,
    audio_mixer: &'a mut StudioAudioMixerState,
    mcp_audit: &'a mut StudioMcpAuditState,
    multiplayer_lab: &'a mut MultiplayerLabSession,
    publish_wizard: &'a mut PublishWizardState,
    undo: &'a mut StudioUndoStack,
    modeler: &'a mut panels::modeler_panel::ModelerPanelState,
    fracture: &'a mut panels::fracture_panel::FracturePanelState,
    terrain_planet: &'a mut panels::terrain_planet_panel::TerrainPlanetPanelState,
    anim_2d: &'a mut panels::anim_2d_panel::Anim2dPanelState,
    shading_audio: &'a mut panels::shading_audio_panel::ShadingAudioPanelState,
    scripting: &'a mut panels::scripting_nodes_panel::ScriptingNodesPanelState,
    debug_coedit: &'a mut panels::debug_coedit_panel::DebugCoeditPanelState,
    deploy_eco: &'a mut panels::deploy_ecosystem_panel::DeployEcosystemPanelState,
    ctrl_tools: &'a mut ControllerDevToolsState,
    bridge: &'a mut StudioSceneBridge,
    glass_cfg: &'a GlassSurfaceConfig,
    floating_glass_rects: &'a mut Vec<(u64, egui::Rect, f32)>,
}

impl TabViewer for StudioDockViewer<'_> {
    type Tab = StudioTab;

    fn id(&mut self, tab: &mut Self::Tab) -> egui::Id {
        egui::Id::new(tab)
    }

    fn title(&mut self, tab: &mut Self::Tab) -> egui::WidgetText {
        tab.title().into()
    }

    fn clear_background(&self, tab: &Self::Tab) -> bool {
        !matches!(tab, StudioTab::Viewport)
    }

    fn ui(&mut self, ui: &mut egui::Ui, tab: &mut Self::Tab) {
        match tab {
            StudioTab::Hierarchy => hierarchy::render_hierarchy_ui(ui, self.hierarchy),
            StudioTab::Viewport => {
                let r = ui.max_rect();
                self.bridge.viewport_rect_pts = Some([r.left(), r.top(), r.width(), r.height()]);
                let (top_pill, bottom_pill) =
                    viewport::render_viewport_ui(ui, self.viewport, self.glass_cfg);
                self.floating_glass_rects.push((1, top_pill, 12.0));
                self.floating_glass_rects.push((2, bottom_pill, 10.0));
            }
            StudioTab::Inspector => inspector::render_inspector_ui(
                ui,
                self.hierarchy,
                self.gizmos,
                self.inspector,
                self.undo,
            ),
            StudioTab::MaterialGraph => {
                material_graph::render_material_graph_ui(ui, self.material_graph);
            }
            StudioTab::WeslEditor => wesl_editor::render_wesl_editor_ui(ui, self.wesl_editor),
            StudioTab::Assets => assets_panel::render_assets_ui(ui, self.assets),
            StudioTab::Console => {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for entry in self.console.entries() {
                        let c = match entry.severity {
                            ConsoleSeverity::Info => tokens::COLOR_TEXT_PRIMARY,
                            ConsoleSeverity::Warn => tokens::COLOR_STATUS_WARN,
                            ConsoleSeverity::Error => tokens::COLOR_STATUS_ERR,
                        };
                        ui.label(
                            egui::RichText::new(format!("[{}] {}", entry.source, entry.message))
                                .color(c)
                                .monospace(),
                        );
                    }
                });
            }
            StudioTab::Profiler => profiler::render_profiler_ui(ui, self.profiler),
            StudioTab::AudioMixer => audio_mixer_ui::render_audio_mixer_ui(ui, self.audio_mixer),
            StudioTab::McpAudit => {
                mcp_panel::render_mcp_audit_ui(ui, self.mcp_audit, self.undo);
            }
            StudioTab::MultiplayerLab => {
                multiplayer_lab::render_multiplayer_lab_ui(ui, self.multiplayer_lab);
            }
            StudioTab::PublishWizard => {
                publish_wizard::render_publish_wizard_ui(ui, self.publish_wizard);
            }
            StudioTab::Modeler => {
                panels::modeler_panel::render_modeler_panel(ui, self.modeler, self.bridge);
            }
            StudioTab::Fracture => {
                panels::fracture_panel::render_fracture_panel(ui, self.fracture, self.bridge);
            }
            StudioTab::TerrainPlanet => {
                panels::terrain_planet_panel::render_terrain_planet_panel(ui, self.terrain_planet);
            }
            StudioTab::Anim2d => {
                panels::anim_2d_panel::render_anim_2d_panel(ui, self.anim_2d, self.bridge);
            }
            StudioTab::LookdevGi => {
                panels::shading_audio_panel::render_lookdev_gi_panel(
                    ui,
                    self.shading_audio,
                    self.bridge,
                );
            }
            StudioTab::AudioDsp => {
                panels::shading_audio_panel::render_audio_dsp_studio(
                    ui,
                    self.shading_audio,
                    self.audio_mixer,
                );
            }
            StudioTab::VaneBitIde => {
                panels::scripting_nodes_panel::render_vanebit_ide_panel(ui, self.scripting);
            }
            StudioTab::NodeScript => {
                panels::scripting_nodes_panel::render_node_script_panel(ui, self.scripting);
            }
            StudioTab::DebugCoedit => {
                panels::debug_coedit_panel::render_debug_coedit_panel(
                    ui,
                    self.debug_coedit,
                    self.ctrl_tools,
                );
            }
            StudioTab::DeployEcosystem => {
                panels::deploy_ecosystem_panel::render_deploy_ecosystem_panel(ui, self.deploy_eco);
            }
        }
    }
}

#[derive(SystemParam)]
struct StudioUiPanels<'w> {
    bar: ResMut<'w, StudioCommandBarState>,
    layout: ResMut<'w, StudioLayoutState>,
    hierarchy: ResMut<'w, StudioHierarchyState>,
    viewport: ResMut<'w, StudioViewportState>,
    gizmos: ResMut<'w, StudioGizmoState>,
    inspector: ResMut<'w, StudioInspectorState>,
    material_graph: ResMut<'w, MaterialGraphDoc>,
    wesl_editor: ResMut<'w, StudioWeslEditorState>,
    assets: ResMut<'w, StudioAssetsState>,
    console: Res<'w, StudioConsoleLog>,
    profiler: Res<'w, StudioProfilerState>,
    audio_mixer: ResMut<'w, StudioAudioMixerState>,
    mcp_audit: ResMut<'w, StudioMcpAuditState>,
    multiplayer_lab: ResMut<'w, MultiplayerLabSession>,
    publish_wizard: ResMut<'w, PublishWizardState>,
    undo: ResMut<'w, StudioUndoStack>,
    glass_cfg: ResMut<'w, GlassSurfaceConfig>,
    glass_queue: ResMut<'w, VaneGlassSurfaceQueue>,
    bridge: ResMut<'w, StudioSceneBridge>,
}

#[derive(SystemParam)]
struct StudioAuthoringPanels<'w> {
    modeler: ResMut<'w, panels::modeler_panel::ModelerPanelState>,
    fracture: ResMut<'w, panels::fracture_panel::FracturePanelState>,
    terrain_planet: ResMut<'w, panels::terrain_planet_panel::TerrainPlanetPanelState>,
    anim_2d: ResMut<'w, panels::anim_2d_panel::Anim2dPanelState>,
    shading_audio: ResMut<'w, panels::shading_audio_panel::ShadingAudioPanelState>,
    scripting: ResMut<'w, panels::scripting_nodes_panel::ScriptingNodesPanelState>,
    debug_coedit: ResMut<'w, panels::debug_coedit_panel::DebugCoeditPanelState>,
    deploy_eco: ResMut<'w, panels::deploy_ecosystem_panel::DeployEcosystemPanelState>,
    ctrl_tools: ResMut<'w, ControllerDevToolsState>,
}

const OMNI_COMMANDS: &[&str] = &[
    "Workspace: Scene",
    "Workspace: Model",
    "Workspace: World",
    "Workspace: Look & Audio",
    "Workspace: Code & Net",
    "Workspace: Animation",
    "Workspace: Multiplayer Lab",
    "Workspace: Deploy",
    "Toggle Liquid Glass",
    "Toggle Floor Grid",
    "Open Publish Wizard",
    "Appearance & Theme",
];

fn decode_logo_texture(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(vane_branding::VANTAGE_LOGO_PNG));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let buf_size = reader.output_buffer_size()?;
    let mut buf = vec![0_u8; buf_size];
    let info = reader.next_frame(&mut buf).ok()?;
    let raw = &buf[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => raw.to_vec(),
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity(raw.len() / 3 * 4);
            for &[r, g, b] in raw.as_chunks::<3>().0 {
                out.extend_from_slice(&[r, g, b, 255]);
            }
            out
        }
        png::ColorType::GrayscaleAlpha => {
            let mut out = Vec::with_capacity(raw.len() * 2);
            for &[l, a] in raw.as_chunks::<2>().0 {
                out.extend_from_slice(&[l, l, l, a]);
            }
            out
        }
        png::ColorType::Grayscale => {
            let mut out = Vec::with_capacity(raw.len() * 4);
            for &g in raw {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            out
        }
        png::ColorType::Indexed => return None,
    };
    let image = egui::ColorImage::from_rgba_unmultiplied(
        [info.width as usize, info.height as usize],
        &rgba,
    );
    Some(ctx.load_texture("vantage_logo_white", image, egui::TextureOptions::LINEAR))
}

fn render_omni_bar_modal(
    ctx: &egui::Context,
    bar: &mut StudioCommandBarState,
    layout: &mut StudioLayoutState,
    glass_cfg: &mut GlassSurfaceConfig,
    bridge: &mut StudioSceneBridge,
) -> Option<egui::Rect> {
    if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::K)) {
        bar.omni_bar_open = !bar.omni_bar_open;
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        bar.omni_bar_open = false;
        bar.settings_popover_open = false;
    }
    if !bar.omni_bar_open {
        return None;
    }

    let active_mode = glass_cfg.effective_mode();
    let mut painted_rect = None;
    let resp = egui::Window::new("Command Palette")
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .frame(
            tokens::transparent_glass_frame(active_mode, 14)
                .corner_radius(egui::CornerRadius::same(16)),
        )
        .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 68.0))
        .fixed_size(egui::vec2(440.0, 290.0))
        .show(ctx, |ui| {
            ui.add(
                egui::TextEdit::singleline(&mut bar.omni_query)
                    .hint_text("Type a command or workspace…")
                    .desired_width(f32::INFINITY),
            );
            ui.add_space(6.0);
            ui.separator();
            let ranked = vane_feel::rank_omni_commands(&bar.omni_query, OMNI_COMMANDS);
            egui::ScrollArea::vertical().show(ui, |ui| {
                for cmd in ranked {
                    if ui.selectable_label(false, cmd).clicked() {
                        match cmd {
                            "Workspace: Scene" => {
                                *layout =
                                    StudioLayoutState::from_preset(StudioWorkspacePreset::Layout);
                            }
                            "Workspace: Model" => {
                                *layout =
                                    StudioLayoutState::from_preset(StudioWorkspacePreset::Modeling);
                            }
                            "Workspace: World" => {
                                *layout =
                                    StudioLayoutState::from_preset(StudioWorkspacePreset::Terrain);
                            }
                            "Workspace: Look & Audio" => {
                                *layout = StudioLayoutState::from_preset(
                                    StudioWorkspacePreset::ShadingAudio,
                                );
                            }
                            "Workspace: Code & Net" => {
                                *layout = StudioLayoutState::from_preset(
                                    StudioWorkspacePreset::Scripting,
                                );
                            }
                            "Workspace: Animation" => {
                                *layout = StudioLayoutState::from_preset(
                                    StudioWorkspacePreset::Animation,
                                );
                            }
                            "Workspace: Multiplayer Lab" => {
                                *layout = StudioLayoutState::from_preset(
                                    StudioWorkspacePreset::MultiplayerLab,
                                );
                            }
                            "Workspace: Deploy" => {
                                *layout =
                                    StudioLayoutState::from_preset(StudioWorkspacePreset::Deploy);
                            }
                            "Toggle Liquid Glass" => {
                                let next = !glass_cfg.is_glass_enabled();
                                glass_cfg.set_glass_enabled(next);
                                let _ = glass_cfg.save();
                            }
                            "Toggle Floor Grid" => bridge.show_grid = !bridge.show_grid,
                            "Open Publish Wizard" => bar.open_publish_wizard = true,
                            "Appearance & Theme" => bar.settings_popover_open = true,
                            _ => {}
                        }
                        bar.omni_bar_open = false;
                        bar.omni_query.clear();
                    }
                }
            });
        });
    if let Some(inner) = resp {
        painted_rect = Some(inner.response.rect);
    }
    painted_rect
}

#[expect(
    clippy::too_many_lines,
    reason = "Floating Appearance popover with Liquid Glass toggle, 6 Color Themes, and GI mode selector"
)]
fn render_settings_popover(
    ctx: &egui::Context,
    bar: &mut StudioCommandBarState,
    glass_cfg: &mut GlassSurfaceConfig,
) -> Option<egui::Rect> {
    if !bar.settings_popover_open {
        return None;
    }

    let accent = tokens::accent_color(glass_cfg.accent_theme);
    let on_accent = tokens::on_accent_color(glass_cfg.accent_theme);

    let popover_frame = egui::Frame::NONE
        .fill(egui::Color32::from_rgb(19, 24, 33))
        .stroke(egui::Stroke::new(
            1.0,
            egui::Color32::from_rgba_unmultiplied(255, 255, 255, 42),
        ))
        .corner_radius(egui::CornerRadius::same(14))
        .shadow(egui::Shadow {
            offset: [0, 8],
            blur: 24,
            spread: 0,
            color: egui::Color32::from_black_alpha(150),
        })
        .inner_margin(egui::Margin::same(14));

    let resp = egui::Window::new("Appearance")
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .frame(popover_frame)
        .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-14.0, 50.0))
        .fixed_size(egui::vec2(268.0, 212.0))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("Appearance")
                        .strong()
                        .size(14.0)
                        .color(tokens::COLOR_TEXT_PRIMARY),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("×").clicked() {
                        bar.settings_popover_open = false;
                    }
                });
            });
            ui.add_space(6.0);
            ui.separator();
            ui.add_space(6.0);

            let mut glass_on = glass_cfg.is_glass_enabled();
            if ui.checkbox(&mut glass_on, "Liquid Glass").changed() {
                glass_cfg.set_glass_enabled(glass_on);
                let _ = glass_cfg.save();
            }

            ui.add_space(8.0);
            ui.label(
                egui::RichText::new("Color Theme")
                    .size(12.0)
                    .color(tokens::COLOR_TEXT_MUTED),
            );
            ui.add_space(4.0);
            egui::Grid::new("vantage_theme_grid")
                .spacing(egui::vec2(6.0, 6.0))
                .show(ui, |ui| {
                    for (idx, theme) in AccentTheme::ALL.iter().copied().enumerate() {
                        let selected = glass_cfg.accent_theme == theme;
                        let swatch = tokens::accent_color(theme);
                        let (rect, resp) =
                            ui.allocate_exact_size(egui::vec2(80.0, 28.0), egui::Sense::click());
                        let p = ui.painter();
                        p.rect_filled(
                            rect,
                            egui::CornerRadius::same(8),
                            if selected {
                                accent
                            } else if resp.hovered() {
                                egui::Color32::from_rgba_unmultiplied(255, 255, 255, 24)
                            } else {
                                egui::Color32::from_rgba_unmultiplied(255, 255, 255, 12)
                            },
                        );
                        p.rect_stroke(
                            rect,
                            egui::CornerRadius::same(8),
                            egui::Stroke::new(
                                1.0,
                                if selected {
                                    accent
                                } else {
                                    egui::Color32::from_rgba_unmultiplied(255, 255, 255, 24)
                                },
                            ),
                            egui::StrokeKind::Inside,
                        );
                        p.circle_filled(
                            egui::pos2(rect.left() + 12.0, rect.center().y),
                            4.5,
                            if selected { on_accent } else { swatch },
                        );
                        p.text(
                            egui::pos2(rect.left() + 22.0, rect.center().y),
                            egui::Align2::LEFT_CENTER,
                            theme.label(),
                            egui::FontId::proportional(11.5),
                            if selected {
                                on_accent
                            } else {
                                tokens::COLOR_TEXT_PRIMARY
                            },
                        );
                        if resp.clicked() {
                            glass_cfg.accent_theme = theme;
                            let _ = glass_cfg.save();
                        }
                        if (idx + 1) % 3 == 0 {
                            ui.end_row();
                        }
                    }
                });

            ui.add_space(8.0);
            ui.label(
                egui::RichText::new("GI Mode")
                    .size(12.0)
                    .color(tokens::COLOR_TEXT_MUTED),
            );
            ui.horizontal(|ui| {
                for (label, tier) in [
                    ("Baked", vane_render::GiTier::Tier1Baked),
                    ("Voxel 2A", vane_render::GiTier::Tier2VoxelGiModeA),
                    ("Voxel 2B", vane_render::GiTier::Tier2VoxelGiModeB),
                ] {
                    ui.selectable_value(&mut bar.gi_tier, tier, label);
                }
            });
        });

    resp.map(|inner| inner.response.rect)
}

fn studio_ui_system(
    mut contexts: EguiContexts,
    mut panels: StudioUiPanels,
    mut authoring: StudioAuthoringPanels,
    mut logo_handle: Local<Option<egui::TextureHandle>>,
) {
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    if logo_handle.is_none() {
        *logo_handle = decode_logo_texture(ctx);
    }
    let logo_id = logo_handle.as_ref().map(egui::TextureHandle::id);

    tokens::apply_vane_theme_config(ctx, &panels.glass_cfg);
    panels.glass_queue.begin_frame(ctx.pixels_per_point());

    let dock_style = layout::studio_dock_style_for_theme(
        ctx.global_style().as_ref(),
        panels.glass_cfg.accent_theme,
    );
    let mut viewport_ui = egui::Ui::new(
        ctx.clone(),
        egui::Id::new("vane_vantage_studio_viewport"),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(ctx.viewport_rect()),
    );

    // Solid top command bar (NOT pushed to GPU glass queue — docked IDE chrome stays sharp solid).
    let _bar_rect = command_bar::render_command_bar(
        &mut viewport_ui,
        &mut panels.bar,
        &mut panels.layout,
        &panels.glass_cfg,
        logo_id,
    );

    panels.bridge.viewport_rect_pts = None;
    let mut floating_glass_rects: Vec<(u64, egui::Rect, f32)> = Vec::new();

    let mut viewer = StudioDockViewer {
        hierarchy: &mut panels.hierarchy,
        viewport: &mut panels.viewport,
        gizmos: &mut panels.gizmos,
        inspector: &mut panels.inspector,
        material_graph: &mut panels.material_graph,
        wesl_editor: &mut panels.wesl_editor,
        assets: &mut panels.assets,
        console: &panels.console,
        profiler: &panels.profiler,
        audio_mixer: &mut panels.audio_mixer,
        mcp_audit: &mut panels.mcp_audit,
        multiplayer_lab: &mut panels.multiplayer_lab,
        publish_wizard: &mut panels.publish_wizard,
        undo: &mut panels.undo,
        modeler: &mut authoring.modeler,
        fracture: &mut authoring.fracture,
        terrain_planet: &mut authoring.terrain_planet,
        anim_2d: &mut authoring.anim_2d,
        shading_audio: &mut authoring.shading_audio,
        scripting: &mut authoring.scripting,
        debug_coedit: &mut authoring.debug_coedit,
        deploy_eco: &mut authoring.deploy_eco,
        ctrl_tools: &mut authoring.ctrl_tools,
        bridge: &mut panels.bridge,
        glass_cfg: &panels.glass_cfg,
        floating_glass_rects: &mut floating_glass_rects,
    };

    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(egui::Color32::TRANSPARENT))
        .show(&mut viewport_ui, |ui| {
            DockArea::new(&mut panels.layout.dock_state)
                .style(dock_style)
                .show_inside(ui, &mut viewer);
        });

    // Queue ONLY floating chrome over the live 3D viewport (never docked solid panels).
    for (id, r, radius) in floating_glass_rects {
        if r.width() > 20.0 && r.height() > 14.0 {
            panels.glass_queue.push(GlassRegionSpec::panel(
                id,
                [r.left(), r.top(), r.width(), r.height()],
                radius,
                1,
            ));
        }
    }

    if let Some(r) = render_omni_bar_modal(
        ctx,
        &mut panels.bar,
        &mut panels.layout,
        &mut panels.glass_cfg,
        &mut panels.bridge,
    ) {
        panels.glass_queue.push(GlassRegionSpec::panel(
            3,
            [r.left(), r.top(), r.width(), r.height()],
            16.0,
            2,
        ));
    }

    // Appearance popover sits over the solid opaque Inspector dock, so it uses an elevated solid
    // card with drop shadow (zero text bleed-through!).
    let _ = render_settings_popover(ctx, &mut panels.bar, &mut panels.glass_cfg);
}

/// Runs Vane VANTAGE natively:
/// - `--headless-smoke`: runs a 1-tick `MinimalPlugins` ECS verification check and exits cleanly.
/// - Default: opens the full windowed Bevy `0.20.1` + `wgpu 30` + `vane-glass-wgpu` + `egui_dock`
///   Pro IDE with live 3D HDR viewport and 8 Blender-style authoring workspaces.
///
/// # Errors
/// Returns [`StudioError`] if Studio initialization fails.
pub fn run_vane_studio(cfg: &StudioCliConfig) -> Result<(), StudioError> {
    let mut glass_cfg = GlassSurfaceConfig::load_or_default();
    if let Some(override_mode) = cfg.glass_mode {
        glass_cfg.mode = override_mode;
        glass_cfg.reduce_transparency_override = false;
    }
    if let Some(override_theme) = cfg.accent_theme {
        glass_cfg.accent_theme = override_theme;
    }

    let mut app = App::new();
    if cfg.headless_smoke {
        app.add_plugins((MinimalPlugins, VaneStudioAppPlugin));
    } else {
        app.add_plugins((
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "Vane VANTAGE — Authoring Studio".to_owned(),
                        resolution: WindowResolution::new(1440, 900),
                        ..default()
                    }),
                    ..default()
                })
                .disable::<bevy::log::LogPlugin>(),
            FrameTimeDiagnosticsPlugin::default(),
            EntityCountDiagnosticsPlugin::default(),
            EguiPlugin::default(),
            VaneGlassRenderPlugin,
            VaneStudioAppPlugin,
        ));
        if let Some(render_app) = app.get_sub_app_mut(bevy::render::RenderApp) {
            render_app.configure_sets(
                bevy::core_pipeline::Core3d,
                VaneGlassRenderSystems::Composite.before(bevy_egui::render::egui_pass),
            );
        }
    }

    app.insert_resource(glass_cfg);
    if cfg.open_settings
        && let Some(mut bar) = app.world_mut().get_resource_mut::<StudioCommandBarState>()
    {
        bar.settings_popover_open = true;
    }
    if let Some(preset) = cfg.workspace {
        app.insert_resource(StudioLayoutState::from_preset(preset));
    }
    if let Some(dir) = &cfg.project_dir
        && let Some(mut assets) = app.world_mut().get_resource_mut::<StudioAssetsState>()
    {
        assets.scan_directory(dir);
    }

    if cfg.headless_smoke {
        app.update();
        tracing::info!(
            studio = vane_branding::STUDIO_OFFICIAL_NAME,
            "Vane VANTAGE headless smoke update passed cleanly"
        );
    } else {
        app.run();
    }
    Ok(())
}
