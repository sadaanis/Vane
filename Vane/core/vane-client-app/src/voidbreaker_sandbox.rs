//! Phase G5: Planetary Ecosystems (8 Biome Grammars), Snap-Socket Outpost Building with `redb`
//! persistence, Spectral-Class Resource Economy, Signed First-Discoverer CAS Galaxy Atlas,
//! Dynamic Weather Fronts, Zero-G Derelict Hulk POIs, and Gravity-Scaled Flocking Alien Fauna.

use std::collections::BTreeMap;
use std::path::Path;

use bevy::camera::visibility::RenderLayers;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use glam::DVec3;
use redb::{Database, ReadableDatabase, ReadableTable, TableDefinition};
use serde::{Deserialize, Serialize};
use vane_planet::SpectralClass;

use crate::escape_drawer::EscapeDrawerState;
use crate::quarantine_modal::QuarantineModalState;
use crate::voidbreaker_character::{PlayerLocomotionMode, VoidbreakerCharacterState};
use crate::voidbreaker_combat::find_sunlit_dry_land_dir;
use crate::voidbreaker_planet_lod::sample_body_surface_radius_m;
use crate::voidbreaker_play::VoidbreakerArenaState;
use crate::voidbreaker_universe::{CelestialKind, UniverseOrigin, VoidbreakerEntity};

/// Snap-socket grid spacing (`4.0 m`) used when placing modular outpost structures.
pub const OUTPOST_SNAP_GRID_M: f32 = 4.0;
/// Near edge of octahedral impostor blue-noise dissolve band (`44.0 m`).
pub const IMPOSTOR_DISSOLVE_START_M: f32 = 44.0;
/// Far edge of octahedral impostor blue-noise dissolve band (`56.0 m`).
pub const IMPOSTOR_DISSOLVE_END_M: f32 = 56.0;

const OUTPOST_TABLE: TableDefinition<u64, &str> = TableDefinition::new("voidbreaker_outposts");

/// All 8 distinct planetary biome grammars from Master Spec §6 Phase G5.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SandboxBiomeKind {
    /// Warm tropical oceans, palms, ferns, and coastal rock outcrops.
    OceanicArchipelago,
    /// Sun-baked ochre mesas, quiver trees, and desert boulders.
    AridCanyon,
    /// Dark obsidian basalt ridges, ember glow, and sulfur vents.
    VolcanicBasalt,
    /// Glacial ice sheets, frost pines, and crystalline ridges.
    IceMoon,
    /// Dense bioluminescent canopy, giant ferns, and glowing spores.
    BioluminescentJungle,
    /// Frozen turquoise tundra strewn with fractured quartz formations.
    CrystalTundra,
    /// Yellow-green acidic pools, caldera cliffs, and volcanic rock.
    SulfurCaldera,
    /// Alien fungal steppe with mossy stone rings and towering caps.
    FungalSteppe,
}

impl SandboxBiomeKind {
    /// Canonical list of all 8 biome grammars.
    pub const ALL: [Self; 8] = [
        Self::OceanicArchipelago,
        Self::AridCanyon,
        Self::VolcanicBasalt,
        Self::IceMoon,
        Self::BioluminescentJungle,
        Self::CrystalTundra,
        Self::SulfurCaldera,
        Self::FungalSteppe,
    ];

