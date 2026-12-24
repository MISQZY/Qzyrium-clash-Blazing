//! Background image decoding, blur rendering, cropping, and disk/memory cache management.

use super::{AppState, ToastKind};
use crate::i18n::ActiveI18n;
use gpui::Context;
use qzyrium_core::background::{
    BackgroundCropRect, MAX_BACKGROUND_BLUR, background_url_cache_path,
    clear_background_memory_cache, download_and_sanitize_background,
    import_local_background_file_cropped, prepare_local_background_crop, render_background_bgra,
    validate_background_url,
};
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;

impl AppState {
    /// Replace `active_background_image` and release the previous GPU atlas texture via `cx.drop_image`.
    pub(super) fn set_active_background_image(
        &mut self,
        next: Option<Arc<gpui::RenderImage>>,
        cx: &mut Context<Self>,
    ) {
        if let Some(old) = std::mem::replace(&mut self.active_background_image, next) {
            cx.drop_image(old.clone(), None);
            // If called during a window event/render cycle where the active window is temporarily
            // removed from `App.windows`, perform a second no-op-safe drop on the next main-thread tick.
            cx.spawn(async move |this, cx| {
                let _ = this.update(cx, |_, cx| cx.drop_image(old, None));
            })
            .detach();
        }
    }

    pub(super) fn clear_active_background_image(&mut self, cx: &mut Context<Self>) {
        self.set_active_background_image(None, cx);
        self.active_background_key = None;
    }

    fn insert_profile_background_path(&mut self, url: String, path: PathBuf) {
        const MAX_PROFILE_BG_PATHS: usize = 64;
        if !self.profile_background_paths.contains_key(&url) {
            while self.profile_background_paths.len() >= MAX_PROFILE_BG_PATHS {
                let Some(oldest) = self.profile_background_paths_order.pop_front() else {
                    self.profile_background_paths.clear();
                    break;
                };
                self.profile_background_paths.remove(&oldest);
            }
            self.profile_background_paths_order.push_back(url.clone());
        }
        self.profile_background_paths.insert(url, path);
    }

    /// Returns true if the user has selected a custom background or the active profile provides one.
    pub fn has_any_background_source(&self) -> bool {
        self.custom_background_path.is_some()
            || self
                .active_profile()
                .and_then(|p| p.background.as_deref())
                .map(str::trim)
                .is_some_and(|u| !u.is_empty())
    }

    /// Resolve the active base (unblurred) page background PNG path when display is enabled.
    /// Custom user background ALWAYS overrides any subscription header background.
    fn effective_base_background(&self) -> Option<PathBuf> {
        if !self.background_enabled {
            return None;
        }
        if let Some(ref path) = self.custom_background_path {
            if path.is_file() {
                return Some(path.clone());
            }
        }
        if let Some(url) = self
            .active_profile()
            .and_then(|p| p.background.as_deref())
            .map(str::trim)
            .filter(|u| !u.is_empty())
        {
            if let Some(path) = self.profile_background_paths.get(url) {
                if path.is_file() {
                    return Some(path.clone());
                }
            }
        }
        None
    }

    /// Decode/blur the active page background into an in-memory `Arc<gpui::RenderImage>` so
    /// `img(render_image)` swaps GPU textures in a single frame with ZERO async disk re-decode
    /// blank flashes on startup or during blur slider drags.
    pub fn ensure_background_blur_ready(&mut self, debounce_ms: u64, cx: &mut Context<Self>) {
        self.refresh_background_render_image(debounce_ms, true, cx);
    }

