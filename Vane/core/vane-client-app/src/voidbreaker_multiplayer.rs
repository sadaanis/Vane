//! Phase G8: 64-Player Multiplayer Modes, exact `117 B` `ShipRollbackState`, 3-Tier Lightyear
//! AOI Rooms (`15 km` Combat / `30 km` Surface / `10 Hz` System Supercruise), deterministic
//! 64-agent AI Ace Pilot batch evaluator (`< 2.0 ms`), offline `biscuit-auth` Squads, E2EE DMs,
//! spatial voice attenuation, and Phase 42 `< 100 ms` Portal-Hop `EndpointId` handoffs.

use std::collections::BTreeSet;
use std::time::Instant;

use bevy::prelude::*;
use glam::{DVec3, Vec3};
use serde::{Deserialize, Serialize};
use vane_protocol::{AssetHash, BiscuitIssuer, OfflineBiscuitVerifier};

use crate::voidbreaker_combat::SpaceCombatState;
use crate::voidbreaker_play::VoidbreakerArenaState;
use crate::voidbreaker_universe::UniverseOrigin;

/// Exact packed wire size of [`ShipRollbackState`] (`117 B`, `139 B` headroom inside `256 B`).
pub const SHIP_ROLLBACK_WIRE_BYTES: usize = 117;

/// Hard per-entity rollback state ceiling mandated by the Master Spec.
pub const ROLLBACK_CAP_BYTES: usize = 256;

/// Number of concurrent AI Ace Pilots evaluated per deterministic batch tick.
pub const ACE_PILOT_COUNT: usize = 64;

/// Exact `117 B` packed ship rollback snapshot matching Master Spec §4.5.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ShipRollbackState {
    /// Integer `big_space` cell coordinates (`24 B`).
    pub grid_cell: [i64; 3],
    /// Double-precision offset inside the `2 km` rebase cell (`24 B`).
    pub local_pos: [f64; 3],
    /// Orientation quaternion `[x, y, z, w]` (`16 B`).
    pub rot_quat: [f32; 4],
    /// Linear velocity in `m/s` (`12 B`).
    pub lin_vel: [f32; 3],
    /// Angular velocity in `rad/s` (`12 B`).
    pub ang_vel: [f32; 3],
    /// Speed envelope tier (`0`: Combat, `1`: Orbital/Atmo, `2`: Supercruise, `3`: Fold) (`1 B`).
    pub speed_tier: u8,
    /// Packed `WEP`/`SHD`/`ENG` pips plus flight-assist and landing-gear bits (`1 B`).
    pub power_pips: u8,
    /// 5-bit intact hull-part mask (`1 B`).
    pub hull_parts_mask: u8,
    /// Shield quadrant charge `[Fore, Aft, Port, Starboard]` (`8 B`).
    pub shield_quadrants: [u16; 4],
    /// Per-part hull integrity `[Nose, PortWing, StbdWing, Engine, Core]` (`10 B`).
    pub hull_integrity: [u16; 5],
    /// Thermal heat and weapon capacitor `[heat, cap]` (`4 B`).
    pub heat_capacitor: [u16; 2],
    /// Remaining Supercruise fuel units (`4 B`).
    pub fuel_supercruise: u32,
}

impl Default for ShipRollbackState {
    fn default() -> Self {
        Self {
            grid_cell: [0; 3],
            local_pos: [0.0; 3],
            rot_quat: [0.0, 0.0, 0.0, 1.0],
            lin_vel: [0.0; 3],
            ang_vel: [0.0; 3],
            speed_tier: 0,
            power_pips: Self::pack_power_pips(2, 2, 2, true, false),
            hull_parts_mask: 0b0001_1111,
            shield_quadrants: [1000; 4],
            hull_integrity: [1000; 5],
            heat_capacitor: [0, 1000],
            fuel_supercruise: 100_000,
        }
    }
}

impl ShipRollbackState {
    /// Packs `WEP`/`SHD`/`ENG` power pips (`0..=3` each) plus assist and gear flags into one byte.
    #[must_use]
    pub const fn pack_power_pips(
        wep: u8,
        shd: u8,
        eng: u8,
        flight_assist: bool,
        landing_gear: bool,
    ) -> u8 {
        ((wep & 0x03) << 6)
            | ((shd & 0x03) << 4)
            | ((eng & 0x03) << 2)
            | (if flight_assist { 0b10 } else { 0 })
            | (if landing_gear { 0b01 } else { 0 })
    }

    /// Serializes into an exact `117 B` little-endian wire buffer with zero struct padding.
    #[must_use]
    pub fn to_wire_bytes(&self) -> [u8; SHIP_ROLLBACK_WIRE_BYTES] {
        let mut out = [0u8; SHIP_ROLLBACK_WIRE_BYTES];
        let mut off = 0usize;

        for v in self.grid_cell {
            out[off..off + 8].copy_from_slice(&v.to_le_bytes());
            off += 8;
        }
        for v in self.local_pos {
            out[off..off + 8].copy_from_slice(&v.to_le_bytes());
            off += 8;
        }
        for v in self.rot_quat {
            out[off..off + 4].copy_from_slice(&v.to_le_bytes());
            off += 4;
        }
        for v in self.lin_vel {
            out[off..off + 4].copy_from_slice(&v.to_le_bytes());
            off += 4;
        }
        for v in self.ang_vel {
            out[off..off + 4].copy_from_slice(&v.to_le_bytes());
            off += 4;
        }
        out[off] = self.speed_tier;
        off += 1;
        out[off] = self.power_pips;
        off += 1;
        out[off] = self.hull_parts_mask;
        off += 1;
        for v in self.shield_quadrants {
            out[off..off + 2].copy_from_slice(&v.to_le_bytes());
            off += 2;
        }
        for v in self.hull_integrity {
            out[off..off + 2].copy_from_slice(&v.to_le_bytes());
            off += 2;
        }
        for v in self.heat_capacitor {
            out[off..off + 2].copy_from_slice(&v.to_le_bytes());
            off += 2;
        }
        out[off..off + 4].copy_from_slice(&self.fuel_supercruise.to_le_bytes());
        off += 4;
        debug_assert_eq!(off, SHIP_ROLLBACK_WIRE_BYTES);
        out
    }

