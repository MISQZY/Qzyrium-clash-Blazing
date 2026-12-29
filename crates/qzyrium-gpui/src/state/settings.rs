//! Settings persistence, appearance/themes, custom localizations, backup/restore, diagnostics, and config preview.

use super::{AppState, CoreState, SidebarPosition, ToastKind};
use crate::i18n::{ActiveI18n, I18n};
use crate::theme::{CustomThemePack, QzyriumPalette};
use gpui::{BorrowAppContext, Context, Window};
use qzyrium_core::background::MAX_BACKGROUND_BLUR;
use qzyrium_core::backup::{
    export_backup_json_with_password, export_diagnostics_zip,
    import_backup_json_with_password_owned, redact_yaml_secrets,
};
use qzyrium_core::{
    ActiveConfigBuilder, CustomLocalizationPack, CustomLocalizationStore, LogMessage, LogSource,
    ProfileItem, ThemeStore, VpnMode,
};
use serde_json::{json, Value};
use std::path::PathBuf;

pub(super) async fn write_settings_via_queue(
    tx: &super::SettingsWriteTx,
    patch: Value,
) -> anyhow::Result<(u64, Value)> {
    let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
    if tx
        .send(super::SettingsWriteCmd::Patch {
            patch,
            reply: reply_tx,
        })
        .is_err()
    {
        anyhow::bail!("Settings writer channel closed");
    }
    reply_rx
        .await
        .map_err(|_| anyhow::anyhow!("Settings writer task cancelled"))?
}

impl AppState {
    pub(super) fn apply_persisted_settings(&mut self, seq: u64, mut value: Value) {
        if seq > self.settings_applied_gen {
            self.settings_applied_gen = seq;
            // Preserve optimistic `selectedGroupProxies` for any group currently switching.
            if !self.proxy_select_inflight.is_empty() {
                if let (Some(incoming), Some(current)) = (
                    value["selectedGroupProxies"].as_object_mut(),
                    self.settings["selectedGroupProxies"].as_object(),
                ) {
                    for group in self.proxy_select_inflight.keys() {
                        match current.get(group) {
                            Some(opt_val) => {
                                incoming.insert(group.clone(), opt_val.clone());
                            }
                            None => {
                                incoming.remove(group);
                            }
                        }
                    }
                }
            }
            self.settings = value;
            if !self.traffic_chart_allowed() {
                self.clear_traffic_history();
            }
            self.refresh_effective_core();
            self.refresh_service_check_targets();
        }
    }

    pub(crate) fn sync_auto_start(
        &mut self,
        enabled: bool,
        as_admin: bool,
        silent: bool,
        cx: &mut Context<Self>,
    ) {
        self.spawn_tokio_blocking(
            cx,
            move |services| services.hooks.set_auto_start(enabled, as_admin, silent),
            |res, s, cx| {
                if let Err(err) = res {
                    let raw = err.to_string();
                    if crate::error_i18n::is_admin_required_error(&raw) {
                        let title = cx.t("app", "adminPrivilegesRequired");
                        s.push_rich_toast(Some(title), raw, None, true, ToastKind::Warning, cx);
                    } else {
                        s.push_toast(raw, ToastKind::Warning, cx);
                    }
                }
            },
        );
    }

    pub fn reload_custom_themes(&mut self) {
        self.custom_themes = ThemeStore::new(&self.services.data_dir)
            .load_all()
            .into_iter()
            .map(CustomThemePack::from)
            .collect();
    }

    pub fn reload_custom_localizations(&mut self) {
        self.custom_localizations =
            CustomLocalizationStore::new(&self.services.data_dir).load_all();
    }

