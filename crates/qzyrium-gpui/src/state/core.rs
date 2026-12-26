//! Core lifecycle, initial boot, routing/mode switching, auto-restart, and log buffers.

use super::{AppState, CoreState, ToastKind};
use crate::i18n::ActiveI18n;
use gpui::{Context, Window};
use qzyrium_core::geo::{is_cached_origin_fresh, load_cached_globe_origin, GLOBE_ORIGIN_CACHE_TTL};
use qzyrium_core::updater::{fetch_whats_new_releases_since, AppReleaseTarget};
use qzyrium_core::{
    resolve_vpn_status, LogMessage, LogSource, TrafficSample, VpnMode, VpnStatusKind,
};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;

impl AppState {
    pub(super) fn refresh_running_core_state(&mut self, cx: &mut Context<Self>) {
        if self.core_status != CoreState::Running {
            return;
        }
        self.fetch_proxies(cx);
        self.fetch_rules(cx);
        self.fetch_connections(cx);
        self.recompute_globe_locations(cx);
    }

    pub fn vpn_status_kind(&self) -> VpnStatusKind {
        resolve_vpn_status(
            self.core_status == CoreState::Running,
            self.busy || self.core_status == CoreState::Starting,
            self.core_status == CoreState::Error || self.error.is_some(),
            self.tun_enabled,
            self.sys_proxy_enabled,
        )
    }

    pub fn load_initial(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.load_initial_with_appearance(window.appearance(), cx);
    }