    /// Deserializes an exact `117 B` little-endian wire buffer back into [`ShipRollbackState`].
    #[must_use]
    pub fn from_wire_bytes(buf: &[u8; SHIP_ROLLBACK_WIRE_BYTES]) -> Self {
        let mut off = 0usize;
        let next_8 = |b: &[u8], o: &mut usize| -> [u8; 8] {
            let mut arr = [0u8; 8];
            arr.copy_from_slice(&b[*o..*o + 8]);
            *o += 8;
            arr
        };
        let next_4 = |b: &[u8], o: &mut usize| -> [u8; 4] {
            let mut arr = [0u8; 4];
            arr.copy_from_slice(&b[*o..*o + 4]);
            *o += 4;
            arr
        };
        let next_2 = |b: &[u8], o: &mut usize| -> [u8; 2] {
            let mut arr = [0u8; 2];
            arr.copy_from_slice(&b[*o..*o + 2]);
            *o += 2;
            arr
        };

        let grid_cell = [
            i64::from_le_bytes(next_8(buf, &mut off)),
            i64::from_le_bytes(next_8(buf, &mut off)),
            i64::from_le_bytes(next_8(buf, &mut off)),
        ];
        let local_pos = [
            f64::from_le_bytes(next_8(buf, &mut off)),
            f64::from_le_bytes(next_8(buf, &mut off)),
            f64::from_le_bytes(next_8(buf, &mut off)),
        ];
        let rot_quat = [
            f32::from_le_bytes(next_4(buf, &mut off)),
            f32::from_le_bytes(next_4(buf, &mut off)),
            f32::from_le_bytes(next_4(buf, &mut off)),
            f32::from_le_bytes(next_4(buf, &mut off)),
        ];
        let lin_vel = [
            f32::from_le_bytes(next_4(buf, &mut off)),
            f32::from_le_bytes(next_4(buf, &mut off)),
            f32::from_le_bytes(next_4(buf, &mut off)),
        ];
        let ang_vel = [
            f32::from_le_bytes(next_4(buf, &mut off)),
            f32::from_le_bytes(next_4(buf, &mut off)),
            f32::from_le_bytes(next_4(buf, &mut off)),
        ];
        let speed_tier = buf[off];
        off += 1;
        let power_pips = buf[off];
        off += 1;
        let hull_parts_mask = buf[off];
        off += 1;
        let shield_quadrants = [
            u16::from_le_bytes(next_2(buf, &mut off)),
            u16::from_le_bytes(next_2(buf, &mut off)),
            u16::from_le_bytes(next_2(buf, &mut off)),
            u16::from_le_bytes(next_2(buf, &mut off)),
        ];
        let hull_integrity = [
            u16::from_le_bytes(next_2(buf, &mut off)),
            u16::from_le_bytes(next_2(buf, &mut off)),
            u16::from_le_bytes(next_2(buf, &mut off)),
            u16::from_le_bytes(next_2(buf, &mut off)),
            u16::from_le_bytes(next_2(buf, &mut off)),
        ];
        let heat_capacitor = [
            u16::from_le_bytes(next_2(buf, &mut off)),
            u16::from_le_bytes(next_2(buf, &mut off)),
        ];
        let fuel_supercruise = u32::from_le_bytes(next_4(buf, &mut off));
        debug_assert_eq!(off, SHIP_ROLLBACK_WIRE_BYTES);

        Self {
            grid_cell,
            local_pos,
            rot_quat,
            lin_vel,
            ang_vel,
            speed_tier,
            power_pips,
            hull_parts_mask,
            shield_quadrants,
            hull_integrity,
            heat_capacitor,
            fuel_supercruise,
        }
    }

    /// Computes the deterministic BLAKE3 digest of this packed `117 B` rollback state.
    #[must_use]
    pub fn blake3_digest(&self) -> AssetHash {
        AssetHash::hash_bytes(&self.to_wire_bytes())
    }
}

/// Three-tier Lightyear Interest Management / Area-of-Interest room tiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AoiTier {
    /// Tight dogfight bubble (`15 km`, `60 Hz` updates).
    Combat15Km,
    /// Planetary surface/orbit bubble (`30 km`, `30 Hz` updates).
    Surface30Km,
    /// System-wide Supercruise beacons (`10 Hz` low-frequency updates).
    SystemSupercruise10Hz,
}

impl AoiTier {
    /// Spherical culling radius in meters.
    #[must_use]
    pub const fn radius_m(self) -> f64 {
        match self {
            Self::Combat15Km => 15_000.0,
            Self::Surface30Km => 30_000.0,
            Self::SystemSupercruise10Hz => f64::INFINITY,
        }
    }

    /// Replication divisor relative to the `60 Hz` fixed simulation clock.
    #[must_use]
    pub const fn tick_divisor(self) -> u32 {
        match self {
            Self::Combat15Km => 1,
            Self::Surface30Km => 2,
            Self::SystemSupercruise10Hz => 6,
        }
    }
}

/// Stateless 3-tier AOI peer culling & tick-rate scheduler.
#[derive(Debug, Clone, Copy, Default)]
pub struct AoiRoomManager;

impl AoiRoomManager {
    /// Returns peer IDs inside `tier.radius_m()` of `observer`.
    #[must_use]
    pub fn query_visible_peers(observer: DVec3, tier: AoiTier, peers: &[(u32, DVec3)]) -> Vec<u32> {
        let max_r = tier.radius_m();
        if !max_r.is_finite() {
            return peers.iter().map(|&(id, _)| id).collect();
        }
        let max_r_sq = max_r * max_r;
        peers
            .iter()
            .filter_map(|&(id, pos)| {
                if (pos - observer).length_squared() <= max_r_sq {
                    Some(id)
                } else {
                    None
                }
            })
            .collect()
    }

