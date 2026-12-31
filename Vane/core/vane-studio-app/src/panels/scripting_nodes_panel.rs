//! Live **`VaneBit` (`.vbt`) Code IDE** (lowered 1:1 to `MoonBit` 1.0 via `vane-vanebit`) AND
//! interactive **`egui-snarl 0.12.0`** Visual Node Script Graph (`vane-node-script`).

use bevy::prelude::*;
use bevy_egui::egui;
use egui_snarl::ui::{PinInfo, SnarlStyle, SnarlViewer, SnarlWidget};
use egui_snarl::{InPin, NodeId, OutPin, Snarl};
use vane_node_script::{EventNodeKind, NodeScriptGraph, SpatialEventWire};
use vane_ui_theme::tokens;
use vane_vanebit::{CompileTarget, compile_vbt_to_mbt};

/// Persistent `VaneBit` IDE + `egui-snarl` node graph state.
#[derive(Resource, Debug, Clone)]
pub struct ScriptingNodesPanelState {
    /// Editable `.vbt` source code.
    pub vbt_source: String,
    /// Last lowered `MoonBit` 1.0 preview output.
    pub moonbit_preview: String,
    /// Last syntax/lower error message.
    pub compiler_error: Option<String>,
    /// Live bidirectional `egui-snarl` + 3D spatial event graph.
    pub node_graph: NodeScriptGraph,
}

impl Default for ScriptingNodesPanelState {
    fn default() -> Self {
        let mut node_graph = NodeScriptGraph::default();
        node_graph.add_spatial_wire(SpatialEventWire {
            source_entity: "airlock_switch".to_owned(),
            target_entity: "blast_door".to_owned(),
            target_action: "open".to_owned(),
            condition_expr: Some("power_ok".to_owned()),
            delay_ticks: 30,
        });
        // Space out node positions horizontally for crisp readability in `egui-snarl`.
        for (idx, id) in node_graph
            .snarl
            .node_ids()
            .map(|(id, _)| id)
            .collect::<Vec<_>>()
            .into_iter()
            .enumerate()
        {
            if let Some(info) = node_graph.snarl.get_node_info_mut(id) {
                #[expect(clippy::cast_precision_loss, reason = "Initial node count <= 8")]
                let x = 20.0 + (idx % 2) as f32 * 265.0;
                #[expect(clippy::cast_precision_loss, reason = "Initial node count <= 8")]
                let y = -100.0 + (idx / 2) as f32 * 165.0;
                info.pos = egui::pos2(x, y);
            }
        }

        let vbt_source = "@export(min: 1.0, max: 30.0)\nvar speed = 12.0\n\n@synced\nvar energy = 100.0\n\non_tick(dt) {\n  wait(0.5)\n}\n".to_owned();
        let (moonbit_preview, compiler_error) =
            match compile_vbt_to_mbt(&vbt_source, "studio_script.vbt", CompileTarget::Client) {
                Ok(m) => (m.mbt_source, None),
                Err(e) => (String::new(), Some(e.to_string())),
            };
        Self {
            vbt_source,
            moonbit_preview,
            compiler_error,
            node_graph,
        }
    }
}

struct VaneSnarlViewer;

impl SnarlViewer<EventNodeKind> for VaneSnarlViewer {
    fn title(&mut self, node: &EventNodeKind) -> String {
        match node {
            EventNodeKind::TriggerSource { .. } => "Trigger Source".to_owned(),
            EventNodeKind::ConditionGate { .. } => "Condition Gate".to_owned(),
            EventNodeKind::DelayTicks { .. } => "Delay (60 Hz Ticks)".to_owned(),
            EventNodeKind::ActionTarget { .. } => "Action Target".to_owned(),
        }
    }

    fn inputs(&mut self, node: &EventNodeKind) -> usize {
        usize::from(!matches!(node, EventNodeKind::TriggerSource { .. }))
    }

    fn outputs(&mut self, node: &EventNodeKind) -> usize {
        usize::from(!matches!(node, EventNodeKind::ActionTarget { .. }))
    }

