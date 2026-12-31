//! Phase G3: Walkable Moving Ship Interiors, 0-G EVA, Magnetic Boots, VRM 1.0 Characters,
//! Spherical Planetary Gravity, Cockpit 2-Bone IK, and Automated 6-Shot Visual QA Capture.

use std::path::PathBuf;

use bevy::app::AppExit;
use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::window::{MonitorSelection, PrimaryWindow, WindowMode};
use bevy_vrm1::prelude::{
    FirstPersonLayers, Initialized, RequestDisableFirstPerson, RequestEnableFirstPerson, VrmHandle,
};
use glam::DVec3;
use vane_gameplay_kit::ik_solver::solve_two_bone_ik;
use vane_physics::{
    VaneBodyKind, VaneCollider, VanePhysicsBody, VanePhysicsConfig, VanePhysicsWorld,
    VaneTransform, VaneVelocity,
};
use vane_voice_vrm::VrmAvatarBinding;

use crate::escape_drawer::EscapeDrawerState;
use crate::quarantine_modal::QuarantineModalState;
use crate::voidbreaker_planet_lod::sample_body_surface_radius_m;
use crate::voidbreaker_play::{
    VoidbreakerArenaState, VoidbreakerCamera, VoidbreakerPlayerShip, VoidbreakerShipVisualRig,
};
use crate::voidbreaker_universe::{CelestialKind, NEAR_RENDER_LAYER_IDX, UniverseOrigin};

const INTERIOR_PLAYER_BODY_ID: u64 = 5001;
const INTERIOR_EYE_HEIGHT_M: f32 = 1.62;
const FOOT_EYE_HEIGHT_M: f32 = 1.64;
const MAG_BOOT_MAX_RANGE_M: f32 = 1.25;
const AIRLOCK_INNER_Z: f32 = 3.60;
const GRAV_CORE_LOCAL: Vec3 = Vec3::new(1.18, 1.22, 1.65);

/// 5-state locomotion finite-state machine matching Voidbreaker Master Spec §4.5.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerLocomotionMode {
    /// Seated inside a starfighter/craft piloting via 6-DoF flight controls.
    Piloting {
        /// Networked ship entity ID.
        ship_net_id: u32,
        /// Cockpit seat slot (`0` = pilot).
        seat_index: u8,
    },
    /// Walking or 0-G floating inside a moving ship's nested local `oxijolt` physics world.
    ShipInterior {
        /// Networked ship entity ID.
        ship_net_id: u32,
    },
    /// Free-flying zero-G spacewalk with optional magnetic boot lock onto a hull body.
    EvaZeroG {
        /// Optional hull body ID when magnetic boots are locked.
        mag_boot_body: Option<u32>,
    },
    /// Walking under spherical planetary gravity on a planet's Cube-Sphere surface.
    SurfaceOnFoot {
        /// Active planet index / ID.
        planet_id: u64,
    },
    /// Driving a deployed planetary rover / ground vehicle.
    VehicleDriver {
        /// Networked vehicle entity ID.
        vehicle_net_id: u32,
    },
}

impl Default for PlayerLocomotionMode {
    fn default() -> Self {
        Self::Piloting {
            ship_net_id: 1,
            seat_index: 0,
        }
    }
}

impl PlayerLocomotionMode {
    /// Concise aerospace visor badge label for the current locomotion mode.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Piloting { .. } => "PILOTING",
            Self::ShipInterior { .. } => "SHIP INTERIOR",
            Self::EvaZeroG {
                mag_boot_body: Some(_),
            } => "EVA // MAG-LOCK",
            Self::EvaZeroG {
                mag_boot_body: None,
            } => "EVA // 0-G",
            Self::SurfaceOnFoot { .. } => "ON FOOT",
            Self::VehicleDriver { .. } => "ROVER",
        }
    }
}

/// Live character locomotion, nested ship interior, EVA, mag-boot, and cockpit IK state.
#[derive(Resource, Debug, Clone)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "Tracks gravity, mag-boots, ground contact, and VRM view-layer states"
)]
pub struct VoidbreakerCharacterState {
    /// Active 5-state locomotion mode.
    pub mode: PlayerLocomotionMode,
    /// Player position in ship-local frame (`+Y` up, `-Z` forward, `m`).
    pub interior_local_pos: Vec3,
    /// Player linear velocity in ship-local frame (`m/s`).
    pub interior_local_vel: Vec3,
    /// Look yaw in ship-local frame (`rad`, `0` = looking forward `-Z`).
    pub interior_yaw: f32,
    /// Look pitch in ship-local frame (`rad`).
    pub interior_pitch: f32,
    /// Toggleable ship artificial gravity (`true` = `-9.81 m/s^2`, `false` = `0.0 m/s^2`).
    pub artificial_gravity_enabled: bool,
    /// Inner airlock door slide `[0.0, 1.0]`.
    pub airlock_inner_open: f32,
    /// Outer airlock door slide `[0.0, 1.0]`.
    pub airlock_outer_open: f32,
    /// Aft landing ramp deploy factor `[0.0, 1.0]`.
    pub landing_ramp_deploy: f32,
    /// Body index inside `UniverseOrigin::bodies` when ship is landed on a planet.
    pub ship_landed_planet: Option<usize>,
    /// Planet outward surface normal at the landing site.
    pub ship_landed_surface_up: Vec3,
    /// Double-precision world-space position during `EvaZeroG`.
    pub eva_world_pos: DVec3,
    /// Linear velocity (`m/s`) during `EvaZeroG`.
    pub eva_vel: Vec3,
    /// Orientation quaternion during `EvaZeroG`.
    pub eva_rot: Quat,
    /// Whether magnetic boots are armed to snap to exterior hulls within `1.25 m`.
    pub mag_boots_armed: bool,
    /// Whether magnetic boots are currently locked to a hull surface.
    pub mag_boots_locked: bool,
    /// Outward hull surface normal under the magnetic boots.
    pub mag_boot_normal: Vec3,
    /// Remaining EVA suit oxygen percentage `[0.0, 100.0]`.
    pub eva_o2_pct: f32,
    /// Remaining EVA RCS propellant percentage `[0.0, 100.0]`.
    pub eva_rcs_pct: f32,
    /// Double-precision world-space position during `SurfaceOnFoot`.
    pub foot_world_pos: DVec3,
    /// Linear velocity (`m/s`) during `SurfaceOnFoot`.
    pub foot_vel: Vec3,
    /// Surface-tangent yaw (`rad`).
    pub foot_yaw: f32,
    /// Surface look pitch (`rad`).
    pub foot_pitch: f32,
    /// Local planetary gravity magnitude (`m/s^2`).
    pub local_gravity_mps2: f32,
    /// Whether the player's boots are touching planetary ground.
    pub foot_grounded: bool,
    /// Jetpack propellant percentage `[0.0, 100.0]`.
    pub jetpack_fuel: f32,
    /// Context-sensitive interactive prompt shown cleanly above the bottom visor bar.
    pub context_prompt: Option<String>,
    /// Animated walking / floating phase accumulator (`rad`).
    pub walk_cycle_phase: f32,
    /// Current cockpit flight stick pitch deflection `[-1.0, 1.0]`.
    pub stick_pitch_cmd: f32,
    /// Current cockpit flight stick roll deflection `[-1.0, 1.0]`.
    pub stick_roll_cmd: f32,
    /// Current cockpit throttle lever position `[0.0, 1.0]`.
    pub throttle_cmd: f32,
    /// Tracks whether `RequestEnableFirstPerson` or `RequestDisableFirstPerson` was last sent.
    pub last_first_person_layer: Option<bool>,
    /// True once `kestrel_interior.glb` scene nodes have been bound into [`InteriorNodeCache`].
    pub interior_nodes_bound: bool,
    /// True while automated QA capture overrides camera/avatar staging.
    pub qa_active: bool,
}

impl Default for VoidbreakerCharacterState {
    fn default() -> Self {
        Self {
            mode: PlayerLocomotionMode::default(),
            interior_local_pos: Vec3::new(0.0, 0.90, -1.05),
            interior_local_vel: Vec3::ZERO,
            interior_yaw: std::f32::consts::PI,
            interior_pitch: -0.06,
            artificial_gravity_enabled: true,
            airlock_inner_open: 0.0,
            airlock_outer_open: 0.0,
            landing_ramp_deploy: 0.0,
            ship_landed_planet: None,
            ship_landed_surface_up: Vec3::Y,
            eva_world_pos: DVec3::ZERO,
            eva_vel: Vec3::ZERO,
            eva_rot: Quat::IDENTITY,
            mag_boots_armed: true,
            mag_boots_locked: false,
            mag_boot_normal: Vec3::Y,
            eva_o2_pct: 100.0,
            eva_rcs_pct: 100.0,
            foot_world_pos: DVec3::ZERO,
            foot_vel: Vec3::ZERO,
            foot_yaw: 0.0,
            foot_pitch: -0.04,
            local_gravity_mps2: 9.81,
            foot_grounded: true,
            jetpack_fuel: 100.0,
            context_prompt: None,
            walk_cycle_phase: 0.0,
            stick_pitch_cmd: 0.0,
            stick_roll_cmd: 0.0,
            throttle_cmd: 0.35,
            last_first_person_layer: None,
            interior_nodes_bound: false,
            qa_active: false,
        }
    }
}

/// Standalone ship-local `oxijolt` physics world centered at `(0, 0, 0)` for zero bulkhead
/// clipping regardless of ship orbital velocity, rotation, or floating-origin rebasing.
#[derive(Resource)]
pub struct ShipInteriorPhysics {
    /// Local double-precision Jolt physics world.
    pub world: VanePhysicsWorld,
}

impl ShipInteriorPhysics {
    /// Initializes the ship-local physics world with cockpit, corridor, bulkhead, and door bounds.
    ///
    /// # Errors
    /// Returns [`vane_physics::PhysicsError`] if Jolt world or collider creation fails.
    pub fn build_default() -> Result<Self, vane_physics::PhysicsError> {
        let mut world = VanePhysicsWorld::new(VanePhysicsConfig {
            gravity: Vec3::new(0.0, -9.81, 0.0),
            ..VanePhysicsConfig::default()
        })?;

        let static_boxes: &[(u64, Vec3, Vec3)] = &[
            (
                5100,
                Vec3::new(0.0, -0.10, 0.80),
                Vec3::new(1.62, 0.10, 5.10),
            ), // floor
            (
                5101,
                Vec3::new(0.0, 2.42, 2.10),
                Vec3::new(1.62, 0.10, 3.80),
            ), // ceiling
            (
                5102,
                Vec3::new(-1.62, 1.18, 0.80),
                Vec3::new(0.10, 1.25, 5.10),
            ), // port wall
            (
                5103,
                Vec3::new(1.62, 1.18, 0.80),
                Vec3::new(0.10, 1.25, 5.10),
            ), // stbd wall
            (
                5104,
                Vec3::new(0.0, 1.18, -3.35),
                Vec3::new(1.62, 1.25, 0.12),
            ), // fwd bulkhead
            (
                5105,
                Vec3::new(0.0, 1.18, 5.88),
                Vec3::new(1.62, 1.25, 0.12),
            ), // aft bulkhead
            (
                5106,
                Vec3::new(-1.12, 0.36, 0.72),
                Vec3::new(0.41, 0.36, 1.02),
            ), // cryo bunk
            (
                5107,
                Vec3::new(1.28, 0.98, 0.12),
                Vec3::new(0.24, 0.98, 0.59),
            ), // eva locker
            (
                5108,
                Vec3::new(1.20, 1.18, 1.65),
                Vec3::new(0.30, 1.18, 0.44),
            ), // grav core
        ];
        for &(id, center, half_extents) in static_boxes {
            world.spawn_body(
                &VanePhysicsBody {
                    logical_id: id,
                    kind: VaneBodyKind::Static,
                    collider: VaneCollider::Box { half_extents },
                    restitution: 0.05,
                    friction: 0.75,
                    linear_damping: 0.0,
                    angular_damping: 0.0,
                    gravity_factor: 0.0,
                },
                &VaneTransform::from_position(center.as_dvec3()),
                &VaneVelocity::default(),
            )?;
        }

        // Dynamic player capsule in ship-local frame (`half_height=0.56, radius=0.32 -> ~1.76 m`)
        world.spawn_body_with_mass(
            &VanePhysicsBody {
                logical_id: INTERIOR_PLAYER_BODY_ID,
                kind: VaneBodyKind::Dynamic,
                collider: VaneCollider::Capsule {
                    half_height: 0.56,
                    radius: 0.32,
                },
                restitution: 0.0,
                friction: 0.25,
                linear_damping: 0.85,
                angular_damping: 1.0,
                gravity_factor: 1.0,
            },
            &VaneTransform::from_position(DVec3::new(0.0, 0.90, -1.05)),
            &VaneVelocity::default(),
            80.0,
        )?;
        Ok(Self { world })
    }
}