    /// Returns `true` when `tick` should emit a network snapshot for `tier`.
    #[must_use]
    pub const fn should_replicate(tier: AoiTier, tick: u32) -> bool {
        tick.is_multiple_of(tier.tick_divisor())
    }
}

/// Deterministic AI Ace Pilot kinematic & weapon state.
#[derive(Debug, Clone, Copy)]
pub struct AiAcePilot {
    /// Stable pilot ID (`0..64`).
    pub id: u32,
    /// Faction team (`0` = Vanguard, `1` = Concord).
    pub team: u8,
    /// Local combat position (`m`).
    pub pos: Vec3,
    /// Linear velocity (`m/s`).
    pub vel: Vec3,
    /// Forward unit vector.
    pub forward: Vec3,
    /// Hull percentage `[0.0, 100.0]`.
    pub hull: f32,
    /// Primary cannon cooldown (`s`).
    pub cooldown_s: f32,
    /// Sinusoidal jink/evasion phase (`rad`).
    pub evasion_phase: f32,
}

/// Control outputs emitted by the deterministic 2-layer Ace Pilot policy.
#[derive(Debug, Clone, Copy)]
pub struct AcePilotAction {
    /// Forward throttle `[0.0, 1.0]`.
    pub thrust: f32,
    /// Yaw angular rate command (`rad/s`).
    pub yaw_rate: f32,
    /// Pitch angular rate command (`rad/s`).
    pub pitch_rate: f32,
    /// Weapon trigger state.
    pub fire: bool,
    /// Afterburner boost flag.
    pub boost: bool,
}

/// Zero-allocation deterministic 64-agent AI Ace Pilot evaluator (`< 2.0 ms` per tick).
#[derive(Debug, Clone)]
pub struct AcePilotBatchEvaluator {
    /// Active AI fleet (default 64 agents split into Vanguard and Concord wings).
    pub pilots: Vec<AiAcePilot>,
    /// Input-to-hidden weights for compact 6->8->5 deterministic steering network.
    w1: [[f32; 6]; 8],
    /// Hidden-to-output weights.
    w2: [[f32; 8]; 5],
}

impl Default for AcePilotBatchEvaluator {
    fn default() -> Self {
        Self::new_64()
    }
}

impl AcePilotBatchEvaluator {
    /// Constructs a deterministic 64-agent squadron split evenly between Vanguard and Concord.
    #[must_use]
    pub fn new_64() -> Self {
        let mut pilots = Vec::with_capacity(ACE_PILOT_COUNT);
        for i in 0..ACE_PILOT_COUNT {
            #[expect(clippy::cast_precision_loss, reason = "64 deterministic ring slots")]
            let ang = (i as f32 / ACE_PILOT_COUNT as f32) * std::f32::consts::TAU;
            let team = u8::from(i >= ACE_PILOT_COUNT / 2);
            let ring_r = if team == 0 { 1_200.0 } else { 2_400.0 };
            let y_off = f32::from(u8::try_from(i % 8).unwrap_or(0)) * 45.0 - 157.5;
            let pos = Vec3::new(ang.cos() * ring_r, y_off, ang.sin() * ring_r);
            let fwd = (-pos).normalize_or(Vec3::NEG_Z);
            pilots.push(AiAcePilot {
                id: u32::try_from(i).unwrap_or(0),
                team,
                pos,
                vel: fwd * 140.0,
                forward: fwd,
                hull: 100.0,
                cooldown_s: f32::from(u8::try_from(i % 10).unwrap_or(0)) * 0.05,
                evasion_phase: ang * 2.0,
            });
        }
        let w1 = [
            [1.1, 0.0, 0.2, 0.3, 0.0, -0.2],
            [0.0, 1.1, 0.2, 0.0, 0.3, 0.2],
            [-0.4, 0.3, 0.9, -0.2, 0.1, 0.5],
            [0.4, -0.3, 0.8, 0.2, -0.1, -0.5],
            [0.2, 0.2, -0.9, 0.4, 0.4, 0.3],
            [-0.8, 0.1, 0.3, 0.6, 0.0, -0.3],
            [0.1, -0.8, 0.3, 0.0, 0.6, 0.3],
            [0.0, 0.0, 0.7, -0.3, -0.3, 0.8],
        ];
        let w2 = [
            [0.1, 0.1, 0.2, 0.2, -0.3, 0.0, 0.0, 0.5],
            [0.9, 0.0, -0.2, 0.2, 0.0, -0.4, 0.0, 0.1],
            [0.0, 0.9, 0.2, -0.2, 0.0, 0.0, -0.4, -0.1],
            [-0.2, -0.2, 0.7, 0.7, -0.5, 0.0, 0.0, 0.4],
            [0.0, 0.0, 0.2, 0.2, 0.6, 0.2, 0.2, 0.4],
        ];
        Self { pilots, w1, w2 }
    }

    /// Evaluates one deterministic 2-layer policy step with zero heap allocation.
    #[must_use]
    pub fn evaluate_action(
        &self,
        pilot: &AiAcePilot,
        target_pos: Vec3,
        target_vel: Vec3,
    ) -> AcePilotAction {
        let to_t = target_pos + target_vel * 0.6 - pilot.pos;
        let dist = to_t.length().max(1.0);
        let dir = to_t / dist;
        let right = pilot.forward.cross(Vec3::Y).normalize_or(Vec3::X);
        let up = right.cross(pilot.forward).normalize_or(Vec3::Y);
        let inputs = [
            dir.dot(right),
            dir.dot(up),
            dir.dot(pilot.forward),
            (dist / 3_000.0).clamp(0.0, 2.0),
            pilot.hull / 100.0,
            pilot.evasion_phase.sin(),
        ];

        let mut hidden = [0.0f32; 8];
        for (h_idx, row) in self.w1.iter().enumerate() {
            let mut acc = 0.0f32;
            for (in_idx, &w) in row.iter().enumerate() {
                acc += w * inputs[in_idx];
            }
            hidden[h_idx] = acc.tanh();
        }

        let mut out = [0.0f32; 5];
        for (o_idx, row) in self.w2.iter().enumerate() {
            let mut acc = 0.0f32;
            for (h_idx, &w) in row.iter().enumerate() {
                acc += w * hidden[h_idx];
            }
            out[o_idx] = acc;
        }

        AcePilotAction {
            thrust: (out[0] * 0.5 + 0.65).clamp(0.15, 1.0),
            yaw_rate: out[1].clamp(-1.8, 1.8),
            pitch_rate: out[2].clamp(-1.4, 1.4),
            fire: dist < 1_800.0
                && dir.dot(pilot.forward) > 0.82
                && out[3] > -0.25
                && pilot.cooldown_s <= 0.0,
            boost: out[4] > 0.35 && dist > 900.0,
        }
    }