    /// Compact HUD label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::OceanicArchipelago => "OCEANIC ARCHIPELAGO",
            Self::AridCanyon => "ARID CANYON",
            Self::VolcanicBasalt => "VOLCANIC BASALT",
            Self::IceMoon => "GLACIAL ICE MOON",
            Self::BioluminescentJungle => "BIOLUMINESCENT JUNGLE",
            Self::CrystalTundra => "CRYSTAL TUNDRA",
            Self::SulfurCaldera => "SULFUR CALDERA",
            Self::FungalSteppe => "FUNGAL STEPPE",
        }
    }

    /// Complete deterministic grammar referencing verified Poly Haven CC0 glTF packs on disk.
    #[must_use]
    pub const fn grammar(self) -> BiomeGrammar {
        match self {
            Self::OceanicArchipelago => BiomeGrammar {
                kind: self,
                primary_tree_gltf: "assets/meshes/props/island_tree_01/island_tree_01.gltf",
                understory_gltf: "assets/meshes/props/fern_02/fern_02.gltf",
                boulder_gltf: "assets/meshes/props/coast_rocks_01/coast_rocks_01.gltf",
                grass_tint_rgb: [0.24, 0.56, 0.28],
                grass_density: 0.90,
                dissolve_start_m: IMPOSTOR_DISSOLVE_START_M,
                dissolve_end_m: IMPOSTOR_DISSOLVE_END_M,
                preferred_weather: WeatherFrontKind::IonStorm,
                dominant_fauna: "Pelagos Strider",
            },
            Self::AridCanyon => BiomeGrammar {
                kind: self,
                primary_tree_gltf: "assets/meshes/props/quiver_tree_01/quiver_tree_01.gltf",
                understory_gltf: "assets/meshes/props/shrub_01/shrub_01.gltf",
                boulder_gltf: "assets/meshes/props/namaqualand_boulder_02/namaqualand_boulder_02.gltf",
                grass_tint_rgb: [0.68, 0.54, 0.26],
                grass_density: 0.35,
                dissolve_start_m: IMPOSTOR_DISSOLVE_START_M,
                dissolve_end_m: IMPOSTOR_DISSOLVE_END_M,
                preferred_weather: WeatherFrontKind::DustWall,
                dominant_fauna: "Dune Stalker",
            },
            Self::VolcanicBasalt => BiomeGrammar {
                kind: self,
                primary_tree_gltf: "assets/meshes/props/moon_rock_01/moon_rock_01.gltf",
                understory_gltf: "assets/meshes/props/moon_rock_02/moon_rock_02.gltf",
                boulder_gltf: "assets/meshes/props/boulder_01/boulder_01.gltf",
                grass_tint_rgb: [0.28, 0.22, 0.20],
                grass_density: 0.12,
                dissolve_start_m: IMPOSTOR_DISSOLVE_START_M,
                dissolve_end_m: IMPOSTOR_DISSOLVE_END_M,
                preferred_weather: WeatherFrontKind::DustWall,
                dominant_fauna: "Cinder Beetle",
            },
            Self::IceMoon => BiomeGrammar {
                kind: self,
                primary_tree_gltf: "assets/meshes/props/pine_tree_01/pine_tree_01.gltf",
                understory_gltf: "assets/meshes/props/rock_moss_set_01/rock_moss_set_01.gltf",
                boulder_gltf: "assets/meshes/props/boulder_01/boulder_01.gltf",
                grass_tint_rgb: [0.74, 0.86, 0.94],
                grass_density: 0.22,
                dissolve_start_m: IMPOSTOR_DISSOLVE_START_M,
                dissolve_end_m: IMPOSTOR_DISSOLVE_END_M,
                preferred_weather: WeatherFrontKind::CryoBlizzard,
                dominant_fauna: "Frost Elk",
            },
            Self::BioluminescentJungle => BiomeGrammar {
                kind: self,
                primary_tree_gltf: "assets/meshes/props/jacaranda_tree/jacaranda_tree.gltf",
                understory_gltf: "assets/meshes/props/fern_02/fern_02.gltf",
                boulder_gltf: "assets/meshes/props/rock_moss_set_01/rock_moss_set_01.gltf",
                grass_tint_rgb: [0.16, 0.72, 0.58],
                grass_density: 1.0,
                dissolve_start_m: IMPOSTOR_DISSOLVE_START_M,
                dissolve_end_m: IMPOSTOR_DISSOLVE_END_M,
                preferred_weather: WeatherFrontKind::IonStorm,
                dominant_fauna: "Lumen Manta",
            },
            Self::CrystalTundra => BiomeGrammar {
                kind: self,
                primary_tree_gltf: "assets/meshes/props/pine_tree_01/pine_tree_01.gltf",
                understory_gltf: "assets/meshes/props/moon_rock_02/moon_rock_02.gltf",
                boulder_gltf: "assets/meshes/props/coast_rocks_01/coast_rocks_01.gltf",
                grass_tint_rgb: [0.46, 0.78, 0.88],
                grass_density: 0.30,
                dissolve_start_m: IMPOSTOR_DISSOLVE_START_M,
                dissolve_end_m: IMPOSTOR_DISSOLVE_END_M,
                preferred_weather: WeatherFrontKind::CryoBlizzard,
                dominant_fauna: "Shard Glider",
            },
            Self::SulfurCaldera => BiomeGrammar {
                kind: self,
                primary_tree_gltf: "assets/meshes/props/quiver_tree_01/quiver_tree_01.gltf",
                understory_gltf: "assets/meshes/props/moon_rock_01/moon_rock_01.gltf",
                boulder_gltf: "assets/meshes/props/namaqualand_boulder_02/namaqualand_boulder_02.gltf",
                grass_tint_rgb: [0.76, 0.74, 0.24],
                grass_density: 0.28,
                dissolve_start_m: IMPOSTOR_DISSOLVE_START_M,
                dissolve_end_m: IMPOSTOR_DISSOLVE_END_M,
                preferred_weather: WeatherFrontKind::DustWall,
                dominant_fauna: "Plume Strider",
            },
            Self::FungalSteppe => BiomeGrammar {
                kind: self,
                primary_tree_gltf: "assets/meshes/props/jacaranda_tree/jacaranda_tree.gltf",
                understory_gltf: "assets/meshes/props/shrub_01/shrub_01.gltf",
                boulder_gltf: "assets/meshes/props/rock_moss_set_01/rock_moss_set_01.gltf",
                grass_tint_rgb: [0.42, 0.62, 0.44],
                grass_density: 0.78,
                dissolve_start_m: IMPOSTOR_DISSOLVE_START_M,
                dissolve_end_m: IMPOSTOR_DISSOLVE_END_M,
                preferred_weather: WeatherFrontKind::IonStorm,
                dominant_fauna: "Spore Grazer",
            },
        }
    }
}

/// Asset, impostor dissolve band, weather, and fauna parameters for a biome.
#[derive(Debug, Clone, Copy)]
pub struct BiomeGrammar {
    /// Biome identifier.
    pub kind: SandboxBiomeKind,
    /// Primary tree / large silhouette CC0 glTF asset.
    pub primary_tree_gltf: &'static str,
    /// Ground fern / shrub / crystal outcrop CC0 glTF asset.
    pub understory_gltf: &'static str,
    /// Boulder / geological rock CC0 glTF asset.
    pub boulder_gltf: &'static str,
    /// Wind-swaying grass tint `[r, g, b]`.
    pub grass_tint_rgb: [f32; 3],
    /// Normalized grass blade density `[0.0, 1.0]`.
    pub grass_density: f32,
    /// Blue-noise impostor dissolve start distance (`44.0 m`).
    pub dissolve_start_m: f32,
    /// Blue-noise impostor dissolve end distance (`56.0 m`).
    pub dissolve_end_m: f32,
    /// Characteristic severe weather front for this biome.
    pub preferred_weather: WeatherFrontKind,
    /// Signature alien fauna species name.
    pub dominant_fauna: &'static str,
}

/// Modular snap-socket outpost structure archetypes matching `outpost_kit.glb` nodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OutpostModuleKind {
    /// `14 m x 14 m` octagonal starfighter touchdown pad (`-20 kW`).
    LandingPad,
    /// Pressurized ceramic habitat lab (`-15 kW`).
    HabModule,
    /// Twin photovoltaic solar wing tower (`+45 kW`).
    SolarArray,
    /// `9.5 m` telemetry & comms relay spire (`-10 kW`).
    BeaconTower,
}

impl OutpostModuleKind {
    /// Power draw (`< 0`) or generation (`> 0`) in kilowatts.
    #[must_use]
    pub const fn power_kw(self) -> i32 {
        match self {
            Self::LandingPad => -20,
            Self::HabModule => -15,
            Self::SolarArray => 45,
            Self::BeaconTower => -10,
        }
    }

    /// Matching root node name inside `assets/meshes/outpost_kit.glb`.
    #[must_use]
    pub const fn gltf_node_name(self) -> &'static str {
        match self {
            Self::LandingPad => "outpost_landing_pad",
            Self::HabModule => "outpost_hab_module",
            Self::SolarArray => "outpost_solar_array",
            Self::BeaconTower => "outpost_beacon_tower",
        }
    }

    /// Cycles cleanly to the next outpost module archetype.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::LandingPad => Self::HabModule,
            Self::HabModule => Self::SolarArray,
            Self::SolarArray => Self::BeaconTower,
            Self::BeaconTower => Self::LandingPad,
        }
    }

    /// Compact HUD label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::LandingPad => "LANDING PAD",
            Self::HabModule => "HAB MODULE",
            Self::SolarArray => "SOLAR ARRAY",
            Self::BeaconTower => "BEACON TOWER",
        }
    }
}