    pub fn load_initial_with_appearance(
        &mut self,
        appearance: gpui::WindowAppearance,
        cx: &mut Context<Self>,
    ) {
        let write_tx = self.settings_write_tx.clone();
        let start_mutation_gen = self.settings_mutation_gen;
        let version_gen = self.core_version_gen;
        // Fetch core binary version independently so slow `mihomo -v` (up to 8s) never blocks
        // profiles appearing or widens the startup settings overwrite window.
        self.spawn_tokio_default(
            cx,
            |services| async move { services.hooks.get_core_binary_version().await },
            move |bin_ver, state, cx| {
                if state.core_version_gen == version_gen {
                    state.core_version = bin_ver;
                    cx.notify();
                }
            },
        );
        self.spawn_tokio_default(
            cx,
            move |services| async move {
                let s = services.settings.get_value().await;
                let profs = services.profiles.get_profiles().await;
                let saved_aid = s["activeProfileId"]
                    .as_str()
                    .filter(|v| !v.is_empty())
                    .map(str::to_string);
                let saved_valid = saved_aid
                    .as_deref()
                    .is_some_and(|aid| profs.iter().any(|p| p.id == aid));
                let had_dangling_active = saved_aid.is_some() && !saved_valid;
                let active = if saved_valid {
                    saved_aid.clone()
                } else {
                    profs.first().map(|p| p.id.clone())
                };
                services
                    .profiles
                    .set_active_profile_id(active.clone())
                    .await;
                let reconciled_settings = if active != saved_aid {
                    super::settings::write_settings_via_queue(
                        &write_tx,
                        json!({ "activeProfileId": active }),
                    )
                    .await
                    .ok()
                } else {
                    None
                };
                let yaml = services
                    .profiles
                    .get_active_profile_content()
                    .await
                    .unwrap_or_default();
                let run = services.hooks.is_core_running().await;
                let cached_origin = load_cached_globe_origin(&services.data_dir);
                (
                    s,
                    reconciled_settings,
                    had_dangling_active,
                    (profs, active),
                    run,
                    yaml,
                    cached_origin,
                )
            },
            move |(
                settings,
                reconciled,
                had_dangling_active,
                profiles,
                running,
                active_yaml,
                cached_origin,
            ),
                  state,
                  cx| {
                if let Some(cached) = cached_origin {
                    state.globe_origin_stale =
                        !is_cached_origin_fresh(&cached, GLOBE_ORIGIN_CACHE_TTL);
                    state.globe_origin = Some(cached.point);
                }
                state.reload_custom_themes();
                state.reload_custom_localizations();
                // Do not overwrite settings that were already applied by app_wiring or edited by the user
                // while initialization was in flight.
                let effective_settings = if state.settings_applied_gen == 0
                    && state.settings_mutation_gen == start_mutation_gen
                {
                    state.apply_settings_snapshot(&settings, appearance, cx);
                    settings
                } else {
                    state.settings.clone()
                };
                if let Some((seq, val)) = reconciled {
                    state.apply_persisted_settings(seq, val);
                }
                state.profiles_ui.items = profiles.0;
                state.profiles_ui.active_id = profiles.1;
                state.profiles_version = state.profiles_version.wrapping_add(1);
                state.initial_profiles_loaded = true;
                state.apply_active_profile_yaml_opts(active_yaml, false, cx);
                state.core_status = if running {
                    CoreState::Running
                } else {
                    CoreState::Stopped
                };
                if running {
                    state.session_started_at = Some(std::time::Instant::now());
                    state.fetch_proxies(cx);
                    if !state.is_view_inactive() {
                        state.fetch_rules(cx);
                        state.fetch_connections(cx);
                    }
                }
                state.ensure_profile_logos_cached(cx);
                state.ensure_backgrounds_cached(cx);
                state.ensure_proxy_icons_and_emojis_cached(cx);

                // Auto-start interactive tour on very first launch
                let tour_done = effective_settings["general"]["tourCompleted"]
                    .as_bool()
                    .unwrap_or(false);
                if !tour_done && state.profiles_ui.items.is_empty() {
                    state.tour_open = true;
                    state.tour_step = 0;
                } else {
                    let last_seen = effective_settings["general"]["lastWhatsNewVersion"]
                        .as_str()
                        .unwrap_or("")
                        .to_string();
                    let current = state.services.app_version.clone();
                    if last_seen != current {
                        state.save_settings_patch(
                            json!({ "general": { "lastWhatsNewVersion": current } }),
                            cx,
                        );
                        // Auto-open What's New dialog on real version upgrades (matching classic)
                        if !last_seen.is_empty() {
                            state.spawn_tokio_default(
                                cx,
                                move |services| async move {
                                    fetch_whats_new_releases_since(
                                        AppReleaseTarget::Desktop,
                                        &services.app_version,
                                        Some(&last_seen),
                                    )
                                    .await
                                    .unwrap_or_default()
                                },
                                |releases, s, cx| {
                                    if !releases.is_empty() {
                                        s.whats_new_releases = releases;
                                        s.whats_new_loading = false;
                                        s.whats_new_open = true;
                                        cx.notify();
                                    }
                                },
                            );
                        }
                    }
                }

                // Auto-connect if configured (skip if we had to recover from a dangling activeProfileId
                // so we never silently route traffic through an unintended fallback profile).
                if !running
                    && !had_dangling_active
                    && effective_settings["general"]["autoConnect"]
                        .as_bool()
                        .unwrap_or(false)
                {
                    state.toggle_kernel(cx);
                }

                // Auto-check updates if configured
                if effective_settings["general"]["autoCheckUpdates"]
                    .as_bool()
                    .unwrap_or(true)
                {
                    state.check_for_app_updates(false, cx);
                }
                state.ensure_periodic_app_update_check(cx);

                // Fetch direct origin for 3D Globe (uses disk cache when fresh, `no_proxy` when
                // TUN is off, or Mihomo's authenticated `DIRECT` probe when TUN is running).
                state.ensure_globe_origin(cx);
                state.recompute_globe_locations(cx);
                cx.notify();
            },
        );
    }

    pub fn restart_as_admin(&mut self, cx: &mut Context<Self>) {
        if self.restarting_as_admin || self.is_elevated {
            return;
        }
        self.restarting_as_admin = true;
        cx.notify();
        self.spawn_tokio_blocking(
            cx,
            |services| services.hooks.restart_as_admin(),
            |res, s, cx| {
                s.restarting_as_admin = false;
                match res {
                    Ok(()) => cx.quit(),
                    Err(e) => {
                        let title = cx.t("app", "adminPrivilegesRequired");
                        let body = cx.t("app", "adminRestartFailed");
                        let detail = Self::localize_error(&e, cx);
                        s.push_rich_toast(
                            Some(title),
                            body,
                            if detail.is_empty() {
                                None
                            } else {
                                Some(detail)
                            },
                            false,
                            ToastKind::Error,
                            cx,
                        );
                        cx.notify();
                    }
                }
            },
        );
    }

    pub(super) fn clear_session(&mut self, cx: &mut Context<Self>) {
        self.reset_session_state(true, cx);
    }