/// Marker on the walkable ship interior root entity parented to `VoidbreakerPlayerShip`.
#[derive(Component)]
pub struct ShipInteriorRoot;

/// Marker on the ship interior gravity-generator dynamic light.
#[derive(Component)]
pub struct GravityCoreLight;

/// Marker on the VRM 1.0 EVA Pilot avatar entity.
#[derive(Component)]
pub struct VoidbreakerPilotAvatar;

/// Cached named scene entities from `kestrel_interior.glb` and `kestrel_eva_pilot.vrm`
/// for smooth animation & live 2-bone cockpit arm IK.
#[derive(Resource, Default)]
pub struct InteriorNodeCache {
    /// Moving right-hand cockpit flight stick pivot.
    pub flight_stick: Option<Entity>,
    /// Moving left-hand cockpit throttle lever pivot.
    pub throttle_lever: Option<Entity>,
    /// Inner pressurized airlock door leaf.
    pub airlock_inner_door: Option<Entity>,
    /// Outer pressurized airlock door leaf.
    pub airlock_outer_door: Option<Entity>,
    /// Hinged aft landing ramp pivot.
    pub landing_ramp: Option<Entity>,
    /// Spinning gyroscopic gravity generator core.
    pub gravity_core: Option<Entity>,
    /// Cached VRM 1.0 humanoid bone entities + glTF rest rotations keyed by canonical bone name.
    pub vrm_bones: std::collections::BTreeMap<String, (Entity, Quat)>,
    /// Tracks whether VRM 1.0 skeleton bones have been bound.
    pub vrm_bones_bound: bool,
}

/// Optional automated 6-shot visual-QA screenshot capture configuration (`--qa-capture-dir`).
#[derive(Resource, Debug, Default, Clone)]
pub struct VoidbreakerQaConfig {
    /// Directory to write `01_orbit_planet.png` .. `06_planet_on_foot.png` when set.
    pub capture_dir: Option<String>,
    /// Current shot index (`0..6`).
    pub shot_index: usize,
    /// Frames elapsed inside the current shot (waits for LOD/assets/LUTs before snapping).
    pub settle_frames: u32,
    /// Prevents double-spawning a screenshot while waiting for capture completion.
    pub shot_triggered: bool,
    /// Saved orbital ship world pos used across orbit/interior/EVA shots.
    pub saved_orbit_pos: Option<DVec3>,
    /// Saved orbital ship rotation.
    pub saved_orbit_rot: Option<Quat>,
}

/// Transforms a ship-local pose `(local_pos, local_rot)` into global double-precision world space.
#[must_use]
pub fn compute_ship_to_world_pose(
    ship_world: DVec3,
    ship_rot: Quat,
    local_pos: Vec3,
    local_rot: Quat,
) -> (DVec3, Quat) {
    let world_offset = (ship_rot * local_pos).as_dvec3();
    (
        ship_world + world_offset,
        (ship_rot * local_rot).normalize(),
    )
}

/// Computes preserved orbital inertia velocity upon exiting an airlock into 0-G EVA:
/// `v_eva = v_ship + ω_ship × (R_ship * r_local) + R_ship * v_walk_local`.
#[must_use]
pub fn compute_eva_exit_velocity(
    ship_vel: Vec3,
    ship_ang_vel: Vec3,
    ship_rot: Quat,
    local_pos: Vec3,
    walk_vel_local: Vec3,
) -> Vec3 {
    let r_world = ship_rot * local_pos;
    let tangential = ship_ang_vel.cross(r_world);
    ship_vel + tangential + ship_rot * walk_vel_local
}

/// Probes the Kestrel starfighter exterior hull envelope along `eva_local_down` within
/// `max_range_m` (`1.25 m`) for magnetic boot attachment, returning `(contact_local, outward_normal)`.
#[must_use]
pub fn evaluate_mag_boot_attachment(
    eva_local_pos: Vec3,
    eva_local_down: Vec3,
    max_range_m: f32,
) -> Option<(Vec3, Vec3)> {
    // Simplified watertight exterior Kestrel hull slabs: dorsal fuselage & swept wings.
    let slabs: &[(Vec3, Vec3)] = &[
        // (min, max) in ship-local frame (+Y up, -Z forward)
        (Vec3::new(-1.80, -0.35, -4.40), Vec3::new(1.80, 1.55, 5.95)),
        (Vec3::new(-6.20, -0.55, -0.80), Vec3::new(6.20, 0.25, 3.80)),
    ];
    let dir = eva_local_down.normalize_or(Vec3::NEG_Y);
    let mut best: Option<(f32, Vec3, Vec3)> = None;

    for &(mn, mx) in slabs {
        // First handle point very close to the top/sides by clamping closest-point fallback
        let clamped = eva_local_pos.clamp(mn, mx);
        let delta = eva_local_pos - clamped;
        let dist = delta.length();
        if dist <= max_range_m && dist > 1e-4 {
            let n = delta / dist;
            if (n.dot(-dir) >= 0.20 || dist <= 0.65) && best.is_none_or(|(bd, _, _)| dist < bd) {
                best = Some((dist, clamped, n));
            }
        } else if dist <= 1e-4 {
            // Exactly on/inside top surface: project upward to dorsal face
            let pt = Vec3::new(eva_local_pos.x, mx.y, eva_local_pos.z);
            return Some((pt, Vec3::Y));
        }
    }
    best.map(|(_, pt, n)| (pt, n))
}

/// Computes outward radial up unit vector and inward planetary gravity vector at `player_world`.
#[must_use]
pub fn compute_spherical_gravity(
    player_world: DVec3,
    planet_center: DVec3,
    surface_gravity_mps2: f32,
) -> (Vec3, Vec3) {
    let up = (player_world - planet_center).normalize_or_zero().as_vec3();
    let safe_up = if up.length_squared() > 0.5 {
        up.normalize()
    } else {
        Vec3::Y
    };
    (safe_up, -safe_up * surface_gravity_mps2.max(0.5))
}

/// Solves deterministic 2-bone pilot arm IK in cockpit-local space for left (throttle)
/// and right (flight stick) hands gripping the moving controls.
#[must_use]
pub fn solve_cockpit_arms_ik(
    stick_pitch: f32,
    stick_roll: f32,
    throttle: f32,
) -> ((Vec3, Vec3), (Vec3, Vec3)) {
    let left_shoulder = Vec3::new(-0.24, 1.05, -2.26);
    let left_elbow_rest = Vec3::new(-0.34, 0.86, -2.52);
    let left_hand_rest = Vec3::new(-0.40, 0.89, -2.76);
    let left_target = Vec3::new(-0.40, 0.89, -2.72 - throttle.clamp(0.0, 1.0) * 0.14);
    let left_pole = Vec3::new(-0.62, 0.65, -2.42);
    let left = solve_two_bone_ik(
        left_shoulder,
        left_elbow_rest,
        left_hand_rest,
        left_target,
        left_pole,
        1.0,
    );

    let right_shoulder = Vec3::new(0.24, 1.05, -2.26);
    let right_elbow_rest = Vec3::new(0.34, 0.86, -2.52);
    let right_hand_rest = Vec3::new(0.38, 0.92, -2.82);
    let right_target = Vec3::new(
        0.38 + stick_roll.clamp(-1.0, 1.0) * 0.08,
        0.92,
        -2.82 - stick_pitch.clamp(-1.0, 1.0) * 0.09,
    );
    let right_pole = Vec3::new(0.62, 0.65, -2.42);
    let right = solve_two_bone_ik(
        right_shoulder,
        right_elbow_rest,
        right_hand_rest,
        right_target,
        right_pole,
        1.0,
    );
    (left, right)
}

/// Spawns the walkable ship interior, local interior lighting, and the player's VRM 1.0 EVA pilot.
pub fn spawn_ship_interior_and_avatar(
    commands: &mut Commands,
    asset_server: &AssetServer,
    ship_entity: Entity,
    near_layer: &RenderLayers,
) {
    let interior_scene: Handle<WorldAsset> = asset_server
        .load(GltfAssetLabel::Scene(0).from_asset("assets/meshes/kestrel_interior.glb"));

    commands.entity(ship_entity).with_children(|ship| {
        ship.spawn((
            ShipInteriorRoot,
            near_layer.clone(),
            Transform::IDENTITY,
            Visibility::Hidden,
        ))
        .with_children(|interior| {
            interior.spawn((
                WorldAssetRoot(interior_scene),
                near_layer.clone(),
                Transform::IDENTITY,
                Visibility::Inherited,
            ));
            // Cockpit soft teal instrument bounce light (illuminates MFDs, stick & pilot arms)
            interior.spawn((
                near_layer.clone(),
                PointLight {
                    color: Color::srgb(0.45, 0.88, 1.0),
                    intensity: 14.0,
                    range: 4.5,
                    shadow_maps_enabled: false,
                    ..default()
                },
                Transform::from_xyz(0.0, 1.28, -2.75),
            ));
            // Mid-deck warm ceiling wash light
            interior.spawn((
                near_layer.clone(),
                PointLight {
                    color: Color::srgb(1.0, 0.94, 0.82),
                    intensity: 28.0,
                    range: 7.5,
                    shadow_maps_enabled: false,
                    ..default()
                },
                Transform::from_xyz(0.0, 2.08, 0.80),
            ));
            // Gravity generator core glow light (cyan 1G / amber 0G)
            interior.spawn((
                GravityCoreLight,
                near_layer.clone(),
                PointLight {
                    color: Color::srgb(0.18, 0.92, 1.0),
                    intensity: 22.0,
                    range: 5.5,
                    shadow_maps_enabled: false,
                    ..default()
                },
                Transform::from_translation(GRAV_CORE_LOCAL + Vec3::new(-0.35, 0.0, 0.0)),
            ));
            // Aft airlock bay light
            interior.spawn((
                near_layer.clone(),
                PointLight {
                    color: Color::srgb(0.95, 0.82, 0.65),
                    intensity: 20.0,
                    range: 5.5,
                    shadow_maps_enabled: false,
                    ..default()
                },
                Transform::from_xyz(0.0, 2.06, 4.70),
            ));
        });
    });

    // Spawn player's VRM 1.0 EVA Pilot avatar (hidden in 3rd-person ship chase, visible in cockpit/interior/EVA/foot)
    let vrm_handle = asset_server.load("assets/characters/kestrel_eva_pilot.vrm");
    commands.spawn((
        crate::voidbreaker_universe::VoidbreakerEntity,
        VoidbreakerPilotAvatar,
        VrmHandle(vrm_handle),
        VrmAvatarBinding::default(),
        Transform::IDENTITY,
        Visibility::Hidden,
    ));
}

/// Discovers named nodes inside `kestrel_interior.glb` and `kestrel_eva_pilot.vrm` once spawned.
pub fn bind_interior_scene_nodes(
    mut char_state: ResMut<VoidbreakerCharacterState>,
    mut cache: ResMut<InteriorNodeCache>,
    named_q: Query<(Entity, &Name, &Transform)>,
) {
    if char_state.interior_nodes_bound && cache.vrm_bones_bound {
        return;
    }
    let bone_names = [
        "hips",
        "spine",
        "chest",
        "leftUpperArm",
        "leftLowerArm",
        "rightUpperArm",
        "rightLowerArm",
        "leftUpperLeg",
        "leftLowerLeg",
        "rightUpperLeg",
        "rightLowerLeg",
    ];
    let mut found_any = false;
    for (ent, name, tf) in &named_q {
        let s = name.as_str();
        if !char_state.interior_nodes_bound {
            match s {
                "flight_stick" => {
                    cache.flight_stick = Some(ent);
                    found_any = true;
                }
                "throttle_lever" => {
                    cache.throttle_lever = Some(ent);
                    found_any = true;
                }
                "airlock_inner_door" => {
                    cache.airlock_inner_door = Some(ent);
                    found_any = true;
                }
                "airlock_outer_door" => {
                    cache.airlock_outer_door = Some(ent);
                    found_any = true;
                }
                "landing_ramp" => {
                    cache.landing_ramp = Some(ent);
                    found_any = true;
                }
                "gravity_generator_core" => {
                    cache.gravity_core = Some(ent);
                    found_any = true;
                }
                _ => {}
            }
        }
        if !cache.vrm_bones_bound && bone_names.contains(&s) {
            cache.vrm_bones.insert(s.to_owned(), (ent, tf.rotation));
        }
    }
    if found_any && cache.airlock_inner_door.is_some() && cache.landing_ramp.is_some() {
        char_state.interior_nodes_bound = true;
    }
    if cache.vrm_bones.len() >= 9 {
        cache.vrm_bones_bound = true;
    }
}

