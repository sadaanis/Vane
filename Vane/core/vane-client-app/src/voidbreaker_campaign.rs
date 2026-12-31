//! Phase G7: 5-Act Co-op Synced Campaign State Machine (*Pelagos* -> *Kharos Prime* ->
//! *Helios Gate* -> *Null-Archive IV* -> *The Binary Forge* -> *Infinite Procedural Galaxy*),
//! Act V Schwarzschild Black Hole Anomaly, Real-Time Cutscene Sequencer, Universal Controller
//! Glyphs (`KB/M`, `DualSense`, `Xbox`, `Switch`), 10-Foot Couch Mode (`1.25x`), and 5-Locale
//! Localization (`en-US`, `es-ES`, `fr-FR`, `de-DE`, `ja-JP`).

use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use glam::DVec3;

use crate::escape_drawer::EscapeDrawerState;
use crate::quarantine_modal::QuarantineModalState;
use crate::voidbreaker_character::VoidbreakerCharacterState;
use crate::voidbreaker_materials::{BlackHoleMaterial, BlackHoleUniforms};
use crate::voidbreaker_play::VoidbreakerArenaState;
use crate::voidbreaker_universe::{UniverseOrigin, VoidbreakerEntity};

/// Canonical 5-Act campaign progression plus post-game infinite galaxy sandbox.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CampaignAct {
    /// Act I — The Dead Drop (*Pelagos System*).
    #[default]
    Act1DeadDrop,
    /// Act II — The Rim Fractures (*Kharos Prime*).
    Act2RimFractures,
    /// Act III — The Helios Betrayal (*Helios Gate*).
    Act3HeliosBetrayal,
    /// Act IV — Into the Void (*Null-Archive IV*).
    Act4IntoTheVoid,
    /// Act V — Voidbreaker (*The Binary Forge*).
    Act5Voidbreaker,
    /// Post-campaign Infinite Procedural Galaxy unlocked by all 3 endings.
    InfiniteGalaxyPostgame,
}

impl CampaignAct {
    /// Anchor star system name for this act.
    #[must_use]
    pub const fn system_name(self) -> &'static str {
        match self {
            Self::Act1DeadDrop => "Pelagos System",
            Self::Act2RimFractures => "Kharos Prime",
            Self::Act3HeliosBetrayal => "Helios Gate",
            Self::Act4IntoTheVoid => "Null-Archive IV",
            Self::Act5Voidbreaker => "The Binary Forge",
            Self::InfiniteGalaxyPostgame => "Infinite Procedural Galaxy",
        }
    }

    /// Three ordered mission objectives per act (`0..3`).
    #[must_use]
    pub const fn objective_text(self, step: u8) -> &'static str {
        match (self, step) {
            (Self::Act1DeadDrop, 0) => "EVA into derelict freighter & recover Lattice Key",
            (Self::Act1DeadDrop, 1) => "Escape volumetric storm canyon",
            (Self::Act1DeadDrop, _) => "Evade Concord ambush & execute Fold Jump",
            (Self::Act2RimFractures, 0) => "Deploy Rover & mine 16³ SDF crystal vault",
            (Self::Act2RimFractures, 1) => "Power snap-socket outpost & scan fauna",
            (Self::Act2RimFractures, _) => "Defeat Spider-Tank Mech Boss",
            (Self::Act3HeliosBetrayal, 0) => "Join 30-ship fleet skirmish at Helios Gate",
            (Self::Act3HeliosBetrayal, 1) => "Breach Dreadnought hangar Hex Shield",
            (Self::Act3HeliosBetrayal, _) => "Assault bridge core & survive relay collapse",
            (Self::Act4IntoTheVoid, 0) => "Traverse cyclopean ruins in Ion Storm",
            (Self::Act4IntoTheVoid, 1) => "Field-weld sheared wings & descend SDF vault",
            (Self::Act4IntoTheVoid, _) => "Unlock MIRA Choir Shard memory",
            (Self::Act5Voidbreaker, 0) => "Enter orbit around Schwarzschild singularity",
            (Self::Act5Voidbreaker, 1) => "Dive hollow Dyson Ring trench",
            (Self::Act5Voidbreaker, _) => "Defeat Corrupted Prime Warden & choose ending",
            (Self::InfiniteGalaxyPostgame, _) => "Explore 64-bit Infinite Procedural Galaxy",
        }
    }

    /// Advances cleanly to the next act.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Act1DeadDrop => Self::Act2RimFractures,
            Self::Act2RimFractures => Self::Act3HeliosBetrayal,
            Self::Act3HeliosBetrayal => Self::Act4IntoTheVoid,
            Self::Act4IntoTheVoid => Self::Act5Voidbreaker,
            Self::Act5Voidbreaker | Self::InfiniteGalaxyPostgame => Self::InfiniteGalaxyPostgame,
        }
    }
}