    pub(crate) fn reset_session_state(&mut self, load_offline: bool, cx: &mut Context<Self>) {
        self.session_gen = self.session_gen.wrapping_add(1);
        self.connections_request = self.connections_request.wrapping_add(1);
        self.proxies_request = self.proxies_request.wrapping_add(1);
        self.connections_pending = false;
        self.proxy_select_inflight.clear();
        self.globe_chains = HashMap::new();
        self.globe_hovered_route = None;
        self.globe_pinned_route = None;
        self.proxies_ui.delays.clear();
        self.proxies_version = self.proxies_version.wrapping_add(1);
        self.proxies_ui.testing_nodes.clear();
        self.proxies_ui.testing_groups.clear();
        self.proxies_ui.testing_group_progress.clear();
        self.proxies_ui.testing_all = false;
        self.proxies_ui.updating_providers.clear();
        self.proxies_ui.providers_fetch_gen = self.proxies_ui.providers_fetch_gen.wrapping_add(1);
        self.proxies_ui.providers_loading = false;
        self.proxies_ui.providers_error = None;
        self.release_rules();
        self.rule_matcher_open = false;
        self.connections_ui.paused = false;
        self.connections_ui.selected_id = None;
        self.connections_ui.selected_snapshot = None;
        self.connections_ui.selected_process = None;
        self.connections_ui.download_total = 0;
        self.connections_ui.upload_total = 0;
        self.connections_consecutive_errors = 0;
        self.connections_version = self.connections_version.wrapping_add(1);
        self.session_started_at = None;
        self.session_upload = 0;
        self.session_download = 0;
        self.traffic = TrafficSample::default();
        self.clear_traffic_history();
        self.traffic_accounting.reset();
        self.connections_ui.items = Arc::default();
        if load_offline {
            self.load_offline_proxies_from_active_yaml(cx);
        }
        self.recompute_globe_locations(cx);
    }

    fn handle_core_error(&mut self, err: anyhow::Error, cx: &mut Context<Self>) {
        let msg = err.to_string();
        let needs_admin = crate::error_i18n::is_admin_required_error(&msg);
        let localized_msg = crate::error_i18n::localize_error_message(&msg, cx.i18n());
        self.core_status = CoreState::Error;
        self.clear_session(cx);
        self.error = Some(localized_msg.clone());
        let err_title = cx.t("app", "coreErrorTitle");
        let fallback_msg = cx.t("app", "coreStartupFailed");
        let first_line = localized_msg
            .lines()
            .next()
            .unwrap_or(&fallback_msg)
            .to_string();
        let details = if msg.contains('\n') || msg.len() > 80 {
            Some(msg)
        } else {
            None
        };
        self.push_rich_toast(
            Some(err_title),
            first_line,
            details,
            needs_admin,
            ToastKind::Error,
            cx,
        );
    }

    fn schedule_auto_restart(&mut self, cx: &mut Context<Self>) {
        let auto_restart = self.settings["general"]["autoRestartCore"]
            .as_bool()
            .unwrap_or(false);
        let max_attempts = self.settings["general"]["coreRestartMaxAttempts"]
            .as_u64()
            .unwrap_or(3)
            .clamp(1, 10) as u32;
        if auto_restart && self.core_restart_attempts < max_attempts {
            self.core_restart_attempts += 1;
            let session_gen = self.session_gen;
            let delay_secs = self.settings["general"]["coreRestartDelaySeconds"]
                .as_u64()
                .unwrap_or(5)
                .clamp(1, 60);
            self.spawn_after(
                cx,
                std::time::Duration::from_secs(delay_secs),
                move |s, cx| {
                    if s.session_gen == session_gen && s.core_status == CoreState::Error && !s.busy
                    {
                        s.restart_kernel(cx);
                    }
                },
            );
        }
    }

    fn schedule_restart_counter_reset(&self, cx: &mut Context<Self>) {
        if self.core_restart_attempts == 0 {
            return;
        }
        let session_gen = self.session_gen;
        self.spawn_after(cx, std::time::Duration::from_secs(60), move |s, _| {
            if s.session_gen == session_gen && s.core_status == CoreState::Running {
                s.core_restart_attempts = 0;
            }
        });
    }

    pub fn core_exited(&mut self, cx: &mut Context<Self>) {
        if self.core_status != CoreState::Running {
            return;
        }
        self.core_status = CoreState::Error;
        self.clear_session(cx);
        let message = cx.t("app", "coreUnexpectedError");
        self.error = Some(message.clone());
        self.push_toast(message, ToastKind::Error, cx);
        self.schedule_auto_restart(cx);
        cx.notify();
    }

    pub fn start_kernel(&mut self, cx: &mut Context<Self>) {
        if self.core_status != CoreState::Running {
            self.toggle_kernel(cx);
        }
    }