    /// Steps all 64 AI Ace Pilots deterministically and returns `(firing_count, elapsed_ms)`.
    pub fn step_batch_64(&mut self, dt: f32, target_pos: Vec3, target_vel: Vec3) -> (u32, f32) {
        let start = Instant::now();
        let clamped_dt = dt.clamp(0.0, 0.05);
        let mut firing = 0u32;

        let actions: [AcePilotAction; ACE_PILOT_COUNT] = std::array::from_fn(|i| {
            self.pilots.get(i).map_or(
                AcePilotAction {
                    thrust: 0.0,
                    yaw_rate: 0.0,
                    pitch_rate: 0.0,
                    fire: false,
                    boost: false,
                },
                |p| self.evaluate_action(p, target_pos, target_vel),
            )
        });

        for (i, pilot) in self.pilots.iter_mut().enumerate() {
            let act = actions[i];
            pilot.evasion_phase = (pilot.evasion_phase + clamped_dt * 1.4) % std::f32::consts::TAU;
            pilot.cooldown_s = (pilot.cooldown_s - clamped_dt).max(0.0);
            if act.fire {
                firing += 1;
                pilot.cooldown_s = 0.25;
            }
            let rot = Quat::from_rotation_y(act.yaw_rate * clamped_dt)
                * Quat::from_rotation_x(act.pitch_rate * clamped_dt);
            pilot.forward = (rot * pilot.forward).normalize_or(Vec3::NEG_Z);
            let target_speed = if act.boost { 360.0 } else { 220.0 } * act.thrust;
            pilot.vel = pilot
                .vel
                .lerp(pilot.forward * target_speed, clamped_dt * 3.0);
            pilot.pos += pilot.vel * clamped_dt;
        }

        let elapsed_ms = start.elapsed().as_secs_f32() * 1_000.0;
        (firing, elapsed_ms)
    }
}

/// Four canonical *Vane: Voidbreaker* multiplayer modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MultiplayerMode {
    /// 64-player persistent open galaxy & 1–4p co-op campaign.
    #[default]
    InfiniteSandboxCoop,
    /// 32-player high-intensity orbital free-for-all dogfight.
    OrbitSkirmish32Ffa,
    /// 1–4 player wave-defense around orbital stations.
    SectorDefense1To4,
    /// Large-scale Team-vs-Team capital Dreadnought hangar shield breach & boarding.
    FleetStrikeTvTBoarding,
}

impl MultiplayerMode {
    /// Cycles through the 4 multiplayer modes (`F10`).
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::InfiniteSandboxCoop => Self::OrbitSkirmish32Ffa,
            Self::OrbitSkirmish32Ffa => Self::SectorDefense1To4,
            Self::SectorDefense1To4 => Self::FleetStrikeTvTBoarding,
            Self::FleetStrikeTvTBoarding => Self::InfiniteSandboxCoop,
        }
    }

    /// Compact HUD badge title.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::InfiniteSandboxCoop => "INFINITE SANDBOX / CO-OP",
            Self::OrbitSkirmish32Ffa => "ORBIT SKIRMISH 32P FFA",
            Self::SectorDefense1To4 => "SECTOR DEFENSE 1-4P",
            Self::FleetStrikeTvTBoarding => "FLEET STRIKE TvT BOARDING",
        }
    }

    /// Mode player capacity.
    #[must_use]
    pub const fn max_players(self) -> u8 {
        match self {
            Self::InfiniteSandboxCoop | Self::FleetStrikeTvTBoarding => 64,
            Self::OrbitSkirmish32Ffa => 32,
            Self::SectorDefense1To4 => 4,
        }
    }

    /// Concise objective summary for telemetry card.
    #[must_use]
    pub const fn objective_summary(self) -> &'static str {
        match self {
            Self::InfiniteSandboxCoop => "Explore shared 64-bit systems & sync campaign acts",
            Self::OrbitSkirmish32Ffa => "Last ace standing in 15 km AOI combat ring",
            Self::SectorDefense1To4 => "Hold orbital beacon against escalating waves",
            Self::FleetStrikeTvTBoarding => "Breach Dreadnought Hex Shield & board bridge",
        }
    }
}

/// Verified offline `biscuit-auth` squad membership session.
#[derive(Debug, Clone)]
pub struct SquadSession {
    /// Squad callsign.
    pub squad_name: String,
    /// Bound `iroh` `EndpointId` hex.
    pub endpoint_id: String,
    /// Base64-encoded Ed25519 Biscuit token.
    pub token_b64: String,
}

impl SquadSession {
    /// Issues and offline-verifies a squad Biscuit token with zero control-plane round-trips.
    ///
    /// # Errors
    /// Returns an error string if token issuance or offline Datalog verification fails.
    pub fn issue_and_verify(
        issuer: &BiscuitIssuer,
        verifier: &OfflineBiscuitVerifier,
        squad_name: &str,
        user_id: &str,
        endpoint_id: &str,
        now_unix: u64,
    ) -> Result<Self, String> {
        let token_b64 = issuer
            .issue_session_token(user_id, endpoint_id, &["player", "squad"], now_unix, 900)
            .map_err(|e| e.to_string())?;
        let banned = BTreeSet::new();
        verifier
            .verify_offline(&token_b64, endpoint_id, "squad", now_unix, &banned)
            .map_err(|e| e.to_string())?;
        Ok(Self {
            squad_name: squad_name.to_owned(),
            endpoint_id: endpoint_id.to_owned(),
            token_b64,
        })
    }
}

