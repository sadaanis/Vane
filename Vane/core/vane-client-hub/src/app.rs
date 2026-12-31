//! Root `rust-glass` `App` shell hosting the full-bleed cosmic wallpaper, floating Liquid Glass
//! sidebar, top search & Glass/Frosted/Solid utility bar, scrollable stage, and modals.

use rust_glass::prelude::*;
use vane_glass_wgpu::GlassSurfaceMode;

use crate::image_cache::HubImageCache;
use crate::state::{HubConfig, HubNavTab, HubState};
use crate::theme::{
    VANE_ACCENT, VANE_BG_CANVAS, VANE_STATUS_OK, VANE_STATUS_WARN, VANE_TEXT_MUTED,
    VANE_TEXT_PRIMARY, apply_surface_config, draw_image_cover,
};
use crate::views;

/// Root native Client Hub application.
pub struct VaneClientHubApp {
    state: HubState,
    images: HubImageCache,
    initialized_fetch: bool,
}

impl VaneClientHubApp {
    /// Creates a new Hub app from `cfg`.
    #[must_use]
    pub fn new(cfg: HubConfig) -> Self {
        let mut images = HubImageCache::default();
        images.preload_local_voidbreaker_media();
        Self {
            state: HubState::new(&cfg),
            images,
            initialized_fetch: false,
        }
    }
}

impl App for VaneClientHubApp {
    fn setup(&mut self, ctx: &mut Context) {
        self.images.upload_pending(ctx);
        apply_surface_config(ctx, &self.state.surface_cfg);
        if !self.initialized_fetch {
            self.initialized_fetch = true;
            let waker = ctx.waker();
            self.state.refresh_remote_data(waker);
        }
    }

    fn images_lost(&mut self, ctx: &mut Context) {
        self.images.clear_gpu_handles();
        self.images.upload_pending(ctx);
    }