    pub fn apply_settings_snapshot(
        &mut self,
        settings: &Value,
        appearance: gpui::WindowAppearance,
        cx: &mut Context<Self>,
    ) {
        let seq = self
            .settings_write_seq
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            + 1;
        self.settings_applied_gen = seq;
        self.settings_mutation_gen = self.settings_mutation_gen.wrapping_add(1);
        self.settings = settings.clone();
        self.mode = VpnMode::from_str_loose(settings["kernel"]["mode"].as_str().unwrap_or("rule"));
        self.tun_enabled = settings["kernel"]["tun"]["enable"]
            .as_bool()
            .unwrap_or(false);
        self.sys_proxy_enabled = settings["sysProxy"]["enable"].as_bool().unwrap_or(false);
        self.sidebar_position = SidebarPosition::from_setting(
            settings["general"]["sidebarPosition"]
                .as_str()
                .unwrap_or("left"),
        );
        self.sidebar_open = !settings["general"]["sidebarCollapsed"]
            .as_bool()
            .unwrap_or(false);
        self.lite_dashboard = settings["general"]["liteDashboard"]
            .as_bool()
            .unwrap_or(false);
        self.globe_twinkle = settings["general"]["globeTwinkle"]
            .as_bool()
            .unwrap_or(true);
        self.seasonal_themes = settings["general"]["seasonalThemes"]
            .as_bool()
            .unwrap_or(true);
        self.dismissed_seasonal_greetings = settings["general"]["dismissedSeasonalGreetings"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        if !self.traffic_chart_allowed() {
            self.clear_traffic_history();
        }
        self.only_vpn_traffic = settings["general"]["onlyVpnTraffic"]
            .as_bool()
            .unwrap_or(true);
        self.background_enabled = settings["general"]["backgroundEnabled"]
            .as_bool()
            .unwrap_or(true);
        self.background_blur = (settings["general"]["backgroundBlur"].as_u64().unwrap_or(0) as u32)
            .min(MAX_BACKGROUND_BLUR);
        self.custom_background_path = settings["general"]["customBackgroundPath"]
            .as_str()
            .and_then(|f| self.resolve_stored_background_file(f));
        self.ensure_backgrounds_cached(cx);
        self.ensure_background_blur_ready(0, cx);
        self.profiles_ui.view_mode = settings["general"]["profilesViewMode"]
            .as_str()
            .unwrap_or("list")
            .to_string();
        self.log_source = if settings["general"]["logsSource"].as_str() == Some("app") {
            LogSource::App
        } else {
            LogSource::Mihomo
        };
        self.log_level_filter = settings["general"]["logsLevel"]
            .as_str()
            .unwrap_or("all")
            .to_string();
        self.log_auto_scroll = settings["general"]["logsAutoScroll"]
            .as_bool()
            .unwrap_or(true);
        self.proxies_ui.pinned_nodes = settings["general"]["pinnedProxies"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::trim))
                    .filter(|s| !s.is_empty() && s.chars().count() <= 256)
                    .take(256)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();

        // Update effective core summary & cached service check targets without re-parsing YAML
        self.refresh_effective_core();
        self.refresh_service_check_targets();

        // Apply language + custom localization overrides
        let lang = settings["general"]["language"].as_str().unwrap_or("ru");
        let custom_loc_id = settings["general"]["customLocalization"].as_str();
        let custom_overrides = custom_loc_id
            .and_then(|id| {
                self.custom_localizations
                    .iter()
                    .find(|pack| pack.id == id)
                    .map(|pack| pack.overrides.clone())
            })
            .unwrap_or_default();

        cx.update_global::<I18n, _>(|i18n, _| {
            i18n.set_locale(lang);
            i18n.set_custom_overrides(custom_overrides);
        });
        self.localization_gen = self.localization_gen.wrapping_add(1);

        let theme_pref = settings["general"]["theme"].as_str().unwrap_or("dark");
        let palette = QzyriumPalette::resolve_with_seasonal(
            theme_pref,
            appearance,
            &self.custom_themes,
            self.seasonal_themes,
        );
        palette.apply(cx);
    }

    pub fn is_seasonal_greeting_dismissed(&self, spec: &qzyrium_core::SeasonalThemeSpec) -> bool {
        if self.dismissed_seasonal_greetings.is_empty() {
            return false;
        }
        self.dismissed_seasonal_greetings
            .contains(&spec.current_dismiss_key())
    }

    pub fn dismiss_seasonal_greeting(&mut self, key: String, cx: &mut Context<Self>) {
        if !self.dismissed_seasonal_greetings.insert(key) {
            return;
        }
        let mut list: Vec<String> = self.dismissed_seasonal_greetings.iter().cloned().collect();
        list.sort();
        if list.len() > 16 {
            let drain = list.len() - 16;
            list.drain(0..drain);
            self.dismissed_seasonal_greetings = list.iter().cloned().collect();
        }
        self.save_settings_patch(
            json!({ "general": { "dismissedSeasonalGreetings": list } }),
            cx,
        );
        cx.notify();
    }