    fn refresh_background_render_image(
        &mut self,
        debounce_ms: u64,
        write_disk_cache: bool,
        cx: &mut Context<Self>,
    ) {
        if self.view_suspended {
            self.bg_blur_gen = self.bg_blur_gen.wrapping_add(1);
            return;
        }
        let Some(base) = self.effective_base_background() else {
            self.bg_blur_gen = self.bg_blur_gen.wrapping_add(1);
            if self.active_background_image.is_some() || self.active_background_key.is_some() {
                self.clear_active_background_image(cx);
                clear_background_memory_cache();
                cx.notify();
            }
            return;
        };
        let blur = self.background_blur.min(MAX_BACKGROUND_BLUR);
        let key = (base.clone(), blur);
        if self.active_background_key.as_ref() == Some(&key)
            && self.active_background_image.is_some()
            && !write_disk_cache
        {
            return;
        }
        if self.active_background_key.as_ref() == Some(&key)
            && self.active_background_image.is_some()
            && blur == 0
        {
            if write_disk_cache {
                clear_background_memory_cache();
            }
            return;
        }

        self.bg_blur_gen = self.bg_blur_gen.wrapping_add(1);
        let my_gen = self.bg_blur_gen;
        let bg_dir = self.services.data_dir.join("backgrounds");
        let tokio = self.services.tokio.clone();
        cx.spawn(async move |this, cx| {
            if debounce_ms > 0 {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(debounce_ms))
                    .await;
                let still_current = this
                    .update(cx, |s, _| s.bg_blur_gen == my_gen)
                    .unwrap_or(false);
                if !still_current {
                    return;
                }
            }
            let src_for_task = base.clone();
            let res = tokio
                .spawn_blocking(move || {
                    let (w, h, bgra) =
                        render_background_bgra(&src_for_task, blur, &bg_dir, write_disk_cache)?;
                    let img = image::RgbaImage::from_raw(w, h, bgra)
                        .ok_or_else(|| anyhow::anyhow!("Invalid background BGRA buffer"))?;
                    Ok::<Arc<gpui::RenderImage>, anyhow::Error>(Arc::new(gpui::RenderImage::new(
                        vec![image::Frame::new(img)],
                    )))
                })
                .await
                .ok()
                .and_then(|r| r.ok());
            if let Some(render_img) = res {
                let _ = this.update(cx, |s, cx| {
                    if s.view_suspended
                        || s.bg_blur_gen != my_gen
                        || s.effective_base_background().as_ref() != Some(&base)
                    {
                        cx.drop_image(render_img, None);
                        return;
                    }
                    s.set_active_background_image(Some(render_img), cx);
                    s.active_background_key = Some((base, blur));
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn set_background_blur(&mut self, blur: u32, persist: bool, cx: &mut Context<Self>) {
        let clamped = blur.min(MAX_BACKGROUND_BLUR);
        let changed = self.background_blur != clamped;
        self.background_blur = clamped;
        if persist {
            self.save_settings_patch(
                json!({ "general": { "backgroundBlur": clamped } }),
                cx,
            );
            self.refresh_background_render_image(0, true, cx);
            cx.notify();
        } else if changed {
            // Pure in-memory blur (~2-4ms, zero disk I/O / PNG encode) for silky 60fps slider drag
            self.refresh_background_render_image(16, false, cx);
            cx.notify();
        }
    }

    /// Resolve a sanitized filename stored in settings strictly inside `<data_dir>/backgrounds/`.
    pub(super) fn resolve_stored_background_file(&self, filename: &str) -> Option<PathBuf> {
        let trimmed = filename.trim();
        if trimmed.is_empty()
            || trimmed.contains('/')
            || trimmed.contains('\\')
            || trimmed.contains("..")
            || !trimmed.ends_with(".png")
        {
            return None;
        }
        let dir = self.services.data_dir.join("backgrounds");
        let candidate = dir.join(trimmed);
        if candidate.is_file() {
            Some(candidate)
        } else {
            None
        }
    }

    /// Download, validate, and sanitize the active subscription header background URL.
    pub fn ensure_backgrounds_cached(&mut self, cx: &mut Context<Self>) {
        if !self.background_enabled {
            return;
        }
        let Some(hdr_url) = self
            .active_profile()
            .and_then(|p| p.background.as_deref())
            .map(str::trim)
            .filter(|u| !u.is_empty())
            .map(String::from)
        else {
            self.ensure_background_blur_ready(0, cx);
            return;
        };
        if self.profile_background_paths.contains_key(&hdr_url)
            || self.background_cache_inflight.contains(&hdr_url)
            || validate_background_url(&hdr_url).is_err()
        {
            self.ensure_background_blur_ready(0, cx);
            return;
        }
        let bg_dir = self.services.data_dir.join("backgrounds");
        let cached = background_url_cache_path(&hdr_url, &bg_dir);
        if cached.is_file() {
            self.insert_profile_background_path(hdr_url, cached);
            self.ensure_background_blur_ready(0, cx);
            return;
        }
        self.ensure_background_blur_ready(0, cx);
        self.background_cache_inflight.insert(hdr_url.clone());

        let fallback_proxy = self.local_proxy_url();
        let url_dl = hdr_url.clone();
        self.spawn_tokio_default(
            cx,
            move |_| async move {
                download_and_sanitize_background(&url_dl, &bg_dir, fallback_proxy.as_deref())
                    .await
                    .ok()
            },
            move |res, s, cx| {
                s.background_cache_inflight.remove(&hdr_url);
                if let Some(path) = res {
                    s.insert_profile_background_path(hdr_url, path);
                    s.ensure_background_blur_ready(0, cx);
                    cx.notify();
                }
            },
        );
    }

    pub fn pick_custom_background_file(&mut self, cx: &mut Context<Self>) {
        if self.background_loading {
            return;
        }
        let open_gen = self.modal_open_gen;
        let bg_dir = self.services.data_dir.join("backgrounds");
        let filter_images = cx.t("networksettings", "fileFilterImages");
        if !self.spawn_dialog_task(
            cx,
            move |services| async move {
                let Some(handle) = rfd::AsyncFileDialog::new()
                    .add_filter(&filter_images, &["png", "jpg", "jpeg", "webp"])
                    .pick_file()
                    .await
                else {
                    return Ok(None);
                };
                let path = handle.path().to_path_buf();
                let prepared = services
                    .tokio
                    .spawn_blocking(move || prepare_local_background_crop(&path, &bg_dir))
                    .await
                    .map_err(|e| anyhow::anyhow!(e))??;
                Ok(Some(prepared))
            },
            move |res, s, _| {
                s.background_loading = false;
                if let Some(prepared) = res.flatten() {
                    // Discard if user navigated away from Settings while the OS file picker was open
                    // so an unmounted SettingsPageView never leaves an invisible modal locking the UI.
                    if s.modal_open_gen != open_gen || !s.active_tab.is_settings_family() {
                        let _ = std::fs::remove_file(prepared.preview_path);
                    } else if let Some(old) = s.bg_crop_session.replace(prepared) {
                        let _ = std::fs::remove_file(old.preview_path);
                    }
                }
            },
        ) {
            return;
        }
        self.background_loading = true;
        cx.notify();
    }

    pub fn cancel_background_crop(&mut self, cx: &mut Context<Self>) {
        if let Some(session) = self.bg_crop_session.take() {
            let _ = std::fs::remove_file(session.preview_path);
            cx.notify();
        }
    }

    pub fn apply_cropped_background(
        &mut self,
        crop: Option<BackgroundCropRect>,
        cx: &mut Context<Self>,
    ) {
        if self.background_loading {
            return;
        }
        let Some(session) = self.bg_crop_session.take() else {
            return;
        };
        self.background_loading = true;
        cx.notify();
        let bg_dir = self.services.data_dir.join("backgrounds");
        let source_path = session.source_path;
        let preview_path = session.preview_path;
        self.spawn_tokio_blocking_ok(
            cx,
            move |_| -> anyhow::Result<PathBuf> {
                let _ = std::fs::remove_file(&preview_path);
                import_local_background_file_cropped(&source_path, crop, &bg_dir)
            },
            |res, s, cx| {
                s.background_loading = false;
                if let Some(path) = res {
                    let fname = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("")
                        .to_string();
                    s.custom_background_path = Some(path);
                    s.ensure_background_blur_ready(0, cx);
                    s.save_settings_patch(
                        json!({
                            "general": {
                                "customBackgroundPath": fname
                            }
                        }),
                        cx,
                    );
                    s.push_toast(
                        cx.t("networksettings", "backgroundUpdated"),
                        ToastKind::Success,
                        cx,
                    );
                }
                cx.notify();
            },
        );
    }

    pub fn clear_custom_background(&mut self, cx: &mut Context<Self>) {
        self.custom_background_path = None;
        self.save_settings_patch(
            json!({
                "general": {
                    "customBackgroundPath": ""
                }
            }),
            cx,
        );
        self.ensure_backgrounds_cached(cx);
        self.ensure_background_blur_ready(0, cx);
        cx.notify();
    }

    pub fn set_background_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.background_enabled = enabled;
        self.save_settings_patch(
            json!({ "general": { "backgroundEnabled": enabled } }),
            cx,
        );
        if enabled {
            self.ensure_backgrounds_cached(cx);
            self.ensure_background_blur_ready(0, cx);
        } else {
            self.bg_blur_gen = self.bg_blur_gen.wrapping_add(1);
            self.clear_active_background_image(cx);
            clear_background_memory_cache();
        }
        cx.notify();
    }
}