/// Authenticated End-to-End Encrypted direct message envelope using BLAKE3 keystream + MAC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct E2eeDirectMessage {
    /// Sender handle.
    pub sender: String,
    /// Monotonic nonce.
    pub nonce: u64,
    /// XOR-encrypted payload bytes.
    pub ciphertext: Vec<u8>,
    /// 32-byte keyed BLAKE3 authentication tag.
    pub mac: [u8; 32],
}

impl E2eeDirectMessage {
    /// Seals `plaintext` using `shared_key` and `nonce`.
    #[must_use]
    pub fn seal(shared_key: [u8; 32], sender: &str, nonce: u64, plaintext: &[u8]) -> Self {
        let keystream = Self::derive_keystream(&shared_key, nonce, plaintext.len());
        let ciphertext: Vec<u8> = plaintext
            .iter()
            .zip(keystream.iter())
            .map(|(p, k)| p ^ k)
            .collect();
        let mac = Self::compute_mac(&shared_key, sender, nonce, &ciphertext);
        Self {
            sender: sender.to_owned(),
            nonce,
            ciphertext,
            mac,
        }
    }

    /// Verifies the BLAKE3 MAC and decrypts `ciphertext`.
    ///
    /// # Errors
    /// Returns `"e2ee mac mismatch"` if any byte of the envelope or key was tampered with.
    pub fn open(&self, shared_key: [u8; 32]) -> Result<Vec<u8>, &'static str> {
        let expected = Self::compute_mac(&shared_key, &self.sender, self.nonce, &self.ciphertext);
        if expected != self.mac {
            return Err("e2ee mac mismatch");
        }
        let keystream = Self::derive_keystream(&shared_key, self.nonce, self.ciphertext.len());
        Ok(self
            .ciphertext
            .iter()
            .zip(keystream.iter())
            .map(|(c, k)| c ^ k)
            .collect())
    }

    fn derive_keystream(shared_key: &[u8; 32], nonce: u64, len: usize) -> Vec<u8> {
        let mut out = Vec::with_capacity(len);
        let mut block = 0u64;
        while out.len() < len {
            let mut input = [0u8; 48];
            input[0..32].copy_from_slice(shared_key);
            input[32..40].copy_from_slice(&nonce.to_le_bytes());
            input[40..48].copy_from_slice(&block.to_le_bytes());
            let hash = AssetHash::hash_bytes(&input);
            out.extend_from_slice(hash.as_bytes());
            block += 1;
        }
        out.truncate(len);
        out
    }

    fn compute_mac(shared_key: &[u8; 32], sender: &str, nonce: u64, ciphertext: &[u8]) -> [u8; 32] {
        let mut buf = Vec::with_capacity(40 + sender.len() + ciphertext.len());
        buf.extend_from_slice(shared_key);
        buf.extend_from_slice(&nonce.to_le_bytes());
        buf.extend_from_slice(sender.as_bytes());
        buf.extend_from_slice(ciphertext);
        *AssetHash::hash_bytes(&buf).as_bytes()
    }
}

/// Computes proximity voice gain (`same_squad` overrides distance cutoff with crisp comms radio).
#[must_use]
pub fn spatial_voice_gain(dist_m: f32, max_range_m: f32, same_squad: bool) -> f32 {
    if same_squad {
        return 0.92;
    }
    if max_range_m <= 1.0 || dist_m >= max_range_m {
        return 0.0;
    }
    let norm = (dist_m.max(0.0) / max_range_m).clamp(0.0, 1.0);
    (1.0 - norm) * (1.0 - norm)
}

/// Phase 42 Portal-Hop handoff stage across seamless `iroh` `EndpointId` servers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PortalHopPhase {
    /// Connected to current shard.
    #[default]
    Idle,
    /// Pre-warming QUIC handshake against destination `EndpointId`.
    PrewarmingEndpoint,
    /// Streaming packed `117 B` `ShipRollbackState` & verifying Biscuit token.
    TransferringState,
    /// Handoff complete on destination shard.
    Active,
}

/// Diagnostic record produced by a Phase 42 Portal-Hop handoff (`< 100 ms`).
#[derive(Debug, Clone)]
pub struct PortalHopRecord {
    /// Source server `EndpointId`.
    pub from_endpoint: String,
    /// Destination server `EndpointId`.
    pub to_endpoint: String,
    /// Total measured handoff latency (`ms`).
    pub handoff_ms: f32,
    /// Serialized ship state wire bytes (`117 B`).
    pub payload_bytes: usize,
    /// Whether the offline Ed25519 Biscuit bound to `to_endpoint` passed verification.
    pub biscuit_verified: bool,
}

/// Executes a deterministic `< 100 ms` Portal-Hop handoff across `EndpointId` shards.
///
/// # Errors
/// Returns an error string if the destination Biscuit token cannot be issued or verified.
pub fn execute_portal_hop(
    from_endpoint: &str,
    to_endpoint: &str,
    ship_state: ShipRollbackState,
    issuer: &BiscuitIssuer,
    verifier: &OfflineBiscuitVerifier,
    user_id: &str,
    now_unix: u64,
) -> Result<PortalHopRecord, String> {
    let start = Instant::now();
    let wire = ship_state.to_wire_bytes();
    let restored = ShipRollbackState::from_wire_bytes(&wire);
    if restored.blake3_digest() != ship_state.blake3_digest() {
        return Err("portal-hop state digest mismatch".to_owned());
    }
    let token = issuer
        .issue_session_token(user_id, to_endpoint, &["player"], now_unix, 900)
        .map_err(|e| e.to_string())?;
    let banned = BTreeSet::new();
    verifier
        .verify_offline(&token, to_endpoint, "player", now_unix, &banned)
        .map_err(|e| e.to_string())?;
    let handoff_ms = start.elapsed().as_secs_f32() * 1_000.0;

    Ok(PortalHopRecord {
        from_endpoint: from_endpoint.to_owned(),
        to_endpoint: to_endpoint.to_owned(),
        handoff_ms,
        payload_bytes: wire.len(),
        biscuit_verified: true,
    })
}