    pub fn on_system_appearance_changed(&mut self, window: &Window, cx: &mut Context<Self>) {
        let theme_pref = self.settings["general"]["theme"].as_str().unwrap_or("dark");
        if theme_pref == "system" {
            let palette = QzyriumPalette::resolve_with_seasonal(
                "system",
                window.appearance(),
                &self.custom_themes,
                self.seasonal_themes,
            );
            palette.apply(cx);
            cx.notify();
        }
    }

    pub fn save_settings_patch(&mut self, patch: Value, cx: &mut Context<Self>) {
        self.save_settings_patch_then(patch, cx, |_, _, _| {});
    }

    pub fn save_settings_with_toast(&mut self, patch: Value, cx: &mut Context<Self>) {
        self.save_settings_patch_then(patch, cx, |saved, s, cx| {
            if saved {
                s.push_toast(
                    cx.t("networksettings", "changesSaved"),
                    ToastKind::Success,
                    cx,
                );
            }
        });
    }

    pub fn persist_startup_settings(
        &mut self,
        enabled: bool,
        as_admin: bool,
        silent: bool,
        cx: &mut Context<Self>,
    ) {
        let general = &self.settings["general"];
        let previous = (
            general["autoStart"].as_bool().unwrap_or(false),
            general["autoStartAsAdmin"].as_bool().unwrap_or(false),
            general["silentStart"].as_bool().unwrap_or(false),
        );
        let update_registration = previous.0 || enabled;
        let patch = json!({
            "general": {
                "autoStart": enabled,
                "autoStartAsAdmin": as_admin,
                "silentStart": silent
            }
        });
        if !update_registration {
            self.save_settings_patch(patch, cx);
            return;
        }
        self.spawn_tokio_blocking(
            cx,
            move |services| services.hooks.set_auto_start(enabled, as_admin, silent),
            move |res, s, cx| {
                if let Err(err) = res {
                    let raw = err.to_string();
                    if crate::error_i18n::is_admin_required_error(&raw) {
                        let title = cx.t("app", "adminPrivilegesRequired");
                        s.push_rich_toast(Some(title), raw, None, true, ToastKind::Warning, cx);
                    } else {
                        s.push_toast(raw, ToastKind::Error, cx);
                    }
                    return;
                }
                s.save_settings_patch_then(patch, cx, move |saved, s, cx| {
                    if !saved {
                        s.spawn_tokio_blocking_ok(
                            cx,
                            move |services| {
                                services
                                    .hooks
                                    .set_auto_start(previous.0, previous.1, previous.2)
                            },
                            |_, _, _| {},
                        );
                    }
                });
            },
        );
    }

    pub fn disable_sys_proxy_now(&mut self, cx: &mut Context<Self>) {
        self.spawn_tokio_ok(
            cx,
            |services| async move { services.hooks.set_sys_proxy(false).await },
            |_, _, _| {},
        );
    }

    pub(crate) fn save_settings_patch_then(
        &mut self,
        patch: Value,
        cx: &mut Context<Self>,
        done: impl FnOnce(bool, &mut Self, &mut Context<Self>) + 'static,
    ) {
        self.settings_mutation_gen = self.settings_mutation_gen.wrapping_add(1);
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        // Enqueue synchronously on the UI thread so disk writes strictly preserve call order (FIFO).
        let enqueued = self
            .settings_write_tx
            .send(super::SettingsWriteCmd::Patch {
                patch,
                reply: reply_tx,
            })
            .is_ok();
        self.spawn_tokio_ok(
            cx,
            move |_| async move {
                if !enqueued {
                    anyhow::bail!("Settings writer channel closed");
                }
                reply_rx
                    .await
                    .map_err(|_| anyhow::anyhow!("Settings writer task cancelled"))?
            },
            move |res, s, cx| {
                let saved = res.is_some();
                if let Some((seq, v)) = res {
                    s.apply_persisted_settings(seq, v);
                }
                done(saved, s, cx);
                cx.notify();
            },
        );
    }