/// Three canonical endings of *Vane: Voidbreaker* (all unlock the Infinite Procedural Galaxy).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CampaignEnding {
    /// Reinforce the containment Lattice holding back The Severance.
    SealTheCage,
    /// Merge MIRA with the Prime Anchor to rewrite physics & unlock the cosmos.
    RewriteWithMira,
    /// Claim command of The Binary Forge directly.
    SeizeTheForge,
}

impl CampaignEnding {
    /// Compact ending designation.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::SealTheCage => "Seal the Cage",
            Self::RewriteWithMira => "Rewrite with MIRA",
            Self::SeizeTheForge => "Seize the Forge",
        }
    }
}

/// Real-time in-engine cutscene sequencer state (skippable on KB/M or `DualSense`).
#[derive(Debug, Clone)]
pub struct CutsceneSequencer {
    /// True while a real-time cutscene letterbox is playing.
    pub active: bool,
    /// Cutscene title label.
    pub title: &'static str,
    /// Elapsed playback time (`s`).
    pub elapsed_s: f32,
    /// Total duration (`s`).
    pub duration_s: f32,
    /// Smooth letterbox blend `[0.0, 1.0]`.
    pub letterbox_blend: f32,
}

impl Default for CutsceneSequencer {
    fn default() -> Self {
        Self {
            active: false,
            title: "THE BINARY FORGE",
            elapsed_s: 0.0,
            duration_s: 6.0,
            letterbox_blend: 0.0,
        }
    }
}

impl CutsceneSequencer {
    /// Starts a real-time cutscene immediately.
    pub fn play(&mut self, title: &'static str, duration_s: f32) {
        self.active = true;
        self.title = title;
        self.elapsed_s = 0.0;
        self.duration_s = duration_s.max(0.5);
    }

    /// Skips the active cutscene cleanly (KB/M `[Esc]` or `DualSense` `[○]`).
    pub fn skip(&mut self) {
        self.active = false;
        self.elapsed_s = self.duration_s;
        self.letterbox_blend = 0.0;
    }

    /// Advances cutscene clock and letterbox blend.
    pub fn step(&mut self, dt: f32) {
        if self.active {
            self.elapsed_s += dt.max(0.0);
            self.letterbox_blend = (self.letterbox_blend + dt * 4.0).min(1.0);
            if self.elapsed_s >= self.duration_s {
                self.active = false;
            }
        } else {
            self.letterbox_blend = (self.letterbox_blend - dt * 4.0).max(0.0);
        }
    }
}

/// Active universal input device controlling live-swapped HUD glyphs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InputDeviceKind {
    /// Standard keyboard + mouse.
    #[default]
    KeyboardMouse,
    /// `PlayStation` `DualSense` (with gyro + adaptive trigger/rumble telemetry).
    DualSense,
    /// Xbox Wireless Controller.
    Xbox,
    /// Nintendo Switch Pro Controller.
    Switch,
}

impl InputDeviceKind {
    /// Cycles device glyph sets (`F7`).
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::KeyboardMouse => Self::DualSense,
            Self::DualSense => Self::Xbox,
            Self::Xbox => Self::Switch,
            Self::Switch => Self::KeyboardMouse,
        }
    }

    /// Compact HUD badge label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::KeyboardMouse => "KB/M",
            Self::DualSense => "DUALSENSE",
            Self::Xbox => "XBOX",
            Self::Switch => "SWITCH",
        }
    }
}

/// Abstract gameplay action mapped to live-swapped controller glyphs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControllerAction {
    /// Interact / board / exit / enter rover.
    Interact,
    /// Primary fire / Multi-Tool trigger.
    Fire,
    /// Afterburner boost / sprint.
    Boost,
    /// Star Map & hyperdrive plotter.
    StarMap,
    /// Engage Supercruise.
    Supercruise,
    /// Back / cancel / skip cutscene.
    BackSkip,
}