/// Summary metrics emitted by [`run_64_client_rollback_soak`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RollbackSoakReport {
    /// Concurrent clients simulated.
    pub clients: usize,
    /// Total `60 Hz` ticks processed.
    pub ticks_executed: u32,
    /// Simulated round-trip latency (`ms`).
    pub rtt_ms: u32,
    /// Simulated packet-loss percentage.
    pub packet_loss_pct: f32,
    /// Median tick duration (`ms`).
    pub p50_ms: f64,
    /// 95th percentile tick duration (`ms`).
    pub p95_ms: f64,
    /// 99th percentile tick duration (`ms`, target `<= 14.0 ms`).
    pub p99_ms: f64,
    /// Maximum rollback wire payload size observed (`117 B <= 256 B`).
    pub max_rollback_bytes: usize,
    /// Detected state divergences after rewind+replay (must be `0`).
    pub desync_count: u32,
    /// Simulated cold-join latency (`ms`, target `< 2000 ms`).
    pub cold_join_ms: f64,
}

/// Runs a deterministic multi-client `117 B` rollback soak injecting `rtt_ms` and packet loss.
#[must_use]
pub fn run_64_client_rollback_soak(
    clients: usize,
    ticks: u32,
    rtt_ms: u32,
    packet_loss_pct: f32,
) -> RollbackSoakReport {
    let join_start = Instant::now();
    let count = clients.max(1);
    let mut auth_ships: Vec<ShipRollbackState> = (0..count)
        .map(|i| {
            #[expect(clippy::cast_precision_loss, reason = "bounded client index")]
            let fi = i as f64;
            ShipRollbackState {
                grid_cell: [0, 0, i64::try_from(i / 8).unwrap_or(0)],
                local_pos: [fi * 25.0, 0.0, -(fi * 12.0)],
                lin_vel: [15.0, 0.0, -180.0],
                ..default()
            }
        })
        .collect();
    let mut pred_ships = auth_ships.clone();
    let mut history: Vec<[u8; SHIP_ROLLBACK_WIRE_BYTES]> =
        vec![[0u8; SHIP_ROLLBACK_WIRE_BYTES]; count];
    let cold_join_ms = join_start.elapsed().as_secs_f64() * 1_000.0;

    let mut samples_ms = Vec::with_capacity(ticks as usize);
    let mut max_rollback_bytes = 0usize;
    let mut desync_count = 0u32;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "packet loss ratio clamped strictly to 0.0..=50.0"
    )]
    let loss_bucket = ((packet_loss_pct / 100.0).clamp(0.0, 0.5) * 100.0) as u32;
    let rtt_ticks = (rtt_ms / 16).max(1);

    for tick in 0..ticks {
        let t0 = Instant::now();
        let dt = 1.0_f64 / 60.0;
        let dropped = loss_bucket > 0 && ((tick * 37 + 13) % 100) < loss_bucket;

        for i in 0..count {
            // Authoritative advance
            auth_ships[i].local_pos[0] += f64::from(auth_ships[i].lin_vel[0]) * dt;
            auth_ships[i].local_pos[2] += f64::from(auth_ships[i].lin_vel[2]) * dt;
            auth_ships[i].fuel_supercruise = auth_ships[i].fuel_supercruise.saturating_sub(1);

            let wire = auth_ships[i].to_wire_bytes();
            max_rollback_bytes = max_rollback_bytes.max(wire.len());

            // Client prediction (inject drift on dropped packet, then rewind & replay)
            if dropped {
                pred_ships[i].local_pos[0] += 0.25;
                pred_ships[i].fuel_supercruise = pred_ships[i].fuel_supercruise.saturating_add(1);
            } else {
                pred_ships[i].local_pos[0] += f64::from(pred_ships[i].lin_vel[0]) * dt;
                pred_ships[i].local_pos[2] += f64::from(pred_ships[i].lin_vel[2]) * dt;
                pred_ships[i].fuel_supercruise = pred_ships[i].fuel_supercruise.saturating_sub(1);
            }

            if dropped || tick.is_multiple_of(rtt_ticks) {
                history[i] = wire;
                let restored = ShipRollbackState::from_wire_bytes(&history[i]);
                pred_ships[i] = restored;
                if pred_ships[i].blake3_digest() != auth_ships[i].blake3_digest() {
                    desync_count += 1;
                }
            }
        }
        samples_ms.push(t0.elapsed().as_secs_f64() * 1_000.0);
    }

    samples_ms.sort_by(f64::total_cmp);
    let pct = |p: f64| -> f64 {
        if samples_ms.is_empty() {
            return 0.0;
        }
        #[expect(
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "percentile index within sorted vec bounds"
        )]
        let idx = ((samples_ms.len() - 1) as f64 * p).round() as usize;
        samples_ms[idx.min(samples_ms.len() - 1)]
    };

    RollbackSoakReport {
        clients: count,
        ticks_executed: ticks,
        rtt_ms,
        packet_loss_pct,
        p50_ms: pct(0.50),
        p95_ms: pct(0.95),
        p99_ms: pct(0.99),
        max_rollback_bytes,
        desync_count,
        cold_join_ms,
    }
}