/// Returns the active player world position regardless of locomotion mode (Ship / EVA / On-Foot).
#[must_use]
pub fn active_player_world_pos(
    arena: &VoidbreakerArenaState,
    universe: &UniverseOrigin,
    char_state: &VoidbreakerCharacterState,
) -> DVec3 {
    match char_state.mode {
        PlayerLocomotionMode::EvaZeroG { .. } => char_state.eva_world_pos,
        PlayerLocomotionMode::SurfaceOnFoot { .. } => char_state.foot_world_pos,
        PlayerLocomotionMode::Piloting { .. }
        | PlayerLocomotionMode::ShipInterior { .. }
        | PlayerLocomotionMode::VehicleDriver { .. } => universe.render_to_world(arena.ship_pos),
    }
}

/// Grouped interior & VRM bone animation queries to stay under Bevy's 16-parameter system limit.
#[derive(bevy::ecs::system::SystemParam)]
pub struct InteriorAnimQueries<'w, 's> {
    /// Transform query covering interior nodes & VRM 1.0 humanoid bones.
    pub anim_q: Query<
        'w,
        's,
        &'static mut Transform,
        (
            Without<VoidbreakerCamera>,
            Without<VoidbreakerPilotAvatar>,
            Without<VoidbreakerPlayerShip>,
            Without<VoidbreakerShipVisualRig>,
        ),
    >,
    /// Gravity-core indicator light.
    pub grav_light_q: Query<'w, 's, &'static mut PointLight, With<GravityCoreLight>>,
    /// Visibility toggle on the walkable ship interior root.
    pub interior_vis_q: Query<
        'w,
        's,
        &'static mut Visibility,
        (With<ShipInteriorRoot>, Without<VoidbreakerPilotAvatar>),
    >,
}