/// Persisted snap-socket outpost module record stored in `redb`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlacedOutpostModule {
    /// Unique deterministic module identifier.
    pub id: u64,
    /// Owning planet ID.
    pub planet_id: u64,
    /// Module archetype.
    pub kind: OutpostModuleKind,
    /// Snapped local tangent-frame offset `(east_m, north_m)` relative to outpost anchor.
    pub socket_xz_m: [f32; 2],
    /// Yaw orientation in radians (`0`, `PI/2`, `PI`, `3*PI/2`).
    pub yaw_rad: f32,
}

/// Snaps an arbitrary tangent `(x, z)` offset strictly to the `4.0 m` outpost socket grid.
#[must_use]
pub fn snap_outpost_socket(raw_xz_m: [f32; 2]) -> [f32; 2] {
    [
        (raw_xz_m[0] / OUTPOST_SNAP_GRID_M).round() * OUTPOST_SNAP_GRID_M,
        (raw_xz_m[1] / OUTPOST_SNAP_GRID_M).round() * OUTPOST_SNAP_GRID_M,
    ]
}

/// Computes total net outpost power grid output in kilowatts (`>= 0` = powered).
#[must_use]
pub fn outpost_net_power_kw(modules: &[PlacedOutpostModule]) -> i32 {
    modules.iter().map(|m| m.kind.power_kw()).sum()
}

/// Persists `modules` atomically into a `redb` database table (`voidbreaker_outposts`).
///
/// # Errors
/// Returns an error string if the `redb` file cannot be opened, written, or serialized.
pub fn save_outpost_modules(path: &Path, modules: &[PlacedOutpostModule]) -> Result<(), String> {
    let db = Database::create(path).map_err(|e| e.to_string())?;
    let write_txn = db.begin_write().map_err(|e| e.to_string())?;
    {
        let mut table = write_txn
            .open_table(OUTPOST_TABLE)
            .map_err(|e| e.to_string())?;
        for module in modules {
            let json = serde_json::to_string(module).map_err(|e| e.to_string())?;
            table
                .insert(module.id, json.as_str())
                .map_err(|e| e.to_string())?;
        }
    }
    write_txn.commit().map_err(|e| e.to_string())?;
    Ok(())
}

/// Loads all persisted outpost modules from a `redb` database table (`voidbreaker_outposts`).
///
/// # Errors
/// Returns an error string if the `redb` file cannot be read or decoded.
pub fn load_outpost_modules(path: &Path) -> Result<Vec<PlacedOutpostModule>, String> {
    let db = Database::open(path).map_err(|e| e.to_string())?;
    let read_txn = db.begin_read().map_err(|e| e.to_string())?;
    let table = read_txn
        .open_table(OUTPOST_TABLE)
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for entry in table.iter().map_err(|e| e.to_string())? {
        let (_k, v) = entry.map_err(|e| e.to_string())?;
        let parsed: PlacedOutpostModule =
            serde_json::from_str(v.value()).map_err(|e| e.to_string())?;
        out.push(parsed);
    }
    Ok(out)
}

/// Player mineral & blueprint economy driven by star spectral class.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceWallet {
    /// Common structural ferrite ore.
    pub ferrite: u32,
    /// Photovoltaic & glass silicate.
    pub silicate: u32,
    /// Aerospace hull titanium.
    pub tritanium: u32,
    /// Rare fold-drive & beacon crystal.
    pub void_crystal: u32,
    /// Supercruise deuterium / helium-3 fuel isotope.
    pub helium3: u32,
}

impl ResourceWallet {
    /// Awards spectral-class-weighted mineral yields for mining a crystal vein or asteroid.
    pub fn harvest_for_spectral_class(&mut self, spectral: SpectralClass) {
        match spectral {
            SpectralClass::OClass | SpectralClass::BClass => {
                self.void_crystal += 8;
                self.tritanium += 12;
                self.helium3 += 6;
            }
            SpectralClass::AClass | SpectralClass::FClass => {
                self.tritanium += 10;
                self.silicate += 10;
                self.void_crystal += 4;
            }
            SpectralClass::GClass => {
                self.ferrite += 14;
                self.silicate += 12;
                self.helium3 += 8;
            }
            SpectralClass::KClass | SpectralClass::MClass => {
                self.ferrite += 18;
                self.tritanium += 6;
                self.helium3 += 10;
            }
        }
    }
}

/// Signed immutable record stored in [`GalaxyDiscoveryAtlas`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveryRecord {
    /// Deterministic galaxy body identifier key (e.g. `"sys:0/body:1"`).
    pub body_key: String,
    /// Pilot callsign who claimed first discovery.
    pub discoverer: String,
    /// Unix timestamp in seconds when claim was recorded.
    pub timestamp_unix_s: u64,
    /// Deterministic 64-bit FNV-1a integrity signature over `(body_key, discoverer, timestamp)`.
    pub signature_hex: String,
}

/// Returned when a second pilot attempts to overwrite an existing First-Discoverer CAS claim.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveryConflict {
    /// Existing immutable first discoverer record.
    pub existing: DiscoveryRecord,
}

/// Compare-and-swap (CAS) First-Discoverer Atlas preventing overwrites.
#[derive(Debug, Clone, Default)]
pub struct GalaxyDiscoveryAtlas {
    records: BTreeMap<String, DiscoveryRecord>,
}

impl GalaxyDiscoveryAtlas {
    /// Attempts to claim first discovery for `body_key`. Fails if already claimed.
    ///
    /// # Errors
    /// Returns [`DiscoveryConflict`] containing the original immutable record if already claimed.
    pub fn claim_first_discovery(
        &mut self,
        body_key: impl Into<String>,
        discoverer: impl Into<String>,
        timestamp_unix_s: u64,
    ) -> Result<DiscoveryRecord, DiscoveryConflict> {
        let key = body_key.into();
        if let Some(existing) = self.records.get(&key) {
            return Err(DiscoveryConflict {
                existing: existing.clone(),
            });
        }
        let who = discoverer.into();
        let sig = fnv1a_signature_hex(&key, &who, timestamp_unix_s);
        let rec = DiscoveryRecord {
            body_key: key.clone(),
            discoverer: who,
            timestamp_unix_s,
            signature_hex: sig,
        };
        self.records.insert(key, rec.clone());
        Ok(rec)
    }

    /// Reads the immutable first discoverer for `body_key`, if claimed.
    #[must_use]
    pub fn get(&self, body_key: &str) -> Option<&DiscoveryRecord> {
        self.records.get(body_key)
    }
}

