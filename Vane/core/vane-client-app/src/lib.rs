//! Shared native Bevy `0.20.1` Vane Client runtime, UX Shell, and isolated host chrome.
//!
//! Renders natively on Linux (Vulkan + Wayland/X11) and Windows (DX12/Vulkan), with zero
//! `bevy_audio` and zero Proton/Wine dependencies. Integrates `oxijolt` double-precision
//! prediction, `leafwing-input-manager` actions, `lightyear 0.31` + `iroh 1.6` QUIC links,
//! `vane-audio` (Firewheel + Steam Audio), `vane-shader-guard`, and `bevy_egui` host UI.

pub mod cache_manager;
pub mod deep_link;
pub mod discover;
pub mod escape_drawer;
pub mod hub;
pub mod in_game_overlay_ui;
pub mod join_overlay;
pub mod main_menu;
pub mod overlay;
pub mod panic_kill;
pub mod quarantine_modal;
pub mod revocations;
pub mod server_browser;
pub mod settings;
pub mod slice;
pub mod storage_manager;
pub mod voidbreaker_audio;
pub mod voidbreaker_campaign;
pub mod voidbreaker_character;
pub mod voidbreaker_cloud_lut;
pub mod voidbreaker_combat;
pub mod voidbreaker_hud;
pub mod voidbreaker_materials;
pub mod voidbreaker_multiplayer;
pub mod voidbreaker_planet_lod;
pub mod voidbreaker_play;
pub mod voidbreaker_polish;
pub mod voidbreaker_sandbox;
pub mod voidbreaker_sector;
pub mod voidbreaker_universe;
pub mod watchdog;

