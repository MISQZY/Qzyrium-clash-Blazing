//! Settings persistence, appearance/themes, custom localizations, backup/restore, diagnostics, and config preview.

use super::{AppState, CoreState, NavTab, SidebarPosition, ToastKind, TunnelMode};
use crate::i18n::{ActiveI18n, I18n};
use crate::theme::{CustomThemePack, QzyriumPalette};
use gpui::{BorrowAppContext, Context, Window};
use qzyrium_core::background::MAX_BACKGROUND_BLUR;
use qzyrium_core::backup::{export_backup_json, export_diagnostics_zip, import_backup_json};
use qzyrium_core::{
    ActiveConfigBuilder, CustomLocalizationPack, CustomLocalizationStore, LogMessage, LogSource,
    ProfileItem, ThemeStore,
};
use serde_json::{Value, json};
use std::path::PathBuf;

impl AppState {
    pub fn reload_custom_themes(&mut self) {
        self.custom_themes = ThemeStore::new(&self.services.data_dir)
            .load_all()
            .into_iter()
            .map(CustomThemePack::from)
            .collect();
    }

    pub fn reload_custom_localizations(&mut self) {
        self.custom_localizations = CustomLocalizationStore::new(&self.services.data_dir).load_all();
    }

    pub fn apply_settings_snapshot(
        &mut self,
        settings: &Value,
        appearance: gpui::WindowAppearance,
        cx: &mut Context<Self>,
    ) {
        self.settings_save_gen = self.settings_save_gen.wrapping_add(1);
        self.settings_applied_gen = self.settings_save_gen;
        self.settings = settings.clone();
        self.mode = TunnelMode::from_setting(settings["kernel"]["mode"].as_str().unwrap_or("rule"));
        self.tun_enabled = settings["kernel"]["tun"]["enable"].as_bool().unwrap_or(false);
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
        self.only_vpn_traffic = settings["general"]["onlyVpnTraffic"]
            .as_bool()
            .unwrap_or(true);
        self.background_enabled = settings["general"]["backgroundEnabled"]
            .as_bool()
            .unwrap_or(true);
        self.background_blur = (settings["general"]["backgroundBlur"]
            .as_u64()
            .unwrap_or(0) as u32)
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

        // Update effective core summary & cached service check targets without re-parsing YAML
        self.effective_core = ActiveConfigBuilder::from_settings(settings.clone())
            .resolve_effective_core_from_header(
                self.cached_profile_header.mixed_port,
                self.cached_profile_header.log_level.as_deref(),
            );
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

        let theme_pref = settings["general"]["theme"].as_str().unwrap_or("dark");
        let palette = QzyriumPalette::resolve(theme_pref, appearance, &self.custom_themes);
        palette.apply(cx);
    }

