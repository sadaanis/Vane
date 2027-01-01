//! Root `rust-glass` `App` shell hosting the general theme-colored ambient backdrop,
//! floating Liquid Glass sidebar with real `Vane` logo, minimal search bar, scrollable stage,
//! and modals.

use rust_glass::prelude::*;

use crate::image_cache::HubImageCache;
use crate::state::{HubConfig, HubNavTab, HubState};
use crate::theme::{VANE_TEXT_PRIMARY, apply_surface_config, paint_hub_backdrop};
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
        images.preload_brand_logos();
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
        reason = "Top-level Client Hub layout: ambient backdrop, sidebar, search bar, stage, and modals"
    )]
    fn update(&mut self, ctx: &mut Context, _info: &FrameInfo) {
        let _ = self.state.drain_events();
        self.images.upload_pending(ctx);
        apply_surface_config(ctx, &self.state.surface_cfg);

        let screen = ctx.screen;

        // 1. General theme-tinted ambient backdrop (no game wallpaper)
        {
            let mut bg = ctx.background();
            paint_hub_backdrop(&mut bg, screen, &self.state.surface_cfg);
        }

        // 2. Layout Geometry
        let pad = 16.0;
        let sidebar_w = 224.0;
        let topbar_h = 54.0;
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

        // 3. Sidebar with single scaled-up real Vane logo (no duplicate text)
        Panel::new("vane_hub_sidebar", sidebar_rect)
            .corner(Corner::Radius(24.0))
            .padding(14.0)
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacer();
                    let logo_r = ui.allocate(vec2(54.0, 54.0));
                    if let Some(logo) = self.images.get("__vane_logo") {
                        let mut p = ui.painter();
                        p.image(
                            logo_r,
                            Corner::Radius(10.0),
                            logo.id,
                            Rect::from_min_size(vec2(0.0, 0.0), vec2(1.0, 1.0)),
                            Color::WHITE,
                        );
                    }
                    ui.spacer();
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

                ui.bottom(|ui| {
                    ui.separator();
                    ui.space(10.0);
                    if let Some(session) = self.state.session.clone() {
                        ui.horizontal_centered(|ui| {
                            ui.styled_text(
                                &format!("@{}", session.username),
                                TextStyle::new(13.5).weight(Weight::Semibold),
                                VANE_TEXT_PRIMARY,
                            );
                            ui.spacer();
                            if ui.button("Sign Out").clicked() {
                                self.state.sign_out();
                            }
                        });
                    } else if ui.prominent_button("Sign In").clicked() {
                        self.state.auth_modal_open = true;
                        self.state.auth_error = None;
                    }
                });
            });

        // 4. Balanced Top Utility & Search Bar
        let topbar_waker = ctx.waker();
        Panel::new("vane_hub_topbar", topbar_rect)
            .corner(Corner::Radius(20.0))
            .padding(9.0)
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    if self.state.selected_world_id.is_some()
                        && ui
                            .add(Button::new("Back").icon(Icon::ChevronLeft).small())
                            .clicked()
                    {
                        self.state.selected_world_id = None;
                    }
                    let search_w = (main_w * 0.42).clamp(220.0, 420.0);
                    ui.add(
                        TextEdit::new(&mut self.state.search_query)
                            .search()
                            .hint("Search worlds, servers…")
                            .width(search_w),
                    );
                    if !self.state.search_query.is_empty() && ui.icon_button(Icon::Close).clicked()
                    {
                        self.state.search_query.clear();
                    }
                    ui.spacer();
                    if let Some(toast) = self.state.status_toast.clone() {
                        ui.caption(&toast);
                        ui.space(8.0);
                    }
                    if ui
                        .add(Button::new("Host").icon(Icon::Layers).small())
                        .clicked()
                    {
                        self.state.host_modal_open = true;
                    }
                    if ui
                        .add(Button::new("Refresh").icon(Icon::Download).small())
                        .clicked()
                    {
                        self.state.refresh_remote_data(topbar_waker.clone());
                        self.state.status_toast = Some("Refreshing catalog & servers…".to_owned());
                    }
                    let account_label = self
                        .state
                        .session
                        .as_ref()
                        .map_or_else(|| "Account".to_owned(), |s| format!("@{}", s.username));
                    if ui
                        .add(Button::new(&account_label).icon(Icon::User).small())
                        .clicked()
                    {
                        if self.state.session.is_some() {
                            self.state.selected_world_id = None;
                            self.state.tab = HubNavTab::Social;
                        } else {
                            self.state.auth_modal_open = true;
                            self.state.auth_error = None;
                        }
                    }
                });
            });

        // 5. Scrollable Stage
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

        // 6. Modals
        views::auth_modal::render_auth_modal(ctx, &mut self.state);
        views::host_modal::render_host_modal(ctx, &mut self.state);
    }
}