pub use cache_manager::{CacheManagerState, CachedWorldItem};
pub use deep_link::{DeepLinkError, VANE_URI_SCHEME, VaneDeepLink};
pub use discover::DiscoverExperience;
pub use escape_drawer::{
    EscapeDrawerState, GuestInputGate, GuestUiElement, GuestUiLayerRegistry, HOST_OVERLAY_Z_BASE,
    HOST_TOP_CAMERA_ORDER, HostOverlayCamera, clamp_guest_global_z_index,
    enforce_guest_ui_z_ceiling_system,
};
pub use hub::{ClientHubState, ClientPowerProfile, LibraryShelfItem, ModGateDecision};
pub use join_overlay::{JoinOverlayState, JoinStage};
pub use main_menu::{
    ClientShellMode, ClientShellState, MainMenuTab, NAV_RAIL_COLLAPSED_PX, NAV_RAIL_EXPANDED_PX,
    TOP_UTILITY_BAR_HEIGHT_PX, VaneClientUiPlugin,
};
pub use overlay::{ClientOverlayState, OverlayTab, VoiceOverlayState};
pub use panic_kill::{PanicKillReceipt, execute_panic_worker_kill};
pub use quarantine_modal::QuarantineModalState;
pub use revocations::{DEFAULT_REVOCATION_POLL_INTERVAL, RevocationEnforcer};
pub use server_browser::{ServerBrowserEntry, ServerTransportPath, StreamSourceBadge};
pub use settings::{ClientSettingsState, GiTierPreset, SettingsCategory};
pub use slice::{VaneClientConfig, parse_client_cli_args, run_vane_client};
pub use storage_manager::ClientStorageManager;
pub use vane_fovea::{
    AngularConeScheduler, CameraAngularPredictor, FoveaBandwidthBudget, FoveaRuntimeState,
    FoveaZone, VaneFoveaPlugin, VaneVrsBackend,
};
pub use vane_gameplay_kit::{
    CombatRewindBuffer, GameplayKitHostCallbacks, GuestUiRegistry, VaneGameplayKitPlugin,
};
pub use vane_render::{
    CubeLut3d, GiLadderConfig, GiTier, HdrOutputMode, HdrPipelineState, NegotiatedSwapchain,
    VaneColorGradingConfig, VaneRenderPlugin, negotiate_hdr_swapchain,
};
pub use vane_terrain::{
    ActiveRagdollHandoff, ActiveRagdollMode, NavmeshTileRegistry, TerrainCell128, TerrainSplatCell,
    VaneTerrainPlugin,
};
pub use vane_voice_vrm::{
    VaneVoiceVrmPlugin, VoiceDatagram, VoiceFrameProcessor, VoicePacketCodec, VrmAvatarBinding,
};
pub use vane_volumetrics::{
    ActiveAtmosphereBinding, CloudTopology, FogPatch26670Status, LocalFroxelGrid, VaneCloudsConfig,
    VaneVolumetricsPlugin, VolumetricFogPatch26670Plugin,
};
pub use vane_voxel_gi::{
    AnisoMipLevel, GpuAtomicVoxelizer, GpuVoxelConeTracer, StaticVoxelBrickBlob, VaneVoxelGiPlugin,
    VoxelClipmapCascade, VoxelGiRuntimeState,
};
pub use voidbreaker_audio::{
    AdaptiveMusicMatrix, CommsTransmission, MusicIntensityTier, RadioDspState, VisemeCue,
    VisemeTimeline, VoiceDspBus, VoidbreakerAudioState, VrmVisemeWeights,
};
pub use voidbreaker_campaign::{
    CampaignAct, CampaignEnding, ControllerAction, CutsceneSequencer, DualSenseTelemetry,
    InputDeviceKind, LocaleCode, VoidbreakerCampaignState, glyph_for_action, localize_act_title,
};
pub use voidbreaker_character::{
    PlayerLocomotionMode, ShipInteriorPhysics, VoidbreakerCharacterState, VoidbreakerQaConfig,
};
pub use voidbreaker_combat::{
    FpsCombatState, HullPart, MultiToolMode, PowerTriangle, SpaceCombatState, WeaponSlot,
};
pub use voidbreaker_hud::{VoidbreakerHudRefs, render_voidbreaker_hud};
pub use voidbreaker_materials::{
    BlackHoleMaterial, BlackHoleUniforms, EntryPlasmaMaterial, EntryPlasmaUniforms,
    HexShieldMaterial, HexShieldUniforms, PlanetOceanMaterial, PlanetOceanUniforms,
    PlanetTerrainMaterial, PlanetTerrainUniforms, SkyboxUniforms, StarCatalogMaterial,
    StarCatalogUniforms, ThrusterPlumeMaterial, ThrusterPlumeUniforms, VoidbreakerSkyboxMaterial,
    VolumetricCloudMaterial, VolumetricCloudUniforms,
};
pub use voidbreaker_multiplayer::{
    AcePilotBatchEvaluator, AoiRoomManager, AoiTier, E2eeDirectMessage, MultiplayerMode,
    PortalHopRecord, RollbackSoakReport, SHIP_ROLLBACK_WIRE_BYTES, ShipRollbackState,
    VoidbreakerMultiplayerState, run_64_client_rollback_soak, spatial_voice_gain,
};
pub use voidbreaker_planet_lod::{PlanetLodManager, VanePlanetLodPlugin};
pub use voidbreaker_play::{VaneVoidbreakerPlayPlugin, VoidbreakerArenaState};
pub use voidbreaker_polish::{
    ModAssetOverride, ModLayerManifest, PSO_MANIFEST_MAGIC, PhotoModeState, PsoHitchTelemetry,
    PsoManifest, PsoPipelineEntry, REPLAY_CAPSULE_MAX_BYTES, ReplayCapsule, ReplayKeyframe,
    ResolvedModStack, UpscalerBackend, UpscalerQuality, VoidbreakerPolishState,
    detect_default_upscaler, resolve_and_verify_mod_stack,
};
pub use voidbreaker_sandbox::{
    BiomeGrammar, DiscoveryRecord, GalaxyDiscoveryAtlas, OutpostModuleKind, PlacedOutpostModule,
    ResourceWallet, SandboxBiomeKind, VoidbreakerSandboxState, WeatherFrontKind, WeatherState,
};
pub use voidbreaker_sector::{VanePlanetSectorPlugin, VoidbreakerSectorState};
pub use voidbreaker_universe::UniverseOrigin;
pub use watchdog::{DegradationTier, PerformanceWatchdog, VaneWatchdogPlugin, WatchdogConfig};
