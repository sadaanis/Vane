//! Native Windows Vane Client entrypoint.
//!
//! Targets native Windows execution (DX12/Vulkan swapchain, Windows HDR headroom hooks,
//! `StrictLpac` `AppContainer` worker isolation, Velopack delta updates).

mod hdr_windows;

use tracing::info;

fn main() -> anyhow::Result<()> {
    let mut args: Vec<String> = std::env::args().collect();

    let exe_is_voidbreaker = std::env::current_exe()
        .ok()
        .and_then(|p| {
            p.file_name()
                .map(|n| n.to_string_lossy().to_ascii_lowercase())
        })
        .is_some_and(|n| n.contains("voidbreaker"));
    if exe_is_voidbreaker && !args.iter().any(|a| a == "--voidbreaker") {
        args.push("--voidbreaker".to_owned());
    }

    #[cfg(target_os = "windows")]
    {
        if args
            .iter()
            .any(|arg| arg == vane_sandbox::DECODE_WORKER_MODE_FLAG)
        {
            vane_sandbox::decode_worker::run_windows_decode_worker_from_args()?;
            return Ok(());
        }
        if args.iter().any(|arg| arg == vane_sandbox::WORKER_MODE_FLAG) {
            vane_sandbox::windows::run_windows_worker_from_args(&args)?;
            return Ok(());
        }
        velopack::VelopackApp::build().run();
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .try_init()
        .map_err(|err| anyhow::anyhow!("failed to initialize tracing subscriber: {err}"))?;

    let hdr_probe = hdr_windows::probe_windows_hdr_display(None, false);
    info!(
        platform = vane_branding::PLATFORM_NAME,
        origin = vane_branding::CANONICAL_ORIGIN,
        target = "windows-native",
        sandbox = "strict-lpac+job-object",
        hdr_mode = hdr_windows::format_windows_hdr_summary(&hdr_probe),
        gpu = hdr_probe.gpu_adapter_name.as_deref().unwrap_or("none"),
        version = env!("CARGO_PKG_VERSION"),
        "Vane Client (Windows Native) initialized"
    );

    if args.iter().any(|arg| arg == "--version-check") {
        return Ok(());
    }

    let launch_direct_runtime = args.iter().any(|a| {
        matches!(
            a.as_str(),
            "--voidbreaker"
                | "--headless"
                | "--legacy-menu"
                | "--qa-capture-dir"
                | "--smoke-frames"
        ) || a.starts_with(vane_client_app::VANE_URI_SCHEME)
    });

    if !launch_direct_runtime {
        let mut hub_cfg = vane_client_hub::HubConfig::default();
        if let Some(pair) = args.windows(2).find(|w| w[0] == "--hub-tab") {
            hub_cfg.initial_tab = match pair[1].as_str() {
                "library" => vane_client_hub::HubNavTab::Library,
                "servers" => vane_client_hub::HubNavTab::Servers,
                "social" => vane_client_hub::HubNavTab::Social,
                "storage" => vane_client_hub::HubNavTab::Storage,
                "settings" => vane_client_hub::HubNavTab::Settings,
                _ => vane_client_hub::HubNavTab::Home,
            };
        }
        if let Some(pair) = args.windows(2).find(|w| w[0] == "--hub-world") {
            hub_cfg.open_world_id = Some(pair[1].clone());
        }
        if args.iter().any(|a| a == "--hub-signin") {
            hub_cfg.open_sign_in = true;
        }
        if let Some(pair) = args.windows(2).find(|w| w[0] == "--hub-glass") {
            hub_cfg.force_glass_mode = Some(match pair[1].as_str() {
                "frosted" => vane_client_hub::GlassSurfaceMode::Frosted,
                "solid" => vane_client_hub::GlassSurfaceMode::CrispSolid,
                _ => vane_client_hub::GlassSurfaceMode::LiquidGlass,
            });
        }
        if let Some([_, theme_slug, ..]) = args.windows(2).find(|w| w[0] == "--hub-theme") {
            hub_cfg.force_accent_theme = vane_client_hub::AccentTheme::from_slug(theme_slug);
        }
        vane_client_hub::run_client_hub(hub_cfg)
            .map_err(|err| anyhow::anyhow!("vane-client-hub failed: {err}"))?;
        return Ok(());
    }

    let cfg = vane_client_app::parse_client_cli_args(&args);
    vane_client_app::run_vane_client(cfg)?;

    Ok(())
}