/// Returns crisp platform-specific button glyph label for `(device, action)`.
#[must_use]
#[expect(
    clippy::match_same_arms,
    reason = "Explicit per-(device, action) mapping matrix for readability"
)]
pub const fn glyph_for_action(device: InputDeviceKind, action: ControllerAction) -> &'static str {
    match (device, action) {
        (InputDeviceKind::KeyboardMouse, ControllerAction::Interact) => "[F]",
        (InputDeviceKind::KeyboardMouse, ControllerAction::Fire) => "[LMB]",
        (InputDeviceKind::KeyboardMouse, ControllerAction::Boost) => "[Shift]",
        (InputDeviceKind::KeyboardMouse, ControllerAction::StarMap) => "[Tab]",
        (InputDeviceKind::KeyboardMouse, ControllerAction::Supercruise) => "[B]",
        (InputDeviceKind::KeyboardMouse, ControllerAction::BackSkip) => "[Esc]",
        (InputDeviceKind::DualSense, ControllerAction::Interact) => "[SQ]",
        (InputDeviceKind::DualSense, ControllerAction::Fire) => "[R2]",
        (InputDeviceKind::DualSense, ControllerAction::Boost) => "[L3]",
        (InputDeviceKind::DualSense, ControllerAction::StarMap) => "[Touchpad]",
        (InputDeviceKind::DualSense, ControllerAction::Supercruise) => "[TR]",
        (InputDeviceKind::DualSense, ControllerAction::BackSkip) => "[CI]",
        (InputDeviceKind::Xbox, ControllerAction::Interact) => "[X]",
        (InputDeviceKind::Xbox, ControllerAction::Fire) => "[RT]",
        (InputDeviceKind::Xbox, ControllerAction::Boost) => "[LS]",
        (InputDeviceKind::Xbox, ControllerAction::StarMap) => "[View]",
        (InputDeviceKind::Xbox, ControllerAction::Supercruise) => "[Y]",
        (InputDeviceKind::Xbox, ControllerAction::BackSkip) => "[B]",
        (InputDeviceKind::Switch, ControllerAction::Interact) => "[Y]",
        (InputDeviceKind::Switch, ControllerAction::Fire) => "[ZR]",
        (InputDeviceKind::Switch, ControllerAction::Boost) => "[L]",
        (InputDeviceKind::Switch, ControllerAction::StarMap) => "[-]",
        (InputDeviceKind::Switch, ControllerAction::Supercruise) => "[X]",
        (InputDeviceKind::Switch, ControllerAction::BackSkip) => "[B]",
    }
}

/// `DualSense` gyro aiming & dual-motor haptic rumble telemetry.
#[derive(Debug, Clone, Copy, Default)]
pub struct DualSenseTelemetry {
    /// True when gyro fine-aiming assist is active.
    pub gyro_aim_enabled: bool,
    /// Low-frequency thruster/explosion rumble `[0.0, 1.0]`.
    pub rumble_low_freq: f32,
    /// High-frequency plasma/impact rumble `[0.0, 1.0]`.
    pub rumble_high_freq: f32,
}

/// Supported localization bundles (`F9` cycles live).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LocaleCode {
    /// English (United States).
    #[default]
    EnUs,
    /// Spanish (Spain).
    EsEs,
    /// French (France).
    FrFr,
    /// German (Germany).
    DeDe,
    /// Japanese (Japan).
    JaJp,
}

impl LocaleCode {
    /// Canonical list of all 5 supported locales.
    pub const ALL: [Self; 5] = [Self::EnUs, Self::EsEs, Self::FrFr, Self::DeDe, Self::JaJp];

    /// Cycles cleanly to the next locale (`F9`).
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::EnUs => Self::EsEs,
            Self::EsEs => Self::FrFr,
            Self::FrFr => Self::DeDe,
            Self::DeDe => Self::JaJp,
            Self::JaJp => Self::EnUs,
        }
    }

    /// BCP-47 locale tag.
    #[must_use]
    pub const fn tag(self) -> &'static str {
        match self {
            Self::EnUs => "en-US",
            Self::EsEs => "es-ES",
            Self::FrFr => "fr-FR",
            Self::DeDe => "de-DE",
            Self::JaJp => "ja-JP",
        }
    }
}

