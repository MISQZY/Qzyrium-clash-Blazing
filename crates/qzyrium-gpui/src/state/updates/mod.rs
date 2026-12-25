//! Mihomo core updates & channels, GeoDB downloads, and shared download progress listener.

mod app_update;

use super::{AppState, ToastKind};
use crate::i18n::ActiveI18n;
use gpui::Context;
use qzyrium_core::geo::LocalGeoIp;
use qzyrium_core::updater::{
    check_core_release_for_source_with_proxy, download_geo_file_with_proxy,
    resolve_core_source_from_settings, DEFAULT_GEO_COUNTRY_URL, DEFAULT_GEO_GEOIP_URL,
    DEFAULT_GEO_GEOSITE_URL,
};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

pub fn normalized_core_channel(settings: &Value) -> String {
    let raw = settings["kernel"]["channel"].as_str().unwrap_or("stable");
    qzyrium_core::updater::CoreChannel::parse_lossy(raw)
        .as_str()
        .to_string()
}

/// Spawn a foreground GPUI task listening on a `tokio::sync::watch` progress channel
/// and return the thread-safe callback that pushes percentage updates into `on_progress`.
fn spawn_progress_listener(
    cx: &mut Context<AppState>,
    mut on_progress: impl FnMut(&mut AppState, u8, &mut Context<AppState>) + 'static,
) -> Arc<dyn Fn(u8) + Send + Sync> {
    let (prog_tx, mut prog_rx) = tokio::sync::watch::channel::<u8>(0);
    cx.spawn(async move |this, cx| {
        while prog_rx.changed().await.is_ok() {
            let pct = *prog_rx.borrow();
            if this.update(cx, |s, cx| on_progress(s, pct, cx)).is_err() {
                break;
            }
        }
    })
    .detach();
    Arc::new(move |pct| {
        let _ = prog_tx.send(pct);
    })
}

impl AppState {
    fn cancel_core_update_check(&mut self) {
        self.core_checking = false;
        self.core_check_gen = self.core_check_gen.wrapping_add(1);
    }

    pub fn invalidate_core_update_check(&mut self) {
        self.core_update_info = None;
        self.cancel_core_update_check();
    }

    pub fn download_geodata(&mut self, kind: &'static str, cx: &mut Context<Self>) {
        if !self.geodata_downloading.insert(kind.to_string()) {
            return;
        }
        let (url, filename) = match kind {
            "geoip" => (DEFAULT_GEO_COUNTRY_URL, "Country.mmdb"),
            "geoip-dat" => (DEFAULT_GEO_GEOIP_URL, "geoip.dat"),
            _ => (DEFAULT_GEO_GEOSITE_URL, "geosite.dat"),
        };
        let mirror = self.settings["kernel"]["coreDownloadMirror"]
            .as_str()
            .unwrap_or("")
            .to_string();
        let dest = self.services.data_dir.join("run").join(filename);
        let fallback_proxy = self.local_proxy_url();
        let dl_msg = cx.t_args("networksettings", "geoDownloading", &[("file", filename)]);
        self.push_toast(dl_msg, ToastKind::Info, cx);

        LocalGeoIp::clear_cache();
        self.spawn_tokio(
            cx,
            move |services| async move {
                let bytes =
                    download_geo_file_with_proxy(url, &mirror, &dest, fallback_proxy.as_deref())
                        .await?;
                let _ = services.hooks.sync_geodata_to_service().await;
                Ok(bytes)
            },
            move |res, s, cx| {
                s.geodata_downloading.remove(kind);
                s.geodata_version = s.geodata_version.wrapping_add(1);
                match res {
                    Ok(bytes) => {
                        LocalGeoIp::clear_cache();
                        s.recompute_globe_locations(cx);
                        let msg = cx.t_args(
                            "networksettings",
                            "geoUpdatedFile",
                            &[("file", filename), ("kb", &(bytes / 1024).to_string())],
                        );
                        s.push_toast(msg, ToastKind::Success, cx);
                    }
                    Err(e) => {
                        let localized = Self::localize_error(&e, cx);
                        let msg = format!(
                            "{} ({})",
                            cx.t("networksettings", "geoUpdateFailed"),
                            localized
                        );
                        s.push_toast(msg, ToastKind::Error, cx);
                    }
                }
                cx.notify();
            },
        );
    }

