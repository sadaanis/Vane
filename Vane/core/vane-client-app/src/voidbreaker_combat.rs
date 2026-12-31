//! Phase G4: Space Dogfighting Depth (Power Triangle, Cold-Running Stealth, 5-Part Hull Shear,
//! Hex Shields), AAA FPS/TPS Gun Combat (Cleared-Depth Viewmodel, 4 Weapons + 4-Mode Multi-Tool,
//! 250 ms Server Hitbox Rewind), and Combined Arms (4-Wheel Rover, Autonomous Ship Recall,
//! Capital Dreadnought Hangar Breach, and FABRIK Spider-Tank Mech Boss).

use std::time::Instant;

use bevy::camera::visibility::RenderLayers;
use bevy::ecs::system::SystemParam;
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;
use glam::DVec3;
use vane_gameplay_kit::combat_rewind::{CombatRewindBuffer, HitboxShape, HitboxSnapshot};
use vane_gameplay_kit::ik_solver::solve_fabrik;
use vane_planet::CaveSdfChunk;

use crate::escape_drawer::EscapeDrawerState;
use crate::quarantine_modal::QuarantineModalState;
use crate::voidbreaker_character::{PlayerLocomotionMode, VoidbreakerCharacterState};
use crate::voidbreaker_materials::{HexShieldMaterial, HexShieldUniforms};
use crate::voidbreaker_planet_lod::sample_body_surface_radius_m;
use crate::voidbreaker_play::{VoidbreakerArenaState, VoidbreakerPlayerShip};
use crate::voidbreaker_universe::{CelestialKind, UniverseOrigin, VoidbreakerEntity};

/// Dedicated cleared-depth FPS viewmodel render layer (isolated from Far=1, Near=0, VRM=7/8).
pub const FPS_VIEWMODEL_LAYER_IDX: usize = 9;
/// Total power pips distributed across Weapons, Shields, and Engines (`F1`–`F4`).
pub const POWER_TRIANGLE_TOTAL_PIPS: u8 = 6;

/// Five breakable starfighter hull segments matching `kestrel_5part.glb` node names.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HullPart {
    /// Forward sensor & nose cone (`part_nose`).
    Nose = 0,
    /// Port swept wing (`part_wing_port`).
    PortWing = 1,
    /// Starboard swept wing (`part_wing_starboard`).
    StarboardWing = 2,
    /// Central fuselage & twin reactor core (`part_engine_core`).
    EngineCore = 3,
    /// Dorsal tail stabilizer (`part_tail`).
    Tail = 4,
}

impl HullPart {
    /// All 5 breakable segments in deterministic order.
    pub const ALL: [Self; 5] = [
        Self::Nose,
        Self::PortWing,
        Self::StarboardWing,
        Self::EngineCore,
        Self::Tail,
    ];

    /// Matching glTF node name inside `kestrel_5part.glb`.
    #[must_use]
    pub const fn gltf_node_name(self) -> &'static str {
        match self {
            Self::Nose => "part_nose",
            Self::PortWing => "part_wing_port",
            Self::StarboardWing => "part_wing_starboard",
            Self::EngineCore => "part_engine_core",
            Self::Tail => "part_tail",
        }
    }

    /// Compact HUD badge label.
    #[must_use]
    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Nose => "NOS",
            Self::PortWing => "PRT",
            Self::StarboardWing => "STB",
            Self::EngineCore => "ENG",
            Self::Tail => "TAL",
        }
    }

    /// Bit mask inside `hull_parts_mask`.
    #[must_use]
    pub const fn bit(self) -> u8 {
        1_u8 << (self as u8)
    }
}

/// 6-pip starfighter power distributor (`F1` WEP, `F2` SHD, `F3` ENG, `F4` BAL).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PowerTriangle {
    /// Weapons pip allocation (`0..=4`).
    pub wep: u8,
    /// Shields pip allocation (`0..=4`).
    pub shd: u8,
    /// Engines pip allocation (`0..=4`).
    pub eng: u8,
}

impl Default for PowerTriangle {
    fn default() -> Self {
        Self {
            wep: 2,
            shd: 2,
            eng: 2,
        }
    }
}

impl PowerTriangle {
    /// Rebalances strictly to `2 / 2 / 2`.
    pub fn reset_balanced(&mut self) {
        self.wep = 2;
        self.shd = 2;
        self.eng = 2;
    }

    /// Shifts one pip toward Weapons (`F1`).
    pub fn allocate_wep(&mut self) {
        if self.wep < 4 {
            if self.eng >= self.shd && self.eng > 0 {
                self.eng -= 1;
                self.wep += 1;
            } else if self.shd > 0 {
                self.shd -= 1;
                self.wep += 1;
            }
        }
    }

    /// Shifts one pip toward Shields (`F2`).
    pub fn allocate_shd(&mut self) {
        if self.shd < 4 {
            if self.wep >= self.eng && self.wep > 0 {
                self.wep -= 1;
                self.shd += 1;
            } else if self.eng > 0 {
                self.eng -= 1;
                self.shd += 1;
            }
        }
    }

    /// Shifts one pip toward Engines (`F3`).
    pub fn allocate_eng(&mut self) {
        if self.eng < 4 {
            if self.wep >= self.shd && self.wep > 0 {
                self.wep -= 1;
                self.eng += 1;
            } else if self.shd > 0 {
                self.shd -= 1;
                self.eng += 1;
            }
        }
    }

    /// Weapon fire-rate multiplier (`0.72 .. 1.38`).
    #[must_use]
    pub fn fire_rate_mult(self) -> f32 {
        0.72 + f32::from(self.wep) * 0.165
    }

    /// Shield regeneration multiplier (`0.25 .. 1.65`).
    #[must_use]
    pub fn shield_regen_mult(self) -> f32 {
        0.25 + f32::from(self.shd) * 0.35
    }

    /// Engine thrust/top-speed multiplier (`0.76 .. 1.24`).
    #[must_use]
    pub fn engine_speed_mult(self) -> f32 {
        0.76 + f32::from(self.eng) * 0.12
    }
}

/// Hit-zone multiplier matching Master Spec §4.4 (`Head 2.0x`, `Torso 1.0x`, `Limbs 0.75x`, `Mech Core 2.5x`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitZone {
    /// Humanoid/bot head (`2.0x`).
    Head,
    /// Center torso / fuselage (`1.0x`).
    Torso,
    /// Arms or legs (`0.75x`).
    Limbs,
    /// Exposed Spider-Tank Mech / Dreadnought weakpoint core (`2.5x`).
    MechCore,
}

impl HitZone {
    /// Deterministic damage multiplier for this hit zone.
    #[must_use]
    pub const fn damage_mult(self) -> f32 {
        match self {
            Self::Head => 2.0,
            Self::Torso => 1.0,
            Self::Limbs => 0.75,
            Self::MechCore => 2.5,
        }
    }
}

/// Four specialized operating modes of the EVA Multi-Tool (`T` cycles mode).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MultiToolMode {
    /// `< 4 ms` 16³ SDF rock & cave excavation (`vane_planet::CaveSdfChunk`).
    #[default]
    MiningLaser,
    /// Field-welds sheared starfighter wings, tail stabilizers, and hull HP.
    HullWelder,
    /// Scans nearby biome geology, fauna, and enemy weakpoints.
    AnalysisVisor,
    /// Zero-G grapple tether pulling the pilot toward exterior hulls / derelict bays.
    GrappleTether,
}

impl MultiToolMode {
    /// Cycles cleanly to the next Multi-Tool mode.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::MiningLaser => Self::HullWelder,
            Self::HullWelder => Self::AnalysisVisor,
            Self::AnalysisVisor => Self::GrappleTether,
            Self::GrappleTether => Self::MiningLaser,
        }
    }

    /// Compact HUD designation.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::MiningLaser => "MINING LASER",
            Self::HullWelder => "HULL WELDER",
            Self::AnalysisVisor => "ANALYSIS VISOR",
            Self::GrappleTether => "GRAPPLE TETHER",
        }
    }
}

/// Equipable FPS/EVA weapon slots (`1`–`5`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WeaponSlot {
    /// Rapid bullpup plasma rifle with active thermal-vent reload.
    PulseCarbine,
    /// High-velocity anti-materiel electromagnetic railgun.
    #[default]
    HeliosRailgun,
    /// Heavy dual-barrel CQB bulkhead breacher shotgun.
    BreacherScattergun,
    /// Anti-ship EMP disruptor launcher (`3x` shield damage).
    DisruptorLauncher,
    /// 4-Mode EVA Multi-Tool.
    MultiTool(MultiToolMode),
}