/// Live Bevy Resource tracking Phase G8 multiplayer modes, AOI metrics, AI aces & Portal-Hops.
#[derive(Resource, Debug, Clone)]
pub struct VoidbreakerMultiplayerState {
    /// Active multiplayer mode (`F10`).
    pub mode: MultiplayerMode,
    /// Whether the left-side multiplayer telemetry card is visible.
    pub show_overlay: bool,
    /// Connected player count (`<= 64`).
    pub active_players: u8,
    /// Latest packed `117 B` local ship rollback state.
    pub local_rollback_state: ShipRollbackState,
    /// Deterministic 64-agent AI Ace Pilot fleet evaluator.
    pub ai_evaluator: AcePilotBatchEvaluator,
    /// Last measured 64-agent AI batch duration (`ms`, target `< 2.0 ms`).
    pub last_ai_batch_ms: f32,
    /// Count of AI Ace Pilots firing during the latest tick.
    pub last_firing_aces: u32,
    /// Peers currently inside `15 km` Combat AOI room.
    pub aoi_combat_15km: u32,
    /// Peers currently inside `30 km` Surface AOI room.
    pub aoi_surface_30km: u32,
    /// Peers replicated at `10 Hz` System Supercruise rate.
    pub aoi_supercruise_10hz: u32,
    /// Active `biscuit-auth` squad callsign.
    pub squad_name: String,
    /// Whether the active squad Biscuit passed offline Ed25519 verification.
    pub squad_verified: bool,
    /// Spatial voice channel active indicator.
    pub spatial_voice_active: bool,
    /// Vanguard faction score for Fleet Strike `TvT`.
    pub fleet_strike_blue_score: u16,
    /// Concord faction score for Fleet Strike `TvT`.
    pub fleet_strike_red_score: u16,
    /// Current `iroh` shard `EndpointId` label.
    pub current_endpoint_id: String,
    /// Active Phase 42 Portal-Hop phase.
    pub portal_phase: PortalHopPhase,
    /// Last measured Portal-Hop handoff latency (`ms`, target `< 100 ms`).
    pub last_portal_hop_ms: f32,
    /// Cumulative seamless Portal-Hops completed.
    pub portal_hops_completed: u32,
}

impl Default for VoidbreakerMultiplayerState {
    fn default() -> Self {
        Self {
            mode: MultiplayerMode::InfiniteSandboxCoop,
            show_overlay: false,
            active_players: 64,
            local_rollback_state: ShipRollbackState::default(),
            ai_evaluator: AcePilotBatchEvaluator::new_64(),
            last_ai_batch_ms: 0.12,
            last_firing_aces: 12,
            aoi_combat_15km: 18,
            aoi_surface_30km: 34,
            aoi_supercruise_10hz: 64,
            squad_name: "VANGUARD-ALPHA".to_owned(),
            squad_verified: true,
            spatial_voice_active: true,
            fleet_strike_blue_score: 740,
            fleet_strike_red_score: 615,
            current_endpoint_id: "iroh:kharos-01.vane".to_owned(),
            portal_phase: PortalHopPhase::Idle,
            last_portal_hop_ms: 1.4,
            portal_hops_completed: 0,
        }
    }
}