    pub fn open_config_preview(&mut self, cx: &mut Context<Self>) {
        self.modal_open_gen = self.modal_open_gen.wrapping_add(1);
        let gen = self.modal_open_gen;
        let synthesis_err_tpl = cx.t("networksettings", "yamlSynthesisError");
        self.spawn_tokio(
            cx,
            move |services| async move {
                let s = services.settings.get_value().await;
                let (profile, raw) = services.profiles.get_active_profile_with_content().await?;
                let rendered = ActiveConfigBuilder::from_settings(s)
                    .render_with_rules(&raw, &profile.custom_rules)
                    .map(|yaml| redact_yaml_secrets(&yaml))
                    .unwrap_or_else(|e| synthesis_err_tpl.replace("{error}", &e.to_string()));
                Ok((redact_yaml_secrets(&raw), rendered))
            },
            move |res, s, cx| {
                if s.modal_open_gen != gen || !s.active_tab.is_settings_family() {
                    return;
                }
                match res {
                    Ok((raw, rendered)) => {
                        s.closing_dialog = None;
                        s.config_preview_raw = raw;
                        s.config_preview_yaml = rendered.into();
                        s.config_preview_diff = false;
                        s.config_preview_open = true;
                    }
                    Err(e) => {
                        s.push_toast(e.to_string(), ToastKind::Error, cx);
                    }
                }
                cx.notify();
            },
        );
    }

    pub fn export_backup(&mut self, cx: &mut Context<Self>) {
        self.export_backup_with_password(None, cx);
    }

    pub fn export_backup_with_password(
        &mut self,
        password: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let pw_opt = password.filter(|p| !p.is_empty());
        let is_encrypted = pw_opt.is_some();
        let filter_backup = cx.t("networksettings", "fileFilterBackup");
        self.spawn_dialog_task(
            cx,
            move |services| async move {
                let default_name = if is_encrypted {
                    "qzyrium-backup-encrypted.json"
                } else {
                    "qzyrium-backup.json"
                };
                // Open the save dialog first so cancelling never wastes CPU encrypting up to 100 MiB.
                let Some(handle) = rfd::AsyncFileDialog::new()
                    .set_file_name(default_name)
                    .add_filter(&filter_backup, &["json"])
                    .save_file()
                    .await
                else {
                    return Ok(None);
                };
                let path = handle.path().to_path_buf();
                let tokio_rt = services.tokio.clone();
                tokio_rt
                    .spawn(async move {
                        let json = export_backup_json_with_password(
                            &services.settings,
                            &services.profiles,
                            &services.data_dir,
                            &services.app_version,
                            pw_opt.as_deref(),
                        )
                        .await?;
                        let write_path = path.clone();
                        tokio::task::spawn_blocking(move || {
                            qzyrium_core::atomic::write_atomic(&write_path, json.as_bytes(), false)
                        })
                        .await
                        .map_err(|e| anyhow::anyhow!(e))??;
                        Ok::<Option<PathBuf>, anyhow::Error>(Some(path))
                    })
                    .await
                    .map_err(|e| anyhow::anyhow!(e))?
            },
            move |res, s, cx| {
                if res.flatten().is_some() {
                    let msg = cx.t(
                        "networksettings",
                        if is_encrypted {
                            "encryptedBackupSaved"
                        } else {
                            "backupSaved"
                        },
                    );
                    s.push_toast(msg, ToastKind::Success, cx);
                }
            },
        );
    }

    pub fn import_backup(&mut self, appearance: gpui::WindowAppearance, cx: &mut Context<Self>) {
        self.import_backup_with_password(None, appearance, cx);
    }

