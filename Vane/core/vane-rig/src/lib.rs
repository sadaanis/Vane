//! Editor-only rigging suite (`vane-rig`) — NEVER linked into `vane-client` or `vane-server`.
//!
//! Provides:
//! - Biped and quadruped auto-rig skeleton builders.
//! - VRM humanoid bone retarget mapping generator.
//! - Visual `oxijolt` vehicle suspension, wheel, turret, and piston joint specs.
//! - Live suspension test simulation over `vane_physics::VanePhysicsWorld`.

use glam::{DVec3, Vec3};
use serde::{Deserialize, Serialize};
use vane_anim::{BoneDef, BoneTransform, MechanicalDriver, RetargetMap, SkeletonDef};
use vane_physics::{
    BreakableConstraintSpec, PhysicsError, VaneBodyKind, VaneCollider, VanePhysicsBody,
    VanePhysicsWorld, VaneTransform, VaneVelocity,
};

/// Archetype preset for one-click auto-rigging.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RigArchetype {
    /// Standard humanoid biped compatible with VRM 1.0.
    Biped,
    /// Four-legged creature rig with spine and leg chains.
    Quadruped,
}

fn push_bone(bones: &mut Vec<BoneDef>, name: &str, parent: Option<usize>, pos: Vec3) -> usize {
    let idx = bones.len();
    bones.push(BoneDef {
        name: name.to_owned(),
        parent,
        bind_local: BoneTransform {
            translation: pos,
            ..BoneTransform::default()
        },
    });
    idx
}

/// Builds a deterministic skeleton hierarchy for `archetype` scaled to `height_m`.
#[allow(clippy::too_many_lines)]
pub fn build_auto_rig(archetype: RigArchetype, height_m: f32) -> SkeletonDef {
    let h = height_m.max(0.2);
    let mut bones = Vec::new();

    match archetype {
        RigArchetype::Biped => {
            let hips = push_bone(&mut bones, "hips", None, Vec3::new(0.0, h * 0.52, 0.0));
            let spine = push_bone(
                &mut bones,
                "spine",
                Some(hips),
                Vec3::new(0.0, h * 0.14, 0.0),
            );
            let chest = push_bone(
                &mut bones,
                "chest",
                Some(spine),
                Vec3::new(0.0, h * 0.14, 0.0),
            );
            let neck = push_bone(
                &mut bones,
                "neck",
                Some(chest),
                Vec3::new(0.0, h * 0.1, 0.0),
            );
            let _head = push_bone(
                &mut bones,
                "head",
                Some(neck),
                Vec3::new(0.0, h * 0.08, 0.0),
            );
            for (side, x) in [("left", -h * 0.12), ("right", h * 0.12)] {
                let u_arm = push_bone(
                    &mut bones,
                    &format!("{side}_upper_arm"),
                    Some(chest),
                    Vec3::new(x, h * 0.06, 0.0),
                );
                let l_arm = push_bone(
                    &mut bones,
                    &format!("{side}_lower_arm"),
                    Some(u_arm),
                    Vec3::new(0.0, -h * 0.16, 0.0),
                );
                let _hand = push_bone(
                    &mut bones,
                    &format!("{side}_hand"),
                    Some(l_arm),
                    Vec3::new(0.0, -h * 0.14, 0.0),
                );

                let u_leg = push_bone(
                    &mut bones,
                    &format!("{side}_upper_leg"),
                    Some(hips),
                    Vec3::new(x * 0.55, -h * 0.02, 0.0),
                );
                let l_leg = push_bone(
                    &mut bones,
                    &format!("{side}_lower_leg"),
                    Some(u_leg),
                    Vec3::new(0.0, -h * 0.24, 0.0),
                );
                let _foot = push_bone(
                    &mut bones,
                    &format!("{side}_foot"),
                    Some(l_leg),
                    Vec3::new(0.0, -h * 0.24, 0.04),
                );
            }
        }
        RigArchetype::Quadruped => {
            let pelvis = push_bone(
                &mut bones,
                "pelvis",
                None,
                Vec3::new(0.0, h * 0.55, -h * 0.3),
            );
            let spine = push_bone(
                &mut bones,
                "spine",
                Some(pelvis),
                Vec3::new(0.0, 0.0, h * 0.35),
            );
            let chest = push_bone(
                &mut bones,
                "chest",
                Some(spine),
                Vec3::new(0.0, 0.0, h * 0.35),
            );
            let neck = push_bone(
                &mut bones,
                "neck",
                Some(chest),
                Vec3::new(0.0, h * 0.18, h * 0.15),
            );
            let _head = push_bone(
                &mut bones,
                "head",
                Some(neck),
                Vec3::new(0.0, h * 0.12, h * 0.15),
            );
            for (prefix, parent, z) in [("front", chest, 0.0), ("rear", pelvis, 0.0)] {
                for (side, x) in [("left", -h * 0.18), ("right", h * 0.18)] {
                    let hip = push_bone(
                        &mut bones,
                        &format!("{prefix}_{side}_upper"),
                        Some(parent),
                        Vec3::new(x, -h * 0.05, z),
                    );
                    let shin = push_bone(
                        &mut bones,
                        &format!("{prefix}_{side}_lower"),
                        Some(hip),
                        Vec3::new(0.0, -h * 0.25, 0.0),
                    );
                    let _paw = push_bone(
                        &mut bones,
                        &format!("{prefix}_{side}_paw"),
                        Some(shin),
                        Vec3::new(0.0, -h * 0.25, 0.03),
                    );
                }
            }
        }
    }

    SkeletonDef { bones }
}

