//! Background image decoding, blur rendering, cropping, and disk/memory cache management.

use super::{AppState, ToastKind};
use crate::i18n::ActiveI18n;
use gpui::Context;
use qzyrium_core::background::{
    BackgroundCropRect, MAX_BACKGROUND_BLUR, PreparedBackgroundCrop, background_url_cache_path,
    clear_background_memory_cache, download_and_sanitize_background,
    import_local_background_file_cropped, prepare_local_background_crop, render_background_bgra,
    validate_background_url,
};
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;

impl AppState {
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
        let Some(base) = self.effective_base_background() else {
            self.bg_blur_gen = self.bg_blur_gen.wrapping_add(1);
            if self.active_background_image.is_some() || self.active_background_key.is_some() {
                self.active_background_image = None;
                self.active_background_key = None;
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
                    if s.bg_blur_gen != my_gen
                        || s.effective_base_background().as_ref() != Some(&base)
                    {
                        return;
                    }
                    s.active_background_image = Some(render_img);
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
            return;
        };
        if self.profile_background_paths.contains_key(&hdr_url)
            || validate_background_url(&hdr_url).is_err()
        {
            return;
        }
        let bg_dir = self.services.data_dir.join("backgrounds");
        let cached = background_url_cache_path(&hdr_url, &bg_dir);
        if cached.is_file() {
            self.profile_background_paths.insert(hdr_url, cached);
            self.ensure_background_blur_ready(0, cx);
            return;
        }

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
                if let Some(path) = res {
                    s.profile_background_paths.insert(hdr_url, path);
                    s.ensure_background_blur_ready(0, cx);
                    cx.notify();
                }
            },
        );
    }

    pub fn pick_custom_background_file(&mut self, cx: &mut Context<Self>) {
        if self.file_dialog_open || self.background_loading {
            return;
        }
        self.file_dialog_open = true;
        self.background_loading = true;
        let open_gen = self.modal_open_gen;
        cx.notify();
        let bg_dir = self.services.data_dir.join("backgrounds");
        self.spawn_tokio_blocking_ok(
            cx,
            move |_| -> anyhow::Result<Option<PreparedBackgroundCrop>> {
                let Some(path) = rfd::FileDialog::new()
                    .add_filter("Images (PNG, JPEG, WebP)", &["png", "jpg", "jpeg", "webp"])
                    .pick_file()
                else {
                    return Ok(None);
                };
                let prepared = prepare_local_background_crop(&path, &bg_dir)?;
                Ok(Some(prepared))
            },
            move |res, s, cx| {
                s.file_dialog_open = false;
                s.background_loading = false;
                if let Some(prepared) = res.flatten() {
                    // Discard if user navigated away from Settings while the OS file picker was open
                    // so an unmounted SettingsPageView never leaves an invisible modal locking the UI.
                    let on_settings = matches!(
                        s.active_tab,
                        super::NavTab::Settings
                            | super::NavTab::SysProxy
                            | super::NavTab::Tun
                            | super::NavTab::Mihomo
                    );
                    if s.modal_open_gen != open_gen || !on_settings {
                        let _ = std::fs::remove_file(prepared.preview_path);
                    } else if let Some(old) = s.bg_crop_session.replace(prepared) {
                        let _ = std::fs::remove_file(old.preview_path);
                    }
                }
                cx.notify();
            },
        );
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
            self.active_background_image = None;
            self.active_background_key = None;
            clear_background_memory_cache();
        }
        cx.notify();
    }
}