/// Steps the Phase G3 5-state locomotion FSM, nested ship-local `oxijolt` physics,
/// 0-G EVA + magnetic boots, spherical planetary walking, animated interior parts,
/// VRM 1.0 camera render-layer switching, and `F11` fullscreen toggle.
#[expect(
    clippy::too_many_lines,
    clippy::cast_possible_truncation,
    reason = "Coordinates FSM transitions, nested oxijolt physics, EVA, on-foot gravity, and VRM layers"
)]
pub fn step_character_locomotion_and_interior(
    mut commands: Commands,
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    drawer: Res<EscapeDrawerState>,
    quarantine: Res<QuarantineModalState>,
    mut arena: ResMut<VoidbreakerArenaState>,
    universe: Res<UniverseOrigin>,
    mut char_state: ResMut<VoidbreakerCharacterState>,
    mut interior_phys: ResMut<ShipInteriorPhysics>,
    cache: Res<InteriorNodeCache>,
    fp_layers: Option<Res<FirstPersonLayers>>,
    mut window_q: Query<&mut Window, With<PrimaryWindow>>,
    mut cam_q: Query<(&mut Transform, &mut RenderLayers), With<VoidbreakerCamera>>,
    mut avatar_q: Query<
        (Entity, &mut Transform, &mut Visibility, Has<Initialized>),
        (
            With<VoidbreakerPilotAvatar>,
            Without<VoidbreakerCamera>,
            Without<VoidbreakerPlayerShip>,
            Without<VoidbreakerShipVisualRig>,
        ),
    >,
    mut anim: InteriorAnimQueries,
) {
    if !arena.active {
        return;
    }

    let dt = time.delta_secs().min(0.05);
    let modal_blocked = drawer.open || quarantine.active_incident.is_some() || arena.star_map_open;

    // F11 toggles borderless fullscreen anytime
    if keys.just_pressed(KeyCode::F11)
        && let Ok(mut win) = window_q.single_mut()
    {
        win.mode = match win.mode {
            WindowMode::Windowed => WindowMode::BorderlessFullscreen(MonitorSelection::Current),
            _ => WindowMode::Windowed,
        };
    }

    let ship_world = universe.render_to_world(arena.ship_pos);
    let ship_rot = arena.ship_rot;
    char_state.context_prompt = None;

    // Update animated cockpit controls from live flight state
    let target_stick_p = if matches!(char_state.mode, PlayerLocomotionMode::Piloting { .. }) {
        (arena.cursor_aim_offset[1]).clamp(-1.0, 1.0)
    } else {
        0.0
    };
    let target_stick_r = if matches!(char_state.mode, PlayerLocomotionMode::Piloting { .. }) {
        (arena.cursor_aim_offset[0]).clamp(-1.0, 1.0)
    } else {
        0.0
    };
    let target_thr = if arena.pulse_active {
        1.0
    } else {
        (arena.speed_mps / 600.0).clamp(0.08, 1.0)
    };
    char_state.stick_pitch_cmd +=
        (target_stick_p - char_state.stick_pitch_cmd) * (8.0 * dt).min(1.0);
    char_state.stick_roll_cmd += (target_stick_r - char_state.stick_roll_cmd) * (8.0 * dt).min(1.0);
    char_state.throttle_cmd += (target_thr - char_state.throttle_cmd) * (6.0 * dt).min(1.0);

    // Clear landed flag if player takes off briskly
    if matches!(char_state.mode, PlayerLocomotionMode::Piloting { .. })
        && char_state.ship_landed_planet.is_some()
        && arena.speed_mps > 25.0
    {
        char_state.ship_landed_planet = None;
    }

    if !modal_blocked && !char_state.qa_active {
        // Automated Planetary Touchdown (`L`) when close to solid rocky land
        if matches!(char_state.mode, PlayerLocomotionMode::Piloting { .. })
            && keys.just_pressed(KeyCode::KeyL)
            && let Some((pid, _, agl, _)) =
                crate::voidbreaker_play::compute_nearest_planet_agl_m(&universe.bodies, ship_world)
            && agl <= 380.0
            && let Some(body) = universe.bodies.get(pid)
        {
            let dir = (ship_world - body.world_pos).normalize_or_zero().as_vec3();
            let surface_r = sample_body_surface_radius_m(body, dir);
            let is_water = matches!(
                body.kind,
                CelestialKind::RockyPlanet {
                    has_ocean: true,
                    ..
                }
            ) && surface_r <= body.radius_m + 0.5;
            if is_water {
                arena.push_toast("CANNOT LAND ON OCEAN — FLY OVER LAND", 2.4);
            } else {
                let landed_world = body.world_pos + dir.as_dvec3() * f64::from(surface_r + 2.6);
                let fwd = (ship_rot * Vec3::NEG_Z - dir * (ship_rot * Vec3::NEG_Z).dot(dir))
                    .normalize_or(Vec3::NEG_Z);
                let right = fwd.cross(dir).normalize_or(Vec3::X);
                let aligned_fwd = dir.cross(right).normalize_or(fwd);
                arena.ship_pos = universe.world_to_render(landed_world);
                arena.ship_rot = Quat::from_mat3(&Mat3::from_cols(right, dir, -aligned_fwd));
                arena.ship_vel = Vec3::ZERO;
                arena.pulse_active = false;
                char_state.ship_landed_planet = Some(pid);
                char_state.ship_landed_surface_up = dir;
                arena.push_toast("TOUCHDOWN CONFIRMED — [F] STAND UP", 3.0);
            }
        }

        // Toggle artificial gravity inside ship OR magnetic boots in EVA (`G`)
        if keys.just_pressed(KeyCode::KeyG) {
            match char_state.mode {
                PlayerLocomotionMode::ShipInterior { .. } => {
                    char_state.artificial_gravity_enabled = !char_state.artificial_gravity_enabled;
                    let g = if char_state.artificial_gravity_enabled {
                        Vec3::new(0.0, -9.81, 0.0)
                    } else {
                        Vec3::ZERO
                    };
                    let _ = interior_phys.world.set_gravity(g);
                    arena.push_toast(
                        if char_state.artificial_gravity_enabled {
                            "ARTIFICIAL GRAVITY: 1.0 G"
                        } else {
                            "ARTIFICIAL GRAVITY: 0.0 G"
                        },
                        2.0,
                    );
                }
                PlayerLocomotionMode::EvaZeroG { .. } => {
                    char_state.mag_boots_armed = !char_state.mag_boots_armed;
                    if !char_state.mag_boots_armed {
                        char_state.mag_boots_locked = false;
                        char_state.mode = PlayerLocomotionMode::EvaZeroG {
                            mag_boot_body: None,
                        };
                    }
                    arena.push_toast(
                        if char_state.mag_boots_armed {
                            "MAG-BOOTS: ARMED"
                        } else {
                            "MAG-BOOTS: OFF"
                        },
                        1.8,
                    );
                }
                _ => {}
            }
        }

        // Mode transition prompt & `[F]` context action
        match char_state.mode {
            PlayerLocomotionMode::Piloting { ship_net_id, .. } => {
                if arena.speed_mps < 60.0 || char_state.ship_landed_planet.is_some() {
                    char_state.context_prompt = Some("[F] STAND UP (WALK INTERIOR)".to_owned());
                    if keys.just_pressed(KeyCode::KeyF) {
                        char_state.mode = PlayerLocomotionMode::ShipInterior { ship_net_id };
                        char_state.interior_local_pos = Vec3::new(0.0, 0.90, -1.05);
                        char_state.interior_local_vel = Vec3::ZERO;
                        char_state.interior_yaw = std::f32::consts::PI; // facing aft corridor
                        char_state.interior_pitch = -0.04;
                        let _ = interior_phys.world.set_pose(
                            INTERIOR_PLAYER_BODY_ID,
                            char_state.interior_local_pos.as_dvec3(),
                            Quat::IDENTITY,
                        );
                        let _ = interior_phys
                            .world
                            .set_velocity(INTERIOR_PLAYER_BODY_ID, VaneVelocity::default());
                        arena.push_toast("SHIP INTERIOR — WASD WALK · G GRAVITY · F INTERACT", 2.8);
                    }
                }
            }
            PlayerLocomotionMode::ShipInterior { ship_net_id } => {
                let p = char_state.interior_local_pos;
                if p.z <= -0.6 {
                    char_state.context_prompt = Some("[F] TAKE PILOT SEAT".to_owned());
                    if keys.just_pressed(KeyCode::KeyF) {
                        char_state.mode = PlayerLocomotionMode::Piloting {
                            ship_net_id,
                            seat_index: 0,
                        };
                        arena.push_toast("PILOT SEAT LOCKED — SYSTEMS ONLINE", 1.8);
                    }
                } else if p.z >= 2.85 {
                    if let Some(pid) = char_state.ship_landed_planet {
                        char_state.context_prompt =
                            Some("[F] DEPLOY RAMP -> PLANET SURFACE".to_owned());
                        if keys.just_pressed(KeyCode::KeyF) {
                            let (exit_w, _) = compute_ship_to_world_pose(
                                ship_world,
                                ship_rot,
                                Vec3::new(0.0, 0.2, 8.8),
                                Quat::IDENTITY,
                            );
                            char_state.mode = PlayerLocomotionMode::SurfaceOnFoot {
                                planet_id: pid as u64,
                            };
                            char_state.foot_world_pos = exit_w;
                            char_state.foot_vel = Vec3::ZERO;
                            char_state.foot_yaw = 0.0;
                            char_state.foot_pitch = -0.04;
                            char_state.landing_ramp_deploy = 1.0;
                            arena.push_toast(
                                "EVA SURFACE — WASD WALK · SPACE JETPACK · F BOARD",
                                2.8,
                            );
                        }
                    } else {
                        char_state.context_prompt = Some("[F] CYCLE AIRLOCK -> 0-G EVA".to_owned());
                        if keys.just_pressed(KeyCode::KeyF) {
                            let (eva_pos, eva_rot) = compute_ship_to_world_pose(
                                ship_world,
                                ship_rot,
                                Vec3::new(0.0, 2.05, 1.5),
                                Quat::IDENTITY,
                            );
                            let exit_vel = compute_eva_exit_velocity(
                                arena.ship_vel,
                                Vec3::ZERO,
                                ship_rot,
                                Vec3::new(0.0, 2.05, 1.5),
                                Vec3::new(0.0, 0.4, 0.0),
                            );
                            char_state.mode = PlayerLocomotionMode::EvaZeroG {
                                mag_boot_body: Some(ship_net_id),
                            };
                            char_state.eva_world_pos = eva_pos;
                            char_state.eva_vel = exit_vel;
                            char_state.eva_rot = eva_rot;
                            char_state.mag_boots_locked = true;
                            char_state.mag_boot_normal = ship_rot * Vec3::Y;
                            arena.push_toast(
                                "0-G EVA ACTIVE — G MAG-BOOTS · WASD RCS · F BOARD",
                                3.0,
                            );
                        }
                    }
                }
            }
            PlayerLocomotionMode::EvaZeroG { .. } => {
                let dist_to_ship = (char_state.eva_world_pos - ship_world).length() as f32;
                if dist_to_ship <= 16.0 {
                    char_state.context_prompt = Some("[F] BOARD KESTREL AIRLOCK".to_owned());
                    if keys.just_pressed(KeyCode::KeyF) {
                        char_state.mode = PlayerLocomotionMode::ShipInterior { ship_net_id: 1 };
                        char_state.interior_local_pos = Vec3::new(0.0, 0.90, 4.4);
                        char_state.interior_yaw = 0.0;
                        let _ = interior_phys.world.set_pose(
                            INTERIOR_PLAYER_BODY_ID,
                            char_state.interior_local_pos.as_dvec3(),
                            Quat::IDENTITY,
                        );
                        arena.push_toast("AIRLOCK PRESSURIZED", 2.0);
                    }
                }
            }
            PlayerLocomotionMode::SurfaceOnFoot { .. } => {
                let dist_to_ship = (char_state.foot_world_pos - ship_world).length() as f32;
                if dist_to_ship <= 14.0 {
                    char_state.context_prompt = Some("[F] BOARD KESTREL RAMP".to_owned());
                    if keys.just_pressed(KeyCode::KeyF) {
                        char_state.mode = PlayerLocomotionMode::ShipInterior { ship_net_id: 1 };
                        char_state.interior_local_pos = Vec3::new(0.0, 0.90, 4.4);
                        char_state.interior_yaw = 0.0;
                        let _ = interior_phys.world.set_pose(
                            INTERIOR_PLAYER_BODY_ID,
                            char_state.interior_local_pos.as_dvec3(),
                            Quat::IDENTITY,
                        );
                        arena.push_toast("RETURNED TO KESTREL", 2.0);
                    }
                }
            }
            PlayerLocomotionMode::VehicleDriver { .. } => {}
        }
    }

    // Step active locomotion physics
    match char_state.mode {
        PlayerLocomotionMode::ShipInterior { .. } if !modal_blocked && !char_state.qa_active => {
            if keys.pressed(KeyCode::KeyQ) || keys.pressed(KeyCode::ArrowLeft) {
                char_state.interior_yaw += 1.9 * dt;
            }
            if keys.pressed(KeyCode::KeyE) || keys.pressed(KeyCode::ArrowRight) {
                char_state.interior_yaw -= 1.9 * dt;
            }
            let fwd = Vec3::new(
                -char_state.interior_yaw.sin(),
                0.0,
                -char_state.interior_yaw.cos(),
            );
            let right = Vec3::new(
                char_state.interior_yaw.cos(),
                0.0,
                -char_state.interior_yaw.sin(),
            );
            let mut move_dir = Vec3::ZERO;
            if keys.pressed(KeyCode::KeyW) || keys.pressed(KeyCode::ArrowUp) {
                move_dir += fwd;
            }
            if keys.pressed(KeyCode::KeyS) || keys.pressed(KeyCode::ArrowDown) {
                move_dir -= fwd;
            }
            if keys.pressed(KeyCode::KeyD) {
                move_dir += right;
            }
            if keys.pressed(KeyCode::KeyA) {
                move_dir -= right;
            }
            let speed = if keys.pressed(KeyCode::ShiftLeft) {
                4.2
            } else {
                2.6
            };
            let mut vel = interior_phys
                .world
                .read_kinematics(INTERIOR_PLAYER_BODY_ID)
                .map_or(VaneVelocity::default(), |(_, _, v)| v);
            let horiz = move_dir.normalize_or_zero() * speed;
            vel.linear.x = horiz.x;
            vel.linear.z = horiz.z;
            if char_state.artificial_gravity_enabled {
                if keys.just_pressed(KeyCode::Space) && char_state.interior_local_pos.y < 1.15 {
                    vel.linear.y = 4.6;
                }
            } else {
                let mut vert = 0.0_f32;
                if keys.pressed(KeyCode::Space) {
                    vert += 2.2;
                }
                if keys.pressed(KeyCode::ControlLeft) {
                    vert -= 2.2;
                }
                vel.linear.y = vert;
            }
            let _ = interior_phys
                .world
                .set_velocity(INTERIOR_PLAYER_BODY_ID, vel);
            let _ = interior_phys.world.step_fixed(dt);
            if let Ok((pos, _, out_vel)) =
                interior_phys.world.read_kinematics(INTERIOR_PLAYER_BODY_ID)
            {
                char_state.interior_local_pos = pos
                    .as_vec3()
                    .clamp(Vec3::new(-1.22, 0.72, -2.95), Vec3::new(1.22, 1.98, 5.45));
                char_state.interior_local_vel = out_vel.linear;
            }
            if move_dir.length_squared() > 0.05 {
                char_state.walk_cycle_phase += dt * 7.5;
            }
        }
        PlayerLocomotionMode::EvaZeroG { .. } if !modal_blocked && !char_state.qa_active => {
            char_state.eva_o2_pct = (char_state.eva_o2_pct - dt * 0.06).max(0.0);
            let inv_ship_rot = ship_rot.inverse();
            let eva_local = (inv_ship_rot * (char_state.eva_world_pos - ship_world).as_vec3())
                .clamp(Vec3::splat(-1_200.0), Vec3::splat(1_200.0));
            let local_down = inv_ship_rot * (char_state.eva_rot * Vec3::NEG_Y);

            if char_state.mag_boots_armed
                && let Some((contact_local, normal_local)) =
                    evaluate_mag_boot_attachment(eva_local, local_down, MAG_BOOT_MAX_RANGE_M)
            {
                char_state.mag_boots_locked = true;
                char_state.mag_boot_normal = (ship_rot * normal_local).normalize_or(Vec3::Y);
                char_state.mode = PlayerLocomotionMode::EvaZeroG {
                    mag_boot_body: Some(1),
                };
                let up_align = Quat::from_rotation_arc(
                    char_state.eva_rot * Vec3::Y,
                    char_state.mag_boot_normal,
                );
                char_state.eva_rot = char_state.eva_rot.slerp(
                    (up_align * char_state.eva_rot).normalize(),
                    (8.0 * dt).min(1.0),
                );
                let target_w =
                    ship_world + (ship_rot * (contact_local + normal_local * 0.92)).as_dvec3();
                char_state.eva_world_pos =
                    char_state.eva_world_pos.lerp(target_w, (10.0 * dt).into());
                char_state.eva_vel = arena.ship_vel;
            } else {
                char_state.mag_boots_locked = false;
                char_state.mode = PlayerLocomotionMode::EvaZeroG {
                    mag_boot_body: None,
                };
            }

            let fwd = char_state.eva_rot * Vec3::NEG_Z;
            let right = char_state.eva_rot * Vec3::X;
            let up = char_state.eva_rot * Vec3::Y;
            let mut rcs = Vec3::ZERO;
            if keys.pressed(KeyCode::KeyW) {
                rcs += fwd;
            }
            if keys.pressed(KeyCode::KeyS) {
                rcs -= fwd;
            }
            if keys.pressed(KeyCode::KeyD) {
                rcs += right;
            }
            if keys.pressed(KeyCode::KeyA) {
                rcs -= right;
            }
            if keys.pressed(KeyCode::Space) {
                rcs += up;
            }
            if keys.pressed(KeyCode::ControlLeft) {
                rcs -= up;
            }
            if rcs.length_squared() > 0.01 {
                char_state.eva_rcs_pct = (char_state.eva_rcs_pct - dt * 0.18).max(0.0);
                if char_state.mag_boots_locked {
                    char_state.eva_world_pos += (rcs.normalize() * 2.2 * dt).as_dvec3();
                    char_state.walk_cycle_phase += dt * 5.2;
                } else {
                    char_state.eva_vel += rcs.normalize() * 6.5 * dt;
                }
            }
            if !char_state.mag_boots_locked {
                let delta = (char_state.eva_vel * dt).as_dvec3();
                char_state.eva_world_pos += delta;
            }
            if keys.pressed(KeyCode::KeyQ) {
                char_state.eva_rot = Quat::from_axis_angle(up, 1.5 * dt) * char_state.eva_rot;
            }
            if keys.pressed(KeyCode::KeyE) {
                char_state.eva_rot = Quat::from_axis_angle(up, -1.5 * dt) * char_state.eva_rot;
            }
        }
        PlayerLocomotionMode::SurfaceOnFoot { planet_id }
            if !modal_blocked && !char_state.qa_active =>
        {
            if let Some(body) = universe.bodies.get(planet_id as usize) {
                let (up, grav_vec) =
                    compute_spherical_gravity(char_state.foot_world_pos, body.world_pos, 9.81);
                char_state.local_gravity_mps2 = grav_vec.length();

                if keys.pressed(KeyCode::KeyQ) || keys.pressed(KeyCode::ArrowLeft) {
                    char_state.foot_yaw += 1.9 * dt;
                }
                if keys.pressed(KeyCode::KeyE) || keys.pressed(KeyCode::ArrowRight) {
                    char_state.foot_yaw -= 1.9 * dt;
                }
                let ref_axis = if up.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
                let east = ref_axis.cross(up).normalize_or(Vec3::X);
                let north = up.cross(east).normalize_or(Vec3::NEG_Z);
                let fwd = (north * char_state.foot_yaw.cos() - east * char_state.foot_yaw.sin())
                    .normalize_or(north);
                let right = fwd.cross(up).normalize_or(east);

                let mut move_dir = Vec3::ZERO;
                if keys.pressed(KeyCode::KeyW) || keys.pressed(KeyCode::ArrowUp) {
                    move_dir += fwd;
                }
                if keys.pressed(KeyCode::KeyS) || keys.pressed(KeyCode::ArrowDown) {
                    move_dir -= fwd;
                }
                if keys.pressed(KeyCode::KeyD) {
                    move_dir += right;
                }
                if keys.pressed(KeyCode::KeyA) {
                    move_dir -= right;
                }
                let speed = if keys.pressed(KeyCode::ShiftLeft) {
                    9.5
                } else {
                    5.4
                };
                let horiz = move_dir.normalize_or_zero() * speed;
                let mut v_up = char_state.foot_vel.dot(up);
                if keys.pressed(KeyCode::Space) && char_state.jetpack_fuel > 1.0 {
                    v_up += 19.5 * dt;
                    char_state.jetpack_fuel = (char_state.jetpack_fuel - 28.0 * dt).max(0.0);
                    char_state.foot_grounded = false;
                } else {
                    v_up -= char_state.local_gravity_mps2 * dt;
                    if char_state.foot_grounded {
                        char_state.jetpack_fuel = (char_state.jetpack_fuel + 32.0 * dt).min(100.0);
                    }
                }
                char_state.foot_vel = horiz + up * v_up;
                let foot_delta = (char_state.foot_vel * dt).as_dvec3();
                char_state.foot_world_pos += foot_delta;

                let dist = (char_state.foot_world_pos - body.world_pos).length() as f32;
                let surf_r = sample_body_surface_radius_m(body, up);
                let min_r = surf_r + 0.05;
                if dist <= min_r {
                    char_state.foot_world_pos = body.world_pos + up.as_dvec3() * f64::from(min_r);
                    let vn = char_state.foot_vel.dot(up);
                    if vn < 0.0 {
                        char_state.foot_vel -= up * vn;
                    }
                    char_state.foot_grounded = true;
                } else {
                    char_state.foot_grounded = false;
                }
                if move_dir.length_squared() > 0.05 {
                    char_state.walk_cycle_phase += dt * 8.5;
                }
            }
        }
        _ => {}
    }

    // Smoothly animate airlock doors, landing ramp, stick, throttle & gravity generator core
    let near_inner = matches!(char_state.mode, PlayerLocomotionMode::ShipInterior { .. })
        && (char_state.interior_local_pos.z - AIRLOCK_INNER_Z).abs() < 1.35;
    let target_inner = if near_inner { 1.0 } else { 0.0 };
    let target_outer = if char_state.ship_landed_planet.is_some()
        || matches!(char_state.mode, PlayerLocomotionMode::EvaZeroG { .. })
    {
        1.0
    } else {
        0.0
    };
    let target_ramp = if char_state.ship_landed_planet.is_some() {
        1.0
    } else {
        0.0
    };
    char_state.airlock_inner_open +=
        (target_inner - char_state.airlock_inner_open) * (5.0 * dt).min(1.0);
    char_state.airlock_outer_open +=
        (target_outer - char_state.airlock_outer_open) * (5.0 * dt).min(1.0);
    char_state.landing_ramp_deploy +=
        (target_ramp - char_state.landing_ramp_deploy) * (4.0 * dt).min(1.0);

    if let Some(ent) = cache.flight_stick
        && let Ok(mut tf) = anim.anim_q.get_mut(ent)
    {
        tf.rotation = Quat::from_euler(
            EulerRot::XYZ,
            -char_state.stick_pitch_cmd * 0.24,
            0.0,
            -char_state.stick_roll_cmd * 0.26,
        );
    }
    if let Some(ent) = cache.throttle_lever
        && let Ok(mut tf) = anim.anim_q.get_mut(ent)
    {
        tf.translation.z = -2.80 - char_state.throttle_cmd * 0.14;
    }
    if let Some(ent) = cache.airlock_inner_door
        && let Ok(mut tf) = anim.anim_q.get_mut(ent)
    {
        tf.translation.x = char_state.airlock_inner_open * 1.48;
    }
    if let Some(ent) = cache.airlock_outer_door
        && let Ok(mut tf) = anim.anim_q.get_mut(ent)
    {
        tf.translation.x = char_state.airlock_outer_open * 1.48;
    }
    if let Some(ent) = cache.landing_ramp
        && let Ok(mut tf) = anim.anim_q.get_mut(ent)
    {
        tf.rotation = Quat::from_rotation_x(-char_state.landing_ramp_deploy * 0.42);
    }
    if let Some(ent) = cache.gravity_core
        && let Ok(mut tf) = anim.anim_q.get_mut(ent)
    {
        let spin_rate = if char_state.artificial_gravity_enabled {
            1.65
        } else {
            0.18
        };
        tf.rotate(Quat::from_euler(
            EulerRot::XYZ,
            spin_rate * dt,
            spin_rate * 0.7 * dt,
            0.0,
        ));
    }

    // Drive live VRM 1.0 skeleton pose & cockpit 2-bone arm IK (never leaves pilot in T-pose)
    if !cache.vrm_bones.is_empty() {
        let ((l_elbow_ik, l_hand_ik), (r_elbow_ik, r_hand_ik)) = solve_cockpit_arms_ik(
            char_state.stick_pitch_cmd,
            char_state.stick_roll_cmd,
            char_state.throttle_cmd,
        );
        let phase = char_state.walk_cycle_phase;
        let stride = phase.sin();
        let stride_cos = phase.cos();
        let breathe = (time.elapsed_secs() * 2.1).sin();

        let set_bone = |name: &str, delta: Quat, q: &mut Query<&mut Transform, _>| {
            if let Some(&(ent, rest_rot)) = cache.vrm_bones.get(name)
                && let Ok(mut tf) = q.get_mut(ent)
            {
                tf.rotation = (rest_rot * delta).normalize();
            }
        };

        match char_state.mode {
            PlayerLocomotionMode::Piloting { .. } => {
                let l_pitch = -0.78 - (l_hand_ik.z + 2.76) * 2.2;
                let r_pitch = -0.78 - (r_hand_ik.z + 2.82) * 2.2;
                let r_yaw = (r_hand_ik.x - 0.38) * 2.0;
                let l_bend = -0.72 + (l_elbow_ik.y - 0.86) * 0.9;
                let r_bend = -0.72 + (r_elbow_ik.y - 0.86) * 0.9;
                set_bone(
                    "spine",
                    Quat::from_rotation_x(0.08 + breathe * 0.012),
                    &mut anim.anim_q,
                );
                set_bone(
                    "chest",
                    Quat::from_rotation_x(0.06 + breathe * 0.012),
                    &mut anim.anim_q,
                );
                set_bone(
                    "leftUpperArm",
                    Quat::from_euler(EulerRot::XYZ, l_pitch, 0.14, -1.02),
                    &mut anim.anim_q,
                );
                set_bone(
                    "leftLowerArm",
                    Quat::from_rotation_x(l_bend),
                    &mut anim.anim_q,
                );
                set_bone(
                    "rightUpperArm",
                    Quat::from_euler(EulerRot::XYZ, r_pitch, -0.14 + r_yaw, 1.02),
                    &mut anim.anim_q,
                );
                set_bone(
                    "rightLowerArm",
                    Quat::from_rotation_x(r_bend),
                    &mut anim.anim_q,
                );
                set_bone(
                    "leftUpperLeg",
                    Quat::from_rotation_x(-1.42),
                    &mut anim.anim_q,
                );
                set_bone(
                    "leftLowerLeg",
                    Quat::from_rotation_x(1.38),
                    &mut anim.anim_q,
                );
                set_bone(
                    "rightUpperLeg",
                    Quat::from_rotation_x(-1.42),
                    &mut anim.anim_q,
                );
                set_bone(
                    "rightLowerLeg",
                    Quat::from_rotation_x(1.38),
                    &mut anim.anim_q,
                );
            }
            PlayerLocomotionMode::EvaZeroG { .. } => {
                if char_state.mag_boots_locked {
                    // Ready braced stance locked to exterior hull
                    set_bone(
                        "spine",
                        Quat::from_rotation_x(0.10 + breathe * 0.018),
                        &mut anim.anim_q,
                    );
                    set_bone(
                        "chest",
                        Quat::from_rotation_x(0.06 + breathe * 0.018),
                        &mut anim.anim_q,
                    );
                    set_bone(
                        "leftUpperArm",
                        Quat::from_rotation_x(-1.26) * Quat::from_rotation_z(-0.22 - stride * 0.12),
                        &mut anim.anim_q,
                    );
                    set_bone(
                        "leftLowerArm",
                        Quat::from_rotation_z(-0.36),
                        &mut anim.anim_q,
                    );
                    set_bone(
                        "rightUpperArm",
                        Quat::from_rotation_x(-1.26) * Quat::from_rotation_z(0.22 + stride * 0.12),
                        &mut anim.anim_q,
                    );
                    set_bone(
                        "rightLowerArm",
                        Quat::from_rotation_z(0.36),
                        &mut anim.anim_q,
                    );
                    set_bone(
                        "leftUpperLeg",
                        Quat::from_euler(EulerRot::XYZ, -0.22 + stride * 0.20, 0.0, 0.08),
                        &mut anim.anim_q,
                    );
                    set_bone(
                        "leftLowerLeg",
                        Quat::from_rotation_x(0.32),
                        &mut anim.anim_q,
                    );
                    set_bone(
                        "rightUpperLeg",
                        Quat::from_euler(EulerRot::XYZ, -0.22 - stride * 0.20, 0.0, -0.08),
                        &mut anim.anim_q,
                    );
                    set_bone(
                        "rightLowerLeg",
                        Quat::from_rotation_x(0.32),
                        &mut anim.anim_q,
                    );
                } else {
                    let s = (time.elapsed_secs() * 1.4).sin();
                    set_bone(
                        "spine",
                        Quat::from_rotation_x(0.14 + s * 0.04),
                        &mut anim.anim_q,
                    );
                    set_bone(
                        "leftUpperArm",
                        Quat::from_rotation_x(-0.88) * Quat::from_rotation_z(-0.48 + s * 0.10),
                        &mut anim.anim_q,
                    );
                    set_bone(
                        "leftLowerArm",
                        Quat::from_rotation_z(-0.52),
                        &mut anim.anim_q,
                    );
                    set_bone(
                        "rightUpperArm",
                        Quat::from_rotation_x(-0.88) * Quat::from_rotation_z(0.48 - s * 0.10),
                        &mut anim.anim_q,
                    );
                    set_bone(
                        "rightLowerArm",
                        Quat::from_rotation_z(0.52),
                        &mut anim.anim_q,
                    );
                    set_bone(
                        "leftUpperLeg",
                        Quat::from_rotation_x(-0.20 + s * 0.08),
                        &mut anim.anim_q,
                    );
                    set_bone(
                        "leftLowerLeg",
                        Quat::from_rotation_x(0.45),
                        &mut anim.anim_q,
                    );
                    set_bone(
                        "rightUpperLeg",
                        Quat::from_rotation_x(-0.28 - s * 0.08),
                        &mut anim.anim_q,
                    );
                    set_bone(
                        "rightLowerLeg",
                        Quat::from_rotation_x(0.52),
                        &mut anim.anim_q,
                    );
                }
            }
            PlayerLocomotionMode::ShipInterior { .. }
            | PlayerLocomotionMode::SurfaceOnFoot { .. }
            | PlayerLocomotionMode::VehicleDriver { .. } => {
                set_bone(
                    "spine",
                    Quat::from_euler(EulerRot::XYZ, 0.03 + breathe * 0.015, stride * 0.04, 0.0),
                    &mut anim.anim_q,
                );
                set_bone(
                    "chest",
                    Quat::from_rotation_x(breathe * 0.018),
                    &mut anim.anim_q,
                );
                set_bone(
                    "leftUpperArm",
                    Quat::from_rotation_x(-1.32) * Quat::from_rotation_z(-stride * 0.24),
                    &mut anim.anim_q,
                );
                set_bone(
                    "leftLowerArm",
                    Quat::from_rotation_z(-0.22),
                    &mut anim.anim_q,
                );
                set_bone(
                    "rightUpperArm",
                    Quat::from_rotation_x(-1.32) * Quat::from_rotation_z(stride * 0.24),
                    &mut anim.anim_q,
                );
                set_bone(
                    "rightLowerArm",
                    Quat::from_rotation_z(0.22),
                    &mut anim.anim_q,
                );
                set_bone(
                    "leftUpperLeg",
                    Quat::from_rotation_x(stride * 0.28),
                    &mut anim.anim_q,
                );
                set_bone(
                    "leftLowerLeg",
                    Quat::from_rotation_x((-stride_cos).max(0.0) * 0.34),
                    &mut anim.anim_q,
                );
                set_bone(
                    "rightUpperLeg",
                    Quat::from_rotation_x(-stride * 0.28),
                    &mut anim.anim_q,
                );
                set_bone(
                    "rightLowerLeg",
                    Quat::from_rotation_x(stride_cos.max(0.0) * 0.34),
                    &mut anim.anim_q,
                );
            }
        }
    }
    for mut gl in &mut anim.grav_light_q {
        gl.color = if char_state.artificial_gravity_enabled {
            Color::srgb(0.18, 0.92, 1.0)
        } else {
            Color::srgb(1.0, 0.50, 0.12)
        };
    }

    // Show ship interior ONLY when camera is inside the ship (prevents oversized box poking through exterior hull)
    let show_interior = (matches!(char_state.mode, PlayerLocomotionMode::Piloting { .. })
        && arena.first_person_cam)
        || matches!(char_state.mode, PlayerLocomotionMode::ShipInterior { .. });
    for mut ivis in &mut anim.interior_vis_q {
        *ivis = if show_interior {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }

    // Update VRM 1.0 Pilot Avatar placement, visibility, and FirstPerson RenderLayers
    let use_first_person = matches!(
        char_state.mode,
        PlayerLocomotionMode::Piloting { .. } | PlayerLocomotionMode::ShipInterior { .. }
    ) && arena.first_person_cam
        || (matches!(char_state.mode, PlayerLocomotionMode::ShipInterior { .. })
            && !char_state.qa_active);

    if let Ok((vrm_ent, mut av_tf, mut av_vis, vrm_ready)) = avatar_q.single_mut() {
        match char_state.mode {
            PlayerLocomotionMode::Piloting { .. } => {
                // Keep 1st-person cockpit view crisp and unobstructed over all 3 MFD screens
                *av_vis = Visibility::Hidden;
            }
            PlayerLocomotionMode::ShipInterior { .. } => {
                let (wpos, wrot) = compute_ship_to_world_pose(
                    ship_world,
                    ship_rot,
                    Vec3::new(
                        char_state.interior_local_pos.x,
                        char_state.interior_local_pos.y - 0.88,
                        char_state.interior_local_pos.z,
                    ),
                    Quat::from_rotation_y(char_state.interior_yaw + std::f32::consts::PI),
                );
                av_tf.translation = universe.world_to_render(wpos);
                av_tf.rotation = wrot;
                *av_vis = Visibility::Visible;
            }
            PlayerLocomotionMode::EvaZeroG { .. } => {
                av_tf.translation = universe.world_to_render(
                    char_state.eva_world_pos - (char_state.eva_rot * Vec3::Y * 0.90).as_dvec3(),
                );
                av_tf.rotation = char_state.eva_rot * Quat::from_rotation_y(std::f32::consts::PI);
                *av_vis = Visibility::Visible;
            }
            PlayerLocomotionMode::SurfaceOnFoot { planet_id } => {
                let up = universe
                    .bodies
                    .get(planet_id as usize)
                    .map_or(Vec3::Y, |b| {
                        (char_state.foot_world_pos - b.world_pos)
                            .normalize_or_zero()
                            .as_vec3()
                    });
                let ref_axis = if up.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
                let east = ref_axis.cross(up).normalize_or(Vec3::X);
                let north = up.cross(east).normalize_or(Vec3::NEG_Z);
                let fwd = (north * char_state.foot_yaw.cos() - east * char_state.foot_yaw.sin())
                    .normalize_or(north);
                let right = fwd.cross(up).normalize_or(east);
                let basis = Mat3::from_cols(-right, up, fwd); // VRM +Z forward
                av_tf.translation = universe.world_to_render(char_state.foot_world_pos);
                av_tf.rotation = Quat::from_mat3(&basis);
                *av_vis = Visibility::Visible;
            }
            PlayerLocomotionMode::VehicleDriver { .. } => {
                *av_vis = Visibility::Hidden;
            }
        }

        if vrm_ready && char_state.last_first_person_layer != Some(use_first_person) {
            if use_first_person {
                commands.trigger(RequestEnableFirstPerson(vrm_ent));
            } else {
                commands.trigger(RequestDisableFirstPerson(vrm_ent));
            }
            char_state.last_first_person_layer = Some(use_first_person);
        }
    }

    // Apply active camera positioning & VRM-compatible RenderLayers (0+7 in 1P, 0+8 in 3P)
    if let Ok((mut cam_tf, mut layers)) = cam_q.single_mut() {
        let extra_layer = fp_layers
            .as_deref()
            .map_or(if use_first_person { 7 } else { 8 }, |l| {
                if use_first_person {
                    l.first_person_only
                } else {
                    l.third_person_only
                }
            });
        *layers = RenderLayers::layer(NEAR_RENDER_LAYER_IDX).with(extra_layer);

        if !char_state.qa_active {
            match char_state.mode {
                PlayerLocomotionMode::Piloting { .. } => {
                    if arena.first_person_cam {
                        // Seated inside the new 3D cockpit behind MFDs & canopy
                        let (eye_w, _) = compute_ship_to_world_pose(
                            ship_world,
                            ship_rot,
                            Vec3::new(0.0, 1.44, -2.28),
                            Quat::IDENTITY,
                        );
                        let (look_w, _) = compute_ship_to_world_pose(
                            ship_world,
                            ship_rot,
                            Vec3::new(0.0, 1.24, -18.0),
                            Quat::IDENTITY,
                        );
                        cam_tf.translation = universe.world_to_render(eye_w);
                        cam_tf.look_at(universe.world_to_render(look_w), ship_rot * Vec3::Y);
                    }
                }
                PlayerLocomotionMode::ShipInterior { .. } => {
                    let local_rot = Quat::from_euler(
                        EulerRot::YXZ,
                        char_state.interior_yaw,
                        char_state.interior_pitch,
                        0.0,
                    );
                    let eye_local = Vec3::new(
                        char_state.interior_local_pos.x,
                        char_state.interior_local_pos.y + (INTERIOR_EYE_HEIGHT_M - 0.88),
                        char_state.interior_local_pos.z,
                    );
                    let (eye_w, cam_rot) =
                        compute_ship_to_world_pose(ship_world, ship_rot, eye_local, local_rot);
                    cam_tf.translation = universe.world_to_render(eye_w);
                    cam_tf.rotation = cam_rot;
                }
                PlayerLocomotionMode::EvaZeroG { .. } => {
                    let cam_pos_w = char_state.eva_world_pos
                        + (char_state.eva_rot * Vec3::new(1.15, 1.05, 3.65)).as_dvec3();
                    let target_w = char_state.eva_world_pos;
                    cam_tf.translation = universe.world_to_render(cam_pos_w);
                    cam_tf.look_at(
                        universe.world_to_render(target_w),
                        char_state.eva_rot * Vec3::Y,
                    );
                }
                PlayerLocomotionMode::SurfaceOnFoot { planet_id } => {
                    let up = universe
                        .bodies
                        .get(planet_id as usize)
                        .map_or(Vec3::Y, |b| {
                            (char_state.foot_world_pos - b.world_pos)
                                .normalize_or_zero()
                                .as_vec3()
                        });
                    let ref_axis = if up.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
                    let east = ref_axis.cross(up).normalize_or(Vec3::X);
                    let north = up.cross(east).normalize_or(Vec3::NEG_Z);
                    let fwd = (north * char_state.foot_yaw.cos()
                        - east * char_state.foot_yaw.sin())
                    .normalize_or(north);
                    let eye_w = char_state.foot_world_pos + (up * FOOT_EYE_HEIGHT_M).as_dvec3();
                    let cam_w = eye_w - (fwd * 3.8).as_dvec3() + (up * 0.85).as_dvec3();
                    cam_tf.translation = universe.world_to_render(cam_w);
                    cam_tf.look_at(
                        universe.world_to_render(eye_w + (fwd * 12.0).as_dvec3()),
                        up,
                    );
                }
                PlayerLocomotionMode::VehicleDriver { .. } => {}
            }
        }
    }
}

/// Bundled mutable Voidbreaker feature resources keeping `drive_visual_qa_capture` under Bevy's param limit.
#[derive(bevy::ecs::system::SystemParam)]
pub struct QaFeatureStates<'w> {
    /// Phase G4 space combat & combined-arms state.
    pub space_combat: ResMut<'w, crate::voidbreaker_combat::SpaceCombatState>,
    /// Phase G4 FPS viewmodel & weapon state.
    pub fps_combat: ResMut<'w, crate::voidbreaker_combat::FpsCombatState>,
    /// Phase G5 planetary sandbox state.
    pub sandbox: ResMut<'w, crate::voidbreaker_sandbox::VoidbreakerSandboxState>,
    /// Phase G6 adaptive music & radio comms state.
    pub audio: ResMut<'w, crate::voidbreaker_audio::VoidbreakerAudioState>,
    /// Phase G7 5-act campaign & controller glyph state.
    pub campaign: ResMut<'w, crate::voidbreaker_campaign::VoidbreakerCampaignState>,
    /// Phase G8 multiplayer & Portal-Hop state.
    pub multiplayer: ResMut<'w, crate::voidbreaker_multiplayer::VoidbreakerMultiplayerState>,
    /// Phase G9 Photo Mode, `XeSS`, PSO manifest & Replay Capsule state.
    pub polish: ResMut<'w, crate::voidbreaker_polish::VoidbreakerPolishState>,
}