    pub fn request_toggle_kernel(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let starting = self.core_status != CoreState::Running;
        let hide_warning = self.settings["general"]["hideSysProxyTunWarning"]
            .as_bool()
            .unwrap_or(false);
        if starting && !self.tun_enabled && !hide_warning && self.active_profile().is_some() {
            self.sysproxy_tun_warning_dont_show = false;
            self.sysproxy_tun_warning_open = true;
            self.closing_dialog = None;
            cx.notify();
            return;
        }
        self.toggle_kernel(cx);
    }

    fn persist_hide_sysproxy_tun_warning_if_checked(&mut self, cx: &mut Context<Self>) {
        if self.sysproxy_tun_warning_dont_show {
            self.settings["general"]["hideSysProxyTunWarning"] = json!(true);
            self.save_settings_patch(json!({ "general": { "hideSysProxyTunWarning": true } }), cx);
        }
    }

    pub fn continue_sysproxy_start(&mut self, cx: &mut Context<Self>) {
        self.persist_hide_sysproxy_tun_warning_if_checked(cx);
        self.sysproxy_tun_warning_open = false;
        self.closing_dialog = None;
        self.toggle_kernel(cx);
    }

    pub fn restart_as_admin_from_sysproxy_warning(&mut self, cx: &mut Context<Self>) {
        self.persist_hide_sysproxy_tun_warning_if_checked(cx);
        self.sysproxy_tun_warning_open = false;
        self.closing_dialog = None;
        self.restart_as_admin(cx);
    }

    fn on_core_started(&mut self, cx: &mut Context<Self>) {
        self.session_gen = self.session_gen.wrapping_add(1);
        self.connections_request = self.connections_request.wrapping_add(1);
        self.proxies_request = self.proxies_request.wrapping_add(1);
        self.connections_pending = false;
        self.connections_consecutive_errors = 0;
        self.core_status = CoreState::Running;
        if self.tun_enabled {
            self.mark_tun_activation();
        }
        self.session_started_at = Some(std::time::Instant::now());
        self.session_upload = 0;
        self.session_download = 0;
        self.clear_traffic_history();
        self.traffic_accounting.reset();
        self.refresh_running_core_state(cx);
        self.ensure_globe_origin(cx);
        if !self.app_update_check_succeeded
            && self.settings["general"]["autoCheckUpdates"]
                .as_bool()
                .unwrap_or(true)
        {
            self.spawn_after(cx, std::time::Duration::from_secs(3), |s, cx| {
                if !s.app_update_check_succeeded && !s.app_checking_update {
                    s.check_for_app_updates(false, cx);
                }
            });
        }
    }

    pub fn switch_to_tun_and_start(&mut self, cx: &mut Context<Self>) {
        self.persist_hide_sysproxy_tun_warning_if_checked(cx);
        self.sysproxy_tun_warning_open = false;
        self.closing_dialog = None;
        if self.busy {
            return;
        }
        if !self.can_use_tun {
            let title = cx.t("app", "adminPrivilegesRequired");
            let body = cx.t("app", "tunStartRequiresAdmin");
            self.push_rich_toast(Some(title), body, None, true, ToastKind::Warning, cx);
            return;
        }
        let prev = (self.tun_enabled, self.sys_proxy_enabled);
        self.core_restart_attempts = 0;
        self.busy = true;
        self.error = None;
        self.core_status = CoreState::Starting;
        self.mark_tun_activation();
        cx.notify();

        let write_tx = self.settings_write_tx.clone();
        self.spawn_tokio(
            cx,
            move |services| async move {
                let persisted = super::settings::write_settings_via_queue(
                    &write_tx,
                    json!({
                        "kernel": { "tun": { "enable": true } },
                        "sysProxy": { "enable": false }
                    }),
                )
                .await?;
                if let Err(err) = services.hooks.start_core().await {
                    let rollback = super::settings::write_settings_via_queue(
                        &write_tx,
                        json!({
                            "kernel": { "tun": { "enable": prev.0 } },
                            "sysProxy": { "enable": prev.1 }
                        }),
                    )
                    .await
                    .ok();
                    return Ok(Err((err, rollback)));
                }
                Ok(Ok(persisted))
            },
            move |res, s, cx| {
                s.busy = false;
                match res {
                    Ok(Ok((seq, val))) => {
                        s.apply_persisted_settings(seq, val);
                        s.tun_enabled = true;
                        s.sys_proxy_enabled = false;
                        s.on_core_started(cx);
                    }
                    Ok(Err((err, rollback))) => {
                        if let Some((seq, val)) = rollback {
                            s.apply_persisted_settings(seq, val);
                        }
                        s.handle_core_error(err, cx);
                    }
                    Err(err) => s.handle_core_error(err, cx),
                }
                s.drain_pending_reload(cx);
                cx.notify();
            },
        );
    }