/// Generates an automatic VRM 1.0 humanoid retarget map between `source` and `target`.
pub fn generate_vrm_retarget_map(source: &SkeletonDef, target: &SkeletonDef) -> RetargetMap {
    let mut map = RetargetMap::default();
    for src in &source.bones {
        let lower = src.name.to_ascii_lowercase();
        if let Some(dst) = target
            .bones
            .iter()
            .find(|t| t.name.to_ascii_lowercase() == lower)
        {
            map.bone_map.insert(src.name.clone(), dst.name.clone());
        }
    }
    map
}

/// Visual mechanical joint archetype authored in the Rig Builder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MechJointKind {
    /// Spring-damper wheeled vehicle suspension joint.
    WheelSuspension,
    /// Rotatable turret yaw/pitch hinge joint.
    Turret,
    /// Linear hydraulic piston actuator.
    Piston,
}

/// Descriptor for a single authored vehicle/mech joint.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MechJointSpec {
    /// Logical joint identifier.
    pub id: u64,
    /// Human-readable joint label.
    pub label: String,
    /// Joint category.
    pub kind: MechJointKind,
    /// Attachment offset relative to chassis center (`m`).
    pub local_offset: Vec3,
    /// Suspension spring stiffness (`N/m`).
    pub stiffness: f32,
    /// Suspension damper coefficient (`N*s/m`).
    pub damping: f32,
    /// Travel distance / stroke limit (`m`).
    pub max_travel_m: f32,
}

/// Complete rigged 4-wheel suspension vehicle specification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VehicleRigSpec {
    /// Chassis mass (`kg`).
    pub chassis_mass_kg: f32,
    /// Chassis half-extents (`m`).
    pub chassis_half_extents: Vec3,
    /// Wheel radius (`m`).
    pub wheel_radius_m: f32,
    /// Four suspension joints (`FL`, `FR`, `RL`, `RR`).
    pub wheels: Vec<MechJointSpec>,
    /// Codeless visual strut drivers wired to suspension travel.
    pub drivers: Vec<MechanicalDriver>,
}