    pub fn check_for_core_updates(&mut self, cx: &mut Context<Self>) {
        if self.core_checking || self.core_installing || self.busy {
            return;
        }
        self.core_check_gen = self.core_check_gen.wrapping_add(1);
        let check_gen = self.core_check_gen;
        self.core_checking = true;
        cx.notify();

        let installed = self.core_version.clone();
        let settings_snapshot = self.settings.clone();
        let mirror = self.settings["kernel"]["coreDownloadMirror"]
            .as_str()
            .unwrap_or("")
            .to_string();
        let fallback_proxy = self.local_proxy_url();

        self.spawn_tokio_ok(
            cx,
            move |_| async move {
                let source = resolve_core_source_from_settings(&settings_snapshot, None)?;
                check_core_release_for_source_with_proxy(
                    &installed,
                    &source,
                    &mirror,
                    fallback_proxy.as_deref(),
                )
                .await
            },
            move |res, s, cx| {
                if s.core_check_gen != check_gen {
                    return;
                }
                s.core_checking = false;
                if let Some(info) = res {
                    let active_ch = normalized_core_channel(&s.settings);
                    if active_ch == "local" || !active_ch.eq_ignore_ascii_case(&info.channel) {
                        cx.notify();
                        return;
                    }
                    let avail = info.update_available;
                    let latest = info.latest_version.clone().unwrap_or_default();
                    s.core_update_info = Some(info);
                    if avail {
                        let msg = format!(
                            "{}: {}",
                            cx.t("networksettings", "coreUpdateAvailable"),
                            latest
                        );
                        s.push_toast(msg, ToastKind::Info, cx);
                    } else {
                        let msg = cx.t("networksettings", "coreIsUpToDate");
                        s.push_toast(msg, ToastKind::Success, cx);
                    }
                }
                cx.notify();
            },
        );
    }

    pub fn import_local_core_binary(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.core_installing {
            return;
        }
        #[cfg(windows)]
        let filter_exe = cx.t("networksettings", "fileFilterExecutable");
        if !self.spawn_dialog_task(
            cx,
            move |_| async move {
                #[allow(unused_mut)]
                let mut dlg = rfd::AsyncFileDialog::new();
                #[cfg(windows)]
                {
                    dlg = dlg.add_filter(&filter_exe, &["exe"]);
                }
                let picked = dlg.pick_file().await.map(|h| h.path().to_path_buf());
                Ok::<Option<PathBuf>, anyhow::Error>(picked)
            },
            |picked_res, s, cx| {
                let Some(Some(path)) = picked_res else {
                    return;
                };
                if s.busy || s.core_installing {
                    return;
                }
                s.busy = true;
                s.core_installing = true;
                s.invalidate_core_update_check();
                s.spawn_tokio(
                    cx,
                    move |services| async move {
                        let res = services.hooks.import_local_core_binary(path).await;
                        let still_running = if res.is_err() {
                            services.hooks.is_core_running().await
                        } else {
                            true
                        };
                        Ok::<_, anyhow::Error>((res, still_running))
                    },
                    |outer, s, cx| {
                        let Ok((res, still_running)) = outer else {
                            s.busy = false;
                            s.core_installing = false;
                            s.drain_pending_reload(cx);
                            cx.notify();
                            return;
                        };
                        if let Ok(new_ver) = res {
                            s.core_version_gen = s.core_version_gen.wrapping_add(1);
                            s.core_version = new_ver.clone();
                            s.core_update_info = None;
                            s.save_settings_patch_then(
                                json!({ "kernel": { "channel": "local" } }),
                                cx,
                                move |saved, s, cx| {
                                    s.busy = false;
                                    s.core_installing = false;
                                    s.refresh_running_core_state(cx);
                                    if saved {
                                        let msg = cx.t_args(
                                            "networksettings",
                                            "coreUpdated",
                                            &[("version", &new_ver)],
                                        );
                                        s.push_toast(msg, ToastKind::Success, cx);
                                    } else {
                                        let msg = format!(
                                            "{} ({})",
                                            cx.t_args(
                                                "networksettings",
                                                "coreUpdated",
                                                &[("version", &new_ver)],
                                            ),
                                            cx.t("networksettings", "coreLocalPersistFailed")
                                        );
                                        s.push_toast(msg, ToastKind::Warning, cx);
                                    }
                                    s.drain_pending_reload(cx);
                                    cx.notify();
                                },
                            );
                        } else {
                            if let Err(err) = res {
                                let localized = AppState::localize_error(&err, cx);
                                s.push_toast(localized, ToastKind::Error, cx);
                            }
                            if !still_running && s.core_status == crate::state::CoreState::Running {
                                s.core_status = crate::state::CoreState::Error;
                                s.clear_session(cx);
                            }
                            s.busy = false;
                            s.core_installing = false;
                            s.drain_pending_reload(cx);
                            cx.notify();
                        }
                    },
                );
            },
        ) {
            return;
        }
        cx.notify();
    }

