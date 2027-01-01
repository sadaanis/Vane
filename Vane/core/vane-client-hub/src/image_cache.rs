//! Disk PNG/JPEG image decoder & GPU texture cache for `rust-glass`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use rust_glass::prelude::*;

/// Cached GPU image entry and original pixel dimensions.
#[derive(Debug, Clone, Copy)]
pub struct CachedTexture {
    /// Handle registered with `rust_glass::Context`.
    pub id: ImageId,
    /// Native decoded width in pixels.
    pub width: u32,
    /// Native decoded height in pixels.
    pub height: u32,
}

/// Manages decoded RGBA buffers and `rust-glass` GPU [`ImageId`] handles.
#[derive(Default)]
pub struct HubImageCache {
    decoded: BTreeMap<String, (u32, u32, Vec<u8>)>,
    gpu_ids: BTreeMap<String, CachedTexture>,
}

impl HubImageCache {
    /// Decodes the embedded real `Vane` logo PNG into memory under key `"__vane_logo"`.
    pub fn preload_brand_logos(&mut self) {
        if self.decoded.contains_key("__vane_logo") {
            return;
        }
        if let Ok(img) = image::load_from_memory(vane_branding::VANE_LOGO_PNG) {
            let rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            self.decoded
                .insert("__vane_logo".to_owned(), (w, h, rgba.into_raw()));
        }
    }

    /// Pre-decodes official *Vane: Voidbreaker* media assets from local disk if available.
    pub fn preload_local_voidbreaker_media(&mut self) {
        let base_candidates = [
            PathBuf::from("Vane/voidbreaker/assets/media"),
            PathBuf::from("Vane/Self Hosted servers/web-portal/public/media/voidbreaker"),
            PathBuf::from(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../voidbreaker/assets/media"
            )),
        ];
        let Some(base) = base_candidates.into_iter().find(|p| p.is_dir()) else {
            return;
        };
        for name in [
            "hero_banner.png",
            "thumb_card.png",
            "shot_orbit.png",
            "shot_surface.png",
            "shot_cockpit.png",
            "shot_interior.png",
            "shot_blackhole.png",
            "shot_mech.png",
        ] {
            let full = base.join(name);
            if full.is_file() {
                self.decode_from_path(name, &full);
            }
        }
    }

    /// Decodes an image file at `path` into memory keyed by `key`.
    pub fn decode_from_path(&mut self, key: &str, path: &Path) {
        if self.decoded.contains_key(key) {
            return;
        }
        let Ok(img) = image::open(path) else {
            return;
        };
        let rgba = img.to_rgba8();
        let (w, h) = rgba.dimensions();
        self.decoded.insert(key.to_owned(), (w, h, rgba.into_raw()));
    }

    /// Uploads all decoded images that are not yet registered with `ctx`.
    pub fn upload_pending(&mut self, ctx: &mut Context) {
        for (key, (w, h, bytes)) in &self.decoded {
            if !self.gpu_ids.contains_key(key) {
                let id = ctx.add_image(*w, *h, bytes.clone());
                self.gpu_ids.insert(
                    key.clone(),
                    CachedTexture {
                        id,
                        width: *w,
                        height: *h,
                    },
                );
            }
        }
    }

    /// Clears GPU handles after device loss so the next frame re-uploads cleanly.
    pub fn clear_gpu_handles(&mut self) {
        self.gpu_ids.clear();
    }

    /// Looks up a registered GPU image by filename key or full path suffix.
    #[must_use]
    pub fn get(&self, key_or_path: &str) -> Option<CachedTexture> {
        if let Some(hit) = self.gpu_ids.get(key_or_path) {
            return Some(*hit);
        }
        let base = Path::new(key_or_path).file_name()?.to_str()?;
        self.gpu_ids.get(base).copied()
    }
}