    #[expect(
        clippy::too_many_lines,
        reason = "Root frame layout renders backdrop, sidebar, top bar, stage, and modals"
    )]
    fn update(&mut self, ctx: &mut Context, _info: &FrameInfo) {
        let _ = self.state.drain_events();
        self.images.upload_pending(ctx);
        apply_surface_config(ctx, &self.state.surface_cfg);

        let screen = ctx.screen;
        let mode = self.state.surface_cfg.effective_mode();

        // 1. Atmospheric Backdrop (real Voidbreaker cosmic frame behind Liquid Glass / Frosted;
        //    crisp obsidian solid surface with zero blur work in Crisp Solid mode).
        {
            let mut bg = ctx.background();
            bg.fill(screen, Corner::Radius(0.0), VANE_BG_CANVAS);
            if mode.uses_gpu_glass()
                && let Some(hero) = self.images.get("hero_banner.png")
            {
                let tint = if mode == GlassSurfaceMode::LiquidGlass {
                    Color::white(0.46)
                } else {
                    Color::white(0.24)
                };
                draw_image_cover(
                    &mut bg,
                    screen,
                    Corner::Radius(0.0),
                    hero.id,
                    (hero.width, hero.height),
                    tint,
                );
                bg.gradient(
                    screen,
                    Corner::Radius(0.0),
                    Color::hex(0x000B_0F14).alpha(0.68),
                    Color::hex(0x000B_0F14).alpha(0.88),
                    vec2(0.0, 1.0),
                );
            }
        }

        // 2. Layout Geometry (16 px Apple-style floating margins)
        let pad = 16.0;
        let sidebar_w = 236.0;
        let topbar_h = 58.0;
        let sidebar_rect = Rect::from_min_size(
            vec2(pad, pad),
            vec2(sidebar_w, (screen.height() - pad * 2.0).max(200.0)),
        );
        let main_x = sidebar_rect.max.x + 14.0;
        let main_w = (screen.width() - main_x - pad).max(320.0);
        let topbar_rect = Rect::from_min_size(vec2(main_x, pad), vec2(main_w, topbar_h));
        let stage_rect = Rect::from_min_size(
            vec2(main_x, topbar_rect.max.y + 14.0),
            vec2(
                main_w,
                (screen.height() - topbar_rect.max.y - pad - 14.0).max(200.0),
            ),
        );

        // 3. Floating Liquid Glass Sidebar
        Panel::new("vane_hub_sidebar", sidebar_rect)
            .corner(Corner::Radius(24.0))
            .padding(14.0)
            .show(ctx, |ui| {
                // Brand Header
                ui.horizontal(|ui| {
                    let badge_r = ui.allocate(vec2(32.0, 32.0));
                    let mut p = ui.painter();
                    p.fill(badge_r, Corner::Radius(10.0), VANE_ACCENT.alpha(0.22));
                    p.stroke(badge_r, Corner::Radius(10.0), 1.0, VANE_ACCENT.alpha(0.65));
                    p.icon(badge_r.center(), 17.0, Icon::Flash, VANE_ACCENT);
                    ui.space(6.0);
                    ui.vertical(140.0, |ui| {
                        ui.styled_text(
                            "Project Vane",
                            TextStyle::new(15.5).weight(Weight::Bold),
                            VANE_TEXT_PRIMARY,
                        );
                        ui.styled_text("Native Client 1.1", TextStyle::new(11.0), VANE_TEXT_MUTED);
                    });
                });

                ui.space(14.0);
                ui.separator();
                ui.space(10.0);

                let mut sel = self.state.tab.as_index();
                let nav_items = [
                    (Icon::Home, "Home"),
                    (Icon::Grid, "Library"),
                    (Icon::Wifi, "Servers"),
                    (Icon::Bell, "Social"),
                    (Icon::Folder, "Storage"),
                    (Icon::Gear, "Settings"),
                ];
                if nav_list(ui, &mut sel, &nav_items) {
                    self.state.tab = HubNavTab::from_index(sel);
                    if self.state.tab != HubNavTab::Home {
                        self.state.selected_world_id = None;
                    }
                    if self.state.tab == HubNavTab::Storage {
                        self.state.rescan_storage();
                    }
                }

                // Bottom Account & Connectivity Section
                ui.bottom(|ui| {
                    ui.separator();
                    ui.space(8.0);
                    let dot_color = if self.state.api_online {
                        VANE_STATUS_OK
                    } else {
                        VANE_STATUS_WARN
                    };
                    let conn_label = if self.state.api_online {
                        match self.state.origin_rtt_ms {
                            Some(ms) => format!("Online · {ms} ms"),
                            None => "Online".to_owned(),
                        }
                    } else {
                        "Offline · Solo Ready".to_owned()
                    };
                    ui.horizontal(|ui| {
                        let r = ui.allocate(vec2(10.0, 14.0));
                        ui.painter().fill(
                            Rect::from_min_size(vec2(r.min.x, r.center().y - 3.5), vec2(7.0, 7.0)),
                            Corner::Capsule,
                            dot_color,
                        );
                        ui.caption(&conn_label);
                    });
                    ui.space(8.0);
                    if let Some(session) = self.state.session.clone() {
                        ui.card(|ui| {
                            ui.horizontal(|ui| {
                                ui.styled_text(
                                    &format!("@{}", session.username),
                                    TextStyle::new(13.0).weight(Weight::Semibold),
                                    VANE_TEXT_PRIMARY,
                                );
                                ui.spacer();
                                if ui.button("Out").clicked() {
                                    self.state.sign_out();
                                }
                            });
                            ui.caption("Ed25519 Session Active");
                        });
                    } else if ui.prominent_button("Sign In").clicked() {
                        self.state.auth_modal_open = true;
                        self.state.auth_error = None;
                    }
                });
            });

        // 4. Floating Liquid Glass Top Utility Bar
        Panel::new("vane_hub_topbar", topbar_rect)
            .corner(Corner::Radius(20.0))
            .padding(10.0)
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    let search_w = (main_w * 0.34).clamp(180.0, 360.0);
                    ui.add(
                        TextEdit::new(&mut self.state.search_query)
                            .search()
                            .hint("Search worlds…")
                            .width(search_w),
                    );
                    if let Some(toast) = self.state.status_toast.clone() {
                        ui.space(10.0);
                        ui.caption(&toast);
                    }
                    ui.spacer();

                    // Instant Togglable Surface Mode Switch (persisted to ui_prefs.json)
                    let mut mode_idx = match self.state.surface_cfg.effective_mode() {
                        GlassSurfaceMode::LiquidGlass => 0,
                        GlassSurfaceMode::Frosted => 1,
                        GlassSurfaceMode::CrispSolid => 2,
                    };
                    if ui
                        .segmented(&mut mode_idx, &["Glass", "Frosted", "Solid"])
                        .changed()
                    {
                        self.state.surface_cfg.mode = match mode_idx {
                            1 => GlassSurfaceMode::Frosted,
                            2 => GlassSurfaceMode::CrispSolid,
                            _ => GlassSurfaceMode::LiquidGlass,
                        };
                        self.state.surface_cfg.reduce_transparency_override = false;
                        self.state.persist_surface_prefs();
                    }
                    ui.space(6.0);
                    if ui.icon_button(Icon::Plus).clicked() {
                        self.state.host_modal_open = true;
                    }
                });
            });

        // 5. Main Scrollable Stage
        region(ctx, "vane_hub_stage", stage_rect, |ui| {
            ScrollArea::new()
                .id("vane_hub_scroll")
                .fade(10.0, 18.0)
                .show(ui, |ui| {
                    if let Some(world_id) = self.state.selected_world_id.clone() {
                        views::world_detail::render_world_detail(
                            ui,
                            &mut self.state,
                            &self.images,
                            &world_id,
                        );
                    } else {
                        match self.state.tab {
                            HubNavTab::Home => {
                                views::home::render_home(ui, &mut self.state, &self.images);
                            }
                            HubNavTab::Library => {
                                views::library::render_library(ui, &mut self.state, &self.images);
                            }
                            HubNavTab::Servers => {
                                views::servers::render_servers(ui, &mut self.state);
                            }
                            HubNavTab::Social => views::social::render_social(ui, &mut self.state),
                            HubNavTab::Storage => {
                                views::storage::render_storage(ui, &mut self.state);
                            }
                            HubNavTab::Settings => {
                                views::settings::render_settings(ui, &mut self.state);
                            }
                        }
                    }
                    ui.space(28.0);
                });
        });

        // 6. Modals (Sign-In / Create Account & Host for Friends)
        views::auth_modal::render_auth_modal(ctx, &mut self.state);
        views::host_modal::render_host_modal(ctx, &mut self.state);
    }
}