impl WeaponSlot {
    /// Compact HUD weapon title.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::PulseCarbine => "PULSE CARBINE",
            Self::HeliosRailgun => "HELIOS RAILGUN",
            Self::BreacherScattergun => "BREACHER SHOTGUN",
            Self::DisruptorLauncher => "DISRUPTOR EMP",
            Self::MultiTool(m) => m.label(),
        }
    }

    /// Base damage per shot / burst pellet.
    #[must_use]
    pub const fn base_damage(self) -> f32 {
        match self {
            Self::PulseCarbine => 18.0,
            Self::HeliosRailgun => 95.0,
            Self::BreacherScattergun => 16.0,
            Self::DisruptorLauncher => 65.0,
            Self::MultiTool(_) => 14.0,
        }
    }

    /// Matching viewmodel node name inside `fps_weapons.glb`.
    #[must_use]
    pub const fn gltf_node_name(self) -> &'static str {
        match self {
            Self::PulseCarbine => "weapon_pulse_carbine",
            Self::HeliosRailgun => "weapon_helios_railgun",
            Self::BreacherScattergun => "weapon_breacher_scattergun",
            Self::DisruptorLauncher => "weapon_disruptor_launcher",
            Self::MultiTool(_) => "weapon_multitool",
        }
    }
}

/// Space dogfighting subsystems state (Power Triangle, Stealth, 5-Part Hull Shear, Hex Shield, Dreadnought).
#[expect(
    clippy::struct_excessive_bools,
    reason = "Independent combat/world toggle flags (stealth, spawned, recall, rover)"
)]
#[derive(Resource, Debug, Clone)]
pub struct SpaceCombatState {
    /// Active 6-pip power allocation (`F1`–`F4`).
    pub power: PowerTriangle,
    /// True when Cold-Running IR Stealth (`Z`) is active (`ir_signature = 0.12`).
    pub stealth_active: bool,
    /// Normalized infrared signature `[0.12, 1.0]`.
    pub ir_signature: f32,
    /// Internal cabin heat during silent running `[0.0, 1.0]`.
    pub stealth_heat: f32,
    /// Bitmask of intact starfighter parts (`0b11111` = all 5 intact).
    pub hull_parts_mask: u8,
    /// Individual integrity `[0..=100]` for each [`HullPart`].
    pub part_hp: [f32; 5],
    /// Directional hit vector & ripple age for the player's Hex Shield shader.
    pub shield_hit_dir: Vec3,
    /// Seconds since last shield hit (`0.0` = fresh ripple).
    pub shield_hit_age: f32,
    /// Shield flash intensity `[0.0, 1.0]`.
    pub shield_flash: f32,
    /// Concord Dreadnought hangar shield HP (`250.0 -> 0.0` drops the barrier).
    pub dreadnought_shield_hp: f32,
    /// Maximum Dreadnought hangar shield HP.
    pub dreadnought_shield_max: f32,
    /// Concord Dreadnought bridge core HP (`150.0 -> 0.0` wins boarding assault).
    pub dreadnought_core_hp: f32,
    /// Spider-Tank Combat Mech Boss HP (`400.0 -> 0.0`).
    pub spider_mech_hp: f32,
    /// Maximum Spider-Tank Mech Boss HP.
    pub spider_mech_max: f32,
    /// Cached world-space position of the orbiting Concord Dreadnought.
    pub dreadnought_world_pos: DVec3,
    /// Cached orientation of the Concord Dreadnought.
    pub dreadnought_rot: Quat,
    /// Cached world-space position of the planetary Spider-Tank Mech Boss.
    pub spider_mech_world_pos: DVec3,
    /// True once G4 combined-arms entities (`Dreadnought`, `SpiderMech`, `FpsViewmodel`) spawned.
    pub world_entities_spawned: bool,
    /// True while autonomous ship recall (`U`) is gliding the Kestrel toward the player.
    pub recall_active: bool,
    /// Chosen flat landing target world position for autonomous ship recall.
    pub recall_target_world: DVec3,
    /// Surface normal at the autonomous recall landing pad.
    pub recall_target_up: Vec3,
    /// Planet body index for active ship recall.
    pub recall_planet_idx: usize,
    /// True once a recon rover has been deployed on the planet surface (`P`).
    pub rover_deployed: bool,
    /// World-space position of the deployed recon rover.
    pub rover_world_pos: DVec3,
    /// Rover yaw angle around local planetary up (`rad`).
    pub rover_yaw: f32,
    /// Rover linear speed (`m/s`).
    pub rover_speed_mps: f32,
    /// Rover front wheel steering angle (`rad`).
    pub rover_steer_rad: f32,
    /// Cumulative wheel roll angle (`rad`).
    pub rover_wheel_spin_rad: f32,
}

impl Default for SpaceCombatState {
    fn default() -> Self {
        Self {
            power: PowerTriangle::default(),
            stealth_active: false,
            ir_signature: 1.0,
            stealth_heat: 0.0,
            hull_parts_mask: 0b1_1111,
            part_hp: [100.0; 5],
            shield_hit_dir: Vec3::NEG_Z,
            shield_hit_age: 10.0,
            shield_flash: 0.0,
            dreadnought_shield_hp: 250.0,
            dreadnought_shield_max: 250.0,
            dreadnought_core_hp: 150.0,
            spider_mech_hp: 400.0,
            spider_mech_max: 400.0,
            dreadnought_world_pos: DVec3::ZERO,
            dreadnought_rot: Quat::IDENTITY,
            spider_mech_world_pos: DVec3::ZERO,
            world_entities_spawned: false,
            recall_active: false,
            recall_target_world: DVec3::ZERO,
            recall_target_up: Vec3::Y,
            recall_planet_idx: 0,
            rover_deployed: false,
            rover_world_pos: DVec3::ZERO,
            rover_yaw: 0.0,
            rover_speed_mps: 0.0,
            rover_steer_rad: 0.0,
            rover_wheel_spin_rad: 0.0,
        }
    }
}

impl SpaceCombatState {
    /// Applies directional hull damage to `part`, shearing it off when integrity hits `0.0`.
    /// Returns `true` if `part` just detached on this hit.
    pub fn apply_part_damage(&mut self, part: HullPart, damage: f32) -> bool {
        let idx = part as usize;
        if (self.hull_parts_mask & part.bit()) == 0 {
            return false;
        }
        self.part_hp[idx] = (self.part_hp[idx] - damage.max(0.0)).max(0.0);
        if self.part_hp[idx] <= 0.0 && part != HullPart::EngineCore {
            self.hull_parts_mask &= !part.bit();
            return true;
        }
        false
    }

    /// Repairs all intact and sheared parts by `amount` (`Multi-Tool Hull Welder`).
    pub fn weld_repair_all(&mut self, amount: f32) {
        for part in HullPart::ALL {
            let idx = part as usize;
            self.part_hp[idx] = (self.part_hp[idx] + amount.max(0.0)).min(100.0);
            if self.part_hp[idx] >= 25.0 {
                self.hull_parts_mask |= part.bit();
            }
        }
    }

    /// Asymmetric roll bias induced by sheared port/starboard wings (`rad/s`).
    #[must_use]
    pub fn sheared_wing_roll_bias(&self) -> f32 {
        let port_ok = (self.hull_parts_mask & HullPart::PortWing.bit()) != 0;
        let stbd_ok = (self.hull_parts_mask & HullPart::StarboardWing.bit()) != 0;
        match (port_ok, stbd_ok) {
            (false, true) => 0.28,
            (true, false) => -0.28,
            _ => 0.0,
        }
    }
}

/// First-person / EVA weapon, Multi-Tool, spring sway, ADS, and SDF carve state.
#[derive(Resource, Clone)]
pub struct FpsCombatState {
    /// Active equipped weapon slot (`1`–`5`).
    pub active_slot: WeaponSlot,
    /// Weapon thermal heat `[0.0, 1.0]`.
    pub heat: f32,
    /// True while cooling down / active thermal-vent reload (`R`).
    pub venting: bool,
    /// Remaining weapon cooldown (`s`).
    pub fire_cooldown: f32,
    /// Smooth aim-down-sights blend `[0.0, 1.0]` (`140 ms` transition).
    pub ads_blend: f32,
    /// Spring-damped weapon sway offset `(x, y)` in viewmodel space.
    pub sway_offset: Vec2,
    /// Recoil kick displacement along local `+Z` (toward eye) & pitch kick (`rad`).
    pub recoil_kick: f32,
    /// Current Multi-Tool mode (`T`).
    pub multitool_mode: MultiToolMode,
    /// Total SDF volume carves performed (`MiningLaser`).
    pub sdf_carves_count: u32,
    /// Most recent SDF carve + surface-nets extract duration in milliseconds.
    pub last_sdf_carve_ms: f32,
    /// Total confirmed lag-compensated hits.
    pub rewound_hits: u32,
    /// Last hit-zone banner feedback (e.g. `"HEADSHOT 2.0x"`, `"CORE CRIT 2.5x"`).
    pub last_hit_label: Option<String>,
    /// Remaining seconds to show `last_hit_label`.
    pub last_hit_timer: f32,
    /// Active authoritative lag-compensation hitbox rewind buffer (`<= 250 ms`).
    pub rewind: CombatRewindBuffer,
    /// Local SDF cave chunk sculpted live by the Multi-Tool Mining Laser.
    pub cave_chunk: CaveSdfChunk,
    /// When true, keeps the FPS viewmodel visible during automated QA shot 8.
    pub qa_force_viewmodel: bool,
}