    pub fn toggle_kernel(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.core_restart_attempts = 0;
        let starting = self.core_status != CoreState::Running;
        if starting && self.tun_enabled && !self.can_use_tun {
            let title = cx.t("app", "adminPrivilegesRequired");
            let body = cx.t("app", "tunStartRequiresAdmin");
            self.push_rich_toast(Some(title), body, None, true, ToastKind::Warning, cx);
            return;
        }

        // Match classic Electron `PageContent.tsx`: auto-enable SysProxy when connecting with neither TUN nor SysProxy
        let auto_enable_proxy = starting && !self.tun_enabled && !self.sys_proxy_enabled;
        self.busy = true;
        self.error = None;
        if starting {
            self.core_status = CoreState::Starting;
            if self.tun_enabled {
                self.mark_tun_activation();
            }
        }
        cx.notify();

        let write_tx = self.settings_write_tx.clone();
        self.spawn_tokio(
            cx,
            move |services| async move {
                let mut persisted: Option<(u64, Value)> = None;
                let mut persist_err: Option<String> = None;
                if auto_enable_proxy {
                    match super::settings::write_settings_via_queue(
                        &write_tx,
                        json!({ "sysProxy": { "enable": true } }),
                    )
                    .await
                    {
                        Ok(p) => persisted = Some(p),
                        Err(e) => persist_err = Some(e.to_string()),
                    }
                }
                if starting {
                    let start_res = services.hooks.start_core().await;
                    match start_res {
                        Ok(()) => Ok(Ok((persisted, persist_err))),
                        Err(err) => {
                            let rollback = if auto_enable_proxy && persisted.is_some() {
                                super::settings::write_settings_via_queue(
                                    &write_tx,
                                    json!({ "sysProxy": { "enable": false } }),
                                )
                                .await
                                .ok()
                            } else {
                                None
                            };
                            Ok(Err((err, rollback)))
                        }
                    }
                } else {
                    services.hooks.stop_core().await.map(|()| Ok((None, None)))
                }
            },
            move |res, s, cx| {
                s.busy = false;
                match res {
                    Ok(Ok((persisted, persist_err))) => {
                        if starting {
                            if let Some((seq, val)) = persisted {
                                s.apply_persisted_settings(seq, val);
                                s.sys_proxy_enabled =
                                    s.settings["sysProxy"]["enable"].as_bool().unwrap_or(false);
                            } else if let Some(err) = persist_err {
                                let localized = Self::localize_error(&anyhow::anyhow!(err), cx);
                                s.push_toast(localized, ToastKind::Warning, cx);
                            }
                            s.on_core_started(cx);
                        } else {
                            s.core_status = CoreState::Stopped;
                            s.clear_session(cx);
                            s.ensure_globe_origin(cx);
                        }
                    }
                    Ok(Err((err, rollback))) => {
                        if let Some((seq, val)) = rollback {
                            s.apply_persisted_settings(seq, val);
                        }
                        s.handle_core_error(err, cx);
                    }
                    Err(err) => s.handle_core_error(err, cx),
                }
                s.drain_pending_reload(cx);
                cx.notify();
            },
        );
    }

    pub fn restart_kernel(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.core_status = CoreState::Starting;
        if self.tun_enabled {
            self.mark_tun_activation();
        }
        self.reset_session_state(false, cx);
        cx.notify();
        self.spawn_tokio(
            cx,
            |services| async move { services.hooks.restart_core().await },
            |res, s, cx| {
                s.busy = false;
                match res {
                    Ok(()) => {
                        s.error = None;
                        s.schedule_restart_counter_reset(cx);
                        s.on_core_started(cx);
                    }
                    Err(e) => {
                        s.handle_core_error(e, cx);
                        if s.core_restart_attempts > 0 {
                            s.schedule_auto_restart(cx);
                        }
                    }
                }
                s.drain_pending_reload(cx);
                cx.notify();
            },
        );
    }

    pub(super) fn stop_core_or_queue(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.core_installing || self.core_status == CoreState::Starting {
            self.pending_stop = true;
            self.pending_reload = false;
            self.pending_reload_confirm = false;
            return;
        }
        if self.core_status == CoreState::Running {
            self.toggle_kernel(cx);
        }
    }