    fn show_input(
        &mut self,
        _pin: &InPin,
        ui: &mut egui::Ui,
        _snarl: &mut Snarl<EventNodeKind>,
    ) -> impl egui_snarl::ui::SnarlPin + 'static {
        ui.label(
            egui::RichText::new("in")
                .size(10.5)
                .color(tokens::COLOR_TEXT_MUTED),
        );
        PinInfo::circle().with_fill(tokens::COLOR_ACCENT_PRIMARY)
    }

    fn show_output(
        &mut self,
        _pin: &OutPin,
        ui: &mut egui::Ui,
        _snarl: &mut Snarl<EventNodeKind>,
    ) -> impl egui_snarl::ui::SnarlPin + 'static {
        ui.label(
            egui::RichText::new("out")
                .size(10.5)
                .color(tokens::COLOR_TEXT_MUTED),
        );
        PinInfo::circle().with_fill(tokens::COLOR_STATUS_OK)
    }

    fn has_body(&mut self, _node: &EventNodeKind) -> bool {
        true
    }

    fn show_body(
        &mut self,
        node: NodeId,
        _inputs: &[InPin],
        _outputs: &[OutPin],
        ui: &mut egui::Ui,
        snarl: &mut Snarl<EventNodeKind>,
    ) {
        if let Some(n) = snarl.get_node_mut(node) {
            match n {
                EventNodeKind::TriggerSource { entity } => {
                    ui.add(egui::TextEdit::singleline(entity).desired_width(130.0));
                }
                EventNodeKind::ConditionGate { condition_expr } => {
                    ui.add(egui::TextEdit::singleline(condition_expr).desired_width(130.0));
                }
                EventNodeKind::DelayTicks { ticks } => {
                    ui.add(egui::DragValue::new(ticks).suffix(" ticks"));
                }
                EventNodeKind::ActionTarget { entity, action } => {
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(entity).desired_width(82.0));
                        ui.add(egui::TextEdit::singleline(action).desired_width(70.0));
                    });
                }
            }
        }
    }
}

/// Renders the live `VaneBit` (`.vbt`) IDE and `MoonBit` 1.0 lowering preview.
pub fn render_vanebit_ide_panel(ui: &mut egui::Ui, state: &mut ScriptingNodesPanelState) {
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new("VaneBit (.vbt) -> MoonBit 1.0 Compiler")
                .strong()
                .color(tokens::COLOR_ACCENT_PRIMARY),
        );
        if ui.button("Compile Now").clicked() {
            match compile_vbt_to_mbt(
                &state.vbt_source,
                "studio_script.vbt",
                CompileTarget::Client,
            ) {
                Ok(m) => {
                    state.moonbit_preview = m.mbt_source;
                    state.compiler_error = None;
                }
                Err(e) => {
                    state.compiler_error = Some(e.to_string());
                }
            }
        }
    });
    if let Some(err) = &state.compiler_error {
        ui.label(
            egui::RichText::new(err)
                .color(tokens::COLOR_STATUS_ERR)
                .monospace(),
        );
    }
    ui.columns(2, |cols| {
        cols[0].label(egui::RichText::new("Source (.vbt)").strong());
        let resp = cols[0].add(
            egui::TextEdit::multiline(&mut state.vbt_source)
                .code_editor()
                .desired_rows(12)
                .desired_width(f32::INFINITY),
        );
        if resp.changed() {
            match compile_vbt_to_mbt(
                &state.vbt_source,
                "studio_script.vbt",
                CompileTarget::Client,
            ) {
                Ok(m) => {
                    state.moonbit_preview = m.mbt_source;
                    state.compiler_error = None;
                }
                Err(e) => {
                    state.compiler_error = Some(e.to_string());
                }
            }
        }
        cols[1].label(egui::RichText::new("Lowered MoonBit 1.0").strong());
        cols[1].add(
            egui::TextEdit::multiline(&mut state.moonbit_preview)
                .code_editor()
                .interactive(false)
                .desired_rows(12)
                .desired_width(f32::INFINITY),
        );
    });
}

/// Renders the real interactive `egui-snarl 0.12.0` visual node graph bound to `vane-node-script`.
pub fn render_node_script_panel(ui: &mut egui::Ui, state: &mut ScriptingNodesPanelState) {
    let rect = ui.max_rect();
    ui.painter()
        .rect_filled(rect, 0.0, egui::Color32::from_rgb(10, 14, 21));
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new("Visual Node Script (egui-snarl 0.12)")
                .strong()
                .color(tokens::COLOR_ACCENT_PRIMARY),
        );
        if ui.button("Emit .vbt").clicked() {
            state.vbt_source = state.node_graph.emit_vanebit();
            if let Ok(m) = compile_vbt_to_mbt(
                &state.vbt_source,
                "studio_script.vbt",
                CompileTarget::Client,
            ) {
                state.moonbit_preview = m.mbt_source;
                state.compiler_error = None;
            }
        }
    });
    let mut viewer = VaneSnarlViewer;
    let style = SnarlStyle {
        bg_pattern: Some(egui_snarl::ui::BackgroundPattern::grid(
            egui::vec2(28.0, 28.0),
            0.0,
        )),
        ..SnarlStyle::default()
    };
    SnarlWidget::new()
        .id(egui::Id::new("vane_vantage_snarl_graph"))
        .style(style)
        .show(&mut state.node_graph.snarl, &mut viewer, ui);
}