    pub fn install_core_update(&mut self, cx: &mut Context<Self>) {
        let channel = normalized_core_channel(&self.settings);
        if channel == "local" {
            return;
        }
        let Some(url) = self
            .core_update_info
            .as_ref()
            .filter(|i| i.channel.eq_ignore_ascii_case(&channel))
            .and_then(|i| i.download_url.clone())
        else {
            return;
        };
        if self.busy || self.core_installing {
            return;
        }
        self.busy = true;
        self.core_installing = true;
        self.cancel_core_update_check();
        cx.notify();

        self.spawn_tokio(
            cx,
            move |services| async move {
                let res = services
                    .hooks
                    .install_core_binary_for_channel(url, channel)
                    .await;
                let still_running = if res.is_err() {
                    services.hooks.is_core_running().await
                } else {
                    true
                };
                Ok::<_, anyhow::Error>((res, still_running))
            },
            |outer, s, cx| {
                s.busy = false;
                s.core_installing = false;
                let Ok((res, still_running)) = outer else {
                    s.drain_pending_reload(cx);
                    cx.notify();
                    return;
                };
                match res {
                    Ok(new_ver) => {
                        s.core_version_gen = s.core_version_gen.wrapping_add(1);
                        s.core_version = new_ver.clone();
                        s.invalidate_core_update_check();
                        s.refresh_running_core_state(cx);
                        let msg =
                            cx.t_args("networksettings", "coreUpdated", &[("version", &new_ver)]);
                        s.push_toast(msg, ToastKind::Success, cx);
                    }
                    Err(err) => {
                        let localized = AppState::localize_error(&err, cx);
                        s.push_toast(localized, ToastKind::Error, cx);
                        if !still_running && s.core_status == crate::state::CoreState::Running {
                            s.core_status = crate::state::CoreState::Error;
                            s.clear_session(cx);
                        }
                    }
                }
                s.drain_pending_reload(cx);
                cx.notify();
            },
        );
    }

    pub fn switch_core_channel(&mut self, channel: String, cx: &mut Context<Self>) {
        if self.busy || self.core_installing {
            return;
        }
        let normalized = qzyrium_core::updater::CoreChannel::parse_lossy(&channel)
            .as_str()
            .to_string();
        let current_ch = normalized_core_channel(&self.settings);
        if current_ch == normalized && self.core_version != "not installed" {
            return;
        }
        self.busy = true;
        self.core_installing = true;
        self.invalidate_core_update_check();
        cx.notify();

        let ch_for_switch = normalized.clone();
        let ch_for_save = normalized.clone();
        // Switch and validate the binary FIRST; only persist `kernel.channel` if switching succeeded
        // (including `"not installed"`, which intentionally selects an uninstalled channel to download).
        self.spawn_tokio(
            cx,
            move |services| async move {
                match services.hooks.switch_core_channel(ch_for_switch).await {
                    Ok(ver) => Ok((Ok(ver), true)),
                    Err(e) => {
                        let still_running = services.hooks.is_core_running().await;
                        Ok((Err(e), still_running))
                    }
                }
            },
            move |outer, s, cx| {
                let (res, still_running) = match outer {
                    Ok(pair) => pair,
                    Err(e) => (Err(e), s.core_status == crate::state::CoreState::Running),
                };
                match res {
                    Ok(ver) => {
                        let is_missing = ver == "not installed";
                        if !ver.is_empty() {
                            s.core_version_gen = s.core_version_gen.wrapping_add(1);
                            s.core_version = ver;
                        }
                        s.save_settings_patch_then(
                            json!({ "kernel": { "channel": ch_for_save } }),
                            cx,
                            move |saved, s, cx| {
                                s.busy = false;
                                s.core_installing = false;
                                if !saved {
                                    s.push_toast(
                                        cx.t("networksettings", "coreChannelPersistFailed"),
                                        ToastKind::Warning,
                                        cx,
                                    );
                                } else if is_missing {
                                    let msg = cx.t("networksettings", "coreChannelNotInstalled");
                                    s.push_toast(msg, ToastKind::Info, cx);
                                }
                                if !is_missing {
                                    s.refresh_running_core_state(cx);
                                }
                                s.drain_pending_reload(cx);
                                cx.notify();
                            },
                        );
                    }
                    Err(e) => {
                        s.busy = false;
                        s.core_installing = false;
                        if !still_running && s.core_status == crate::state::CoreState::Running {
                            s.core_status = crate::state::CoreState::Stopped;
                            s.reset_session_state(true, cx);
                        }
                        s.push_toast(e.to_string(), ToastKind::Warning, cx);
                        s.drain_pending_reload(cx);
                        cx.notify();
                    }
                }
            },
        );
    }
}