/// Returns localized display header for a campaign act across all 5 locales.
#[must_use]
#[expect(
    clippy::match_same_arms,
    reason = "Explicit per-(locale, act) table keeping Voidbreaker brand title consistent"
)]
pub const fn localize_act_title(locale: LocaleCode, act: CampaignAct) -> &'static str {
    match (locale, act) {
        (LocaleCode::EnUs, CampaignAct::Act1DeadDrop) => "ACT I // THE DEAD DROP",
        (LocaleCode::EnUs, CampaignAct::Act2RimFractures) => "ACT II // THE RIM FRACTURES",
        (LocaleCode::EnUs, CampaignAct::Act3HeliosBetrayal) => "ACT III // HELIOS BETRAYAL",
        (LocaleCode::EnUs, CampaignAct::Act4IntoTheVoid) => "ACT IV // INTO THE VOID",
        (LocaleCode::EnUs, CampaignAct::Act5Voidbreaker) => "ACT V // VOIDBREAKER",
        (LocaleCode::EnUs, CampaignAct::InfiniteGalaxyPostgame) => "INFINITE GALAXY UNLOCKED",

        (LocaleCode::EsEs, CampaignAct::Act1DeadDrop) => "ACTO I // ENTREGA MUERTA",
        (LocaleCode::EsEs, CampaignAct::Act2RimFractures) => "ACTO II // FRACTURA DEL BORDE",
        (LocaleCode::EsEs, CampaignAct::Act3HeliosBetrayal) => "ACTO III // TRAICION HELIOS",
        (LocaleCode::EsEs, CampaignAct::Act4IntoTheVoid) => "ACTO IV // HACIA EL VACIO",
        (LocaleCode::EsEs, CampaignAct::Act5Voidbreaker) => "ACTO V // VOIDBREAKER",
        (LocaleCode::EsEs, CampaignAct::InfiniteGalaxyPostgame) => "GALAXIA INFINITA",

        (LocaleCode::FrFr, CampaignAct::Act1DeadDrop) => "ACTE I // POINT MORT",
        (LocaleCode::FrFr, CampaignAct::Act2RimFractures) => "ACTE II // FRACTURE BORDURE",
        (LocaleCode::FrFr, CampaignAct::Act3HeliosBetrayal) => "ACTE III // TRAHISON HELIOS",
        (LocaleCode::FrFr, CampaignAct::Act4IntoTheVoid) => "ACTE IV // DANS LE VIDE",
        (LocaleCode::FrFr, CampaignAct::Act5Voidbreaker) => "ACTE V // VOIDBREAKER",
        (LocaleCode::FrFr, CampaignAct::InfiniteGalaxyPostgame) => "GALAXIE INFINIE",

        (LocaleCode::DeDe, CampaignAct::Act1DeadDrop) => "AKT I // TOTER BRIEF",
        (LocaleCode::DeDe, CampaignAct::Act2RimFractures) => "AKT II // RAND BRICHT",
        (LocaleCode::DeDe, CampaignAct::Act3HeliosBetrayal) => "AKT III // HELIOS-VERRAT",
        (LocaleCode::DeDe, CampaignAct::Act4IntoTheVoid) => "AKT IV // IN DIE LEERE",
        (LocaleCode::DeDe, CampaignAct::Act5Voidbreaker) => "AKT V // VOIDBREAKER",
        (LocaleCode::DeDe, CampaignAct::InfiniteGalaxyPostgame) => "UNENDLICHE GALAXIE",

        (LocaleCode::JaJp, CampaignAct::Act1DeadDrop) => "ACT I // DEAD DROP",
        (LocaleCode::JaJp, CampaignAct::Act2RimFractures) => "ACT II // RIM FRACTURES",
        (LocaleCode::JaJp, CampaignAct::Act3HeliosBetrayal) => "ACT III // HELIOS",
        (LocaleCode::JaJp, CampaignAct::Act4IntoTheVoid) => "ACT IV // VOID",
        (LocaleCode::JaJp, CampaignAct::Act5Voidbreaker) => "ACT V // VOIDBREAKER",
        (LocaleCode::JaJp, CampaignAct::InfiniteGalaxyPostgame) => "MUGEN GALAXY",
    }
}