impl VehicleRigSpec {
    /// Default balanced 4-wheel suspension vehicle rig for sandboxes and Voidbreaker rovers.
    pub fn default_rover() -> Self {
        let offsets = [
            ("FL", Vec3::new(-1.05, -0.35, 1.45)),
            ("FR", Vec3::new(1.05, -0.35, 1.45)),
            ("RL", Vec3::new(-1.05, -0.35, -1.45)),
            ("RR", Vec3::new(1.05, -0.35, -1.45)),
        ];
        let mut wheels = Vec::with_capacity(4);
        let mut drivers = Vec::with_capacity(4);
        for (idx, (tag, offset)) in offsets.into_iter().enumerate() {
            wheels.push(MechJointSpec {
                id: 100 + idx as u64,
                label: format!("wheel_{tag}"),
                kind: MechJointKind::WheelSuspension,
                local_offset: offset,
                stiffness: 28_000.0,
                damping: 3_600.0,
                max_travel_m: 0.35,
            });
            drivers.push(MechanicalDriver {
                name: format!("strut_{tag}"),
                source_channel: format!("compression_{tag}"),
                target_channel: format!("strut_y_{tag}"),
                scale: 1.0,
                offset: 0.0,
                clamp_min: 0.0,
                clamp_max: 0.35,
            });
        }
        Self {
            chassis_mass_kg: 1_200.0,
            chassis_half_extents: Vec3::new(1.0, 0.45, 2.1),
            wheel_radius_m: 0.42,
            wheels,
            drivers,
        }
    }

    /// Spawns this rigged chassis and its 4 suspension wheels inside a live `oxijolt` physics world.
    ///
    /// Returns `(chassis_id, wheel_ids)`.
    ///
    /// # Errors
    /// Propagates any [`PhysicsError`] returned by `oxijolt`.
    pub fn spawn_in_oxijolt(
        &self,
        world: &mut VanePhysicsWorld,
        base_id: u64,
        spawn_pos: DVec3,
    ) -> Result<(u64, Vec<u64>), PhysicsError> {
        let chassis = VanePhysicsBody {
            logical_id: base_id,
            kind: VaneBodyKind::Dynamic,
            collider: VaneCollider::Box {
                half_extents: self.chassis_half_extents,
            },
            restitution: 0.15,
            friction: 0.6,
            linear_damping: 0.05,
            angular_damping: 0.05,
            gravity_factor: 1.0,
        };
        world.spawn_body_with_mass(
            &chassis,
            &VaneTransform::from_position(spawn_pos),
            &VaneVelocity::default(),
            self.chassis_mass_kg,
        )?;
        let mut wheel_ids = Vec::with_capacity(self.wheels.len());
        for (idx, w) in self.wheels.iter().enumerate() {
            let wid = base_id + 1 + idx as u64;
            let wpos = spawn_pos + w.local_offset.as_dvec3();
            let wheel_body = VanePhysicsBody {
                logical_id: wid,
                kind: VaneBodyKind::Dynamic,
                collider: VaneCollider::Sphere {
                    radius: self.wheel_radius_m,
                },
                restitution: 0.2,
                friction: 0.9,
                linear_damping: 0.05,
                angular_damping: 0.05,
                gravity_factor: 1.0,
            };
            world.spawn_body_with_mass(
                &wheel_body,
                &VaneTransform::from_position(wpos),
                &VaneVelocity::default(),
                28.0,
            )?;
            world.create_breakable_fixed_constraint(
                w.id + base_id * 10,
                BreakableConstraintSpec {
                    logical_id_a: base_id,
                    logical_id_b: wid,
                    break_impulse_linear: 250_000.0,
                    break_impulse_angular: 180_000.0,
                },
            )?;
            wheel_ids.push(wid);
        }
        Ok((base_id, wheel_ids))
    }

    /// Computes vertical spring-damper suspension force for one wheel sample.
    pub fn suspension_force_n(
        &self,
        wheel_idx: usize,
        compression_m: f32,
        compression_vel_mps: f32,
    ) -> f32 {
        let Some(spec) = self.wheels.get(wheel_idx) else {
            return 0.0;
        };
        let c = compression_m.clamp(0.0, spec.max_travel_m);
        (spec.stiffness * c + spec.damping * compression_vel_mps).max(0.0)
    }
}