    pub fn import_backup_with_password(
        &mut self,
        password: Option<String>,
        appearance: gpui::WindowAppearance,
        cx: &mut Context<Self>,
    ) {
        let pw_opt = password.filter(|p| !p.is_empty());
        let filter_backup = cx.t("networksettings", "fileFilterBackup");
        let write_tx = self.settings_write_tx.clone();
        self.spawn_dialog_task(
            cx,
            move |services| async move {
                const MAX_BACKUP_BYTES: u64 = 100 * 1024 * 1024;
                let Some(handle) = rfd::AsyncFileDialog::new()
                    .add_filter(&filter_backup, &["json"])
                    .pick_file()
                    .await
                else {
                    return Ok(None);
                };
                let path = handle.path().to_path_buf();
                let tokio_rt = services.tokio.clone();
                tokio_rt
                    .spawn(async move {
                        let raw = tokio::task::spawn_blocking(move || -> anyhow::Result<String> {
                            let len = std::fs::metadata(&path)?.len();
                            if len > MAX_BACKUP_BYTES {
                                anyhow::bail!("Backup file exceeds maximum allowed size (100 MiB)");
                            }
                            Ok(std::fs::read_to_string(&path)?)
                        })
                        .await
                        .map_err(|e| anyhow::anyhow!(e))??;
                        // Serialize backup import through `settings_write_tx` so earlier queued
                        // settings patches finish before import and cannot overwrite imported data.
                        let (done_tx, done_rx) = tokio::sync::oneshot::channel();
                        let queued = write_tx.send(super::SettingsWriteCmd::Exclusive(Box::pin(
                            async move {
                                let res = async {
                                    let archive = import_backup_json_with_password_owned(
                                        raw,
                                        pw_opt.as_deref(),
                                        &services.settings,
                                        &services.profiles,
                                        &services.data_dir,
                                    )
                                    .await?;
                                    let active = services.profiles.get_active_profile_id().await;
                                    let active_yaml = services
                                        .profiles
                                        .get_active_profile_content()
                                        .await
                                        .unwrap_or_default();
                                    Ok::<
                                        (Value, Vec<ProfileItem>, Option<String>, String),
                                        anyhow::Error,
                                    >((
                                        archive.settings,
                                        archive.profiles,
                                        active,
                                        active_yaml,
                                    ))
                                }
                                .await;
                                let _ = done_tx.send(res);
                            },
                        )));
                        if queued.is_err() {
                            anyhow::bail!("Settings writer channel closed");
                        }
                        let imported = done_rx
                            .await
                            .map_err(|_| anyhow::anyhow!("Settings writer task cancelled"))??;
                        Ok::<Option<(Value, Vec<ProfileItem>, Option<String>, String)>, anyhow::Error>(
                            Some(imported),
                        )
                    })
                    .await
                    .map_err(|e| anyhow::anyhow!(e))?
            },
            move |res, s, cx| {
                if let Some((settings, profs, active, active_yaml)) = res.flatten() {
                    let prev_auto = (
                        s.settings["general"]["autoStart"].as_bool().unwrap_or(false),
                        s.settings["general"]["autoStartAsAdmin"]
                            .as_bool()
                            .unwrap_or(false),
                        s.settings["general"]["silentStart"].as_bool().unwrap_or(false),
                    );
                    let prev_channel = crate::state::normalized_core_channel(&s.settings);
                    let next_channel = crate::state::normalized_core_channel(&settings);
                    let channel_changed = next_channel != prev_channel;

                    s.close_all_page_modals();
                    s.reload_custom_themes();
                    s.reload_custom_localizations();
                    s.apply_settings_snapshot(&settings, appearance, cx);
                    s.settings_snapshot_gen = s.settings_snapshot_gen.wrapping_add(1);
                    s.profiles_ui.items = profs;
                    s.profiles_ui.active_id = active;
                    s.profiles_version = s.profiles_version.wrapping_add(1);
                    if s.profiles_ui.active_id.is_none()
                        && matches!(s.core_status, CoreState::Running | CoreState::Starting)
                    {
                        s.set_active_profile_yaml(&active_yaml);
                        s.load_offline_proxies_from_yaml(&active_yaml);
                        s.stop_core_or_queue(cx);
                    } else if channel_changed {
                        // Do not fire a competing reload_core() with the old channel binary;
                        // switch_core_channel below handles the transition cleanly.
                        s.set_active_profile_yaml(&active_yaml);
                        s.load_offline_proxies_from_yaml(&active_yaml);
                    } else {
                        s.apply_active_profile_yaml(active_yaml, cx);
                    }
                    s.ensure_profile_logos_cached(cx);
                    s.ensure_backgrounds_cached(cx);
                    s.ensure_proxy_icons_and_emojis_cached(cx);

                    let next_auto = (
                        settings["general"]["autoStart"].as_bool().unwrap_or(false),
                        settings["general"]["autoStartAsAdmin"]
                            .as_bool()
                            .unwrap_or(false),
                        settings["general"]["silentStart"].as_bool().unwrap_or(false),
                    );
                    if next_auto != prev_auto && (prev_auto.0 || next_auto.0) {
                        s.sync_auto_start(next_auto.0, next_auto.1, next_auto.2, cx);
                    }

                    if channel_changed {
                        s.busy = true;
                        s.core_installing = true;
                        s.invalidate_core_update_check();
                        s.core_version_gen = s.core_version_gen.wrapping_add(1);
                        let version_gen = s.core_version_gen;
                        let ch_for_switch = next_channel.clone();
                        let prev_ch_restore = prev_channel.clone();
                        s.spawn_tokio(
                            cx,
                            move |services| async move {
                                match services.hooks.switch_core_channel(ch_for_switch).await {
                                    Ok(ver) => Ok((Ok(ver), true)),
                                    Err(err) => {
                                        let fallback_ver =
                                            services.hooks.get_core_binary_version().await;
                                        let still_running = services.hooks.is_core_running().await;
                                        Ok((Err((err, fallback_ver)), still_running))
                                    }
                                }
                            },
                            move |outer, s, cx| {
                                s.busy = false;
                                s.core_installing = false;
                                let Ok((res, still_running)) = outer else {
                                    s.drain_pending_reload(cx);
                                    cx.notify();
                                    return;
                                };
                                match res {
                                    Ok(ver) => {
                                        if s.core_version_gen == version_gen && !ver.is_empty() {
                                            s.core_version = ver;
                                        }
                                        s.refresh_running_core_state(cx);
                                    }
                                    Err((err, fallback_ver)) => {
                                        if s.core_version_gen == version_gen
                                            && !fallback_ver.is_empty()
                                        {
                                            s.core_version = fallback_ver;
                                        }
                                        if !still_running
                                            && s.core_status == CoreState::Running
                                        {
                                            s.core_status = CoreState::Stopped;
                                            s.reset_session_state(true, cx);
                                        }
                                        // Roll back persisted channel pointer so UI matches actual binary.
                                        s.settings["kernel"]["channel"] = json!(prev_ch_restore);
                                        s.save_settings_patch(
                                            json!({ "kernel": { "channel": prev_ch_restore } }),
                                            cx,
                                        );
                                        s.push_toast(err.to_string(), ToastKind::Warning, cx);
                                    }
                                }
                                s.drain_pending_reload(cx);
                                cx.notify();
                            },
                        );
                    }

                    let msg = cx.t("networksettings", "backupRestored");
                    s.push_toast(msg, ToastKind::Success, cx);
                }
            },
        );
    }