    pub fn on_system_appearance_changed(&mut self, window: &Window, cx: &mut Context<Self>) {
        let theme_pref = self.settings["general"]["theme"]
            .as_str()
            .unwrap_or("dark");
        if theme_pref == "system" {
            let palette = QzyriumPalette::resolve("system", window.appearance(), &self.custom_themes);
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
                s.push_toast(cx.t("networksettings", "changesSaved"), ToastKind::Success, cx);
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
        self.settings_save_gen = self.settings_save_gen.wrapping_add(1);
        let gen = self.settings_save_gen;
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        // Enqueue synchronously on the UI thread so disk writes strictly preserve call order (FIFO).
        let enqueued = self.settings_write_tx.send((patch, reply_tx)).is_ok();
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
                if let Some(v) = res {
                    if gen > s.settings_applied_gen {
                        s.settings_applied_gen = gen;
                        s.settings = v.clone();
                        s.effective_core = ActiveConfigBuilder::from_settings(v)
                            .resolve_effective_core_from_header(
                                s.cached_profile_header.mixed_port,
                                s.cached_profile_header.log_level.as_deref(),
                            );
                        s.refresh_service_check_targets();
                    }
                }
                done(saved, s, cx);
                cx.notify();
            },
        );
    }

    pub fn open_config_preview(&mut self, cx: &mut Context<Self>) {
        self.modal_open_gen = self.modal_open_gen.wrapping_add(1);
        let gen = self.modal_open_gen;
        self.spawn_tokio(
            cx,
            |services| async move {
                let s = services.settings.get_value().await;
                let (profile, raw) = services.profiles.get_active_profile_with_content().await?;
                let rendered = ActiveConfigBuilder::from_settings(s)
                    .render_with_rules(&raw, &profile.custom_rules)
                    .unwrap_or_else(|e| format!("# Config synthesis error: {}", e));
                Ok((raw, rendered))
            },
            move |res, s, cx| {
                if s.modal_open_gen != gen
                    || !matches!(
                        s.active_tab,
                        NavTab::Settings | NavTab::SysProxy | NavTab::Tun | NavTab::Mihomo
                    )
                {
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
        if self.file_dialog_open {
            return;
        }
        self.file_dialog_open = true;
        self.spawn_tokio_ok(
            cx,
            |services| async move {
                let json = export_backup_json(
                    &services.settings,
                    &services.profiles,
                    &services.data_dir,
                    &services.app_version,
                )
                .await?;
                tokio::task::spawn_blocking(move || {
                    let chosen = rfd::FileDialog::new()
                        .set_file_name("qzyrium-backup.json")
                        .add_filter("Qzyrium Backup", &["json"])
                        .save_file();
                    if let Some(path) = chosen {
                        qzyrium_core::atomic::write_atomic(&path, json.as_bytes(), false)?;
                        Ok::<Option<PathBuf>, anyhow::Error>(Some(path))
                    } else {
                        Ok(None)
                    }
                })
                .await?
            },
            |res, s, cx| {
                s.file_dialog_open = false;
                if res.flatten().is_some() {
                    let msg = cx.t("networksettings", "backupSaved");
                    s.push_toast(msg, ToastKind::Success, cx);
                }
                cx.notify();
            },
        );
    }

    pub fn import_backup(&mut self, appearance: gpui::WindowAppearance, cx: &mut Context<Self>) {
        if self.file_dialog_open {
            return;
        }
        self.file_dialog_open = true;
        self.spawn_tokio_ok(
            cx,
            |services| async move {
                let picked = tokio::task::spawn_blocking(|| {
                    const MAX_BACKUP_BYTES: u64 = 100 * 1024 * 1024;
                    let Some(path) = rfd::FileDialog::new()
                        .add_filter("Qzyrium Backup", &["json"])
                        .pick_file()
                    else {
                        return Ok::<Option<String>, anyhow::Error>(None);
                    };
                    let len = std::fs::metadata(&path)?.len();
                    if len > MAX_BACKUP_BYTES {
                        anyhow::bail!("Backup file exceeds maximum allowed size (100 MiB)");
                    }
                    Ok(Some(std::fs::read_to_string(&path)?))
                })
                .await??;
                let Some(raw) = picked else {
                    return Ok(None);
                };
                let archive = import_backup_json(
                    &raw,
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
                Ok::<Option<(Value, Vec<ProfileItem>, Option<String>, String)>, anyhow::Error>(Some(
                    (archive.settings, archive.profiles, active, active_yaml),
                ))
            },
            move |res, s, cx| {
                s.file_dialog_open = false;
                if let Some((settings, profs, active, active_yaml)) = res.flatten() {
                    s.modal_open_gen = s.modal_open_gen.wrapping_add(1);
                    s.profiles_ui.info_dialog_id = None;
                    s.finish_close("file-editor-backdrop");
                    s.finish_close("prof-rule-ed-backdrop");
                    s.finish_close("diff-backdrop");
                    s.profiles_ui.delete_confirm_id = None;
                    s.connections_ui.selected_id = None;
                    s.connections_ui.selected_snapshot = None;
                    s.connections_ui.quick_rule_target = None;
                    s.reload_custom_themes();
                    s.reload_custom_localizations();
                    s.apply_settings_snapshot(&settings, appearance, cx);
                    s.settings_snapshot_gen = s.settings_snapshot_gen.wrapping_add(1);
                    s.profiles_ui.items = profs;
                    s.profiles_ui.active_id = active;
                    s.set_active_profile_yaml(&active_yaml);
                    if s.core_status != CoreState::Running {
                        s.load_offline_proxies_from_yaml(&active_yaml);
                    }
                    s.ensure_profile_logos_cached(cx);
                    s.ensure_backgrounds_cached(cx);
                    s.ensure_proxy_icons_and_emojis_cached(cx);
                    let msg = cx.t("networksettings", "backupRestored");
                    s.push_toast(msg, ToastKind::Success, cx);
                    s.reload_core_if_running(cx);
                }
                cx.notify();
            },
        );
    }

    pub fn export_diagnostics(&mut self, cx: &mut Context<Self>) {
        if self.file_dialog_open {
            return;
        }
        self.file_dialog_open = true;
        let settings = self.settings.clone();
        let core_ver = self.core_version.clone();
        let elevated = self.is_elevated;
        let mihomo_logs: Vec<LogMessage> = self.logs.iter().map(|msg| (**msg).clone()).collect();
        let app_logs: Vec<LogMessage> = self.app_logs.iter().map(|msg| (**msg).clone()).collect();

        self.spawn_tokio_blocking_ok(
            cx,
            move |services| {
                let chosen = rfd::FileDialog::new()
                    .set_file_name("qzyrium-diagnostics.zip")
                    .add_filter("ZIP Archive", &["zip"])
                    .save_file();
                let Some(path) = chosen else {
                    return Ok(None);
                };
                export_diagnostics_zip(
                    &path,
                    &settings,
                    &services.app_version,
                    &core_ver,
                    elevated,
                    &mihomo_logs,
                    &app_logs,
                )?;
                Ok(Some(path))
            },
            |res, s, cx| {
                s.file_dialog_open = false;
                if res.flatten().is_some() {
                    let msg = cx.t("networksettings", "diagnosticsSaved");
                    s.push_toast(msg, ToastKind::Success, cx);
                }
                cx.notify();
            },
        );
    }

    pub fn import_custom_theme(
        &mut self,
        appearance: gpui::WindowAppearance,
        cx: &mut Context<Self>,
    ) {
        if self.file_dialog_open {
            return;
        }
        self.file_dialog_open = true;
        let data_dir = self.services.data_dir.clone();
        let title = cx.t("networksettings", "themeImportConflictTitle");
        let description = cx.t("networksettings", "themeImportConflictDescription");
        let replace = cx.t("networksettings", "themeImportReplace");
        let copy = cx.t("networksettings", "themeImportCopy");
        let copy_name = cx.t("networksettings", "themeCopyName");
        let cancel = cx.t("networksettings", "cancel");
        self.spawn_tokio_blocking_ok(
            cx,
            move |_| {
                const MAX_THEME_BYTES: u64 = 256 * 1024;
                let Some(path) = rfd::FileDialog::new()
                    .add_filter("Theme JSON", &["json"])
                    .pick_file()
                else {
                    return Ok(None);
                };
                let len = std::fs::metadata(&path)?.len();
                if len > MAX_THEME_BYTES {
                    anyhow::bail!("Theme file exceeds maximum allowed size (256 KiB)");
                }
                let raw = std::fs::read_to_string(&path)?;
                let store = ThemeStore::new(&data_dir);
                let mut pack: qzyrium_core::CustomThemePack = serde_json::from_str(&raw)?;
                ThemeStore::validate(&pack)?;
                if let Some(existing) = store
                    .load_all()
                    .iter()
                    .find(|t| t.id.eq_ignore_ascii_case(&pack.id))
                {
                    use rfd::{MessageButtons, MessageDialog, MessageDialogResult};
                    let choice = MessageDialog::new()
                        .set_title(title)
                        .set_description(description.replace("{name}", &existing.name))
                        .set_buttons(MessageButtons::YesNoCancelCustom(
                            replace.clone(),
                            copy.clone(),
                            cancel,
                        ))
                        .show();
                    if choice == MessageDialogResult::Custom(copy)
                        || choice == MessageDialogResult::No
                    {
                        pack.id = uuid::Uuid::new_v4().to_string();
                        pack.name = copy_name
                            .replace("{name}", &pack.name.chars().take(64).collect::<String>());
                    } else if choice == MessageDialogResult::Custom(replace)
                        || choice == MessageDialogResult::Yes
                    {
                        pack.id = existing.id.clone();
                    } else {
                        return Ok(None);
                    }
                }
                store.save(&pack)?;
                Ok(Some(pack))
            },
            move |res, s, cx| {
                s.file_dialog_open = false;
                if let Some(pack) = res.flatten() {
                    s.reload_custom_themes();
                    if s.settings["general"]["theme"].as_str() == Some(&pack.id) {
                        QzyriumPalette::resolve(&pack.id, appearance, &s.custom_themes).apply(cx);
                    }
                    let msg =
                        cx.t_args("networksettings", "themeImported", &[("name", &pack.name)]);
                    s.push_toast(msg, ToastKind::Success, cx);
                }
                cx.notify();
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
            let palette = QzyriumPalette::resolve("dark", appearance, &self.custom_themes);
            palette.apply(cx);
            self.save_settings_patch(json!({ "general": { "theme": "dark" } }), cx);
        }
        let msg = cx.t("networksettings", "themeDeleted");
        self.push_toast(msg, ToastKind::Info, cx);
        cx.notify();
    }

    pub fn download_theme_example(&mut self, cx: &mut Context<Self>) {
        if self.file_dialog_open {
            return;
        }
        self.file_dialog_open = true;
        self.spawn_tokio_blocking_ok(
            cx,
            |_| {
                let Some(path) = rfd::FileDialog::new()
                    .set_file_name("qzyrium-theme-example.json")
                    .add_filter("Theme JSON", &["json"])
                    .save_file()
                else {
                    return Ok(None);
                };
                let sample = ThemeStore::sample_template_json();
                qzyrium_core::atomic::write_atomic(&path, sample.as_bytes(), false)?;
                Ok(Some(path))
            },
            |res, s, cx| {
                s.file_dialog_open = false;
                if let Some(p) = res.flatten() {
                    let path_s = p.display().to_string();
                    let msg = cx.t_args("networksettings", "exampleSaved", &[("path", &path_s)]);
                    s.push_toast(msg, ToastKind::Success, cx);
                }
                cx.notify();
            },
        );
    }

    pub fn import_custom_localization(
        &mut self,
        appearance: gpui::WindowAppearance,
        cx: &mut Context<Self>,
    ) {
        if self.file_dialog_open {
            return;
        }
        self.file_dialog_open = true;
        let data_dir = self.services.data_dir.clone();
        self.spawn_tokio_blocking_ok(
            cx,
            move |_| -> anyhow::Result<Option<CustomLocalizationPack>> {
                const MAX_LOCALIZATION_BYTES: u64 = 2 * 1024 * 1024;
                let Some(path) = rfd::FileDialog::new()
                    .add_filter("Localization JSON", &["json"])
                    .pick_file()
                else {
                    return Ok(None);
                };
                let len = std::fs::metadata(&path)?.len();
                if len > MAX_LOCALIZATION_BYTES {
                    anyhow::bail!("Localization file exceeds maximum allowed size (2 MiB)");
                }
                let raw = std::fs::read_to_string(&path)?;
                let pack = CustomLocalizationStore::new(&data_dir).import_from_json(&raw)?;
                Ok(Some(pack))
            },
            move |res, s, cx| {
                s.file_dialog_open = false;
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
                cx.notify();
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
        if self.file_dialog_open {
            return;
        }
        self.file_dialog_open = true;
        let language = self.settings["general"]["language"]
            .as_str()
            .unwrap_or("en")
            .to_owned();
        self.spawn_tokio_blocking_ok(
            cx,
            move |_| {
                let Some(path) = rfd::FileDialog::new()
                    .set_file_name("qzyrium-localization-example.json")
                    .add_filter("Localization JSON", &["json"])
                    .save_file()
                else {
                    return Ok(None);
                };
                let sample = crate::i18n::localization_example(&language);
                qzyrium_core::atomic::write_atomic(&path, sample.as_bytes(), false)?;
                Ok(Some(path))
            },
            |res, s, cx| {
                s.file_dialog_open = false;
                if let Some(p) = res.flatten() {
                    let path_s = p.display().to_string();
                    let msg = cx.t_args("networksettings", "exampleSaved", &[("path", &path_s)]);
                    s.push_toast(msg, ToastKind::Success, cx);
                }
                cx.notify();
            },
        );
    }
}