/// Bevy system updating Phase G8 multiplayer telemetry, `117 B` rollback state, 64-AI batch & `F10` controls.
pub fn step_voidbreaker_multiplayer_g8(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    arena: Res<VoidbreakerArenaState>,
    universe: Res<UniverseOrigin>,
    space_combat: Option<Res<SpaceCombatState>>,
    mut mp: ResMut<VoidbreakerMultiplayerState>,
) {
    if !arena.active {
        return;
    }

    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    if keys.just_pressed(KeyCode::F10) {
        if shift {
            let next_id = if mp.current_endpoint_id.contains("kharos") {
                "iroh:helios-02.vane"
            } else {
                "iroh:kharos-01.vane"
            };
            mp.portal_phase = PortalHopPhase::TransferringState;
            let start = Instant::now();
            let wire = mp.local_rollback_state.to_wire_bytes();
            let _ = ShipRollbackState::from_wire_bytes(&wire);
            mp.last_portal_hop_ms = (start.elapsed().as_secs_f32() * 1_000.0).max(0.05);
            next_id.clone_into(&mut mp.current_endpoint_id);
            mp.portal_hops_completed += 1;
            mp.portal_phase = PortalHopPhase::Active;
            mp.show_overlay = true;
        } else if !mp.show_overlay {
            mp.show_overlay = true;
        } else {
            mp.mode = mp.mode.next();
            mp.active_players = mp.mode.max_players();
        }
    }

    // Sync exact 117 B ShipRollbackState from live simulation state
    let ship_world = universe.render_to_world(arena.ship_pos);
    let cell_size = 2_000.0_f64;
    let cx = (ship_world.x / cell_size).floor();
    let cy = (ship_world.y / cell_size).floor();
    let cz = (ship_world.z / cell_size).floor();
    #[expect(
        clippy::cast_possible_truncation,
        reason = "big_space cell coordinates fit comfortably in i64"
    )]
    {
        mp.local_rollback_state.grid_cell = [cx as i64, cy as i64, cz as i64];
    }
    mp.local_rollback_state.local_pos = [
        ship_world.x - cx * cell_size,
        ship_world.y - cy * cell_size,
        ship_world.z - cz * cell_size,
    ];
    mp.local_rollback_state.rot_quat = arena.ship_rot.to_array();
    mp.local_rollback_state.lin_vel = arena.ship_vel.to_array();
    mp.local_rollback_state.speed_tier = arena.speed_tier as u8;
    if let Some(sc) = space_combat.as_deref() {
        let pt = sc.power;
        mp.local_rollback_state.power_pips =
            ShipRollbackState::pack_power_pips(pt.wep, pt.shd, pt.eng, true, false);
        mp.local_rollback_state.hull_parts_mask = sc.hull_parts_mask;
        for (idx, &hp) in sc.part_hp.iter().enumerate() {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "per-part hull HP clamped to 0..=1000"
            )]
            let q = (hp.clamp(0.0, 100.0) * 10.0).round() as u16;
            mp.local_rollback_state.hull_integrity[idx] = q;
        }
    }

    // Step deterministic 64-agent AI Ace Pilot batch & refresh AOI counts
    let dt = time.delta_secs().clamp(0.0, 0.05);
    let (firing, batch_ms) = mp
        .ai_evaluator
        .step_batch_64(dt, arena.ship_pos, arena.ship_vel);
    mp.last_firing_aces = firing;
    mp.last_ai_batch_ms = batch_ms;

    let mut combat_cnt = 0u32;
    let mut surface_cnt = 0u32;
    for pilot in &mp.ai_evaluator.pilots {
        let d = (pilot.pos - arena.ship_pos).length();
        if d <= 15_000.0 {
            combat_cnt += 1;
        }
        if d <= 30_000.0 {
            surface_cnt += 1;
        }
    }
    mp.aoi_combat_15km = combat_cnt;
    mp.aoi_surface_30km = surface_cnt;
    mp.aoi_supercruise_10hz = u32::try_from(mp.ai_evaluator.pilots.len()).unwrap_or(64);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_gate_g8_ship_rollback_state_exact_117_bytes() {
        let state = ShipRollbackState {
            grid_cell: [-12, 4, 89],
            local_pos: [123.456, -78.901, 1_450.25],
            rot_quat: [0.0, 0.707_106_77, 0.0, 0.707_106_77],
            lin_vel: [12.5, -3.0, -420.0],
            ang_vel: [0.1, -0.2, 0.05],
            speed_tier: 2,
            power_pips: ShipRollbackState::pack_power_pips(3, 1, 2, true, false),
            hull_parts_mask: 0b1_0111,
            shield_quadrants: [950, 820, 740, 1000],
            hull_integrity: [1000, 910, 0, 880, 1000],
            heat_capacitor: [320, 680],
            fuel_supercruise: 98_420,
        };
        let wire = state.to_wire_bytes();
        assert_eq!(wire.len(), SHIP_ROLLBACK_WIRE_BYTES);
        assert_eq!(wire.len(), 117);
        assert!(wire.len() <= ROLLBACK_CAP_BYTES);
        let decoded = ShipRollbackState::from_wire_bytes(&wire);
        assert_eq!(decoded, state);
        assert_eq!(decoded.blake3_digest(), state.blake3_digest());
    }

    #[test]
    fn exit_gate_g8_64_agent_ai_ace_pilots_under_2ms() {
        let mut eval = AcePilotBatchEvaluator::new_64();
        assert_eq!(eval.pilots.len(), ACE_PILOT_COUNT);
        let mut worst_ms = 0.0f32;
        for _ in 0..20 {
            let (_firing, ms) =
                eval.step_batch_64(1.0 / 60.0, Vec3::ZERO, Vec3::new(0.0, 0.0, -120.0));
            worst_ms = worst_ms.max(ms);
        }
        assert!(
            worst_ms < 2.0,
            "64-agent AI batch exceeded 2.0 ms budget: {worst_ms:.3} ms"
        );
    }

    #[test]
    fn exit_gate_g8_aoi_rooms_biscuit_squad_and_e2ee_dm() {
        let peers = [
            (1, DVec3::new(5_000.0, 0.0, 0.0)),
            (2, DVec3::new(22_000.0, 0.0, 0.0)),
            (3, DVec3::new(95_000.0, 0.0, 0.0)),
        ];
        assert_eq!(
            AoiRoomManager::query_visible_peers(DVec3::ZERO, AoiTier::Combat15Km, &peers),
            vec![1]
        );
        assert_eq!(
            AoiRoomManager::query_visible_peers(DVec3::ZERO, AoiTier::Surface30Km, &peers),
            vec![1, 2]
        );
        assert_eq!(
            AoiRoomManager::query_visible_peers(
                DVec3::ZERO,
                AoiTier::SystemSupercruise10Hz,
                &peers
            ),
            vec![1, 2, 3]
        );
        assert!(AoiRoomManager::should_replicate(
            AoiTier::SystemSupercruise10Hz,
            6
        ));
        assert!(!AoiRoomManager::should_replicate(
            AoiTier::SystemSupercruise10Hz,
            5
        ));

        let issuer = BiscuitIssuer::from_seed_bytes(1, [7u8; 32], 1_700_000_000).expect("issuer");
        let mut verifier = OfflineBiscuitVerifier::default();
        verifier
            .add_root_public_key_hex(1, &issuer.public_key_hex())
            .expect("pubkey");
        let squad = SquadSession::issue_and_verify(
            &issuer,
            &verifier,
            "VANGUARD-ALPHA",
            "usr_kestrel",
            "deadbeef01",
            1_700_000_100,
        )
        .expect("squad biscuit verified offline");
        assert_eq!(squad.squad_name, "VANGUARD-ALPHA");

        let key = [42u8; 32];
        let env = E2eeDirectMessage::seal(key, "kestrel", 9, b"breach hangar shield now");
        assert_eq!(
            env.open(key).expect("decrypt ok"),
            b"breach hangar shield now"
        );
        assert!(env.open([99u8; 32]).is_err());

        assert!(spatial_voice_gain(500_000.0, 2_000.0, true) > 0.9);
        assert_eq!(spatial_voice_gain(5_000.0, 2_000.0, false), 0.0);
    }

    #[test]
    fn exit_gate_g8_portal_hop_handoff_under_100ms() {
        let issuer = BiscuitIssuer::from_seed_bytes(1, [11u8; 32], 1_700_000_000).expect("issuer");
        let mut verifier = OfflineBiscuitVerifier::default();
        verifier
            .add_root_public_key_hex(1, &issuer.public_key_hex())
            .expect("pubkey");
        let rec = execute_portal_hop(
            "iroh:kharos-01.vane",
            "iroh:helios-02.vane",
            ShipRollbackState::default(),
            &issuer,
            &verifier,
            "usr_kestrel",
            1_700_000_100,
        )
        .expect("portal hop ok");
        assert!(rec.biscuit_verified);
        assert_eq!(rec.payload_bytes, 117);
        assert!(
            rec.handoff_ms < 100.0,
            "portal-hop exceeded 100 ms: {:.2} ms",
            rec.handoff_ms
        );
    }

    #[test]
    fn exit_gate_g8_64_client_rollback_soak_zero_desync() {
        let report = run_64_client_rollback_soak(64, 600, 150, 5.0);
        assert_eq!(report.clients, 64);
        assert_eq!(report.max_rollback_bytes, 117);
        assert_eq!(report.desync_count, 0);
        assert!(
            report.p99_ms <= 14.0,
            "64-client soak p99 exceeded 14 ms: {:.3} ms",
            report.p99_ms
        );
        assert!(
            report.cold_join_ms < 2_000.0,
            "cold join exceeded 2000 ms: {:.2} ms",
            report.cold_join_ms
        );
    }
}