    pub fn export_diagnostics(&mut self, cx: &mut Context<Self>) {
        let settings = self.settings.clone();
        let core_ver = self.core_version.clone();
        let elevated = self.is_elevated;
        let mihomo_logs: Vec<LogMessage> = self.logs.iter().map(|msg| (**msg).clone()).collect();
        let app_logs: Vec<LogMessage> = self.app_logs.iter().map(|msg| (**msg).clone()).collect();
        let filter_zip = cx.t("networksettings", "fileFilterZip");

        self.spawn_dialog_task(
            cx,
            move |services| async move {
                let Some(handle) = rfd::AsyncFileDialog::new()
                    .set_file_name("qzyrium-diagnostics.zip")
                    .add_filter(&filter_zip, &["zip"])
                    .save_file()
                    .await
                else {
                    return Ok(None);
                };
                let path = handle.path().to_path_buf();
                let app_version = services.app_version.clone();
                services
                    .tokio
                    .spawn_blocking(move || {
                        export_diagnostics_zip(
                            &path,
                            &settings,
                            &app_version,
                            &core_ver,
                            elevated,
                            &mihomo_logs,
                            &app_logs,
                        )?;
                        Ok::<Option<PathBuf>, anyhow::Error>(Some(path))
                    })
                    .await
                    .map_err(|e| anyhow::anyhow!(e))?
            },
            |res, s, cx| {
                if res.flatten().is_some() {
                    let msg = cx.t("networksettings", "diagnosticsSaved");
                    s.push_toast(msg, ToastKind::Success, cx);
                }
            },
        );
    }