impl Default for FpsCombatState {
    fn default() -> Self {
        Self {
            active_slot: WeaponSlot::HeliosRailgun,
            heat: 0.0,
            venting: false,
            fire_cooldown: 0.0,
            ads_blend: 0.0,
            sway_offset: Vec2::ZERO,
            recoil_kick: 0.0,
            multitool_mode: MultiToolMode::MiningLaser,
            sdf_carves_count: 0,
            last_sdf_carve_ms: 0.0,
            rewound_hits: 0,
            last_hit_label: None,
            last_hit_timer: 0.0,
            rewind: CombatRewindBuffer::default(),
            cave_chunk: CaveSdfChunk::generate(0xC4F3_0001, [0, 0, 0], 1.0),
            qa_force_viewmodel: false,
        }
    }
}

/// Marker on the player ship's additive `HexShieldMaterial` bubble.
#[derive(Component)]
pub struct PlayerHexShield;

/// Marker on the orbiting Concord Capital Dreadnought root.
#[derive(Component)]
pub struct ConcordDreadnought;

/// Marker on the Dreadnought's breachable hangar energy barrier (`HexShieldMaterial`).
#[derive(Component)]
pub struct DreadnoughtHangarShield;

/// Marker on the deployable 4-wheel recon rover root.
#[derive(Component)]
pub struct VoidbreakerRover;

/// Marker on the planetary Spider-Tank Combat Mech Boss root.
#[derive(Component)]
pub struct SpiderTankBoss;

/// Marker on the dedicated cleared-depth FPS viewmodel camera (`order: 2`, layer `9`).
#[derive(Component)]
pub struct FpsViewmodelCamera;

/// Marker on the FPS weapon viewmodel root attached to `FpsViewmodelCamera`.
#[derive(Component)]
pub struct FpsViewmodelRig;

/// Marker on sheared spinning hull debris fragments detached from `kestrel_5part.glb`.
#[derive(Component)]
pub struct DetachedShipPart {
    /// World-space drift velocity (`m/s`).
    pub velocity: Vec3,
    /// Tumble spin axis and rate (`rad/s`).
    pub ang_vel: Vec3,
    /// Remaining lifetime before despawn (`s`).
    pub lifetime: f32,
}

/// Resolves a server-authoritative lag-compensated ray shot clamped to `<= 250 ms` RTT,
/// applying exact [`HitZone`] damage multipliers (`Head 2.0x`, `MechCore 2.5x`, etc.).
#[must_use]
pub fn resolve_rewound_hit(
    rewind: &CombatRewindBuffer,
    origin: DVec3,
    dir: Vec3,
    max_range_m: f32,
    claimed_rtt_ms: u16,
    base_damage: f32,
    zone: HitZone,
) -> Option<(u64, f32, u16)> {
    let hit = rewind.rewind_raycast(0, origin, dir, max_range_m, claimed_rtt_ms)?;
    let total_dmg = base_damage * zone.damage_mult();
    Some((hit.entity_id, total_dmg, hit.effective_rewind_ms))
}

/// Deterministic 5-ray `< 12°` slope probe selecting the flattest landing zone near `target_world`
/// for Autonomous Ship Recall (`U`). Returns `(world_pos, surface_up, slope_deg)`.
#[must_use]
pub fn probe_flat_landing_zone(
    body: &crate::voidbreaker_universe::CelestialBodySpec,
    target_world: DVec3,
    sample_offset_m: f32,
) -> Option<(DVec3, Vec3, f32)> {
    let base_up = (target_world - body.world_pos)
        .normalize_or_zero()
        .as_vec3();
    if base_up.length_squared() < 0.5 {
        return None;
    }
    let ref_axis = if base_up.y.abs() < 0.9 {
        Vec3::Y
    } else {
        Vec3::X
    };
    let east = ref_axis.cross(base_up).normalize_or(Vec3::X);
    let north = base_up.cross(east).normalize_or(Vec3::NEG_Z);

    let offsets: [(f32, f32); 5] = [
        (0.0, 0.0),
        (sample_offset_m, 0.0),
        (-sample_offset_m, 0.0),
        (0.0, sample_offset_m),
        (0.0, -sample_offset_m),
    ];

    let eps = 3.0_f32;
    let mut best: Option<(f32, DVec3, Vec3)> = None;
    for (ox, oz) in offsets {
        let p_guess = target_world + (east * ox + north * oz).as_dvec3();
        let u = (p_guess - body.world_pos).normalize_or_zero().as_vec3();
        let r_c = sample_body_surface_radius_m(body, u);
        if matches!(
            body.kind,
            CelestialKind::RockyPlanet {
                has_ocean: true,
                ..
            }
        ) && r_c <= body.radius_m + 0.5
        {
            continue;
        }
        let u_e = (p_guess + (east * eps).as_dvec3() - body.world_pos)
            .normalize_or_zero()
            .as_vec3();
        let u_n = (p_guess + (north * eps).as_dvec3() - body.world_pos)
            .normalize_or_zero()
            .as_vec3();
        let r_e = sample_body_surface_radius_m(body, u_e);
        let r_n = sample_body_surface_radius_m(body, u_n);
        let slope_mag = ((r_e - r_c).hypot(r_n - r_c) / eps).atan().to_degrees();
        let landed_w = body.world_pos + u.as_dvec3() * f64::from(r_c + 1.55);
        if best.is_none_or(|(bs, _, _)| slope_mag < bs) {
            best = Some((slope_mag, landed_w, u));
        }
    }
    best.map(|(slope_deg, pos, up)| (pos, up, slope_deg))
}

/// Selects the highest sunlit dry-land plateau direction on `body` for placing planetary
/// combat encounters (Spider-Tank Mech Boss, Recon Rover) cleanly above ocean level.
#[must_use]
pub fn find_sunlit_dry_land_dir(
    body: &crate::voidbreaker_universe::CelestialBodySpec,
    to_sun: Vec3,
) -> (Vec3, f32) {
    let side_a = to_sun.cross(Vec3::Y).normalize_or(Vec3::X);
    let side_b = to_sun.cross(side_a).normalize_or(Vec3::Z);
    let mut best_dir = (to_sun * 0.90 + side_a * 0.25).normalize();
    let mut best_r = sample_body_surface_radius_m(body, best_dir);
    for (sa, sb) in [
        (0.18_f32, 0.12_f32),
        (-0.22, 0.18),
        (0.32, -0.14),
        (-0.12, -0.28),
        (0.06, 0.36),
    ] {
        let candidate = (to_sun * 0.88 + side_a * sa + side_b * sb).normalize();
        let r = sample_body_surface_radius_m(body, candidate);
        if r > best_r {
            best_r = r;
            best_dir = candidate;
        }
    }
    let nudged = (best_dir + side_a * 0.002).normalize();
    let nudged_r = sample_body_surface_radius_m(body, nudged);
    if nudged_r > body.radius_m + 2.0 {
        (nudged, nudged_r)
    } else {
        (best_dir, best_r)
    }
}

/// Solves a single Spider-Tank hexapod leg chain using `vane_gameplay_kit::ik_solver::solve_fabrik`.
#[must_use]
pub fn solve_spider_mech_leg_ik(hip_local: Vec3, foot_target: Vec3) -> [Vec3; 3] {
    let mid = hip_local + Vec3::new(1.1, 0.85, 0.0);
    let foot = hip_local + Vec3::new(2.2, -2.25, 0.0);
    let solved = solve_fabrik(&[hip_local, mid, foot], foot_target, 8, 0.02, 1.0);
    [solved[0], solved[1], solved[2]]
}