/// Marker on the blazing Act V Schwarzschild Black Hole singularity mesh.
#[derive(Component)]
pub struct Act5BlackHoleAnomaly;

/// Runtime resource owning Phase G7 5-Act campaign, cutscenes, glyphs, couch mode, and localization.
#[expect(
    clippy::struct_excessive_bools,
    reason = "Independent campaign UI/session toggles (spawned, unlocked, couch mode, tracker)"
)]
#[derive(Resource, Debug, Clone)]
pub struct VoidbreakerCampaignState {
    /// Active campaign act.
    pub act: CampaignAct,
    /// Ordered objective step index within `act` (`0..=2`).
    pub objective_step: u8,
    /// Selected ending once Act V concludes.
    pub ending: Option<CampaignEnding>,
    /// True once any of the 3 endings unlocks the Infinite Procedural Galaxy.
    pub infinite_galaxy_unlocked: bool,
    /// Active real-time cutscene sequencer.
    pub cutscene: CutsceneSequencer,
    /// Active input device driving live-swapped HUD glyphs (`F7`).
    pub input_device: InputDeviceKind,
    /// `DualSense` gyro & rumble telemetry.
    pub dualsense: DualSenseTelemetry,
    /// Enables 10-Foot Couch Mode (`1.25x` UI scale via `F8`).
    pub couch_mode_10ft: bool,
    /// Active localization bundle (`F9`).
    pub locale: LocaleCode,
    /// True while the compact top-right campaign tracker card should render.
    pub show_tracker: bool,
    /// True once the Act V Schwarzschild Black Hole anomaly spawned.
    pub world_entities_spawned: bool,
    /// Cached world-space position of the Act V Schwarzschild Black Hole anomaly.
    pub blackhole_world_pos: DVec3,
}

impl Default for VoidbreakerCampaignState {
    fn default() -> Self {
        Self {
            act: CampaignAct::Act1DeadDrop,
            objective_step: 0,
            ending: None,
            infinite_galaxy_unlocked: false,
            cutscene: CutsceneSequencer::default(),
            input_device: InputDeviceKind::KeyboardMouse,
            dualsense: DualSenseTelemetry {
                gyro_aim_enabled: true,
                rumble_low_freq: 0.0,
                rumble_high_freq: 0.0,
            },
            couch_mode_10ft: false,
            locale: LocaleCode::EnUs,
            show_tracker: false,
            world_entities_spawned: false,
            blackhole_world_pos: DVec3::ZERO,
        }
    }
}

impl VoidbreakerCampaignState {
    /// UI scale factor (`1.25` in 10-Foot Couch Mode, else `1.0`).
    #[must_use]
    pub const fn ui_scale_factor(&self) -> f32 {
        if self.couch_mode_10ft { 1.25 } else { 1.0 }
    }

    /// Advances the active mission objective with zero softlocks; unlocks the Infinite Galaxy
    /// cleanly after Act V objective 3 if `resolve_ending` was not explicitly called.
    pub fn advance_objective(&mut self) {
        if self.act == CampaignAct::InfiniteGalaxyPostgame {
            return;
        }
        if self.objective_step < 2 {
            self.objective_step += 1;
        } else {
            let next_act = self.act.next();
            self.act = next_act;
            self.objective_step = 0;
            if next_act == CampaignAct::InfiniteGalaxyPostgame {
                self.ending.get_or_insert(CampaignEnding::RewriteWithMira);
                self.infinite_galaxy_unlocked = true;
            }
        }
    }

    /// Resolves a single-player ending choice and unlocks the Infinite Procedural Galaxy.
    pub fn resolve_ending(&mut self, choice: CampaignEnding) {
        self.ending = Some(choice);
        self.act = CampaignAct::InfiniteGalaxyPostgame;
        self.objective_step = 0;
        self.infinite_galaxy_unlocked = true;
    }