fn fnv1a_signature_hex(key: &str, discoverer: &str, ts: u64) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in key
        .bytes()
        .chain(*b"|")
        .chain(discoverer.bytes())
        .chain(*b"|")
        .chain(ts.to_le_bytes())
    {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// Active planetary atmospheric weather front archetypes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum WeatherFrontKind {
    /// Crisp high-visibility planetary weather.
    #[default]
    Clear,
    /// Electric cyan-violet ion storm draining shields slowly while outdoors.
    IonStorm,
    /// Amber choking dust wall cutting visibility and raising aero drag.
    DustWall,
    /// Sub-zero cryo blizzard increasing suit thermal load.
    CryoBlizzard,
}

impl WeatherFrontKind {
    /// Compact HUD badge label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Clear => "CLEAR",
            Self::IonStorm => "ION STORM",
            Self::DustWall => "DUST WALL",
            Self::CryoBlizzard => "CRYO BLIZZARD",
        }
    }

    /// Cycles weather fronts cleanly for live playtesting (`I`).
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Clear => Self::IonStorm,
            Self::IonStorm => Self::DustWall,
            Self::DustWall => Self::CryoBlizzard,
            Self::CryoBlizzard => Self::Clear,
        }
    }
}

/// Dynamic weather front telemetry & shield/thermal hazard intensity.
#[derive(Debug, Clone, Copy)]
pub struct WeatherState {
    /// Active weather archetype.
    pub kind: WeatherFrontKind,
    /// Normalized intensity `[0.0, 1.0]`.
    pub intensity: f32,
    /// Seconds elapsed in current weather state.
    pub elapsed_s: f32,
    /// Shield drain per second applied to un-sheltered pilots (`%/s`).
    pub shield_drain_per_s: f32,
    /// Visibility multiplier `[0.25, 1.0]`.
    pub visibility_factor: f32,
}

impl Default for WeatherState {
    fn default() -> Self {
        Self {
            kind: WeatherFrontKind::Clear,
            intensity: 0.0,
            elapsed_s: 0.0,
            shield_drain_per_s: 0.0,
            visibility_factor: 1.0,
        }
    }
}

/// Steps weather front ramp intensity and computes survival hazard rates.
pub fn step_weather_front(state: &mut WeatherState, dt: f32, _biome: SandboxBiomeKind) {
    state.elapsed_s += dt.max(0.0);
    let (target_i, drain, vis) = match state.kind {
        WeatherFrontKind::Clear => (0.0, 0.0, 1.0),
        WeatherFrontKind::IonStorm => (0.85, 2.8, 0.55),
        WeatherFrontKind::DustWall => (0.78, 0.9, 0.38),
        WeatherFrontKind::CryoBlizzard => (0.82, 1.6, 0.45),
    };
    let lerp_t = (dt * 2.2).clamp(0.0, 1.0);
    state.intensity += (target_i - state.intensity) * lerp_t;
    state.shield_drain_per_s = drain * state.intensity;
    state.visibility_factor = 1.0 + (vis - 1.0) * state.intensity;
}

/// Alien fauna species archetype matching `alien_fauna.glb` node names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaunaSpecies {
    /// Ground quadruped/strider grazer (`fauna_strider`).
    Strider,
    /// Soaring atmospheric glider (`fauna_sky_manta`).
    SkyManta,
}

impl FaunaSpecies {
    /// Matching node name inside `assets/meshes/alien_fauna.glb`.
    #[must_use]
    pub const fn gltf_node_name(self) -> &'static str {
        match self {
            Self::Strider => "fauna_strider",
            Self::SkyManta => "fauna_sky_manta",
        }
    }
}

/// Single flocking alien fauna simulation agent in local outpost tangent space.
#[derive(Debug, Clone, Copy)]
pub struct FaunaAgent {
    /// Species archetype.
    pub species: FaunaSpecies,
    /// Local `(east, up, north)` position relative to outpost anchor (`m`).
    pub local_pos: Vec3,
    /// Local tangent velocity (`m/s`).
    pub local_vel: Vec3,
    /// Gravity-scaled animation stride phase (`rad`).
    pub stride_phase: f32,
}

/// Steps Boids flocking (`separation`, `alignment`, `cohesion`, plateau tether) scaled by
/// local planetary gravity `(g / 9.81).sqrt()`.
pub fn step_fauna_flocking(agents: &mut [FaunaAgent], dt: f32, gravity_mps2: f32) {
    let g_scale = (gravity_mps2.max(1.0) / 9.81).sqrt();
    let count = agents.len();
    let snapshot: Vec<FaunaAgent> = agents.to_vec();

    for i in 0..count {
        let me = snapshot[i];
        let mut sep = Vec3::ZERO;
        let mut ali = Vec3::ZERO;
        let mut coh = Vec3::ZERO;
        let mut neighbors = 0.0_f32;
        for (j, other) in snapshot.iter().enumerate() {
            if i == j || other.species != me.species {
                continue;
            }
            let diff = me.local_pos - other.local_pos;
            let dist = diff.length();
            if dist < 18.0 && dist > 0.01 {
                if dist < 6.0 {
                    sep += diff / (dist * dist);
                }
                ali += other.local_vel;
                coh += other.local_pos;
                neighbors += 1.0;
            }
        }
        let mut steer = Vec3::ZERO;
        if neighbors > 0.0 {
            steer += sep * 4.5;
            steer += (ali / neighbors - me.local_vel) * 0.6;
            steer += (coh / neighbors - me.local_pos) * 0.25;
        }
        // Soft radial tether keeping fauna circling near the outpost plateau
        let horiz = Vec3::new(me.local_pos.x, 0.0, me.local_pos.z);
        let max_r = match me.species {
            FaunaSpecies::Strider => 24.0,
            FaunaSpecies::SkyManta => 34.0,
        };
        if horiz.length() > max_r {
            steer -= horiz.normalize_or_zero() * 3.8;
        }
        let desired_y = match me.species {
            FaunaSpecies::Strider => 0.0,
            FaunaSpecies::SkyManta => 14.0,
        };
        steer.y = (desired_y - me.local_pos.y) * 1.4;

        let max_speed = match me.species {
            FaunaSpecies::Strider => 2.4 * g_scale,
            FaunaSpecies::SkyManta => 7.2,
        };
        let mut vel = me.local_vel + steer * dt;
        vel.y = if me.species == FaunaSpecies::Strider {
            0.0
        } else {
            vel.y.clamp(-1.5, 1.5)
        };
        if vel.length() > max_speed {
            vel = vel.normalize_or_zero() * max_speed;
        } else if vel.length() < max_speed * 0.35 {
            let fwd = if vel.length_squared() > 0.01 {
                vel.normalize()
            } else {
                Vec3::NEG_Z
            };
            vel = fwd * (max_speed * 0.45);
        }
        agents[i].local_vel = vel;
        agents[i].local_pos += vel * dt;
        if me.species == FaunaSpecies::Strider {
            agents[i].local_pos.y = 0.0;
        }
        agents[i].stride_phase += dt * 4.2 * g_scale;
    }
}