    pub fn import_custom_theme(
        &mut self,
        appearance: gpui::WindowAppearance,
        cx: &mut Context<Self>,
    ) {
        let data_dir = self.services.data_dir.clone();
        let title = cx.t("networksettings", "themeImportConflictTitle");
        let description = cx.t("networksettings", "themeImportConflictDescription");
        let replace = cx.t("networksettings", "themeImportReplace");
        let copy = cx.t("networksettings", "themeImportCopy");
        let copy_name = cx.t("networksettings", "themeCopyName");
        let cancel = cx.t("networksettings", "cancel");
        let filter_theme = cx.t("networksettings", "fileFilterThemeJson");
        self.spawn_dialog_task(
            cx,
            move |services| async move {
                const MAX_THEME_BYTES: u64 = 256 * 1024;
                let Some(handle) = rfd::AsyncFileDialog::new()
                    .add_filter(&filter_theme, &["json"])
                    .pick_file()
                    .await
                else {
                    return Ok(None);
                };
                let path = handle.path().to_path_buf();
                let load_dir = data_dir.clone();
                let (mut pack, existing) = services
                    .tokio
                    .spawn_blocking(
                        move || -> anyhow::Result<(
                            qzyrium_core::CustomThemePack,
                            Option<(String, String)>,
                        )> {
                            let len = std::fs::metadata(&path)?.len();
                            if len > MAX_THEME_BYTES {
                                anyhow::bail!(
                                    "Theme file exceeds maximum allowed size (256 KiB)"
                                );
                            }
                            let raw = std::fs::read_to_string(&path)?;
                            let store = ThemeStore::new(&load_dir);
                            let pack: qzyrium_core::CustomThemePack = serde_json::from_str(&raw)?;
                            ThemeStore::validate(&pack)?;
                            let existing = store
                                .load_all()
                                .into_iter()
                                .find(|t| t.id.eq_ignore_ascii_case(&pack.id))
                                .map(|t| (t.id, t.name));
                            Ok((pack, existing))
                        },
                    )
                    .await
                    .map_err(|e| anyhow::anyhow!(e))??;

                if let Some((existing_id, existing_name)) = existing {
                    use rfd::{AsyncMessageDialog, MessageButtons, MessageDialogResult};
                    let choice = AsyncMessageDialog::new()
                        .set_title(title)
                        .set_description(description.replace("{name}", &existing_name))
                        .set_buttons(MessageButtons::YesNoCancelCustom(
                            replace.clone(),
                            copy.clone(),
                            cancel,
                        ))
                        .show()
                        .await;
                    if choice == MessageDialogResult::Custom(copy)
                        || choice == MessageDialogResult::No
                    {
                        pack.id = uuid::Uuid::new_v4().to_string();
                        pack.name = copy_name
                            .replace("{name}", &pack.name.chars().take(64).collect::<String>());
                    } else if choice == MessageDialogResult::Custom(replace)
                        || choice == MessageDialogResult::Yes
                    {
                        pack.id = existing_id;
                    } else {
                        return Ok(None);
                    }
                }
                services
                    .tokio
                    .spawn_blocking(move || -> anyhow::Result<qzyrium_core::CustomThemePack> {
                        ThemeStore::new(&data_dir).save(&pack)?;
                        Ok(pack)
                    })
                    .await
                    .map_err(|e| anyhow::anyhow!(e))?
                    .map(Some)
            },
            move |res, s, cx| {
                if let Some(pack) = res.flatten() {
                    s.reload_custom_themes();
                    if s.settings["general"]["theme"].as_str() == Some(&pack.id) {
                        QzyriumPalette::resolve_with_seasonal(
                            &pack.id,
                            appearance,
                            &s.custom_themes,
                            s.seasonal_themes,
                        )
                        .apply(cx);
                    }
                    let msg =
                        cx.t_args("networksettings", "themeImported", &[("name", &pack.name)]);
                    s.push_toast(msg, ToastKind::Success, cx);
                }
            },
        );
    }

    pub fn delete_custom_theme(
        &mut self,
        id: String,
        appearance: gpui::WindowAppearance,
        cx: &mut Context<Self>,
    ) {
        if let Err(e) = ThemeStore::new(&self.services.data_dir).delete(&id) {
            self.push_toast(e.to_string(), ToastKind::Error, cx);
            return;
        }
        self.reload_custom_themes();
        if self.settings["general"]["theme"].as_str() == Some(id.as_str()) {
            let palette = QzyriumPalette::resolve_with_seasonal(
                "dark",
                appearance,
                &self.custom_themes,
                self.seasonal_themes,
            );
            palette.apply(cx);
            self.save_settings_patch(json!({ "general": { "theme": "dark" } }), cx);
        }
        let msg = cx.t("networksettings", "themeDeleted");
        self.push_toast(msg, ToastKind::Info, cx);
        cx.notify();
    }