    pub(super) fn drain_pending_reload(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.core_installing {
            return;
        }
        if self.pending_stop {
            self.pending_stop = false;
            self.pending_reload = false;
            self.pending_reload_confirm = false;
            if self.core_status == CoreState::Running {
                self.toggle_kernel(cx);
            }
            return;
        }
        if !self.pending_reload {
            return;
        }
        self.pending_reload = false;
        let confirm = std::mem::take(&mut self.pending_reload_confirm);
        if self.core_status == CoreState::Running {
            self.reload_after_save(confirm, cx);
        }
    }

    pub fn reload_core_if_running(&mut self, cx: &mut Context<Self>) {
        self.reload_after_save(false, cx);
    }

    pub(crate) fn reload_after_save(&mut self, confirm: bool, cx: &mut Context<Self>) {
        if self.core_status == CoreState::Starting {
            self.pending_reload = true;
            self.pending_reload_confirm |= confirm;
            return;
        }
        if self.core_status != CoreState::Running {
            if confirm {
                self.push_toast(
                    cx.t("networksettings", "changesSaved"),
                    ToastKind::Success,
                    cx,
                );
            }
            return;
        }
        if self.busy || self.core_installing {
            self.pending_reload = true;
            self.pending_reload_confirm |= confirm;
            return;
        }
        self.busy = true;
        cx.notify();
        self.spawn_tokio(
            cx,
            |services| async move {
                let res = services.hooks.reload_core().await;
                let still_running = if res.is_err() {
                    services.hooks.is_core_running().await
                } else {
                    true
                };
                Ok::<_, anyhow::Error>((res, still_running))
            },
            move |outer, s, cx| {
                s.busy = false;
                let Ok((res, still_running)) = outer else {
                    s.drain_pending_reload(cx);
                    cx.notify();
                    return;
                };
                match res {
                    Ok(()) => {
                        if confirm {
                            s.push_toast(
                                cx.t("networksettings", "changesSaved"),
                                ToastKind::Success,
                                cx,
                            );
                        }
                        s.fetch_proxies(cx);
                        s.fetch_rules(cx);
                        s.recompute_globe_locations(cx);
                    }
                    Err(e) => {
                        if !still_running {
                            s.core_status = CoreState::Error;
                            s.clear_session(cx);
                        }
                        let localized = Self::localize_error(&e, cx);
                        let msg = cx.t_args("app", "reloadFailed", &[("error", &localized)]);
                        s.push_toast(msg, ToastKind::Error, cx);
                    }
                }
                s.drain_pending_reload(cx);
                cx.notify();
            },
        );
    }

    /// Re-apply System Proxy / PAC settings immediately when SysProxy is already active
    /// (fixes Critical bug where editing Host/Mode/Bypass/PAC while enabled had no effect).
    pub fn reapply_sys_proxy_if_active(&mut self, cx: &mut Context<Self>) {
        if !self.sys_proxy_enabled || self.tun_enabled || self.core_status != CoreState::Running {
            return;
        }
        self.spawn_tokio_ok(
            cx,
            |services| async move { services.hooks.set_sys_proxy(true).await },
            |_, _, _| {},
        );
    }