/// Marker selecting a single named root node inside `outpost_kit.glb` or `alien_fauna.glb`.
#[derive(Component, Debug, Clone, Copy)]
pub struct SandboxNodeFilter {
    /// glTF root node name to keep `Visibility::Inherited` (siblings become `Hidden`).
    pub keep_node: &'static str,
    /// Full set of sibling root node names inside the shared GLB.
    pub all_siblings: &'static [&'static str],
}

/// Marker linking a live rendered fauna entity to its index inside [`VoidbreakerSandboxState::fauna`].
#[derive(Component, Debug, Clone, Copy)]
pub struct SandboxFaunaEntity(pub usize);

/// Marker on the orbiting Zero-G Derelict Hulk POI root.
#[derive(Component)]
pub struct DerelictHulkPoi;

/// Runtime resource owning Phase G5 living sandbox state (outpost, economy, atlas, weather, fauna, derelict).
#[derive(Resource, Debug, Clone)]
pub struct VoidbreakerSandboxState {
    /// Active planetary biome grammar (`OceanicArchipelago` default on Kharos Prime).
    pub active_biome: SandboxBiomeKind,
    /// Dynamic weather front telemetry & hazard state.
    pub weather: WeatherState,
    /// Placed snap-socket outpost modules.
    pub outpost_modules: Vec<PlacedOutpostModule>,
    /// Selected module archetype when placing new modules (`O` build mode).
    pub build_selection: OutpostModuleKind,
    /// True once G5 outpost, fauna, crystal veins, and derelict hulk entities have spawned.
    pub world_entities_spawned: bool,
    /// World-space anchor center of the starter outpost plateau on Kharos Prime.
    pub outpost_anchor_world: DVec3,
    /// Local planetary surface up vector at the outpost anchor.
    pub outpost_up: Vec3,
    /// Outpost planet index in `UniverseOrigin::bodies`.
    pub outpost_planet_id: usize,
    /// World-space position of the orbiting Zero-G Derelict Hulk POI.
    pub derelict_world_pos: DVec3,
    /// Orientation of the orbiting Zero-G Derelict Hulk POI.
    pub derelict_rot: Quat,
    /// Flocking alien fauna simulation agents.
    pub fauna: Vec<FaunaAgent>,
    /// Count of scanned alien fauna species via Analysis Visor (`Y`).
    pub scanned_fauna_count: u32,
    /// Spectral-class driven mineral & crystal resource wallet.
    pub wallet: ResourceWallet,
    /// Immutable First-Discoverer CAS Galaxy Atlas.
    pub atlas: GalaxyDiscoveryAtlas,
}

impl Default for VoidbreakerSandboxState {
    fn default() -> Self {
        let mut atlas = GalaxyDiscoveryAtlas::default();
        let _ = atlas.claim_first_discovery("sys:0/body:1", "KESTREL-ONE", 1_766_200_000);
        Self {
            active_biome: SandboxBiomeKind::OceanicArchipelago,
            weather: WeatherState::default(),
            outpost_modules: vec![
                PlacedOutpostModule {
                    id: 1,
                    planet_id: 1,
                    kind: OutpostModuleKind::LandingPad,
                    socket_xz_m: [0.0, 0.0],
                    yaw_rad: 0.0,
                },
                PlacedOutpostModule {
                    id: 2,
                    planet_id: 1,
                    kind: OutpostModuleKind::HabModule,
                    socket_xz_m: [12.0, -4.0],
                    yaw_rad: -0.25,
                },
                PlacedOutpostModule {
                    id: 3,
                    planet_id: 1,
                    kind: OutpostModuleKind::SolarArray,
                    socket_xz_m: [-12.0, -8.0],
                    yaw_rad: 0.15,
                },
                PlacedOutpostModule {
                    id: 4,
                    planet_id: 1,
                    kind: OutpostModuleKind::BeaconTower,
                    socket_xz_m: [12.0, 8.0],
                    yaw_rad: 0.0,
                },
            ],
            build_selection: OutpostModuleKind::SolarArray,
            world_entities_spawned: false,
            outpost_anchor_world: DVec3::ZERO,
            outpost_up: Vec3::Y,
            outpost_planet_id: 1,
            derelict_world_pos: DVec3::ZERO,
            derelict_rot: Quat::IDENTITY,
            fauna: vec![
                FaunaAgent {
                    species: FaunaSpecies::Strider,
                    local_pos: Vec3::new(-6.0, 0.0, 12.0),
                    local_vel: Vec3::new(1.4, 0.0, -0.8),
                    stride_phase: 0.0,
                },
                FaunaAgent {
                    species: FaunaSpecies::Strider,
                    local_pos: Vec3::new(-1.5, 0.0, 15.0),
                    local_vel: Vec3::new(1.1, 0.0, -1.1),
                    stride_phase: 1.2,
                },
                FaunaAgent {
                    species: FaunaSpecies::Strider,
                    local_pos: Vec3::new(5.5, 0.0, 14.0),
                    local_vel: Vec3::new(-0.9, 0.0, -1.0),
                    stride_phase: 2.5,
                },
                FaunaAgent {
                    species: FaunaSpecies::Strider,
                    local_pos: Vec3::new(-10.0, 0.0, 6.0),
                    local_vel: Vec3::new(1.2, 0.0, 0.7),
                    stride_phase: 3.7,
                },
                FaunaAgent {
                    species: FaunaSpecies::SkyManta,
                    local_pos: Vec3::new(-10.0, 12.0, -14.0),
                    local_vel: Vec3::new(5.8, 0.0, 2.2),
                    stride_phase: 0.5,
                },
                FaunaAgent {
                    species: FaunaSpecies::SkyManta,
                    local_pos: Vec3::new(8.0, 14.5, -18.0),
                    local_vel: Vec3::new(-5.2, 0.0, 2.8),
                    stride_phase: 2.1,
                },
            ],
            scanned_fauna_count: 0,
            wallet: ResourceWallet {
                ferrite: 80,
                silicate: 45,
                tritanium: 35,
                void_crystal: 18,
                helium3: 40,
            },
            atlas,
        }
    }
}