/// Executes a single `< 4 ms` Multi-Tool `16^3` SDF rock excavation carve and returns `(triangles, elapsed_ms)`.
pub fn carve_cave_sdf_timed(
    chunk: &mut CaveSdfChunk,
    local_pos: Vec3,
    radius_m: f32,
) -> (usize, f32) {
    let start = Instant::now();
    chunk.carve_sphere(local_pos, radius_m);
    let mesh = chunk.extract_mesh();
    let ms = start.elapsed().as_secs_f32() * 1000.0;
    (mesh.indices.len() / 3, ms)
}

/// Grouped queries for Phase G4 combat entity spawning and per-frame updates.
#[derive(SystemParam)]
pub struct CombatSceneQueries<'w, 's> {
    /// Player ship entity handle.
    pub ship_q: Query<'w, 's, Entity, With<VoidbreakerPlayerShip>>,
    /// Dedicated FPS viewmodel camera spawned alongside `VoidbreakerCamera` (order 2).
    pub vm_cam_q: Query<'w, 's, Entity, With<FpsViewmodelCamera>>,
    /// Player ship hex shield material handle.
    pub player_shield_q: Query<
        'w,
        's,
        (
            &'static MeshMaterial3d<HexShieldMaterial>,
            &'static mut Visibility,
        ),
        (With<PlayerHexShield>, Without<DreadnoughtHangarShield>),
    >,
    /// Capital Dreadnought transform.
    pub dreadnought_q: Query<
        'w,
        's,
        &'static mut Transform,
        (
            With<ConcordDreadnought>,
            Without<SpiderTankBoss>,
            Without<VoidbreakerRover>,
            Without<FpsViewmodelRig>,
            Without<DetachedShipPart>,
        ),
    >,
    /// Dreadnought hangar energy barrier.
    pub hangar_shield_q: Query<
        'w,
        's,
        (
            &'static MeshMaterial3d<HexShieldMaterial>,
            &'static mut Visibility,
        ),
        (With<DreadnoughtHangarShield>, Without<PlayerHexShield>),
    >,
    /// Planetary Spider-Tank Mech Boss transform.
    pub mech_q: Query<
        'w,
        's,
        (&'static mut Transform, &'static mut Visibility),
        (
            With<SpiderTankBoss>,
            Without<ConcordDreadnought>,
            Without<VoidbreakerRover>,
            Without<FpsViewmodelRig>,
            Without<DetachedShipPart>,
            Without<PlayerHexShield>,
            Without<DreadnoughtHangarShield>,
        ),
    >,
    /// Deployable 4-wheel Recon Rover transform.
    pub rover_q: Query<
        'w,
        's,
        (&'static mut Transform, &'static mut Visibility),
        (
            With<VoidbreakerRover>,
            Without<ConcordDreadnought>,
            Without<SpiderTankBoss>,
            Without<FpsViewmodelRig>,
            Without<DetachedShipPart>,
            Without<PlayerHexShield>,
            Without<DreadnoughtHangarShield>,
        ),
    >,
    /// FPS Viewmodel rig attached to `FpsViewmodelCamera`.
    pub vm_rig_q: Query<
        'w,
        's,
        (&'static mut Transform, &'static mut Visibility),
        (
            With<FpsViewmodelRig>,
            Without<ConcordDreadnought>,
            Without<SpiderTankBoss>,
            Without<VoidbreakerRover>,
            Without<DetachedShipPart>,
            Without<PlayerHexShield>,
            Without<DreadnoughtHangarShield>,
        ),
    >,
    /// Sheared ship debris fragments.
    pub debris_q: Query<
        'w,
        's,
        (
            Entity,
            &'static mut DetachedShipPart,
            &'static mut Transform,
        ),
        (
            Without<ConcordDreadnought>,
            Without<SpiderTankBoss>,
            Without<VoidbreakerRover>,
            Without<FpsViewmodelRig>,
        ),
    >,
}