    fn save_example_json(
        &mut self,
        file_name: &'static str,
        filter_name: String,
        build_sample: impl FnOnce() -> String + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        self.spawn_dialog_task(
            cx,
            move |services| async move {
                let Some(handle) = rfd::AsyncFileDialog::new()
                    .set_file_name(file_name)
                    .add_filter(&filter_name, &["json"])
                    .save_file()
                    .await
                else {
                    return Ok(None);
                };
                let path = handle.path().to_path_buf();
                services
                    .tokio
                    .spawn_blocking(move || {
                        let sample = build_sample();
                        qzyrium_core::atomic::write_atomic(&path, sample.as_bytes(), false)?;
                        Ok::<Option<PathBuf>, anyhow::Error>(Some(path))
                    })
                    .await
                    .map_err(|e| anyhow::anyhow!(e))?
            },
            |res, s, cx| {
                if let Some(p) = res.flatten() {
                    let path_s = p.display().to_string();
                    let msg = cx.t_args("networksettings", "exampleSaved", &[("path", &path_s)]);
                    s.push_toast(msg, ToastKind::Success, cx);
                }
            },
        );
    }

    pub fn download_theme_example(&mut self, cx: &mut Context<Self>) {
        let filter_theme = cx.t("networksettings", "fileFilterThemeJson");
        self.save_example_json(
            "qzyrium-theme-example.json",
            filter_theme,
            ThemeStore::sample_template_json,
            cx,
        );
    }

    pub fn import_custom_localization(
        &mut self,
        appearance: gpui::WindowAppearance,
        cx: &mut Context<Self>,
    ) {
        let data_dir = self.services.data_dir.clone();
        let filter_loc = cx.t("networksettings", "fileFilterLocalizationJson");
        self.spawn_dialog_task(
            cx,
            move |services| async move {
                const MAX_LOCALIZATION_BYTES: u64 = 2 * 1024 * 1024;
                let Some(handle) = rfd::AsyncFileDialog::new()
                    .add_filter(&filter_loc, &["json"])
                    .pick_file()
                    .await
                else {
                    return Ok(None);
                };
                let path = handle.path().to_path_buf();
                services
                    .tokio
                    .spawn_blocking(move || -> anyhow::Result<Option<CustomLocalizationPack>> {
                        let len = std::fs::metadata(&path)?.len();
                        if len > MAX_LOCALIZATION_BYTES {
                            anyhow::bail!("Localization file exceeds maximum allowed size (2 MiB)");
                        }
                        let raw = std::fs::read_to_string(&path)?;
                        let pack =
                            CustomLocalizationStore::new(&data_dir).import_from_json(&raw)?;
                        Ok(Some(pack))
                    })
                    .await
                    .map_err(|e| anyhow::anyhow!(e))?
            },
            move |res, s, cx| {
                if let Some(pack) = res.flatten() {
                    s.reload_custom_localizations();
                    if s.settings["general"]["customLocalization"].as_str() == Some(&pack.id) {
                        let mut next = s.settings.clone();
                        next["general"]["language"] = json!(pack.base_language);
                        s.apply_settings_snapshot(&next, appearance, cx);
                        s.save_settings_patch(
                            json!({ "general": { "language": pack.base_language } }),
                            cx,
                        );
                    }
                    let msg = cx.t_args(
                        "networksettings",
                        "localizationLoaded",
                        &[("name", &pack.name)],
                    );
                    s.push_toast(msg, ToastKind::Success, cx);
                }
            },
        );
    }

    pub fn delete_custom_localization(
        &mut self,
        id: String,
        appearance: gpui::WindowAppearance,
        cx: &mut Context<Self>,
    ) {
        if let Err(e) = CustomLocalizationStore::new(&self.services.data_dir).delete(&id) {
            self.push_toast(e.to_string(), ToastKind::Error, cx);
            return;
        }
        self.reload_custom_localizations();
        if self.settings["general"]["customLocalization"].as_str() == Some(id.as_str()) {
            let mut next = self.settings.clone();
            next["general"]["customLocalization"] = Value::Null;
            self.apply_settings_snapshot(&next, appearance, cx);
            self.save_settings_patch(json!({ "general": { "customLocalization": null } }), cx);
        }
        let msg = cx.t("networksettings", "localizationRemoved");
        self.push_toast(msg, ToastKind::Info, cx);
        cx.notify();
    }

    pub fn download_localization_example(&mut self, cx: &mut Context<Self>) {
        let language = self.settings["general"]["language"]
            .as_str()
            .unwrap_or("en")
            .to_owned();
        let filter_loc = cx.t("networksettings", "fileFilterLocalizationJson");
        self.save_example_json(
            "qzyrium-localization-example.json",
            filter_loc,
            move || crate::i18n::localization_example(&language),
            cx,
        );
    }
}