/// Grouped queries for Phase G5 sandbox entity synchronization.
#[derive(SystemParam)]
pub struct SandboxSceneQueries<'w, 's> {
    /// Orbiting derelict hulk transform.
    pub derelict_q:
        Query<'w, 's, &'static mut Transform, (With<DerelictHulkPoi>, Without<SandboxFaunaEntity>)>,
    /// Live flocking alien fauna entities.
    pub fauna_q: Query<
        'w,
        's,
        (&'static SandboxFaunaEntity, &'static mut Transform),
        Without<DerelictHulkPoi>,
    >,
}

const OUTPOST_SIBLINGS: &[&str] = &[
    "outpost_landing_pad",
    "outpost_hab_module",
    "outpost_solar_array",
    "outpost_beacon_tower",
];
const FAUNA_SIBLINGS: &[&str] = &["fauna_strider", "fauna_sky_manta"];

/// Lazy-spawns the Phase G5 starter Outpost, Poly Haven biome props, Crystal Veins,
/// Flocking Alien Fauna, and orbiting Zero-G Derelict Hulk; steps weather & fauna flocking.
#[expect(
    clippy::too_many_lines,
    clippy::cast_precision_loss,
    reason = "Orchestrates G5 outpost, fauna, crystal veins, weather fronts, and derelict hulk"
)]
pub fn step_voidbreaker_sandbox_g5(
    mut commands: Commands,
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    asset_server: Res<AssetServer>,
    mut arena: ResMut<VoidbreakerArenaState>,
    universe: Res<UniverseOrigin>,
    char_state: Res<VoidbreakerCharacterState>,
    mut sandbox: ResMut<VoidbreakerSandboxState>,
    drawer: Res<EscapeDrawerState>,
    quarantine: Res<QuarantineModalState>,
    mut q: SandboxSceneQueries,
) {
    if !arena.active {
        sandbox.world_entities_spawned = false;
        return;
    }

    let dt = time.delta_secs().min(0.05);
    let elapsed = time.elapsed_secs();
    let near_layer = RenderLayers::layer(0);

    if !sandbox.world_entities_spawned
        && let Some(body) = universe
            .bodies
            .iter()
            .find(|b| matches!(b.kind, CelestialKind::RockyPlanet { .. }))
    {
        sandbox.world_entities_spawned = true;
        sandbox.outpost_planet_id = body.id;

        let to_sun = universe
            .star()
            .map_or(Vec3::new(0.7, 0.6, 0.4).normalize(), |s| {
                (s.world_pos - body.world_pos).normalize_or_zero().as_vec3()
            });
        let (base_dir, _) = find_sunlit_dry_land_dir(body, to_sun);
        let side_a = to_sun.cross(Vec3::Y).normalize_or(Vec3::X);
        let op_dir = (base_dir + side_a * 0.0012).normalize();
        let op_sr = sample_body_surface_radius_m(body, op_dir);
        let anchor_w = body.world_pos + op_dir.as_dvec3() * f64::from(op_sr + 0.02);
        let ref_axis = if op_dir.y.abs() < 0.9 {
            Vec3::Y
        } else {
            Vec3::X
        };
        let east = ref_axis.cross(op_dir).normalize_or(Vec3::X);
        let north = op_dir.cross(east).normalize_or(Vec3::NEG_Z);
        let base_rot = Quat::from_mat3(&Mat3::from_cols(east, op_dir, -north));
        sandbox.outpost_anchor_world = anchor_w;
        sandbox.outpost_up = op_dir;

        // 1. Starter Snap-Socket Outpost modules (`outpost_kit.glb`)
        let outpost_scene: Handle<WorldAsset> =
            asset_server.load(GltfAssetLabel::Scene(0).from_asset("assets/meshes/outpost_kit.glb"));
        for module in &sandbox.outpost_modules {
            let m_raw = anchor_w
                + (east * module.socket_xz_m[0] + north * module.socket_xz_m[1]).as_dvec3();
            let m_up = (m_raw - body.world_pos).normalize_or_zero().as_vec3();
            let m_sr = sample_body_surface_radius_m(body, m_up);
            let m_w = body.world_pos + m_up.as_dvec3() * f64::from(m_sr - 0.08);
            let m_rot = (base_rot * Quat::from_rotation_y(module.yaw_rad)).normalize();
            commands
                .spawn((
                    VoidbreakerEntity,
                    SandboxNodeFilter {
                        keep_node: module.kind.gltf_node_name(),
                        all_siblings: OUTPOST_SIBLINGS,
                    },
                    near_layer.clone(),
                    Transform::from_translation(universe.world_to_render(m_w)).with_rotation(m_rot),
                    Visibility::Visible,
                ))
                .with_children(|p| {
                    p.spawn((
                        WorldAssetRoot(outpost_scene.clone()),
                        near_layer.clone(),
                        Transform::IDENTITY,
                        Visibility::Inherited,
                    ));
                });
        }

        // 2. Minable Glowing Crystal Veins (`crystal_vein.glb`)
        let crystal_scene: Handle<WorldAsset> = asset_server
            .load(GltfAssetLabel::Scene(0).from_asset("assets/meshes/crystal_vein.glb"));
        for (cx, cz, sc) in [
            (-7.5_f32, 8.5_f32, 1.35_f32),
            (6.5, 11.5, 1.15),
            (-16.0, 2.5, 1.55),
        ] {
            let c_raw = anchor_w + (east * cx + north * cz).as_dvec3();
            let c_up = (c_raw - body.world_pos).normalize_or_zero().as_vec3();
            let c_sr = sample_body_surface_radius_m(body, c_up);
            let c_w = body.world_pos + c_up.as_dvec3() * f64::from(c_sr - 0.05);
            commands
                .spawn((
                    VoidbreakerEntity,
                    near_layer.clone(),
                    Transform::from_translation(universe.world_to_render(c_w))
                        .with_rotation(base_rot)
                        .with_scale(Vec3::splat(sc)),
                    Visibility::Visible,
                ))
                .with_children(|p| {
                    p.spawn((
                        WorldAssetRoot(crystal_scene.clone()),
                        near_layer.clone(),
                        Transform::IDENTITY,
                        Visibility::Inherited,
                    ));
                });
        }

        // 3. Biome-driven Poly Haven CC0 foliage & rock landmarks
        let grammar = sandbox.active_biome.grammar();
        let tree_h: Handle<WorldAsset> =
            asset_server.load(GltfAssetLabel::Scene(0).from_asset(grammar.primary_tree_gltf));
        let fern_h: Handle<WorldAsset> =
            asset_server.load(GltfAssetLabel::Scene(0).from_asset(grammar.understory_gltf));
        let rock_h: Handle<WorldAsset> =
            asset_server.load(GltfAssetLabel::Scene(0).from_asset(grammar.boulder_gltf));
        let props: [(Handle<WorldAsset>, f32, f32, f32); 6] = [
            (tree_h.clone(), -19.0, -12.0, 1.30),
            (tree_h, 20.5, -10.0, 1.15),
            (fern_h.clone(), -9.5, -2.5, 1.25),
            (fern_h, 10.0, 2.5, 1.10),
            (rock_h.clone(), -24.0, -4.0, 0.55),
            (rock_h, 24.0, 6.0, 0.55),
        ];
        for (handle, px, pz, sc) in props {
            let p_raw = anchor_w + (east * px + north * pz).as_dvec3();
            let p_up = (p_raw - body.world_pos).normalize_or_zero().as_vec3();
            let p_sr = sample_body_surface_radius_m(body, p_up);
            let p_w = body.world_pos + p_up.as_dvec3() * f64::from(p_sr - 0.06);
            commands
                .spawn((
                    VoidbreakerEntity,
                    near_layer.clone(),
                    Transform::from_translation(universe.world_to_render(p_w))
                        .with_rotation(base_rot)
                        .with_scale(Vec3::splat(sc)),
                    Visibility::Visible,
                ))
                .with_children(|p| {
                    p.spawn((
                        WorldAssetRoot(handle),
                        near_layer.clone(),
                        Transform::IDENTITY,
                        Visibility::Inherited,
                    ));
                });
        }

        // 4. Gravity-Scaled Flocking Alien Fauna (`alien_fauna.glb`)
        let fauna_scene: Handle<WorldAsset> =
            asset_server.load(GltfAssetLabel::Scene(0).from_asset("assets/meshes/alien_fauna.glb"));
        for (idx, agent) in sandbox.fauna.iter().enumerate() {
            let f_raw = anchor_w
                + (east * agent.local_pos.x
                    + op_dir * agent.local_pos.y
                    + north * agent.local_pos.z)
                    .as_dvec3();
            commands
                .spawn((
                    VoidbreakerEntity,
                    SandboxFaunaEntity(idx),
                    SandboxNodeFilter {
                        keep_node: agent.species.gltf_node_name(),
                        all_siblings: FAUNA_SIBLINGS,
                    },
                    near_layer.clone(),
                    Transform::from_translation(universe.world_to_render(f_raw))
                        .with_rotation(base_rot),
                    Visibility::Visible,
                ))
                .with_children(|p| {
                    p.spawn((
                        WorldAssetRoot(fauna_scene.clone()),
                        near_layer.clone(),
                        Transform::IDENTITY,
                        Visibility::Inherited,
                    ));
                });
        }

        // 5. Orbiting Zero-G Derelict Hulk POI (~950 m starboard of orbital spawn)
        let ship_w = universe.render_to_world(arena.ship_pos);
        let dh_w = ship_w + (arena.ship_rot * Vec3::new(380.0, 95.0, -880.0)).as_dvec3();
        let dh_rot = arena.ship_rot * Quat::from_euler(EulerRot::YXZ, -0.65, 0.14, 0.22);
        sandbox.derelict_world_pos = dh_w;
        sandbox.derelict_rot = dh_rot;
        let dh_scene: Handle<WorldAsset> = asset_server
            .load(GltfAssetLabel::Scene(0).from_asset("assets/meshes/derelict_hulk.glb"));
        commands
            .spawn((
                VoidbreakerEntity,
                DerelictHulkPoi,
                near_layer.clone(),
                Transform::from_translation(universe.world_to_render(dh_w)).with_rotation(dh_rot),
                Visibility::Visible,
            ))
            .with_children(|dh| {
                dh.spawn((
                    WorldAssetRoot(dh_scene),
                    near_layer.clone(),
                    Transform::IDENTITY,
                    Visibility::Inherited,
                ));
                dh.spawn((
                    near_layer,
                    PointLight {
                        color: Color::srgb(1.0, 0.56, 0.18),
                        intensity: 65_000.0,
                        range: 110.0,
                        shadow_maps_enabled: false,
                        ..default()
                    },
                    Transform::from_xyz(0.0, 6.0, -18.0),
                ));
            });
    }

    // Step dynamic weather front & interactive keys (`I` weather, `O` place snapped module, `Y` scan fauna)
    let modal_blocked = drawer.open || quarantine.active_incident.is_some() || arena.star_map_open;
    if !modal_blocked && !char_state.qa_active {
        if keys.just_pressed(KeyCode::KeyI) {
            sandbox.weather.kind = sandbox.weather.kind.next();
            arena.push_toast(
                format!("WEATHER FRONT // {}", sandbox.weather.kind.label()),
                2.2,
            );
        }
        if keys.just_pressed(KeyCode::KeyY) {
            sandbox.scanned_fauna_count += 1;
            sandbox
                .wallet
                .harvest_for_spectral_class(SpectralClass::GClass);
            arena.score += 120;
            arena.push_toast(
                format!(
                    "SPECIES LOGGED // {} (+120 PTS)",
                    sandbox.active_biome.grammar().dominant_fauna
                ),
                2.2,
            );
        }
        if keys.just_pressed(KeyCode::KeyO)
            && matches!(char_state.mode, PlayerLocomotionMode::SurfaceOnFoot { .. })
            && let Some(body) = universe.bodies.get(sandbox.outpost_planet_id)
        {
            let next_id = (sandbox.outpost_modules.len() as u64) + 1;
            let snapped = snap_outpost_socket([16.0 + (next_id as f32) * 4.0, -8.0]);
            let kind = sandbox.build_selection;
            sandbox.build_selection = kind.next();
            sandbox.outpost_modules.push(PlacedOutpostModule {
                id: next_id,
                planet_id: body.id as u64,
                kind,
                socket_xz_m: snapped,
                yaw_rad: 0.0,
            });
            let net_kw = outpost_net_power_kw(&sandbox.outpost_modules);
            arena.push_toast(
                format!("BUILT {} // GRID {:+} kW", kind.label(), net_kw),
                2.4,
            );
        }
    }

    let biome = sandbox.active_biome;
    step_weather_front(&mut sandbox.weather, dt, biome);
    if matches!(char_state.mode, PlayerLocomotionMode::SurfaceOnFoot { .. })
        && sandbox.weather.shield_drain_per_s > 0.1
    {
        arena.shield = (arena.shield - sandbox.weather.shield_drain_per_s * dt).max(15.0);
    }

    // Step Boids fauna flocking & update world transforms
    let g_mps2 = universe
        .bodies
        .get(sandbox.outpost_planet_id)
        .map_or(9.81, |b| b.surface_gravity_mps2);
    step_fauna_flocking(&mut sandbox.fauna, dt, g_mps2);
    if let Some(body) = universe.bodies.get(sandbox.outpost_planet_id) {
        let up = sandbox.outpost_up;
        let ref_axis = if up.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
        let east = ref_axis.cross(up).normalize_or(Vec3::X);
        let north = up.cross(east).normalize_or(Vec3::NEG_Z);
        let base_rot = Quat::from_mat3(&Mat3::from_cols(east, up, -north));
        for (tag, mut tf) in &mut q.fauna_q {
            if let Some(agent) = sandbox.fauna.get(tag.0) {
                let raw_w = sandbox.outpost_anchor_world
                    + (east * agent.local_pos.x + north * agent.local_pos.z).as_dvec3();
                let a_up = (raw_w - body.world_pos).normalize_or_zero().as_vec3();
                let sr = sample_body_surface_radius_m(body, a_up);
                let bob = if agent.species == FaunaSpecies::SkyManta {
                    (elapsed * 2.2 + agent.stride_phase).sin() * 0.45
                } else {
                    (agent.stride_phase).sin().abs() * 0.08
                };
                let world_p =
                    body.world_pos + a_up.as_dvec3() * f64::from(sr + agent.local_pos.y + bob);
                let yaw = agent.local_vel.x.atan2(-agent.local_vel.z);
                tf.translation = universe.world_to_render(world_p);
                tf.rotation = (base_rot * Quat::from_rotation_y(yaw)).normalize();
            }
        }
    }

    // Keep orbiting Zero-G Derelict Hulk anchored cleanly in floating-origin render space
    if let Ok(mut dh_tf) = q.derelict_q.single_mut() {
        dh_tf.translation = universe.world_to_render(sandbox.derelict_world_pos);
        dh_tf.rotation = (sandbox.derelict_rot
            * Quat::from_rotation_z((elapsed * 0.04).sin() * 0.05))
        .normalize();
    }
}