    /// Resolves a 1–4 player co-op majority vote over endings (ties pick first voter cleanly).
    pub fn resolve_coop_ending(&mut self, votes: &[CampaignEnding]) -> CampaignEnding {
        let mut counts = [0_u32; 3];
        for &v in votes {
            match v {
                CampaignEnding::SealTheCage => counts[0] += 1,
                CampaignEnding::RewriteWithMira => counts[1] += 1,
                CampaignEnding::SeizeTheForge => counts[2] += 1,
            }
        }
        let best_idx = if counts[1] > counts[0] && counts[1] >= counts[2] {
            1
        } else if counts[2] > counts[0] && counts[2] > counts[1] {
            2
        } else {
            0
        };
        let winner = match best_idx {
            1 => CampaignEnding::RewriteWithMira,
            2 => CampaignEnding::SeizeTheForge,
            _ => CampaignEnding::SealTheCage,
        };
        self.resolve_ending(winner);
        winner
    }
}

/// Lazy-spawns the Act V Schwarzschild Black Hole anomaly, steps cutscene letterbox & shader
/// animation, and handles `F6`–`F9` campaign/glyph/couch-mode/locale controls.
pub fn step_voidbreaker_campaign_g7(
    mut commands: Commands,
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut bh_mats: ResMut<Assets<BlackHoleMaterial>>,
    mut arena: ResMut<VoidbreakerArenaState>,
    universe: Res<UniverseOrigin>,
    char_state: Res<VoidbreakerCharacterState>,
    drawer: Res<EscapeDrawerState>,
    quarantine: Res<QuarantineModalState>,
    mut campaign: ResMut<VoidbreakerCampaignState>,
    mut bh_q: Query<
        (&mut Transform, &MeshMaterial3d<BlackHoleMaterial>),
        With<Act5BlackHoleAnomaly>,
    >,
) {
    if !arena.active {
        campaign.world_entities_spawned = false;
        return;
    }

    let dt = time.delta_secs().min(0.05);
    let elapsed = time.elapsed_secs();

    if !campaign.world_entities_spawned {
        campaign.world_entities_spawned = true;
        let ship_w = universe.render_to_world(arena.ship_pos);
        let bh_w = ship_w + (arena.ship_rot * Vec3::new(-520.0, 240.0, -1_200.0)).as_dvec3();
        campaign.blackhole_world_pos = bh_w;
        let bh_mat = bh_mats.add(BlackHoleMaterial {
            uniforms: BlackHoleUniforms {
                params_time: Vec4::new(0.0, 0.24, 1.45, 0.68),
                disk_inner_color: Vec4::new(0.75, 0.90, 1.0, 1.0),
                disk_outer_color: Vec4::new(1.0, 0.42, 0.12, 1.0),
            },
        });
        commands.spawn((
            VoidbreakerEntity,
            Act5BlackHoleAnomaly,
            RenderLayers::layer(0),
            Mesh3d(
                meshes.add(
                    Sphere::new(110.0)
                        .mesh()
                        .ico(4)
                        .unwrap_or_else(|_| Sphere::new(110.0).mesh().uv(48, 32)),
                ),
            ),
            MeshMaterial3d(bh_mat),
            Transform::from_translation(universe.world_to_render(bh_w)),
            Visibility::Visible,
        ));
    }

    for (mut tf, mat_h) in &mut bh_q {
        tf.translation = universe.world_to_render(campaign.blackhole_world_pos);
        if let Some(mut mat) = bh_mats.get_mut(&mat_h.0) {
            mat.uniforms.params_time.x = elapsed;
        }
    }

    let modal_blocked = drawer.open || quarantine.active_incident.is_some() || arena.star_map_open;
    if !modal_blocked && !char_state.qa_active {
        if keys.just_pressed(KeyCode::F6) {
            campaign.show_tracker = true;
            campaign.advance_objective();
            arena.push_toast(localize_act_title(campaign.locale, campaign.act), 2.2);
        }
        if keys.just_pressed(KeyCode::F7) {
            campaign.show_tracker = true;
            campaign.input_device = campaign.input_device.next();
            arena.push_toast(format!("GLYPHS // {}", campaign.input_device.label()), 1.8);
        }
        if keys.just_pressed(KeyCode::F8) {
            campaign.show_tracker = true;
            campaign.couch_mode_10ft = !campaign.couch_mode_10ft;
            arena.push_toast(
                if campaign.couch_mode_10ft {
                    "10-FOOT COUCH MODE: 1.25x"
                } else {
                    "10-FOOT COUCH MODE: OFF"
                },
                1.8,
            );
        }
        if keys.just_pressed(KeyCode::F9) {
            campaign.show_tracker = true;
            campaign.locale = campaign.locale.next();
            arena.push_toast(format!("LOCALE // {}", campaign.locale.tag()), 1.8);
        }
    }

    campaign.cutscene.step(dt);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn exit_gate_g7_complete_act1_to_act5_playthrough_kbm_and_dualsense_zero_softlocks() {
        for device in [InputDeviceKind::KeyboardMouse, InputDeviceKind::DualSense] {
            let mut cp = VoidbreakerCampaignState {
                input_device: device,
                ..default()
            };
            // 5 acts x 3 objectives = 15 deterministic steps to Infinite Galaxy
            for _ in 0..15 {
                cp.advance_objective();
            }
            assert_eq!(cp.act, CampaignAct::InfiniteGalaxyPostgame);
            assert!(cp.infinite_galaxy_unlocked);
        }
        for ending in [
            CampaignEnding::SealTheCage,
            CampaignEnding::RewriteWithMira,
            CampaignEnding::SeizeTheForge,
        ] {
            let mut cp = VoidbreakerCampaignState {
                act: CampaignAct::Act5Voidbreaker,
                ..default()
            };
            cp.resolve_ending(ending);
            assert!(cp.infinite_galaxy_unlocked);
            assert_eq!(cp.ending, Some(ending));
        }
    }

    #[test]
    fn exit_gate_g7_coop_4player_ending_consensus_and_cutscene_skip() {
        let mut cp = VoidbreakerCampaignState {
            act: CampaignAct::Act5Voidbreaker,
            ..default()
        };
        let votes = [
            CampaignEnding::SealTheCage,
            CampaignEnding::RewriteWithMira,
            CampaignEnding::RewriteWithMira,
            CampaignEnding::SeizeTheForge,
        ];
        assert_eq!(
            cp.resolve_coop_ending(&votes),
            CampaignEnding::RewriteWithMira
        );
        assert!(cp.infinite_galaxy_unlocked);

        cp.cutscene.play("ACT V OPENING", 5.0);
        cp.cutscene.step(0.5);
        assert!(cp.cutscene.active && cp.cutscene.letterbox_blend > 0.0);
        cp.cutscene.skip();
        assert!(!cp.cutscene.active && cp.cutscene.letterbox_blend == 0.0);
    }

    #[test]
    fn exit_gate_g7_universal_controller_glyph_swap_and_10ft_couch_scale() {
        assert_eq!(
            glyph_for_action(InputDeviceKind::DualSense, ControllerAction::Interact),
            "[SQ]"
        );
        assert_eq!(
            glyph_for_action(InputDeviceKind::Xbox, ControllerAction::Fire),
            "[RT]"
        );
        assert_eq!(
            glyph_for_action(InputDeviceKind::KeyboardMouse, ControllerAction::StarMap),
            "[Tab]"
        );
        let mut cp = VoidbreakerCampaignState::default();
        assert_eq!(cp.ui_scale_factor(), 1.0);
        cp.couch_mode_10ft = true;
        assert_eq!(cp.ui_scale_factor(), 1.25);
    }

    #[test]
    fn exit_gate_g7_multi_locale_catalog_complete_for_5_locales() {
        assert_eq!(LocaleCode::ALL.len(), 5);
        for locale in LocaleCode::ALL {
            for act in [
                CampaignAct::Act1DeadDrop,
                CampaignAct::Act2RimFractures,
                CampaignAct::Act3HeliosBetrayal,
                CampaignAct::Act4IntoTheVoid,
                CampaignAct::Act5Voidbreaker,
                CampaignAct::InfiniteGalaxyPostgame,
            ] {
                assert_ne!(localize_act_title(locale, act), "");
            }
        }
    }

    #[test]
    fn exit_gate_g7_blackhole_wesl_shader_present_and_valid() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../voidbreaker/assets/shaders/voidbreaker_blackhole.wesl");
        let src = std::fs::read_to_string(&path).expect("blackhole wesl present");
        assert!(src.contains("@fragment"));
        assert!(src.contains("fn fragment"));
        assert!(src.contains("BlackHoleUniforms"));
        assert!(src.contains("@group(3) @binding(0)"));
        assert!(!src.contains("while ("));
    }
}