    /// Mutually exclusive 3-way routing mode switcher: "off" | "sysproxy" | "tun".
    pub fn set_connection_routing(&mut self, routing: &str, cx: &mut Context<Self>) {
        let (tun, proxy) = match routing {
            "tun" => {
                if !self.can_use_tun {
                    let title = cx.t("app", "adminPrivilegesRequired");
                    let body = cx.t("networksettings", "tunRequiresAdmin");
                    self.push_rich_toast(Some(title), body, None, true, ToastKind::Warning, cx);
                    return;
                }
                (true, false)
            }
            "sysproxy" => (false, true),
            _ => (false, false),
        };

        let old = (self.tun_enabled, self.sys_proxy_enabled);
        if self.busy || old == (tun, proxy) {
            return;
        }
        self.busy = true;
        cx.notify();

        let running = self.core_status == CoreState::Running;
        if running && tun {
            self.mark_tun_activation();
        }
        let write_tx = self.settings_write_tx.clone();
        enum RoutingUpdateOutcome {
            Applied(u64, Value),
            Failed(anyhow::Error, Option<(u64, Value)>),
            SettingsRollbackFailed(anyhow::Error, anyhow::Error),
            RoutingRollbackFailed(anyhow::Error, anyhow::Error, Option<(u64, Value)>),
        }
        self.spawn_tokio(
            cx,
            move |services| async move {
                let patch = |tun: bool, proxy: bool| {
                    json!({
                        "kernel": { "tun": { "enable": tun } },
                        "sysProxy": { "enable": proxy }
                    })
                };
                let (seq, updated) =
                    super::settings::write_settings_via_queue(&write_tx, patch(tun, proxy)).await?;
                if running {
                    let apply = |enabled| {
                        if old.0 != tun {
                            services.hooks.reload_core()
                        } else {
                            services.hooks.set_sys_proxy(enabled)
                        }
                    };
                    if let Err(err) = apply(proxy).await {
                        let rb_settings = match super::settings::write_settings_via_queue(
                            &write_tx,
                            patch(old.0, old.1),
                        )
                        .await
                        {
                            Ok(pair) => pair,
                            Err(rollback) => {
                                return Ok(RoutingUpdateOutcome::SettingsRollbackFailed(
                                    err, rollback,
                                ));
                            }
                        };
                        if let Err(rollback) = apply(old.1).await {
                            return Ok(RoutingUpdateOutcome::RoutingRollbackFailed(
                                err,
                                rollback,
                                Some(rb_settings),
                            ));
                        }
                        return Ok(RoutingUpdateOutcome::Failed(err, Some(rb_settings)));
                    }
                }
                Ok(RoutingUpdateOutcome::Applied(seq, updated))
            },
            move |res, s, cx| {
                s.busy = false;
                match res {
                    Ok(RoutingUpdateOutcome::Applied(seq, v)) => {
                        s.apply_persisted_settings(seq, v);
                        s.tun_enabled = tun;
                        s.sys_proxy_enabled = proxy;
                        if running && old.0 != tun {
                            if tun {
                                s.mark_tun_activation();
                            }
                            s.traffic = TrafficSample::default();
                            s.clear_traffic_history();
                            s.traffic_accounting.reset();
                            s.refresh_running_core_state(cx);
                            s.ensure_globe_origin(cx);
                        }
                    }
                    Ok(RoutingUpdateOutcome::SettingsRollbackFailed(err, rollback)) => {
                        let err_s = Self::localize_error(&err, cx);
                        let rb_s = Self::localize_error(&rollback, cx);
                        let msg = cx.t_args(
                            "networksettings",
                            "settingsRollbackError",
                            &[("error", &err_s), ("rollback", &rb_s)],
                        );
                        s.push_toast(msg, ToastKind::Error, cx);
                    }
                    Ok(RoutingUpdateOutcome::RoutingRollbackFailed(err, rollback, rb_settings)) => {
                        if let Some((seq, v)) = rb_settings {
                            s.apply_persisted_settings(seq, v);
                        }
                        let err_s = Self::localize_error(&err, cx);
                        let rb_s = Self::localize_error(&rollback, cx);
                        let msg = cx.t_args(
                            "networksettings",
                            "routingRollbackError",
                            &[("error", &err_s), ("rollback", &rb_s)],
                        );
                        s.push_toast(msg, ToastKind::Error, cx);
                    }
                    Ok(RoutingUpdateOutcome::Failed(err, rb_settings)) => {
                        if let Some((seq, v)) = rb_settings {
                            s.apply_persisted_settings(seq, v);
                        }
                        s.push_toast(err.to_string(), ToastKind::Error, cx);
                    }
                    Err(err) => {
                        s.push_toast(err.to_string(), ToastKind::Error, cx);
                    }
                }
                s.drain_pending_reload(cx);
                cx.notify();
            },
        );
    }