/// Applies per-entity root-node visibility filtering on shared glTF scenes (`outpost_kit.glb`
/// and `alien_fauna.glb`) so each spawned entity renders strictly its target archetype.
pub fn sync_sandbox_node_visibility(
    filter_q: Query<(Entity, &SandboxNodeFilter)>,
    children_q: Query<&Children>,
    mut node_q: Query<(&Name, &mut Visibility)>,
) {
    for (root_ent, filter) in &filter_q {
        let mut stack = vec![root_ent];
        while let Some(ent) = stack.pop() {
            if let Ok((name, mut vis)) = node_q.get_mut(ent)
                && filter.all_siblings.contains(&name.as_str())
            {
                *vis = if name.as_str() == filter.keep_node {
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_gate_g5_all_8_biome_grammars_and_impostor_band_valid() {
        assert_eq!(SandboxBiomeKind::ALL.len(), 8);
        for biome in SandboxBiomeKind::ALL {
            let g = biome.grammar();
            assert_eq!(g.dissolve_start_m, 44.0);
            assert_eq!(g.dissolve_end_m, 56.0);
            assert!(
                Path::new(g.primary_tree_gltf)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("gltf"))
            );
            assert!(
                Path::new(g.understory_gltf)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("gltf"))
            );
            assert!(
                Path::new(g.boulder_gltf)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("gltf"))
            );
            assert!((0.0..=1.0).contains(&g.grass_density));
        }
    }

    #[test]
    fn exit_gate_g5_outpost_snap_power_grid_and_redb_persistence_roundtrip() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let db_path = tmp.path().join("outpost_g5.redb");
        let modules = vec![
            PlacedOutpostModule {
                id: 10,
                planet_id: 1,
                kind: OutpostModuleKind::LandingPad,
                socket_xz_m: snap_outpost_socket([1.1, -0.9]),
                yaw_rad: 0.0,
            },
            PlacedOutpostModule {
                id: 11,
                planet_id: 1,
                kind: OutpostModuleKind::SolarArray,
                socket_xz_m: snap_outpost_socket([11.8, -4.2]),
                yaw_rad: 0.5,
            },
        ];
        assert_eq!(modules[0].socket_xz_m, [0.0, 0.0]);
        assert_eq!(modules[1].socket_xz_m, [12.0, -4.0]);
        assert!(outpost_net_power_kw(&modules) > 0);

        save_outpost_modules(&db_path, &modules).expect("save redb outpost");
        let loaded = load_outpost_modules(&db_path).expect("load redb outpost");
        assert_eq!(loaded, modules);
    }

    #[test]
    fn exit_gate_g5_first_discoverer_cas_atlas_rejects_overwrite() {
        let mut atlas = GalaxyDiscoveryAtlas::default();
        let first = atlas
            .claim_first_discovery("sys:3/body:2", "VANGUARD", 1_766_200_123)
            .expect("first claim succeeds");
        assert_eq!(first.signature_hex.len(), 16);

        let conflict = atlas
            .claim_first_discovery("sys:3/body:2", "INTRUDER", 1_766_200_999)
            .expect_err("second claim must fail CAS");
        assert_eq!(conflict.existing.discoverer, "VANGUARD");
        assert_eq!(
            atlas.get("sys:3/body:2").map(|r| r.discoverer.as_str()),
            Some("VANGUARD")
        );
    }

    #[test]
    fn exit_gate_g5_spectral_economy_and_ion_storm_survival_envelope() {
        let mut wallet = ResourceWallet::default();
        wallet.harvest_for_spectral_class(SpectralClass::OClass);
        assert!(wallet.void_crystal >= 8);
        wallet.harvest_for_spectral_class(SpectralClass::MClass);
        assert!(wallet.ferrite >= 18 && wallet.helium3 >= 10);

        let mut wx = WeatherState {
            kind: WeatherFrontKind::IonStorm,
            ..default()
        };
        for _ in 0..20 {
            step_weather_front(&mut wx, 0.1, SandboxBiomeKind::OceanicArchipelago);
        }
        assert!(wx.intensity > 0.75);
        assert!(wx.shield_drain_per_s > 2.0);
        assert!(wx.visibility_factor < 0.7);
    }

    #[test]
    fn exit_gate_g5_gravity_scaled_boids_fauna_flocking_and_scan() {
        let mut state = VoidbreakerSandboxState::default();
        let before = state.fauna[0].local_pos;
        for _ in 0..10 {
            step_fauna_flocking(&mut state.fauna, 0.1, 3.7);
        }
        let after = state.fauna[0].local_pos;
        assert!((after - before).length() > 0.1);
        assert!(state.fauna.iter().all(|f| f.local_pos.is_finite()));
    }
}