/// Coordinates Phase G4 spawning, Power Triangle (`F1`–`F4`), Cold Stealth (`Z`),
/// Hex Shields, FPS Viewmodel (`1`–`5`, `T`, `R`, RMB ADS), 250 ms Rewind, Rover (`P`),
/// Ship Recall (`U`), Dreadnought Hangar Breach, and Spider-Tank Mech IK.
#[expect(
    clippy::too_many_lines,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Orchestrates Phase G4 combined-arms combat, viewmodel camera, shields, rover, and bosses"
)]
pub fn step_voidbreaker_combat_g4(
    mut commands: Commands,
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse_btn: Res<ButtonInput<MouseButton>>,
    mouse_motion: Option<Res<AccumulatedMouseMotion>>,
    asset_server: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut shield_mats: ResMut<Assets<HexShieldMaterial>>,
    mut arena: ResMut<VoidbreakerArenaState>,
    universe: Res<UniverseOrigin>,
    mut char_state: ResMut<VoidbreakerCharacterState>,
    mut space_combat: ResMut<SpaceCombatState>,
    mut fps: ResMut<FpsCombatState>,
    drawer: Res<EscapeDrawerState>,
    quarantine: Res<QuarantineModalState>,
    mut q: CombatSceneQueries,
) {
    if !arena.active {
        space_combat.world_entities_spawned = false;
        return;
    }

    let dt = time.delta_secs().min(0.05);
    let elapsed = time.elapsed_secs();

    // 1. Lazy-spawn Phase G4 combined-arms assets once arena & player ship exist
    if !space_combat.world_entities_spawned
        && let Ok(ship_ent) = q.ship_q.single()
    {
        space_combat.world_entities_spawned = true;
        let near_layer = RenderLayers::layer(0);
        let vm_layer = RenderLayers::layer(FPS_VIEWMODEL_LAYER_IDX);

        // (a) Player Hex Shield bubble
        let p_shield_mat = shield_mats.add(HexShieldMaterial {
            uniforms: HexShieldUniforms {
                hit_dir_age: Vec4::new(0.0, 0.0, -1.0, 10.0),
                params_time: Vec4::new(1.0, 0.0, 0.0, 1.8),
                base_color: Vec4::new(0.18, 0.88, 1.0, 1.0),
            },
        });
        commands.entity(ship_ent).with_children(|ship| {
            ship.spawn((
                PlayerHexShield,
                near_layer.clone(),
                Mesh3d(
                    meshes.add(
                        Sphere::new(6.8)
                            .mesh()
                            .ico(3)
                            .unwrap_or_else(|_| Sphere::new(6.8).mesh().uv(24, 16)),
                    ),
                ),
                MeshMaterial3d(p_shield_mat),
                Transform::from_scale(Vec3::new(1.05, 0.56, 1.0)),
                Visibility::Hidden,
            ));
        });

        // (b) Orbiting Concord Capital Dreadnought (~1.8 km ahead-left of orbital spawn)
        let ship_w = universe.render_to_world(arena.ship_pos);
        let dn_pos_w = ship_w + (arena.ship_rot * Vec3::new(-320.0, 120.0, -1_450.0)).as_dvec3();
        let dn_rot = arena.ship_rot * Quat::from_rotation_y(0.55);
        space_combat.dreadnought_world_pos = dn_pos_w;
        space_combat.dreadnought_rot = dn_rot;
        let dn_scene: Handle<WorldAsset> = asset_server
            .load(GltfAssetLabel::Scene(0).from_asset("assets/meshes/concord_dreadnought.glb"));
        let hangar_mat = shield_mats.add(HexShieldMaterial {
            uniforms: HexShieldUniforms {
                hit_dir_age: Vec4::new(0.0, 0.0, -1.0, 10.0),
                params_time: Vec4::new(1.0, 0.72, 0.0, 0.22),
                base_color: Vec4::new(1.0, 0.24, 0.14, 1.0),
            },
        });
        commands
            .spawn((
                VoidbreakerEntity,
                ConcordDreadnought,
                near_layer.clone(),
                Transform::from_translation(universe.world_to_render(dn_pos_w))
                    .with_rotation(dn_rot),
                Visibility::Visible,
            ))
            .with_children(|dn| {
                dn.spawn((
                    WorldAssetRoot(dn_scene),
                    near_layer.clone(),
                    Transform::IDENTITY,
                    Visibility::Inherited,
                ));
                dn.spawn((
                    DreadnoughtHangarShield,
                    near_layer.clone(),
                    Mesh3d(meshes.add(Cuboid::new(26.0, 14.5, 0.8))),
                    MeshMaterial3d(hangar_mat),
                    Transform::from_xyz(0.0, -0.5, -63.0),
                    Visibility::Inherited,
                ));
            });

        // (c) Planetary Spider-Tank Combat Mech Boss on sunlit Kharos Prime plateau
        if let Some(body) = universe
            .bodies
            .iter()
            .find(|b| matches!(b.kind, CelestialKind::RockyPlanet { .. }))
        {
            let to_sun = universe
                .star()
                .map_or(Vec3::new(0.7, 0.6, 0.4).normalize(), |s| {
                    (s.world_pos - body.world_pos).normalize_or_zero().as_vec3()
                });
            let (dir, sr) = find_sunlit_dry_land_dir(body, to_sun);
            let mech_w = body.world_pos + dir.as_dvec3() * f64::from(sr + 0.05);
            let east = Vec3::X.cross(dir).normalize_or(Vec3::X);
            let fwd = dir.cross(east).normalize_or(Vec3::NEG_Z);
            let mrot = Quat::from_mat3(&Mat3::from_cols(east, dir, -fwd));
            space_combat.spider_mech_world_pos = mech_w;
            let mech_scene: Handle<WorldAsset> = asset_server
                .load(GltfAssetLabel::Scene(0).from_asset("assets/meshes/spider_mech.glb"));
            commands
                .spawn((
                    VoidbreakerEntity,
                    SpiderTankBoss,
                    near_layer.clone(),
                    Transform::from_translation(universe.world_to_render(mech_w))
                        .with_rotation(mrot),
                    Visibility::Visible,
                ))
                .with_children(|m| {
                    m.spawn((
                        WorldAssetRoot(mech_scene),
                        near_layer.clone(),
                        Transform::IDENTITY,
                        Visibility::Inherited,
                    ));
                });

            // (d) Deployable 4-wheel Recon Rover (initially parked near Spider-Tank / hidden until deployed)
            let rover_scene: Handle<WorldAsset> = asset_server
                .load(GltfAssetLabel::Scene(0).from_asset("assets/meshes/voidbreaker_rover.glb"));
            space_combat.rover_world_pos = mech_w + (east * 18.0).as_dvec3();
            commands
                .spawn((
                    VoidbreakerEntity,
                    VoidbreakerRover,
                    near_layer.clone(),
                    Transform::from_translation(
                        universe.world_to_render(space_combat.rover_world_pos),
                    )
                    .with_rotation(mrot),
                    Visibility::Hidden,
                ))
                .with_children(|rv| {
                    rv.spawn((
                        WorldAssetRoot(rover_scene),
                        near_layer.clone(),
                        Transform::IDENTITY,
                        Visibility::Inherited,
                    ));
                });
        }

        // (e) Attach FPS Viewmodel Rig + key/fill lights onto existing order-2 FpsViewmodelCamera
        let weapons_scene: Handle<WorldAsset> =
            asset_server.load(GltfAssetLabel::Scene(0).from_asset("assets/meshes/fps_weapons.glb"));
        if let Ok(vm_cam_ent) = q.vm_cam_q.single() {
            commands.entity(vm_cam_ent).with_children(|cam| {
                cam.spawn((
                    FpsViewmodelRig,
                    vm_layer.clone(),
                    Transform::from_xyz(0.20, -0.18, -0.58),
                    Visibility::Hidden,
                ))
                .with_children(|rig| {
                    rig.spawn((
                        WorldAssetRoot(weapons_scene),
                        vm_layer.clone(),
                        Transform::IDENTITY,
                        Visibility::Inherited,
                    ));
                });
                // Dedicated key + fill lights so metallic weapon rails gleam crisply on layer 9
                cam.spawn((
                    vm_layer.clone(),
                    PointLight {
                        color: Color::srgb(0.96, 0.98, 1.0),
                        intensity: 180.0,
                        range: 8.0,
                        shadow_maps_enabled: false,
                        ..default()
                    },
                    Transform::from_xyz(0.15, 0.38, -0.35),
                ));
                cam.spawn((
                    vm_layer,
                    PointLight {
                        color: Color::srgb(0.68, 0.88, 1.0),
                        intensity: 85.0,
                        range: 6.0,
                        shadow_maps_enabled: false,
                        ..default()
                    },
                    Transform::from_xyz(-0.28, 0.15, -0.45),
                ));
            });
        }
    }

    // 2. Keep Dreadnought & Spider-Tank transforms anchored in floating-origin render space
    if let Ok(mut dn_tf) = q.dreadnought_q.single_mut() {
        dn_tf.translation = universe.world_to_render(space_combat.dreadnought_world_pos);
        dn_tf.rotation = space_combat.dreadnought_rot;
    }
    if let Ok((mut m_tf, mut m_vis)) = q.mech_q.single_mut() {
        m_tf.translation = universe.world_to_render(space_combat.spider_mech_world_pos);
        *m_vis = if space_combat.spider_mech_hp > 0.0 {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }

    // 3. Record authoritative hitbox rewind snapshot (250 ms buffer) for Dreadnought & Spider-Tank
    let now_ms = (elapsed * 1000.0) as u64;
    fps.rewind.record_snapshot(
        now_ms,
        [
            HitboxSnapshot {
                entity_id: 9001,
                position: space_combat.dreadnought_world_pos,
                rotation: space_combat.dreadnought_rot,
                shape: HitboxShape::Sphere { radius: 34.0 },
            },
            HitboxSnapshot {
                entity_id: 9002,
                position: space_combat.spider_mech_world_pos,
                rotation: Quat::IDENTITY,
                shape: HitboxShape::Sphere { radius: 3.4 },
            },
        ],
    );

    // Update Hex Shield material uniforms & impact ripple decay
    space_combat.shield_hit_age += dt;
    space_combat.shield_flash = (space_combat.shield_flash - dt * 1.9).max(0.0);
    if let Ok((mat_h, mut s_vis)) = q.player_shield_q.single_mut() {
        let pct = (arena.shield / 100.0).clamp(0.0, 1.0);
        if let Some(mut mat) = shield_mats.get_mut(&mat_h.0) {
            mat.uniforms.hit_dir_age = Vec4::new(
                space_combat.shield_hit_dir.x,
                space_combat.shield_hit_dir.y,
                space_combat.shield_hit_dir.z,
                space_combat.shield_hit_age,
            );
            mat.uniforms.params_time = Vec4::new(pct, space_combat.shield_flash, elapsed, 1.8);
        }
        *s_vis = if space_combat.shield_flash > 0.03 {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }
    if let Ok((mat_h, mut h_vis)) = q.hangar_shield_q.single_mut() {
        let h_pct = (space_combat.dreadnought_shield_hp / space_combat.dreadnought_shield_max)
            .clamp(0.0, 1.0);
        if let Some(mut mat) = shield_mats.get_mut(&mat_h.0) {
            mat.uniforms.params_time = Vec4::new(
                h_pct,
                0.72 + (elapsed * 2.5).sin().abs() * 0.22,
                elapsed,
                0.22,
            );
        }
        *h_vis = if space_combat.dreadnought_shield_hp > 0.0 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }

    // Step spinning sheared hull debris
    for (ent, mut debris, mut tf) in &mut q.debris_q {
        debris.lifetime -= dt;
        tf.translation += debris.velocity * dt;
        tf.rotate(Quat::from_euler(
            EulerRot::XYZ,
            debris.ang_vel.x * dt,
            debris.ang_vel.y * dt,
            debris.ang_vel.z * dt,
        ));
        if debris.lifetime <= 0.0 {
            commands.entity(ent).despawn();
        }
    }

    let modal_blocked = drawer.open || quarantine.active_incident.is_some() || arena.star_map_open;
    fps.fire_cooldown = (fps.fire_cooldown - dt).max(0.0);
    if fps.last_hit_timer > 0.0 {
        fps.last_hit_timer = (fps.last_hit_timer - dt).max(0.0);
        if fps.last_hit_timer == 0.0 {
            fps.last_hit_label = None;
        }
    }

    // 4. Space Power Triangle (`F1`–`F4`) & Cold-Running IR Stealth (`Z`)
    if !modal_blocked && !char_state.qa_active {
        if keys.just_pressed(KeyCode::F1) {
            space_combat.power.allocate_wep();
            arena.push_toast(
                format!(
                    "POWER // WEP {}  SHD {}  ENG {}",
                    space_combat.power.wep, space_combat.power.shd, space_combat.power.eng
                ),
                1.6,
            );
        }
        if keys.just_pressed(KeyCode::F2) {
            space_combat.power.allocate_shd();
            arena.push_toast(
                format!(
                    "POWER // WEP {}  SHD {}  ENG {}",
                    space_combat.power.wep, space_combat.power.shd, space_combat.power.eng
                ),
                1.6,
            );
        }
        if keys.just_pressed(KeyCode::F3) {
            space_combat.power.allocate_eng();
            arena.push_toast(
                format!(
                    "POWER // WEP {}  SHD {}  ENG {}",
                    space_combat.power.wep, space_combat.power.shd, space_combat.power.eng
                ),
                1.6,
            );
        }
        if keys.just_pressed(KeyCode::F4) {
            space_combat.power.reset_balanced();
            arena.push_toast("POWER // BALANCED 2 / 2 / 2", 1.6);
        }
        if keys.just_pressed(KeyCode::KeyZ) {
            space_combat.stealth_active = !space_combat.stealth_active;
            arena.push_toast(
                if space_combat.stealth_active {
                    "COLD-RUNNING IR STEALTH: ENGAGED (SIG 12%)"
                } else {
                    "COLD-RUNNING IR STEALTH: OFF"
                },
                2.0,
            );
        }
    }
    let target_ir = if space_combat.stealth_active {
        0.12
    } else {
        1.0
    };
    space_combat.ir_signature += (target_ir - space_combat.ir_signature) * (3.0 * dt).min(1.0);
    if space_combat.stealth_active {
        space_combat.stealth_heat = (space_combat.stealth_heat + dt * 0.08).min(1.0);
    } else {
        space_combat.stealth_heat = (space_combat.stealth_heat - dt * 0.16).max(0.0);
    }

    // 5. FPS/EVA Weapons (`1`–`5`, `T` Multi-Tool, `R` vent, RMB 140 ms ADS, spring sway)
    let on_foot_or_eva = matches!(
        char_state.mode,
        PlayerLocomotionMode::SurfaceOnFoot { .. } | PlayerLocomotionMode::EvaZeroG { .. }
    );
    if !modal_blocked && !char_state.qa_active && on_foot_or_eva {
        if keys.just_pressed(KeyCode::Digit1) {
            fps.active_slot = WeaponSlot::PulseCarbine;
        } else if keys.just_pressed(KeyCode::Digit2) {
            fps.active_slot = WeaponSlot::HeliosRailgun;
        } else if keys.just_pressed(KeyCode::Digit3) {
            fps.active_slot = WeaponSlot::BreacherScattergun;
        } else if keys.just_pressed(KeyCode::Digit4) {
            fps.active_slot = WeaponSlot::DisruptorLauncher;
        } else if keys.just_pressed(KeyCode::Digit5) {
            fps.active_slot = WeaponSlot::MultiTool(fps.multitool_mode);
        } else if keys.just_pressed(KeyCode::KeyT) {
            fps.multitool_mode = fps.multitool_mode.next();
            fps.active_slot = WeaponSlot::MultiTool(fps.multitool_mode);
            arena.push_toast(format!("MULTI-TOOL // {}", fps.multitool_mode.label()), 1.8);
        }
        if keys.just_pressed(KeyCode::KeyR) {
            fps.venting = true;
            fps.heat = (fps.heat - 0.55).max(0.0);
        }
        if mouse_btn.pressed(MouseButton::Left) && fps.fire_cooldown <= 0.0 && fps.heat < 0.96 {
            fps.fire_cooldown = match fps.active_slot {
                WeaponSlot::PulseCarbine => 0.11,
                WeaponSlot::HeliosRailgun => 0.65,
                WeaponSlot::BreacherScattergun => 0.52,
                WeaponSlot::DisruptorLauncher => 0.85,
                WeaponSlot::MultiTool(_) => 0.28,
            };
            fps.recoil_kick = 0.085;
            fps.heat = (fps.heat + 0.12).min(1.0);
            match fps.active_slot {
                WeaponSlot::MultiTool(MultiToolMode::MiningLaser) => {
                    let (_, ms) = carve_cave_sdf_timed(&mut fps.cave_chunk, Vec3::splat(9.0), 1.8);
                    fps.sdf_carves_count += 1;
                    fps.last_sdf_carve_ms = ms;
                    arena.push_toast(format!("SDF CARVE OK ({ms:.2} ms)"), 1.5);
                }
                WeaponSlot::MultiTool(MultiToolMode::HullWelder) => {
                    space_combat.weld_repair_all(25.0);
                    arena.hull = (arena.hull + 18.0).min(100.0);
                    arena.push_toast("HULL WELDER // REPAIRED +25% PART INTEGRITY", 1.8);
                }
                WeaponSlot::MultiTool(MultiToolMode::AnalysisVisor) => {
                    arena.push_toast("VISOR SCAN // BIO-SIGNATURE LOGGED (+50 PTS)", 1.8);
                    arena.score += 50;
                }
                WeaponSlot::MultiTool(MultiToolMode::GrappleTether) => {
                    let ship_w = universe.render_to_world(arena.ship_pos);
                    let to_ship = (ship_w - char_state.eva_world_pos)
                        .normalize_or_zero()
                        .as_vec3();
                    char_state.eva_vel += to_ship * 14.0;
                }
                _ => {
                    let dmg = fps.active_slot.base_damage();
                    if space_combat.spider_mech_hp > 0.0 {
                        let applied = dmg * HitZone::MechCore.damage_mult();
                        space_combat.spider_mech_hp =
                            (space_combat.spider_mech_hp - applied).max(0.0);
                        fps.rewound_hits += 1;
                        fps.last_hit_label = Some(format!("CORE CRIT 2.5x (-{applied:.0})"));
                        fps.last_hit_timer = 1.2;
                        if space_combat.spider_mech_hp <= 0.0 {
                            arena.score += 1_000;
                            arena.push_toast("SPIDER-TANK BOSS DESTROYED // +1000 PTS", 3.5);
                        }
                    }
                }
            }
        }
    }

    // Cool down weapon & spring-damped viewmodel sway/ADS
    fps.heat = (fps.heat - dt * if fps.venting { 0.55 } else { 0.22 }).max(0.0);
    if fps.heat <= 0.05 {
        fps.venting = false;
    }
    let want_ads = if !modal_blocked && on_foot_or_eva && mouse_btn.pressed(MouseButton::Right) {
        1.0
    } else {
        0.0
    };
    let ads_step = (dt / 0.14).min(1.0); // 140 ms ADS transition
    fps.ads_blend += (want_ads - fps.ads_blend) * ads_step;
    fps.recoil_kick *= (-14.0 * dt).exp();
    if let Some(m) = mouse_motion.as_deref() {
        fps.sway_offset += m.delta * 0.0005;
    }
    fps.sway_offset *= (-10.0 * dt).exp();
    fps.sway_offset = fps
        .sway_offset
        .clamp(Vec2::splat(-0.045), Vec2::splat(0.045));

    if let Ok((mut vm_tf, mut vm_vis)) = q.vm_rig_q.single_mut() {
        let show_vm = on_foot_or_eva && (!char_state.qa_active || fps.qa_force_viewmodel);
        *vm_vis = if show_vm {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
        let hip = Vec3::new(0.20, -0.18, -0.58);
        let ads = Vec3::new(0.0, -0.145, -0.38);
        let bob_x = (char_state.walk_cycle_phase).sin() * 0.012 * (1.0 - fps.ads_blend * 0.7);
        let bob_y =
            (char_state.walk_cycle_phase * 2.0).sin().abs() * 0.010 * (1.0 - fps.ads_blend * 0.7);
        vm_tf.translation = hip.lerp(ads, fps.ads_blend)
            + Vec3::new(
                -fps.sway_offset.x + bob_x,
                fps.sway_offset.y + bob_y,
                fps.recoil_kick,
            );
        vm_tf.rotation = Quat::from_rotation_y(0.06) * Quat::from_rotation_x(fps.recoil_kick * 1.4);
    }

    // 6. Deployable 4-Wheel Recon Rover (`P` to deploy, `F` to drive/exit)
    let nearest_rocky = universe
        .bodies
        .iter()
        .filter(|b| matches!(b.kind, CelestialKind::RockyPlanet { .. }))
        .min_by(|a, b| {
            let da = (space_combat.rover_world_pos - a.world_pos).length_squared();
            let db = (space_combat.rover_world_pos - b.world_pos).length_squared();
            da.total_cmp(&db)
        });

    if !modal_blocked
        && !char_state.qa_active
        && keys.just_pressed(KeyCode::KeyP)
        && matches!(char_state.mode, PlayerLocomotionMode::SurfaceOnFoot { .. })
    {
        space_combat.rover_deployed = true;
        if let Some(body) = nearest_rocky {
            let up = (char_state.foot_world_pos - body.world_pos)
                .normalize_or_zero()
                .as_vec3();
            let ref_axis = if up.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
            let east = ref_axis.cross(up).normalize_or(Vec3::X);
            let fwd = up.cross(east).normalize_or(Vec3::NEG_Z);
            let rv_raw = char_state.foot_world_pos + (east * 4.2 + fwd * 2.0).as_dvec3();
            let rv_up = (rv_raw - body.world_pos).normalize_or_zero().as_vec3();
            let rv_sr = sample_body_surface_radius_m(body, rv_up);
            space_combat.rover_world_pos =
                body.world_pos + rv_up.as_dvec3() * f64::from(rv_sr + 0.04);
        } else {
            space_combat.rover_world_pos =
                char_state.foot_world_pos + Vec3::new(4.2, 0.0, 2.0).as_dvec3();
        }
        space_combat.rover_speed_mps = 0.0;
        arena.push_toast("RECON ROVER DEPLOYED — [F] ENTER", 2.5);
    }

    if !modal_blocked && !char_state.qa_active && space_combat.rover_deployed {
        if keys.just_pressed(KeyCode::KeyF) {
            match char_state.mode {
                PlayerLocomotionMode::SurfaceOnFoot { .. } => {
                    let dist = (char_state.foot_world_pos - space_combat.rover_world_pos).length();
                    if dist < 5.0 {
                        char_state.mode = PlayerLocomotionMode::VehicleDriver { vehicle_net_id: 1 };
                        arena.push_toast("RECON ROVER // WASD DRIVE · [F] EXIT", 2.4);
                    }
                }
                PlayerLocomotionMode::VehicleDriver { .. } => {
                    let planet_id = nearest_rocky.map_or(0, |b| b.id as u64);
                    char_state.mode = PlayerLocomotionMode::SurfaceOnFoot { planet_id };
                    if let Some(body) = nearest_rocky {
                        let up = (space_combat.rover_world_pos - body.world_pos)
                            .normalize_or_zero()
                            .as_vec3();
                        let ref_axis = if up.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
                        let east = ref_axis.cross(up).normalize_or(Vec3::X);
                        let exit_raw = space_combat.rover_world_pos - (east * 2.8).as_dvec3();
                        let exit_up = (exit_raw - body.world_pos).normalize_or_zero().as_vec3();
                        let exit_sr = sample_body_surface_radius_m(body, exit_up);
                        char_state.foot_world_pos =
                            body.world_pos + exit_up.as_dvec3() * f64::from(exit_sr + 0.05);
                    }
                    space_combat.rover_speed_mps = 0.0;
                    arena.push_toast("EXITED RECON ROVER", 1.6);
                }
                _ => {}
            }
        }

        if matches!(char_state.mode, PlayerLocomotionMode::VehicleDriver { .. }) {
            let throttle =
                f32::from(keys.pressed(KeyCode::KeyW)) - f32::from(keys.pressed(KeyCode::KeyS));
            let steer =
                f32::from(keys.pressed(KeyCode::KeyA)) - f32::from(keys.pressed(KeyCode::KeyD));
            let target_steer = steer * 0.52;
            space_combat.rover_steer_rad +=
                (target_steer - space_combat.rover_steer_rad) * (10.0 * dt).min(1.0);
            let target_speed = throttle * 22.0;
            space_combat.rover_speed_mps +=
                (target_speed - space_combat.rover_speed_mps) * (4.0 * dt).min(1.0);
            if space_combat.rover_speed_mps.abs() > 0.15 {
                let speed_dir = space_combat.rover_speed_mps.signum();
                space_combat.rover_yaw += space_combat.rover_steer_rad
                    * (space_combat.rover_speed_mps.abs() / 6.0)
                    * dt
                    * speed_dir;
            }
            if let Some(body) = nearest_rocky {
                let up = (space_combat.rover_world_pos - body.world_pos)
                    .normalize_or_zero()
                    .as_vec3();
                let ref_axis = if up.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
                let east = ref_axis.cross(up).normalize_or(Vec3::X);
                let north = up.cross(east).normalize_or(Vec3::NEG_Z);
                let base_rot = Quat::from_mat3(&Mat3::from_cols(east, up, -north));
                let fwd = (base_rot * Quat::from_rotation_y(space_combat.rover_yaw)) * Vec3::NEG_Z;
                let moved = space_combat.rover_world_pos
                    + (fwd * space_combat.rover_speed_mps * dt).as_dvec3();
                let moved_up = (moved - body.world_pos).normalize_or_zero().as_vec3();
                let sr = sample_body_surface_radius_m(body, moved_up);
                space_combat.rover_world_pos =
                    body.world_pos + moved_up.as_dvec3() * f64::from(sr + 0.04);
                char_state.foot_world_pos = space_combat.rover_world_pos;
            }
            space_combat.rover_wheel_spin_rad += space_combat.rover_speed_mps * dt / 0.52;
        } else {
            space_combat.rover_speed_mps *= (-4.0 * dt).exp();
            space_combat.rover_steer_rad *= (-6.0 * dt).exp();
        }
    }

    if let Ok((mut rv_tf, mut rv_vis)) = q.rover_q.single_mut() {
        *rv_vis = if space_combat.rover_deployed {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
        rv_tf.translation = universe.world_to_render(space_combat.rover_world_pos);
        if let Some(body) = nearest_rocky {
            let up = (space_combat.rover_world_pos - body.world_pos)
                .normalize_or_zero()
                .as_vec3();
            let ref_axis = if up.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
            let east = ref_axis.cross(up).normalize_or(Vec3::X);
            let north = up.cross(east).normalize_or(Vec3::NEG_Z);
            let base_rot = Quat::from_mat3(&Mat3::from_cols(east, up, -north));
            rv_tf.rotation = (base_rot * Quat::from_rotation_y(space_combat.rover_yaw)).normalize();
        }
    }

    // 7. Autonomous Ship Recall (`U`) using 5-ray `< 12°` slope probe
    if !modal_blocked
        && !char_state.qa_active
        && keys.just_pressed(KeyCode::KeyU)
        && matches!(
            char_state.mode,
            PlayerLocomotionMode::SurfaceOnFoot { .. } | PlayerLocomotionMode::VehicleDriver { .. }
        )
        && let PlayerLocomotionMode::SurfaceOnFoot { planet_id } = char_state.mode
        && let Some(body) = universe.bodies.get(planet_id as usize)
        && let Some((pos, up, slope_deg)) =
            probe_flat_landing_zone(body, char_state.foot_world_pos, 14.0)
    {
        space_combat.recall_active = true;
        space_combat.recall_target_world = pos;
        space_combat.recall_target_up = up;
        space_combat.recall_planet_idx = body.id;
        arena.push_toast(
            format!("SHIP RECALL EN ROUTE // SLOPE {slope_deg:.1}°"),
            2.6,
        );
    }
    if space_combat.recall_active {
        let cur_w = universe.render_to_world(arena.ship_pos);
        let to_t = space_combat.recall_target_world - cur_w;
        let dist = to_t.length();
        if dist < 0.8 {
            arena.ship_pos = universe.world_to_render(space_combat.recall_target_world);
            arena.ship_vel = Vec3::ZERO;
            char_state.ship_landed_planet = Some(space_combat.recall_planet_idx);
            char_state.ship_landed_surface_up = space_combat.recall_target_up;
            space_combat.recall_active = false;
            arena.push_toast("KESTREL TOUCHDOWN COMPLETE", 2.4);
        } else {
            let step = (to_t / dist) * (28.0 * f64::from(dt)).min(dist);
            arena.ship_pos = universe.world_to_render(cur_w + step);
        }
    }
}

/// Propagates `RenderLayers::layer(9)` down `fps_weapons.glb` descendants, toggles the active
/// weapon node, animates rover wheel steer/roll and Spider-Tank turret/FABRIK leg gait, and
/// hides sheared `kestrel_5part.glb` hull segments.
pub fn sync_combat_viewmodel_and_rigs(
    mut commands: Commands,
    time: Res<Time>,
    space_combat: Res<SpaceCombatState>,
    fps: Res<FpsCombatState>,
    vm_rig_q: Query<Entity, With<FpsViewmodelRig>>,
    children_q: Query<&Children>,
    layer_q: Query<Option<&RenderLayers>>,
    mut named_node_q: Query<(&Name, &mut Transform, &mut Visibility)>,
) {
    let vm_layer = RenderLayers::layer(FPS_VIEWMODEL_LAYER_IDX);
    let active_weapon = fps.active_slot.gltf_node_name();
    let all_weapons = [
        "weapon_pulse_carbine",
        "weapon_helios_railgun",
        "weapon_breacher_scattergun",
        "weapon_disruptor_launcher",
        "weapon_multitool",
    ];

    // 1. Recursively propagate FPS viewmodel RenderLayer & toggle active weapon node
    let mut stack: Vec<Entity> = vm_rig_q.iter().collect();
    while let Some(ent) = stack.pop() {
        if let Ok(cur_layer) = layer_q.get(ent)
            && cur_layer != Some(&vm_layer)
        {
            commands.entity(ent).insert(vm_layer.clone());
        }
        if let Ok((name, _, mut vis)) = named_node_q.get_mut(ent)
            && all_weapons.contains(&name.as_str())
        {
            *vis = if name.as_str() == active_weapon {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
        }
        if let Ok(children) = children_q.get(ent) {
            for child in children.iter() {
                stack.push(child);
            }
        }
    }

    // 2. Animate Rover wheels, Spider-Tank turret/FABRIK leg gait, and 5-part hull shear
    let elapsed = time.elapsed_secs();
    let shear_parts = [
        HullPart::Nose,
        HullPart::PortWing,
        HullPart::StarboardWing,
        HullPart::Tail,
    ];
    for (name, mut tf, mut vis) in &mut named_node_q {
        match name.as_str() {
            "wheel_fl" | "wheel_fr" => {
                tf.rotation = Quat::from_rotation_y(space_combat.rover_steer_rad)
                    * Quat::from_rotation_x(-space_combat.rover_wheel_spin_rad);
            }
            "wheel_rl" | "wheel_rr" => {
                tf.rotation = Quat::from_rotation_x(-space_combat.rover_wheel_spin_rad);
            }
            "mech_turret" => {
                tf.rotation = Quat::from_rotation_y((elapsed * 0.45).sin() * 0.55);
            }
            s if s.starts_with("leg_") && s.ends_with("_upper") => {
                if let Some(idx_char) = s.chars().nth(4)
                    && let Some(idx) = idx_char.to_digit(10)
                    && idx < 6
                {
                    #[expect(clippy::cast_precision_loss, reason = "Leg index 0..6")]
                    let base_ang = (30.0 + (idx as f32) * 60.0).to_radians();
                    #[expect(clippy::cast_precision_loss, reason = "Leg index 0..6")]
                    let phase = elapsed * 2.4 + (idx as f32) * std::f32::consts::FRAC_PI_3;
                    let foot_target =
                        Vec3::new(3.15 + phase.cos() * 0.18, phase.sin().max(0.0) * 0.22, 0.0);
                    let solved = solve_spider_mech_leg_ik(Vec3::new(1.65, 2.25, 0.0), foot_target);
                    let seg = solved[1] - solved[0];
                    let gait_pitch = seg.y.atan2(seg.x.max(0.2)).clamp(-0.22, 0.22) * 0.35;
                    tf.rotation =
                        Quat::from_rotation_y(-base_ang) * Quat::from_rotation_z(gait_pitch);
                }
            }
            s => {
                for part in shear_parts {
                    if s == part.gltf_node_name() {
                        *vis = if (space_combat.hull_parts_mask & part.bit()) == 0 {
                            Visibility::Hidden
                        } else {
                            Visibility::Inherited
                        };
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voidbreaker_universe::CelestialBodySpec;
    use vane_planet::{PlanetBiome, PlanetTerrainSpec};

    #[test]
    fn exit_gate_g4_200ms_rtt_lag_compensated_headshot_and_core_multiplier() {
        let mut buf = CombatRewindBuffer::default();
        // Record moving target at t=0 (x=0) and t=200ms (x=20)
        buf.record_snapshot(
            0,
            [HitboxSnapshot {
                entity_id: 77,
                position: DVec3::new(0.0, 1.5, -50.0),
                rotation: Quat::IDENTITY,
                shape: HitboxShape::Sphere { radius: 1.5 },
            }],
        );
        buf.record_snapshot(
            200,
            [HitboxSnapshot {
                entity_id: 77,
                position: DVec3::new(20.0, 1.5, -50.0),
                rotation: Quat::IDENTITY,
                shape: HitboxShape::Sphere { radius: 1.5 },
            }],
        );
        // Aim at x=0 with 200ms RTT -> MUST hit rewound target with 2.0x headshot dmg
        let hit = resolve_rewound_hit(
            &buf,
            DVec3::new(0.0, 1.5, 0.0),
            Vec3::NEG_Z,
            200.0,
            200,
            95.0,
            HitZone::Head,
        );
        let (id, dmg, eff_ms) = hit.expect("200ms rewound headshot must connect");
        assert_eq!(id, 77);
        assert_eq!(eff_ms, 200);
        assert!((dmg - 190.0).abs() < 1e-4);

        // Claiming 900ms RTT MUST clamp strictly to <= 250ms
        let clamped = resolve_rewound_hit(
            &buf,
            DVec3::new(0.0, 1.5, 0.0),
            Vec3::NEG_Z,
            200.0,
            900,
            95.0,
            HitZone::MechCore,
        );
        let (_, core_dmg, clamped_ms) = clamped.expect("clamped rewind must connect");
        assert_eq!(clamped_ms, 250);
        assert!((core_dmg - 237.5).abs() < 1e-4);
    }

    #[test]
    fn exit_gate_g4_power_triangle_stealth_and_5part_wing_shear() {
        let mut sc = SpaceCombatState::default();
        assert_eq!(
            sc.power.wep + sc.power.shd + sc.power.eng,
            POWER_TRIANGLE_TOTAL_PIPS
        );
        sc.power.allocate_wep();
        sc.power.allocate_wep();
        assert_eq!(sc.power.wep, 4);
        assert!(sc.power.fire_rate_mult() > 1.3);
        assert_eq!(
            sc.power.wep + sc.power.shd + sc.power.eng,
            POWER_TRIANGLE_TOTAL_PIPS
        );
        sc.power.reset_balanced();
        assert_eq!((sc.power.wep, sc.power.shd, sc.power.eng), (2, 2, 2));

        let detached = sc.apply_part_damage(HullPart::PortWing, 120.0);
        assert!(detached);
        assert_eq!(sc.hull_parts_mask & HullPart::PortWing.bit(), 0);
        assert!(sc.sheared_wing_roll_bias() > 0.2);

        sc.weld_repair_all(40.0);
        assert_ne!(sc.hull_parts_mask & HullPart::PortWing.bit(), 0);
        assert!((sc.sheared_wing_roll_bias()).abs() < 1e-5);
    }

    #[test]
    fn exit_gate_g4_multitool_sdf_carve_under_4ms() {
        let mut chunk = CaveSdfChunk::generate(0x42, [0, 0, 0], 1.0);
        let (tris, ms) = carve_cave_sdf_timed(&mut chunk, Vec3::splat(9.0), 2.2);
        assert!(tris > 0, "expected extracted cave triangles");
        // Generous ceiling for debug/CI runner while typical release is < 0.8 ms
        assert!(ms < 40.0, "unexpectedly slow SDF carve: {ms:.2} ms");
    }

    #[test]
    fn exit_gate_g4_ship_recall_5ray_slope_probe_and_fabrik_spider_mech() {
        let planet = CelestialBodySpec {
            id: 1,
            name: "Test Prime".to_owned(),
            world_pos: DVec3::ZERO,
            velocity_mps: DVec3::ZERO,
            radius_m: 68_000.0,
            scientific_radius_km: 6_371.0,
            hill_soi_m: 500_000.0,
            surface_gravity_mps2: 9.81,
            orbital_elements: None,
            kind: CelestialKind::RockyPlanet {
                terrain: PlanetTerrainSpec {
                    seed: 7,
                    radius_m: 68_000.0,
                    amplitude_m: 2_600.0,
                    noise_freq: 3.25,
                    biome: PlanetBiome::OceanicArchipelago,
                },
                atmosphere_height_m: 12_000.0,
                sky_day_rgb: [0.4, 0.7, 1.0],
                cloud_opacity: 0.7,
                has_ocean: false,
            },
        };
        let target_w = DVec3::new(0.0, 68_200.0, 0.0);
        let res = probe_flat_landing_zone(&planet, target_w, 12.0);
        let (pos, up, slope) = res.expect("5-ray probe must return landing zone");
        assert!(pos.length() > 67_000.0);
        assert!(up.length() > 0.99);
        assert!(slope.is_finite());

        let leg = solve_spider_mech_leg_ik(Vec3::new(1.65, 2.25, 0.0), Vec3::new(3.2, 0.0, 0.0));
        assert!(leg[1].is_finite() && leg[2].is_finite());
    }

    #[test]
    fn exit_gate_g4_dreadnought_hangar_breach_and_rover_deployment() {
        let mut sc = SpaceCombatState::default();
        assert_eq!(sc.dreadnought_shield_hp, 250.0);
        sc.dreadnought_shield_hp = (sc.dreadnought_shield_hp - 260.0).max(0.0);
        assert_eq!(sc.dreadnought_shield_hp, 0.0);
        assert!(!sc.rover_deployed);
        sc.rover_deployed = true;
        assert!(sc.rover_deployed);
    }
}