    pub fn update_mode(&mut self, mode: VpnMode, cx: &mut Context<Self>) {
        if self.mode == mode || self.busy {
            return;
        }
        let old = self.mode;
        self.busy = true;
        cx.notify();

        let running = self.core_status == CoreState::Running;
        let auto_close = self.settings["general"]["autoCloseConnection"]
            .as_bool()
            .unwrap_or(false);
        let write_tx = self.settings_write_tx.clone();
        self.spawn_tokio(
            cx,
            move |services| async move {
                let (seq, updated) = super::settings::write_settings_via_queue(
                    &write_tx,
                    json!({ "kernel": { "mode": mode.as_str() } }),
                )
                .await?;
                if running {
                    if let Err(err) = services
                        .api_client
                        .patch_configs(json!({ "mode": mode.as_str() }))
                        .await
                    {
                        let rollback = super::settings::write_settings_via_queue(
                            &write_tx,
                            json!({ "kernel": { "mode": old.as_str() } }),
                        )
                        .await
                        .ok();
                        return Ok(Err((err, rollback)));
                    }
                    if auto_close {
                        let _ = services.api_client.close_all_connections().await;
                    }
                }
                Ok(Ok((seq, updated)))
            },
            move |res, s, cx| {
                s.busy = false;
                match res {
                    Ok(Ok((seq, v))) => {
                        s.apply_persisted_settings(seq, v);
                        s.mode = mode;
                        s.recompute_globe_locations(cx);
                    }
                    Ok(Err((err, rollback))) => {
                        if let Some((seq, v)) = rollback {
                            s.apply_persisted_settings(seq, v);
                        }
                        let localized = Self::localize_error(&err, cx);
                        s.push_toast(localized, ToastKind::Error, cx);
                    }
                    Err(err) => {
                        let localized = Self::localize_error(&err, cx);
                        s.push_toast(localized, ToastKind::Error, cx);
                    }
                }
                s.drain_pending_reload(cx);
                cx.notify();
            },
        );
    }

    pub fn enter_core_only(&mut self, _cx: &mut Context<Self>) {
        self.services.hooks.enter_core_only();
    }

    pub(super) fn local_proxy_url(&self) -> Option<String> {
        (self.core_status == CoreState::Running && self.effective_core.mixed_port > 0)
            .then(|| format!("http://127.0.0.1:{}", self.effective_core.mixed_port))
    }

    // ─── Traffic History & Chart ───────────────────────────────────────────────

    pub fn is_low_memory_mode(&self) -> bool {
        self.settings["general"]["lowMemoryMode"]
            .as_bool()
            .unwrap_or(false)
    }

    pub fn traffic_chart_allowed(&self) -> bool {
        !self.lite_dashboard && !self.is_low_memory_mode()
    }

    pub fn clear_traffic_history(&mut self) {
        self.traffic_history.clear();
        self.traffic_history.shrink_to_fit();
    }

    pub fn push_traffic_sample(&mut self, sample: TrafficSample, cx: &mut Context<Self>) {
        if self.core_status != CoreState::Running {
            return;
        }
        self.session_upload += sample.up;
        self.session_download += sample.down;
        self.traffic = sample.clone();
        if self.traffic_chart_allowed() && !self.is_view_inactive() {
            while self.traffic_history.len() >= super::TRAFFIC_HISTORY_CAPACITY {
                self.traffic_history.pop_front();
            }
            self.traffic_history.push_back(sample);
        } else if !self.traffic_history.is_empty() {
            self.clear_traffic_history();
        }
        if !self.is_view_inactive() && self.active_tab == super::NavTab::Dashboard {
            cx.notify();
        }
    }

    // ─── Logs ──────────────────────────────────────────────────────────────────

    pub fn push_log(&mut self, msg: LogMessage, cx: &mut Context<Self>) {
        self.push_log_batch(vec![msg], cx);
    }

    pub fn push_log_batch(&mut self, batch: Vec<LogMessage>, cx: &mut Context<Self>) {
        if batch.is_empty() {
            return;
        }
        let configured_max = self.settings["general"]["maxLogs"]
            .as_u64()
            .unwrap_or(500)
            .clamp(100, 5000) as usize;
        let max_logs = if self.is_view_inactive() {
            configured_max.min(150)
        } else {
            configured_max
        };
        for msg in batch {
            let (target, seq) = match msg.source {
                LogSource::Mihomo => (&mut self.logs, &mut self.logs_seq),
                LogSource::App => (&mut self.app_logs, &mut self.app_logs_seq),
            };
            target.push_back(Arc::new(msg));
            *seq = seq.wrapping_add(1);
            while target.len() > max_logs {
                target.pop_front();
            }
        }
        self.logs_version = self.logs_version.wrapping_add(1);
        if !self.is_view_inactive() && self.active_tab == super::NavTab::Logs {
            cx.notify();
        }
    }

    pub fn clear_logs(&mut self, cx: &mut Context<Self>) {
        match self.log_source {
            LogSource::Mihomo => {
                self.logs.clear();
                self.logs.shrink_to_fit();
                self.logs_clear_gen = self.logs_clear_gen.wrapping_add(1);
            }
            LogSource::App => {
                self.app_logs.clear();
                self.app_logs.shrink_to_fit();
                self.app_logs_clear_gen = self.app_logs_clear_gen.wrapping_add(1);
            }
        }
        self.logs_version = self.logs_version.wrapping_add(1);
        cx.notify();
    }
}