/// Automated 15-shot visual-QA capture driver enabled only when `--qa-capture-dir <DIR>` is set.
#[expect(
    clippy::too_many_lines,
    reason = "Stages 15 deterministic visual verification views and saves PNG screenshots"
)]
pub fn drive_visual_qa_capture(
    mut commands: Commands,
    mut qa: ResMut<VoidbreakerQaConfig>,
    mut arena: ResMut<VoidbreakerArenaState>,
    universe: Res<UniverseOrigin>,
    mut char_state: ResMut<VoidbreakerCharacterState>,
    mut features: QaFeatureStates,
    mut cam_q: Query<&mut Transform, With<VoidbreakerCamera>>,
    mut exit_writer: MessageWriter<AppExit>,
) {
    let space_combat = &mut *features.space_combat;
    let fps_combat = &mut *features.fps_combat;
    let sandbox = &mut *features.sandbox;
    let audio = &mut *features.audio;
    let campaign = &mut *features.campaign;
    let multiplayer = &mut *features.multiplayer;
    let polish = &mut *features.polish;

    let Some(dir_str) = qa.capture_dir.clone() else {
        return;
    };
    if !arena.active {
        return;
    }
    char_state.qa_active = true;

    let shots: &[&str] = &[
        "01_orbit_planet.png",
        "02_cockpit_3d_ik.png",
        "03_ship_interior_walk.png",
        "04_eva_magboots.png",
        "05_surface_low_flight.png",
        "06_planet_on_foot.png",
        "07_dreadnought_hex_shield.png",
        "08_rover_and_spider_mech.png",
        "09_fps_railgun_viewmodel.png",
        "10_outpost_and_fauna.png",
        "11_ion_storm_and_derelict.png",
        "12_audio_comms_and_adaptive_hud.png",
        "13_act5_blackhole_campaign.png",
        "14_multiplayer_fleet_strike.png",
        "15_photo_mode_final_showcase.png",
    ];
    if qa.shot_index >= shots.len() {
        exit_writer.write(AppExit::Success);
        return;
    }

    if qa.saved_orbit_pos.is_none() {
        qa.saved_orbit_pos = Some(universe.render_to_world(arena.ship_pos));
        qa.saved_orbit_rot = Some(arena.ship_rot);
    }
    let orbit_pos = qa
        .saved_orbit_pos
        .unwrap_or_else(|| universe.render_to_world(arena.ship_pos));
    let orbit_rot = qa.saved_orbit_rot.unwrap_or(arena.ship_rot);

    // Find Kharos Prime (first RockyPlanet) for low-altitude & on-foot landing shots
    let rocky_opt = universe
        .bodies
        .iter()
        .find(|b| matches!(b.kind, CelestialKind::RockyPlanet { .. }));

    // Stage scene for active shot
    fps_combat.qa_force_viewmodel = qa.shot_index == 8;
    audio.comms_active = qa.shot_index == 11;
    campaign.show_tracker = qa.shot_index == 12;
    multiplayer.show_overlay = qa.shot_index == 13;
    polish.photo_mode.active = qa.shot_index == 14;
    polish.photo_mode.hide_hud = true;
    match qa.shot_index {
        0 => {
            // Orbit hero shot
            char_state.mode = PlayerLocomotionMode::Piloting {
                ship_net_id: 1,
                seat_index: 0,
            };
            arena.first_person_cam = false;
            arena.ship_pos = universe.world_to_render(orbit_pos);
            arena.ship_rot = orbit_rot;
            arena.ship_vel = Vec3::new(0.0, 0.0, -180.0);
        }
        1 => {
            // 3D interior cockpit with crisp dark MFDs, flight stick, throttle, clear canopy & planet outside
            char_state.mode = PlayerLocomotionMode::Piloting {
                ship_net_id: 1,
                seat_index: 0,
            };
            arena.first_person_cam = true;
            arena.ship_pos = universe.world_to_render(orbit_pos);
            arena.ship_rot = orbit_rot;
            if let Ok(mut cam_tf) = cam_q.single_mut() {
                let (eye_w, _) = compute_ship_to_world_pose(
                    orbit_pos,
                    orbit_rot,
                    Vec3::new(0.0, 1.38, -2.36),
                    Quat::IDENTITY,
                );
                let (look_w, _) = compute_ship_to_world_pose(
                    orbit_pos,
                    orbit_rot,
                    Vec3::new(0.0, 1.02, -4.40),
                    Quat::IDENTITY,
                );
                cam_tf.translation = universe.world_to_render(eye_w);
                cam_tf.look_at(universe.world_to_render(look_w), orbit_rot * Vec3::Y);
            }
        }
        2 => {
            // Ship interior corridor looking toward gravity core, cryo bunk, airlock & upright EVA suit
            char_state.mode = PlayerLocomotionMode::ShipInterior { ship_net_id: 1 };
            char_state.artificial_gravity_enabled = true;
            char_state.interior_local_pos = Vec3::new(0.0, 0.88, 0.72);
            char_state.interior_yaw = std::f32::consts::PI;
            arena.ship_pos = universe.world_to_render(orbit_pos);
            arena.ship_rot = orbit_rot;
            if let Ok(mut cam_tf) = cam_q.single_mut() {
                let (eye_w, _) = compute_ship_to_world_pose(
                    orbit_pos,
                    orbit_rot,
                    Vec3::new(-0.38, 1.54, -1.05),
                    Quat::IDENTITY,
                );
                let (look_w, _) = compute_ship_to_world_pose(
                    orbit_pos,
                    orbit_rot,
                    Vec3::new(0.28, 1.05, 3.20),
                    Quat::IDENTITY,
                );
                cam_tf.translation = universe.world_to_render(eye_w);
                cam_tf.look_at(universe.world_to_render(look_w), orbit_rot * Vec3::Y);
            }
        }
        3 => {
            // 0-G EVA with Magnetic Boots locked onto the sleek exterior dorsal hull of kestrel_5part.glb
            let (eva_w, eva_r) = compute_ship_to_world_pose(
                orbit_pos,
                orbit_rot,
                Vec3::new(0.65, 1.62, 0.45),
                Quat::IDENTITY,
            );
            char_state.mode = PlayerLocomotionMode::EvaZeroG {
                mag_boot_body: Some(1),
            };
            char_state.mag_boots_locked = true;
            char_state.eva_world_pos = eva_w;
            char_state.eva_rot = eva_r;
            arena.ship_pos = universe.world_to_render(orbit_pos);
            arena.ship_rot = orbit_rot;
            if let Ok(mut cam_tf) = cam_q.single_mut() {
                let (cam_w, _) = compute_ship_to_world_pose(
                    orbit_pos,
                    orbit_rot,
                    Vec3::new(3.95, 2.75, 4.95),
                    Quat::IDENTITY,
                );
                let (look_w, _) = compute_ship_to_world_pose(
                    orbit_pos,
                    orbit_rot,
                    Vec3::new(0.25, 1.05, 0.35),
                    Quat::IDENTITY,
                );
                cam_tf.translation = universe.world_to_render(cam_w);
                cam_tf.look_at(universe.world_to_render(look_w), orbit_rot * Vec3::Y);
            }
        }
        4 => {
            // Low-altitude SUNLIT DAY-HEMISPHERE flight above Kharos Prime coastline / flora / terrain
            if let Some(body) = rocky_opt {
                let to_sun = universe
                    .star()
                    .map_or(Vec3::new(0.7, 0.6, 0.4).normalize(), |s| {
                        (s.world_pos - body.world_pos).normalize_or_zero().as_vec3()
                    });
                let tangent = to_sun.cross(Vec3::Y).normalize_or(Vec3::X);
                let dir = (to_sun * 0.88 + tangent * 0.32 + Vec3::Y * 0.34).normalize();
                let sr = sample_body_surface_radius_m(body, dir).max(body.radius_m + 35.0);
                let pos_w = body.world_pos + dir.as_dvec3() * f64::from(sr + 210.0);
                let north = dir.cross(Vec3::X).normalize_or(Vec3::NEG_Z);
                let right = north.cross(dir).normalize_or(Vec3::X);
                let fwd = dir.cross(right).normalize_or(north);
                char_state.mode = PlayerLocomotionMode::Piloting {
                    ship_net_id: 1,
                    seat_index: 0,
                };
                arena.first_person_cam = false;
                arena.ship_pos = universe.world_to_render(pos_w);
                arena.ship_rot = Quat::from_mat3(&Mat3::from_cols(right, dir, -fwd));
                arena.ship_vel = fwd * 120.0;
            }
        }
        5 => {
            // Landed Kestrel on SUNLIT DAY HEMISPHERE + upright VRM 1.0 EVA Pilot solidly on terrain
            if let Some(body) = rocky_opt {
                let to_sun = universe
                    .star()
                    .map_or(Vec3::new(0.7, 0.6, 0.4).normalize(), |s| {
                        (s.world_pos - body.world_pos).normalize_or_zero().as_vec3()
                    });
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
                let land_w = body.world_pos + best_dir.as_dvec3() * f64::from(best_r + 1.55);
                let east = Vec3::X.cross(best_dir).normalize_or(Vec3::X);
                let fwd = best_dir.cross(east).normalize_or(Vec3::NEG_Z);
                let srot = Quat::from_mat3(&Mat3::from_cols(east, best_dir, -fwd));
                arena.ship_pos = universe.world_to_render(land_w);
                arena.ship_rot = srot;
                arena.ship_vel = Vec3::ZERO;
                char_state.ship_landed_planet = Some(body.id);
                char_state.ship_landed_surface_up = best_dir;
                char_state.landing_ramp_deploy = 1.0;

                // Snap EVA pilot boots strictly to exact sampled terrain radius right beside the landed Kestrel
                let (foot_raw, _) = compute_ship_to_world_pose(
                    land_w,
                    srot,
                    Vec3::new(4.2, 0.0, 6.4),
                    Quat::IDENTITY,
                );
                let foot_up = (foot_raw - body.world_pos).normalize_or_zero().as_vec3();
                let foot_sr = sample_body_surface_radius_m(body, foot_up);
                let foot_w = body.world_pos + foot_up.as_dvec3() * f64::from(foot_sr + 0.02);
                char_state.mode = PlayerLocomotionMode::SurfaceOnFoot {
                    planet_id: body.id as u64,
                };
                char_state.foot_world_pos = foot_w;
                if let Ok(mut cam_tf) = cam_q.single_mut() {
                    let (cam_raw, _) = compute_ship_to_world_pose(
                        land_w,
                        srot,
                        Vec3::new(9.2, 0.8, 14.8),
                        Quat::IDENTITY,
                    );
                    let cam_up = (cam_raw - body.world_pos).normalize_or_zero().as_vec3();
                    let cam_sr = sample_body_surface_radius_m(body, cam_up);
                    let cam_w = body.world_pos + cam_up.as_dvec3() * f64::from(cam_sr + 2.45);
                    let look_w = body.world_pos
                        + best_dir.as_dvec3() * f64::from(best_r + 1.35)
                        + (east * 1.4 + fwd * -2.2).as_dvec3();
                    cam_tf.translation = universe.world_to_render(cam_w);
                    cam_tf.look_at(universe.world_to_render(look_w), best_dir);
                }
            }
        }
        6 => {
            // Phase G4: Concord Capital Dreadnought with glowing Hex Shield hangar barrier
            char_state.mode = PlayerLocomotionMode::Piloting {
                ship_net_id: 1,
                seat_index: 0,
            };
            arena.first_person_cam = false;
            space_combat.shield_hit_dir = Vec3::new(-0.35, 0.25, -0.90).normalize();
            space_combat.shield_hit_age = 0.28;
            space_combat.shield_flash = 0.88;
            let dn_w = space_combat.dreadnought_world_pos;
            let dn_rot = space_combat.dreadnought_rot;
            let (ship_w, _) = compute_ship_to_world_pose(
                dn_w,
                dn_rot,
                Vec3::new(32.0, 12.0, -142.0),
                Quat::IDENTITY,
            );
            arena.ship_pos = universe.world_to_render(ship_w);
            arena.ship_rot =
                (dn_rot * Quat::from_rotation_y(std::f32::consts::PI - 0.18)).normalize();
            arena.ship_vel = Vec3::ZERO;
            if let Ok(mut cam_tf) = cam_q.single_mut() {
                let (cam_w, _) = compute_ship_to_world_pose(
                    dn_w,
                    dn_rot,
                    Vec3::new(98.0, 42.0, -210.0),
                    Quat::IDENTITY,
                );
                cam_tf.translation = universe.world_to_render(cam_w);
                cam_tf.look_at(
                    universe
                        .world_to_render(dn_w + (dn_rot * Vec3::new(0.0, 4.0, -12.0)).as_dvec3()),
                    dn_rot * Vec3::Y,
                );
            }
        }
        7 => {
            // Phase G4: Deployable 4-wheel Recon Rover & FABRIK Spider-Tank Mech Boss on sunlit Kharos Prime dry land
            if let Some(body) = rocky_opt {
                space_combat.rover_deployed = true;
                let mech_w = space_combat.spider_mech_world_pos;
                let up = (mech_w - body.world_pos).normalize_or_zero().as_vec3();
                let mech_sr = sample_body_surface_radius_m(body, up);
                let ref_axis = if up.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
                let east = ref_axis.cross(up).normalize_or(Vec3::X);
                let fwd = up.cross(east).normalize_or(Vec3::NEG_Z);
                let rv_raw = mech_w + (east * 8.5 + fwd * 2.5).as_dvec3();
                let rv_up = (rv_raw - body.world_pos).normalize_or_zero().as_vec3();
                let rv_sr = sample_body_surface_radius_m(body, rv_up);
                space_combat.rover_world_pos =
                    body.world_pos + rv_up.as_dvec3() * f64::from(rv_sr + 0.04);
                char_state.mode = PlayerLocomotionMode::SurfaceOnFoot {
                    planet_id: body.id as u64,
                };
                char_state.foot_world_pos = space_combat.rover_world_pos - (east * 3.8).as_dvec3();
                if let Ok(mut cam_tf) = cam_q.single_mut() {
                    let mut best_cam_dir = fwd;
                    let mut best_delta = f32::INFINITY;
                    let mut best_cam_sr = mech_sr;
                    for cand in [fwd, -fwd, east, -east] {
                        let c_raw = mech_w + (cand * 18.5).as_dvec3();
                        let c_up = (c_raw - body.world_pos).normalize_or_zero().as_vec3();
                        let c_sr = sample_body_surface_radius_m(body, c_up);
                        let delta = (c_sr - mech_sr).abs();
                        if delta < best_delta {
                            best_delta = delta;
                            best_cam_dir = cand;
                            best_cam_sr = c_sr;
                        }
                    }
                    let side_offset = up.cross(best_cam_dir).normalize_or(east) * 3.5;
                    let cam_raw = mech_w + (best_cam_dir * 18.5 + side_offset).as_dvec3();
                    let cam_up = (cam_raw - body.world_pos).normalize_or_zero().as_vec3();
                    let cam_sr = sample_body_surface_radius_m(body, cam_up).max(best_cam_sr - 0.5);
                    let cam_w = body.world_pos + cam_up.as_dvec3() * f64::from(cam_sr + 3.2);
                    let look_w = mech_w + (east * 3.2 + up * 1.9).as_dvec3();
                    cam_tf.translation = universe.world_to_render(cam_w);
                    cam_tf.look_at(universe.world_to_render(look_w), up);
                }
            }
        }
        8 => {
            // Phase G4: Dedicated Cleared-Depth FPS Railgun / Weapon Combat View
            sandbox.weather.kind = crate::voidbreaker_sandbox::WeatherFrontKind::Clear;
            fps_combat.active_slot = crate::voidbreaker_combat::WeaponSlot::HeliosRailgun;
            fps_combat.ads_blend = 0.0;
            if let Some(body) = rocky_opt {
                let mech_w = space_combat.spider_mech_world_pos;
                let up = (mech_w - body.world_pos).normalize_or_zero().as_vec3();
                let mech_sr = sample_body_surface_radius_m(body, up);
                let ref_axis = if up.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
                let east = ref_axis.cross(up).normalize_or(Vec3::X);
                let fwd = up.cross(east).normalize_or(Vec3::NEG_Z);
                char_state.mode = PlayerLocomotionMode::SurfaceOnFoot {
                    planet_id: body.id as u64,
                };
                let mut best_dir = fwd;
                let mut best_delta = f32::INFINITY;
                let mut best_sr = mech_sr;
                for cand in [fwd, -fwd, east, -east] {
                    let e_raw = mech_w + (cand * 18.0).as_dvec3();
                    let e_up = (e_raw - body.world_pos).normalize_or_zero().as_vec3();
                    let e_sr = sample_body_surface_radius_m(body, e_up);
                    let delta = (e_sr - mech_sr).abs();
                    if delta < best_delta {
                        best_delta = delta;
                        best_dir = cand;
                        best_sr = e_sr;
                    }
                }
                let eye_raw = mech_w + (best_dir * 18.0).as_dvec3();
                let eye_up = (eye_raw - body.world_pos).normalize_or_zero().as_vec3();
                let eye_sr = sample_body_surface_radius_m(body, eye_up).max(best_sr - 0.5);
                char_state.foot_world_pos =
                    body.world_pos + eye_up.as_dvec3() * f64::from(eye_sr + 0.04);
                if let Ok(mut cam_tf) = cam_q.single_mut() {
                    let cam_w = body.world_pos + eye_up.as_dvec3() * f64::from(eye_sr + 2.35);
                    cam_tf.translation = universe.world_to_render(cam_w);
                    cam_tf.look_at(universe.world_to_render(mech_w + (up * 2.5).as_dvec3()), up);
                }
            }
        }
        9 => {
            // Phase G5: Snap-socket Outpost, Crystal Veins, Poly Haven foliage & Flocking Fauna
            sandbox.weather.kind = crate::voidbreaker_sandbox::WeatherFrontKind::Clear;
            sandbox.weather.intensity = 0.0;
            if let Some(body) = rocky_opt {
                let anchor_w = sandbox.outpost_anchor_world;
                let up = sandbox.outpost_up;
                let ref_axis = if up.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
                let east = ref_axis.cross(up).normalize_or(Vec3::X);
                let north = up.cross(east).normalize_or(Vec3::NEG_Z);
                char_state.mode = PlayerLocomotionMode::SurfaceOnFoot {
                    planet_id: body.id as u64,
                };
                let f_raw = anchor_w + (east * 2.0 + north * 12.0).as_dvec3();
                let f_up = (f_raw - body.world_pos).normalize_or_zero().as_vec3();
                let f_sr = sample_body_surface_radius_m(body, f_up);
                char_state.foot_world_pos =
                    body.world_pos + f_up.as_dvec3() * f64::from(f_sr + 0.04);
                if let Ok(mut cam_tf) = cam_q.single_mut() {
                    let c_raw = anchor_w + (east * 5.0 + north * 23.0).as_dvec3();
                    let c_up = (c_raw - body.world_pos).normalize_or_zero().as_vec3();
                    let c_sr = sample_body_surface_radius_m(body, c_up);
                    let cam_w = body.world_pos + c_up.as_dvec3() * f64::from(c_sr + 5.6);
                    let look_w = anchor_w + (up * 2.4 + east * 1.0).as_dvec3();
                    cam_tf.translation = universe.world_to_render(cam_w);
                    cam_tf.look_at(universe.world_to_render(look_w), up);
                }
            }
        }
        10 => {
            // Phase G5: Zero-G Derelict Hulk EVA with Ion Storm atmospheric alert
            sandbox.weather.kind = crate::voidbreaker_sandbox::WeatherFrontKind::IonStorm;
            sandbox.weather.intensity = 0.85;
            sandbox.weather.shield_drain_per_s = 2.4;
            let dh_w = sandbox.derelict_world_pos;
            let dh_rot = sandbox.derelict_rot;
            let (eva_w, eva_r) = compute_ship_to_world_pose(
                dh_w,
                dh_rot,
                Vec3::new(-16.0, 6.0, -4.0),
                Quat::IDENTITY,
            );
            char_state.mode = PlayerLocomotionMode::EvaZeroG {
                mag_boot_body: None,
            };
            char_state.mag_boots_locked = false;
            char_state.eva_world_pos = eva_w;
            char_state.eva_rot = eva_r;
            if let Ok(mut cam_tf) = cam_q.single_mut() {
                let (cam_w, _) = compute_ship_to_world_pose(
                    dh_w,
                    dh_rot,
                    Vec3::new(-54.0, 14.0, -10.0),
                    Quat::IDENTITY,
                );
                cam_tf.translation = universe.world_to_render(cam_w);
                cam_tf.look_at(
                    universe.world_to_render(dh_w + (dh_rot * Vec3::new(0.0, 0.5, 0.0)).as_dvec3()),
                    dh_rot * Vec3::Y,
                );
            }
        }
        11 => {
            // Phase G6: Orbital Piloting with Holographic Radio Comms Portrait, Lip-Sync & -6 dB Ducking
            sandbox.weather.kind = crate::voidbreaker_sandbox::WeatherFrontKind::Clear;
            char_state.mode = PlayerLocomotionMode::Piloting {
                ship_net_id: 1,
                seat_index: 0,
            };
            arena.first_person_cam = false;
            arena.ship_pos = universe.world_to_render(orbit_pos);
            arena.ship_rot = orbit_rot;
            arena.ship_vel = Vec3::new(0.0, 0.0, -210.0);
            audio.comms_active = true;
            audio.comms_index = 1; // VOSS // WINGMAN (300-3400Hz Quindar)
            audio.comms_elapsed_s = 0.85;
            audio.music.active_tier = crate::voidbreaker_audio::MusicIntensityTier::Dogfight;
            audio.music.bar_index = 12;
        }
        12 => {
            // Phase G7: Act V Schwarzschild Black Hole Anomaly + Campaign Tracker & DualSense Glyphs
            sandbox.weather.kind = crate::voidbreaker_sandbox::WeatherFrontKind::Clear;
            char_state.mode = PlayerLocomotionMode::Piloting {
                ship_net_id: 1,
                seat_index: 0,
            };
            arena.first_person_cam = false;
            campaign.act = crate::voidbreaker_campaign::CampaignAct::Act5Voidbreaker;
            campaign.objective_step = 0;
            campaign.input_device = crate::voidbreaker_campaign::InputDeviceKind::DualSense;
            campaign.show_tracker = true;
            let bh_w = campaign.blackhole_world_pos;
            let ship_w = bh_w + (orbit_rot * Vec3::new(45.0, -18.0, 290.0)).as_dvec3();
            arena.ship_pos = universe.world_to_render(ship_w);
            arena.ship_rot = orbit_rot;
            arena.ship_vel = Vec3::ZERO;
            if let Ok(mut cam_tf) = cam_q.single_mut() {
                let cam_w = bh_w + (orbit_rot * Vec3::new(56.0, -6.0, 322.0)).as_dvec3();
                cam_tf.translation = universe.world_to_render(cam_w);
                cam_tf.look_at(universe.world_to_render(bh_w), orbit_rot * Vec3::Y);
            }
        }
        13 => {
            // Phase G8: Fleet Strike TvT Boarding around Concord Dreadnought + 117 B rollback & Portal-Hop card
            sandbox.weather.kind = crate::voidbreaker_sandbox::WeatherFrontKind::Clear;
            char_state.mode = PlayerLocomotionMode::Piloting {
                ship_net_id: 1,
                seat_index: 0,
            };
            arena.first_person_cam = false;
            multiplayer.mode =
                crate::voidbreaker_multiplayer::MultiplayerMode::FleetStrikeTvTBoarding;
            multiplayer.active_players = 64;
            multiplayer.show_overlay = true;
            multiplayer.fleet_strike_blue_score = 740;
            multiplayer.fleet_strike_red_score = 615;
            "iroh:helios-02.vane".clone_into(&mut multiplayer.current_endpoint_id);
            multiplayer.portal_hops_completed = 2;
            multiplayer.last_portal_hop_ms = 0.84;
            space_combat.shield_hit_dir = Vec3::new(-0.35, 0.25, -0.90).normalize();
            space_combat.shield_hit_age = 0.22;
            space_combat.shield_flash = 0.92;
            let dn_w = space_combat.dreadnought_world_pos;
            let dn_rot = space_combat.dreadnought_rot;
            let (ship_w, _) = compute_ship_to_world_pose(
                dn_w,
                dn_rot,
                Vec3::new(42.0, 14.0, -148.0),
                Quat::IDENTITY,
            );
            arena.ship_pos = universe.world_to_render(ship_w);
            arena.ship_rot =
                (dn_rot * Quat::from_rotation_y(std::f32::consts::PI - 0.22)).normalize();
            arena.ship_vel = Vec3::new(0.0, 0.0, -145.0);
            if let Ok(mut cam_tf) = cam_q.single_mut() {
                let (cam_w, _) = compute_ship_to_world_pose(
                    dn_w,
                    dn_rot,
                    Vec3::new(112.0, 44.0, -218.0),
                    Quat::IDENTITY,
                );
                cam_tf.translation = universe.world_to_render(cam_w);
                cam_tf.look_at(
                    universe
                        .world_to_render(dn_w + (dn_rot * Vec3::new(-18.0, 4.0, -8.0)).as_dvec3()),
                    dn_rot * Vec3::Y,
                );
            }
        }
        14 => {
            // Phase G9: 100% HUD-free Universal 3D Photo Mode final hero showcase above Kharos Prime
            sandbox.weather.kind = crate::voidbreaker_sandbox::WeatherFrontKind::Clear;
            char_state.mode = PlayerLocomotionMode::Piloting {
                ship_net_id: 1,
                seat_index: 0,
            };
            arena.first_person_cam = false;
            polish.photo_mode.active = true;
            polish.photo_mode.hide_hud = true;
            let bank = Quat::from_rotation_z(-0.28) * Quat::from_rotation_y(0.32);
            arena.ship_pos = universe.world_to_render(orbit_pos);
            arena.ship_rot = (orbit_rot * bank).normalize();
            arena.ship_vel = Vec3::new(0.0, 0.0, -240.0);
            if let Ok(mut cam_tf) = cam_q.single_mut() {
                let (cam_w, _) = compute_ship_to_world_pose(
                    orbit_pos,
                    orbit_rot,
                    Vec3::new(11.5, 4.2, 13.8),
                    Quat::IDENTITY,
                );
                let (look_w, _) = compute_ship_to_world_pose(
                    orbit_pos,
                    orbit_rot,
                    Vec3::new(-1.5, -1.2, -16.0),
                    Quat::IDENTITY,
                );
                cam_tf.translation = universe.world_to_render(cam_w);
                cam_tf.look_at(universe.world_to_render(look_w), orbit_rot * Vec3::Y);
            }
        }
        _ => {}
    }

    qa.settle_frames += 1;
    let waiting_for_assets =
        qa.shot_index <= 1 && !char_state.interior_nodes_bound && qa.settle_frames < 220;
    let target_wait = if qa.shot_index == 0 || qa.shot_index == 4 || qa.shot_index == 5 {
        65
    } else if qa.shot_index == 1 {
        55
    } else {
        40
    };
    if !waiting_for_assets && qa.settle_frames >= target_wait && !qa.shot_triggered {
        qa.shot_triggered = true;
        let out_dir = PathBuf::from(dir_str);
        let _ = std::fs::create_dir_all(&out_dir);
        let out_path = out_dir.join(shots[qa.shot_index]);
        tracing::info!(shot = qa.shot_index, path = %out_path.display(), "Saving Voidbreaker visual-QA screenshot");
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(out_path));
    }
    if !waiting_for_assets && qa.settle_frames >= target_wait + 8 {
        qa.shot_index += 1;
        qa.settle_frames = 0;
        qa.shot_triggered = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn g3_ship_to_world_and_eva_inertia_exact() {
        let ship_w = DVec3::new(100_000.0, 20_000.0, -50_000.0);
        let ship_rot = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        let (eva_w, _) =
            compute_ship_to_world_pose(ship_w, ship_rot, Vec3::new(0.0, 1.0, 4.0), Quat::IDENTITY);
        assert!((eva_w.x - (ship_w.x + 4.0)).abs() < 1e-4);
        assert!((eva_w.y - (ship_w.y + 1.0)).abs() < 1e-4);

        let v_ship = Vec3::new(120.0, 0.0, -40.0);
        let omega = Vec3::new(0.0, 0.5, 0.0);
        let v_eva = compute_eva_exit_velocity(
            v_ship,
            omega,
            Quat::IDENTITY,
            Vec3::new(0.0, 0.0, 4.0),
            Vec3::new(1.0, 0.0, 0.0),
        );
        // omega x r = (0,0.5,0) x (0,0,4) = (2, 0, 0)
        assert!((v_eva - Vec3::new(123.0, 0.0, -40.0)).length() < 1e-4);
    }

    #[test]
    fn g3_mag_boot_attachment_and_spherical_gravity() {
        let hit = evaluate_mag_boot_attachment(Vec3::new(0.0, 2.25, 0.5), Vec3::NEG_Y, 1.25);
        assert!(hit.is_some());
        let (_, n) = hit.unwrap_or((Vec3::ZERO, Vec3::ZERO));
        assert!(n.y > 0.9);

        let miss = evaluate_mag_boot_attachment(Vec3::new(0.0, 6.0, 0.5), Vec3::NEG_Y, 1.25);
        assert!(miss.is_none());

        let (up, g) = compute_spherical_gravity(DVec3::new(0.0, 68_010.0, 0.0), DVec3::ZERO, 9.81);
        assert!((up - Vec3::Y).length() < 1e-5);
        assert!((g.y + 9.81).abs() < 1e-4);
    }

    #[test]
    fn g3_cockpit_two_bone_ik_finite_and_tracks_controls() {
        let ((l_el_0, l_h_0), (r_el_0, r_h_0)) = solve_cockpit_arms_ik(0.0, 0.0, 0.0);
        let ((_l_el_1, l_h_1), (_r_el_1, r_h_1)) = solve_cockpit_arms_ik(1.0, 1.0, 1.0);
        assert!(l_el_0.is_finite() && r_el_0.is_finite());
        assert!(l_h_1.z < l_h_0.z - 0.05);
        assert!(r_h_1.x > r_h_0.x + 0.03);
        assert!(r_h_1.z < r_h_0.z - 0.03);
    }

    #[test]
    fn g3_nested_ship_interior_oxijolt_no_clipping() {
        let mut phys = ShipInteriorPhysics::build_default().expect("init ShipInteriorPhysics");
        // Drive player toward port wall for 120 ticks at 60 Hz; oxijolt must clamp inside x > -1.52
        for _ in 0..120 {
            let _ = phys.world.set_velocity(
                INTERIOR_PLAYER_BODY_ID,
                VaneVelocity {
                    linear: Vec3::new(-4.0, 0.0, 0.0),
                    angular: Vec3::ZERO,
                },
            );
            let _ = phys.world.step_fixed(1.0 / 60.0);
        }
        let (pos, _, _) = phys
            .world
            .read_kinematics(INTERIOR_PLAYER_BODY_ID)
            .expect("read interior capsule");
        assert!(pos.x > -1.55, "player clipped port wall: x={}", pos.x);
        assert!(pos.y > 0.55, "player fell through floor: y={}", pos.y);
    }
}
