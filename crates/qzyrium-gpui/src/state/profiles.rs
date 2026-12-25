//! Profile CRUD, activation, remote updates, raw YAML editor, diff preview, logos, and clipboard import.

use super::{AppState, CoreState, NavTab, ToastKind};
use crate::i18n::ActiveI18n;
use gpui::Context;
use qzyrium_core::converter::{
    download_profile_logo, is_probable_subscription_url, logo_cache_path, parse_clash_deep_link,
};
use qzyrium_core::geo::parse_profile_header_fast;
use qzyrium_core::{ActiveConfigBuilder, AddProfileDto, ProfileFetchOptions, ProfileItem};
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;

impl AppState {
    pub fn active_profile(&self) -> Option<&ProfileItem> {
        if let Some(ref id) = self.profiles_ui.active_id {
            self.profiles_ui.items.iter().find(|p| p.id == *id)
        } else {
            self.profiles_ui.items.first()
        }
    }

    pub(super) fn upsert_profile_item(&mut self, item: ProfileItem) {
        if let Some(existing) = self.profiles_ui.items.iter_mut().find(|p| p.id == item.id) {
            *existing = item;
        } else {
            self.profiles_ui.items.push(item);
        }
        self.profiles_version = self.profiles_version.wrapping_add(1);
    }

    pub(super) fn insert_logo_path(&mut self, url: String, path: PathBuf) {
        const MAX_LOGO_PATHS: usize = 128;
        if !self.profiles_ui.logo_paths.contains_key(&url) {
            while self.profiles_ui.logo_paths.len() >= MAX_LOGO_PATHS {
                let Some(oldest) = self.logo_paths_order.pop_front() else {
                    self.profiles_ui.logo_paths.clear();
                    break;
                };
                self.profiles_ui.logo_paths.remove(&oldest);
            }
            self.logo_paths_order.push_back(url.clone());
        }
        self.profiles_ui.logo_paths.insert(url, path);
    }

    fn insert_clipboard_dismissed(&mut self, url: String) {
        const MAX_CLIPBOARD_DISMISSED: usize = 64;
        if self.clipboard_dismissed.insert(url.clone()) {
            while self.clipboard_dismissed.len() > MAX_CLIPBOARD_DISMISSED {
                let Some(oldest) = self.clipboard_dismissed_order.pop_front() else {
                    break;
                };
                self.clipboard_dismissed.remove(&oldest);
            }
            self.clipboard_dismissed_order.push_back(url);
        }
    }

    pub(super) fn collect_pending_logo_urls<I, S>(&mut self, urls: I) -> Vec<String>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut pending = Vec::new();
        for raw in urls {
            let url = raw.as_ref().trim();
            if url.is_empty()
                || self.profiles_ui.logo_paths.contains_key(url)
                || self.logo_cache_inflight.contains(url)
            {
                continue;
            }
            let owned = url.to_string();
            self.logo_cache_inflight.insert(owned.clone());
            pending.push(owned);
        }
        pending
    }

    pub fn ensure_profile_logos_cached(&mut self, cx: &mut Context<Self>) {
        let urls: Vec<String> = self
            .profiles_ui
            .items
            .iter()
            .filter_map(|p| p.logo.as_deref())
            .map(str::to_owned)
            .collect();
        let pending = self.collect_pending_logo_urls(&urls);
        if pending.is_empty() {
            return;
        }
        let logos_dir = self.services.data_dir.join("logos");
        let tokio = self.services.tokio.clone();
        let (hit_tx, hit_rx) = tokio::sync::oneshot::channel();
        let (dl_tx, mut dl_rx) = tokio::sync::mpsc::channel::<(String, Option<PathBuf>)>(32);

        let pending_cleanup = pending.clone();
        let pending_guard = pending.clone();
        tokio.spawn(async move {
            use futures_util::stream::{self, StreamExt};
            let (cached_hits, to_download, failed_lookup) = match tokio::task::spawn_blocking({
                let logos_dir = logos_dir.clone();
                let pending_for_task = pending_cleanup.clone();
                move || {
                    let mut hits: Vec<(String, PathBuf)> = Vec::new();
                    let mut missing: Vec<String> = Vec::new();
                    for url in pending_for_task {
                        let cached = logo_cache_path(&url, &logos_dir);
                        if cached.exists()
                            && std::fs::metadata(&cached)
                                .map(|m| m.len() > 0)
                                .unwrap_or(false)
                        {
                            hits.push((url, cached));
                        } else {
                            missing.push(url);
                        }
                    }
                    (hits, missing)
                }
            })
            .await
            {
                Ok((hits, missing)) => (hits, missing, Vec::new()),
                Err(_) => (Vec::new(), Vec::new(), pending_cleanup),
            };

            // Phase 1: publish disk hits immediately before downloading missing logos.
            let _ = hit_tx.send((cached_hits, failed_lookup));

            if to_download.is_empty() {
                return;
            }
            // Phase 2: download misses with bounded concurrency (4) and stream partial updates.
            stream::iter(to_download)
                .for_each_concurrent(4, |url| {
                    let logos_dir = logos_dir.clone();
                    let dl_tx = dl_tx.clone();
                    async move {
                        let path = download_profile_logo(&url, &logos_dir).await.ok();
                        let _ = dl_tx.send((url, path)).await;
                    }
                })
                .await;
        });

        cx.spawn(async move |this, cx| {
            if let Ok((hits, failed_lookup)) = hit_rx.await {
                let _ = this.update(cx, |s, cx| {
                    let changed = !hits.is_empty();
                    for url in failed_lookup {
                        s.logo_cache_inflight.remove(&url);
                    }
                    for (url, path) in hits {
                        s.logo_cache_inflight.remove(&url);
                        s.insert_logo_path(url, path);
                    }
                    if changed {
                        cx.notify();
                    }
                });
            }
            while let Some(first) = dl_rx.recv().await {
                let mut batch = vec![first];
                while let Ok(item) = dl_rx.try_recv() {
                    batch.push(item);
                }
                let ok = this
                    .update(cx, |s, cx| {
                        let mut changed = false;
                        for (url, path) in batch {
                            s.logo_cache_inflight.remove(&url);
                            if let Some(p) = path {
                                s.insert_logo_path(url, p);
                                changed = true;
                            }
                        }
                        if changed {
                            cx.notify();
                        }
                    })
                    .is_ok();
                if !ok {
                    return;
                }
            }
            let _ = this.update(cx, |s, _| {
                for url in pending_guard {
                    s.logo_cache_inflight.remove(&url);
                }
            });
        })
        .detach();
    }

    pub(super) fn refresh_effective_core(&mut self) {
        self.effective_core = ActiveConfigBuilder::from_settings(self.settings.clone())
            .resolve_effective_core_from_header(
                self.cached_profile_header.mixed_port,
                self.cached_profile_header.log_level.as_deref(),
            );
    }

    pub fn set_active_profile_yaml(&mut self, yaml: &str) {
        self.profile_yaml_gen = self.profile_yaml_gen.wrapping_add(1);
        self.cached_profile_header = Arc::new(parse_profile_header_fast(yaml));
        self.refresh_effective_core();
    }

    pub(super) fn apply_active_profile_yaml(&mut self, yaml: String, cx: &mut Context<Self>) {
        self.apply_active_profile_yaml_opts(yaml, true, cx);
    }

    pub(super) fn apply_active_profile_yaml_opts(
        &mut self,
        yaml: String,
        reload_if_running: bool,
        cx: &mut Context<Self>,
    ) {
        self.profile_yaml_gen = self.profile_yaml_gen.wrapping_add(1);
        let gen = self.profile_yaml_gen;
        let running = self.core_status == CoreState::Running;
        if running && reload_if_running {
            self.reload_core_if_running(cx);
        }
        let selected: std::collections::HashMap<String, String> = self.settings
            ["selectedGroupProxies"]
            .as_object()
            .map(|m| {
                m.iter()
                    .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                    .collect()
            })
            .unwrap_or_default();
        let run_dir = self.services.data_dir.join("run");
        self.spawn_tokio_blocking(
            cx,
            move |_| {
                let header = parse_profile_header_fast(&yaml);
                let offline = if running {
                    None
                } else {
                    Some(qzyrium_core::converter::parse_offline_proxies(
                        &yaml, &run_dir, &selected,
                    ))
                };
                Ok((header, offline))
            },
            move |res, s, cx| {
                if s.profile_yaml_gen != gen {
                    return;
                }
                if let Ok((header, offline)) = res {
                    s.cached_profile_header = Arc::new(header);
                    s.refresh_effective_core();
                    if s.core_status != CoreState::Running {
                        if let Some((groups, nodes)) = offline {
                            s.apply_offline_proxies(groups, nodes);
                            s.ensure_proxy_icons_and_emojis_cached(cx);
                        }
                    }
                    s.recompute_globe_locations(cx);
                    cx.notify();
                }
            },
        );
    }

    pub fn check_clipboard(&mut self, cx: &mut Context<Self>) {
        const MAX_CLIPBOARD_SCAN_BYTES: usize = 4096;
        if let Some(item) = cx.read_from_clipboard() {
            if let Some(text) = item.text() {
                if text.len() > MAX_CLIPBOARD_SCAN_BYTES {
                    return;
                }
                let trimmed = text.trim();
                if !is_probable_subscription_url(trimmed) {
                    return;
                }
                let (url, name) =
                    parse_clash_deep_link(trimmed).unwrap_or_else(|| (trimmed.to_string(), None));

                if self.clipboard_dismissed.contains(&url) {
                    return;
                }
                // Skip if already imported in profiles
                if self
                    .profiles_ui
                    .items
                    .iter()
                    .any(|p| p.url.as_deref() == Some(url.as_str()))
                {
                    return;
                }
                if self.clipboard_url.as_deref() != Some(url.as_str()) {
                    self.clipboard_url = Some(url);
                    self.clipboard_name = name;
                    cx.notify();
                }
            }
        }
    }

    pub fn dismiss_clipboard(&mut self, cx: &mut Context<Self>) {
        if let Some(url) = self.clipboard_url.take() {
            self.insert_clipboard_dismissed(url);
        }
        self.clipboard_name = None;
        cx.notify();
    }

    pub fn import_from_clipboard_banner(&mut self, cx: &mut Context<Self>) {
        let url = self.clipboard_url.take();
        let name = self.clipboard_name.take();
        if let Some(u) = url {
            self.insert_clipboard_dismissed(u.clone());
            self.set_tab(NavTab::Profiles, cx);
            self.prepare_open_modal();
            self.profiles_ui.add_prefill_url = Some(u);
            self.profiles_ui.add_prefill_name = name;
            self.profiles_ui.add_dialog_open = true;
            cx.notify();
        }
    }

    fn build_fetch_options(&self) -> ProfileFetchOptions {
        ProfileFetchOptions {
            custom_ua: None,
            default_ua: self.settings["general"]["userAgent"]
                .as_str()
                .map(String::from),
            send_hwid: false,
            update_via_proxy: false,
            proxy_port: if self.core_status == CoreState::Running {
                Some(self.effective_core.mixed_port)
            } else {
                None
            },
            timeout_secs: self.settings["kernel"]["subscriptionTimeoutSeconds"].as_u64(),
        }
    }

    pub fn refresh_profiles(&mut self, cx: &mut Context<Self>) {
        self.spawn_tokio_default(
            cx,
            |services| async move {
                let p = services.profiles.get_profiles().await;
                let a = services.profiles.get_active_profile_id().await;
                (p, a)
            },
            |(profs, active), s, cx| {
                s.profiles_ui.items = profs;
                s.profiles_ui.active_id = active;
                s.profiles_version = s.profiles_version.wrapping_add(1);
                cx.notify();
            },
        );
    }

    fn mark_profile_updated(&mut self, id: String, cx: &mut Context<Self>) {
        self.profile_updated_gen = self.profile_updated_gen.wrapping_add(1);
        let gen = self.profile_updated_gen;
        self.profiles_ui
            .recently_updated_ids
            .insert(id.clone(), gen);
        self.spawn_after(cx, std::time::Duration::from_millis(1500), move |s, cx| {
            if s.profiles_ui.recently_updated_ids.get(&id).copied() == Some(gen) {
                s.profiles_ui.recently_updated_ids.remove(&id);
                cx.notify();
            }
        });
    }

    pub fn update_startup_stale_profiles(&mut self, cx: &mut Context<Self>) {
        if self.profiles_ui.updating_all {
            return;
        }
        let max_age_secs = self.settings["general"]["profileStartupMaxAgeHours"]
            .as_u64()
            .unwrap_or(24)
            .clamp(1, 720)
            .saturating_mul(3600) as i64;
        self.profiles_ui.updating_all = true;
        let opts = self.build_fetch_options();
        cx.notify();

        self.spawn_tokio_default(
            cx,
            move |services| async move {
                let hooks = services.hooks.clone();
                let res = services
                    .profiles
                    .update_startup_stale_remote_profiles_with_validator(
                        max_age_secs,
                        opts,
                        move |yaml, rules| {
                            let hooks = hooks.clone();
                            async move { hooks.validate_profile_yaml(yaml, rules).await }
                        },
                    )
                    .await;
                let yaml = services
                    .profiles
                    .get_active_profile_content()
                    .await
                    .unwrap_or_default();
                (res, yaml)
            },
            |(results, active_yaml), s, cx| {
                s.finish_auto_profile_updates(results, active_yaml, cx);
            },
        );
    }

    pub fn update_stale_auto_profiles(&mut self, cx: &mut Context<Self>) {
        if self.profiles_ui.updating_all {
            return;
        }
        let global_interval_mins = self.settings["general"]["profileUpdateInterval"]
            .as_u64()
            .and_then(|v| u32::try_from(v).ok())
            .filter(|&m| m > 0);
        self.profiles_ui.updating_all = true;
        let opts = self.build_fetch_options();
        cx.notify();

        self.spawn_tokio_default(
            cx,
            move |services| async move {
                let hooks = services.hooks.clone();
                let res = services
                    .profiles
                    .update_stale_auto_remote_profiles_with_validator(
                        global_interval_mins,
                        opts,
                        move |yaml, rules| {
                            let hooks = hooks.clone();
                            async move { hooks.validate_profile_yaml(yaml, rules).await }
                        },
                    )
                    .await;
                let yaml = services
                    .profiles
                    .get_active_profile_content()
                    .await
                    .unwrap_or_default();
                (res, yaml)
            },
            |(results, active_yaml), s, cx| {
                s.finish_auto_profile_updates(results, active_yaml, cx);
            },
        );
    }

    fn finish_auto_profile_updates(
        &mut self,
        results: Vec<(String, anyhow::Result<ProfileItem>)>,
        active_yaml: String,
        cx: &mut Context<Self>,
    ) {
        self.profiles_ui.updating_all = false;
        let mut ok_count = 0usize;
        let mut active_updated = false;
        for (id, res) in results {
            if let Ok(updated) = res {
                ok_count += 1;
                if self.profiles_ui.active_id.as_deref() == Some(id.as_str()) {
                    active_updated = true;
                }
                self.upsert_profile_item(updated);
                self.mark_profile_updated(id, cx);
            }
        }
        if ok_count > 0 {
            self.ensure_profile_logos_cached(cx);
            self.ensure_backgrounds_cached(cx);
            self.ensure_proxy_icons_and_emojis_cached(cx);
            if active_updated {
                self.apply_active_profile_yaml(active_yaml, cx);
            }
            if self.settings["general"]["subscriptionNotifications"]
                .as_bool()
                .unwrap_or(true)
            {
                let msg = cx.t_args(
                    "profiles",
                    "updatedSubscriptionsCount",
                    &[("count", &ok_count.to_string())],
                );
                self.push_toast(msg, ToastKind::Info, cx);
            }
            self.maybe_notify_subscription_health(cx);
        }
        cx.notify();
    }

    pub fn maybe_notify_subscription_health(&mut self, cx: &mut Context<Self>) {
        if !self.settings["general"]["subscriptionNotifications"]
            .as_bool()
            .unwrap_or(true)
        {
            return;
        }
        let Some(active) = self.active_profile().cloned() else {
            return;
        };
        let Some(extra) = active.extra.as_ref() else {
            return;
        };
        let health = qzyrium_core::compute_subscription_health(extra, 0);
        if health.is_expired {
            let msg = format!("{}: {}", active.name, cx.t("profiles", "expired"));
            self.push_toast(msg, ToastKind::Warning, cx);
        } else if health.is_expiring_soon {
            let msg = format!("{}: {}", active.name, cx.t("profiles", "expiresSoon"));
            self.push_toast(msg, ToastKind::Warning, cx);
        } else if matches!(
            health.quota_state,
            Some(qzyrium_core::QuotaHealth::Exhausted | qzyrium_core::QuotaHealth::Near)
        ) {
            let msg = format!("{}: {}", active.name, cx.t("profiles", "quotaLow"));
            self.push_toast(msg, ToastKind::Warning, cx);
        }
    }

    pub fn update_all_profiles(&mut self, cx: &mut Context<Self>) {
        if self.profiles_ui.updating_all {
            return;
        }
        self.profiles_ui.updating_all = true;
        let opts = self.build_fetch_options();
        cx.notify();

        self.spawn_tokio_default(
            cx,
            move |services| async move {
                let hooks = services.hooks.clone();
                let res = services
                    .profiles
                    .update_all_remote_profiles_with_validator(opts, move |yaml, rules| {
                        let hooks = hooks.clone();
                        async move { hooks.validate_profile_yaml(yaml, rules).await }
                    })
                    .await;
                let yaml = services
                    .profiles
                    .get_active_profile_content()
                    .await
                    .unwrap_or_default();
                (res, yaml)
            },
            |(results, active_yaml), s, cx| {
                s.profiles_ui.updating_all = false;
                let mut ok_count = 0usize;
                let mut err_count = 0usize;
                let mut active_updated = false;
                for (id, res) in results {
                    match res {
                        Ok(updated) => {
                            ok_count += 1;
                            if s.profiles_ui.active_id.as_deref() == Some(id.as_str()) {
                                active_updated = true;
                            }
                            s.upsert_profile_item(updated);
                            s.mark_profile_updated(id, cx);
                        }
                        Err(_) => err_count += 1,
                    }
                }
                if err_count == 0 {
                    let msg = cx.t_args(
                        "profiles",
                        "updatedSubscriptionsCount",
                        &[("count", &ok_count.to_string())],
                    );
                    s.push_toast(msg, ToastKind::Success, cx);
                } else {
                    let msg = cx.t_args(
                        "profiles",
                        "updatedSubscriptionsPartial",
                        &[
                            ("ok", &ok_count.to_string()),
                            ("failed", &err_count.to_string()),
                        ],
                    );
                    s.push_toast(msg, ToastKind::Warning, cx);
                }
                s.ensure_profile_logos_cached(cx);
                s.ensure_backgrounds_cached(cx);
                s.ensure_proxy_icons_and_emojis_cached(cx);
                if active_updated {
                    s.apply_active_profile_yaml(active_yaml, cx);
                }
                cx.notify();
            },
        );
    }

    pub fn add_profile(&mut self, dto: AddProfileDto, cx: &mut Context<Self>) {
        if self.profiles_ui.add_submitting {
            return;
        }
        self.profiles_ui.add_submitting = true;
        self.profiles_ui.add_error = None;
        cx.notify();

        let opts = self.build_fetch_options();
        let write_tx = self.settings_write_tx.clone();
        self.spawn_tokio(
            cx,
            move |services| async move {
                let item = services
                    .profiles
                    .add_profile_with_options(dto, opts)
                    .await?;
                let active = services.profiles.get_active_profile_id().await;
                let persisted = if let Some(ref aid) = active {
                    super::settings::write_settings_via_queue(
                        &write_tx,
                        json!({ "activeProfileId": aid }),
                    )
                    .await
                    .ok()
                } else {
                    None
                };
                let active_yaml = services
                    .profiles
                    .get_active_profile_content()
                    .await
                    .unwrap_or_default();
                Ok((item, active, active_yaml, persisted))
            },
            |res, s, cx| {
                s.profiles_ui.add_submitting = false;
                match res {
                    Ok((item, active, active_yaml, persisted)) => {
                        if let Some((seq, val)) = persisted {
                            s.apply_persisted_settings(seq, val);
                        }
                        let added_name = item.name.clone();
                        s.upsert_profile_item(item);
                        s.profiles_ui.active_id = active;
                        s.finish_close("add-prof-backdrop");
                        s.set_active_profile_yaml(&active_yaml);
                        if s.core_status != CoreState::Running {
                            s.load_offline_proxies_from_yaml(&active_yaml);
                        }
                        s.ensure_profile_logos_cached(cx);
                        s.ensure_backgrounds_cached(cx);
                        s.ensure_proxy_icons_and_emojis_cached(cx);
                        let msg = cx.t_args("profiles", "profileAdded", &[("name", &added_name)]);
                        s.push_toast(msg, ToastKind::Success, cx);
                    }
                    Err(e) => {
                        s.profiles_ui.add_error = Some(Self::localize_error(&e, cx));
                        s.push_toast(e.to_string(), ToastKind::Error, cx);
                    }
                }
                cx.notify();
            },
        );
    }

    pub fn activate_profile(&mut self, id: String, cx: &mut Context<Self>) {
        if self.busy
            || self.profiles_ui.activating_id.is_some()
            || self.profiles_ui.active_id.as_deref() == Some(id.as_str())
        {
            return;
        }
        self.busy = true;
        self.profiles_ui.activating_id = Some(id.clone());
        cx.notify();

        let running = self.core_status == CoreState::Running;
        let write_tx = self.settings_write_tx.clone();
        enum ActivateProfileOutcome {
            Activated(String, String, u64, serde_json::Value),
            Failed(anyhow::Error, Option<(u64, serde_json::Value)>),
            ProfileRollbackFailed(anyhow::Error, anyhow::Error),
            CoreRollbackFailed(
                anyhow::Error,
                anyhow::Error,
                Option<(u64, serde_json::Value)>,
            ),
        }
        self.spawn_tokio(
            cx,
            move |services| async move {
                let yaml = services.profiles.get_profile_content(&id).await?;
                let previous = services.profiles.get_active_profile_id().await;
                let old_setting = services.settings.get_value().await["activeProfileId"].clone();
                let (seq, updated) = super::settings::write_settings_via_queue(
                    &write_tx,
                    json!({ "activeProfileId": id }),
                )
                .await?;
                services
                    .profiles
                    .set_active_profile_id(Some(id.clone()))
                    .await;
                if running {
                    if let Err(err) = services.hooks.reload_core().await {
                        services.profiles.set_active_profile_id(previous).await;
                        let rb_settings = match super::settings::write_settings_via_queue(
                            &write_tx,
                            json!({ "activeProfileId": old_setting }),
                        )
                        .await
                        {
                            Ok(pair) => pair,
                            Err(rollback) => {
                                return Ok(ActivateProfileOutcome::ProfileRollbackFailed(
                                    err, rollback,
                                ));
                            }
                        };
                        if let Err(rollback) = services.hooks.reload_core().await {
                            return Ok(ActivateProfileOutcome::CoreRollbackFailed(
                                err,
                                rollback,
                                Some(rb_settings),
                            ));
                        }
                        return Ok(ActivateProfileOutcome::Failed(err, Some(rb_settings)));
                    }
                }
                Ok(ActivateProfileOutcome::Activated(id, yaml, seq, updated))
            },
            |res, s, cx| {
                s.busy = false;
                s.profiles_ui.activating_id = None;
                match res {
                    Ok(ActivateProfileOutcome::Activated(aid, yaml, seq, updated)) => {
                        s.apply_persisted_settings(seq, updated);
                        s.profiles_ui.active_id = Some(aid);
                        s.proxies_ui.expanded_groups.clear();
                        s.apply_active_profile_yaml_opts(yaml, false, cx);
                        s.ensure_backgrounds_cached(cx);
                        s.ensure_proxy_icons_and_emojis_cached(cx);
                        if s.core_status == CoreState::Running {
                            s.fetch_proxies(cx);
                            s.fetch_rules(cx);
                        }
                    }
                    Ok(ActivateProfileOutcome::ProfileRollbackFailed(err, rollback)) => {
                        let err_s = Self::localize_error(&err, cx);
                        let rb_s = Self::localize_error(&rollback, cx);
                        let msg = cx.t_args(
                            "networksettings",
                            "profileRollbackError",
                            &[("error", &err_s), ("rollback", &rb_s)],
                        );
                        s.push_toast(msg, ToastKind::Error, cx);
                    }
                    Ok(ActivateProfileOutcome::CoreRollbackFailed(err, rollback, rb_settings)) => {
                        if let Some((seq, v)) = rb_settings {
                            s.apply_persisted_settings(seq, v);
                        }
                        let err_s = Self::localize_error(&err, cx);
                        let rb_s = Self::localize_error(&rollback, cx);
                        let msg = cx.t_args(
                            "networksettings",
                            "coreRollbackError",
                            &[("error", &err_s), ("rollback", &rb_s)],
                        );
                        s.push_toast(msg, ToastKind::Error, cx);
                    }
                    Ok(ActivateProfileOutcome::Failed(err, rb_settings)) => {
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

    pub fn update_profile(&mut self, id: String, cx: &mut Context<Self>) {
        if !self.profiles_ui.updating_ids.insert(id.clone()) {
            return;
        }
        cx.notify();

        let opts = self.build_fetch_options();
        let id_c = id.clone();
        self.spawn_tokio_ok(
            cx,
            move |services| async move {
                let hooks = services.hooks.clone();
                let (updated, yaml) = services
                    .profiles
                    .update_profile_with_validator(&id_c, opts, move |yaml, rules| async move {
                        hooks.validate_profile_yaml(yaml, rules).await
                    })
                    .await?;
                Ok((updated, yaml))
            },
            move |res, s, cx| {
                s.profiles_ui.updating_ids.remove(&id);
                if let Some((updated, yaml)) = res {
                    let is_active = s.profiles_ui.active_id.as_deref() == Some(id.as_str());
                    let updated_name = updated.name.clone();
                    s.upsert_profile_item(updated);
                    s.mark_profile_updated(id.clone(), cx);
                    s.ensure_profile_logos_cached(cx);
                    s.ensure_backgrounds_cached(cx);
                    let msg = cx.t_args("profiles", "profileUpdated", &[("name", &updated_name)]);
                    s.push_toast(msg, ToastKind::Success, cx);
                    if is_active {
                        s.apply_active_profile_yaml(yaml, cx);
                    }
                    s.ensure_proxy_icons_and_emojis_cached(cx);
                }
                cx.notify();
            },
        );
    }

    pub fn delete_profile(&mut self, id: String, cx: &mut Context<Self>) {
        let was_active = self.profiles_ui.active_id.as_deref() == Some(id.as_str());
        let id_c = id.clone();
        let write_tx = self.settings_write_tx.clone();
        self.spawn_tokio_ok(
            cx,
            move |services| async move {
                services.profiles.delete_profile(&id_c).await?;
                let active = services.profiles.get_active_profile_id().await;
                let persisted_res = super::settings::write_settings_via_queue(
                    &write_tx,
                    json!({ "activeProfileId": active }),
                )
                .await;
                let active_yaml = services
                    .profiles
                    .get_active_profile_content()
                    .await
                    .unwrap_or_default();
                Ok((active, active_yaml, persisted_res))
            },
            move |res, s, cx| {
                if s.profiles_ui.delete_confirm_id.as_deref() == Some(id.as_str()) {
                    s.profiles_ui.delete_confirm_id = None;
                }
                if let Some((active, active_yaml, persisted_res)) = res {
                    let save_err = match persisted_res {
                        Ok((seq, val)) => {
                            s.apply_persisted_settings(seq, val);
                            None
                        }
                        Err(e) => {
                            s.settings["activeProfileId"] = json!(active);
                            Some(e)
                        }
                    };
                    s.profiles_ui.items.retain(|p| p.id != id);
                    s.profiles_ui.active_id = active;
                    s.profiles_version = s.profiles_version.wrapping_add(1);
                    s.modal_open_gen = s.modal_open_gen.wrapping_add(1);
                    if s.profiles_ui.info_dialog_id.as_deref() == Some(id.as_str()) {
                        s.profiles_ui.info_dialog_id = None;
                    }
                    if s.profiles_ui.qr_dialog_id.as_deref() == Some(id.as_str()) {
                        s.finish_close("prof-qr-backdrop");
                    }
                    if s.profiles_ui.editor_dialog_id.as_deref() == Some(id.as_str()) {
                        s.finish_close("file-editor-backdrop");
                    }
                    if s.profiles_ui.rule_editor_profile_id.as_deref() == Some(id.as_str()) {
                        s.finish_close("prof-rule-ed-backdrop");
                    }
                    if s.profiles_ui.diff_dialog_id.as_deref() == Some(id.as_str()) {
                        s.finish_close("diff-backdrop");
                    }
                    s.ensure_backgrounds_cached(cx);
                    if was_active {
                        if matches!(s.core_status, CoreState::Running | CoreState::Starting)
                            && s.profiles_ui.active_id.is_none()
                        {
                            s.set_active_profile_yaml(&active_yaml);
                            s.load_offline_proxies_from_yaml(&active_yaml);
                            s.stop_core_or_queue(cx);
                        } else {
                            s.apply_active_profile_yaml(active_yaml, cx);
                        }
                    }
                    if let Some(err) = save_err {
                        let localized_err = Self::localize_error(&err, cx);
                        let msg = cx.t_args(
                            "profiles",
                            "activeProfileSaveFailed",
                            &[("error", &localized_err)],
                        );
                        s.push_toast(msg, ToastKind::Warning, cx);
                    } else {
                        let msg = cx.t("profiles", "profileDeleted");
                        s.push_toast(msg, ToastKind::Info, cx);
                    }
                }
                cx.notify();
            },
        );
    }

    pub fn save_profile_item(&mut self, updated: ProfileItem, cx: &mut Context<Self>) {
        if self.profiles_ui.info_saving {
            return;
        }
        self.profiles_ui.info_saving = true;
        cx.notify();
        let updated_id = updated.id.clone();
        self.spawn_tokio_ok(
            cx,
            move |services| async move { services.profiles.update_profile_item(updated).await },
            move |res, s, cx| {
                s.profiles_ui.info_saving = false;
                if let Some(item) = res {
                    s.upsert_profile_item(item);
                    if s.profiles_ui.info_dialog_id.as_deref() == Some(updated_id.as_str()) {
                        s.profiles_ui.info_dialog_id = None;
                    }
                    let msg = cx.t("profiles", "profileSettingsSaved");
                    s.push_toast(msg, ToastKind::Success, cx);
                }
                cx.notify();
            },
        );
    }

    pub fn open_profile_editor(&mut self, id: String, cx: &mut Context<Self>) {
        self.modal_open_gen = self.modal_open_gen.wrapping_add(1);
        let gen = self.modal_open_gen;
        let id_c = id.clone();
        self.spawn_tokio(
            cx,
            move |services| async move { services.profiles.get_profile_content(&id_c).await },
            move |res, s, cx| {
                if s.modal_open_gen != gen
                    || s.active_tab != NavTab::Profiles
                    || !s.profiles_ui.items.iter().any(|p| p.id == id)
                {
                    return;
                }
                match res {
                    Ok(content) => {
                        s.closing_dialog = None;
                        s.profiles_ui.editor_original = content;
                        s.profiles_ui.editor_show_diff = false;
                        s.profiles_ui.editor_side_by_side = false;
                        s.profiles_ui.editor_dialog_id = Some(id);
                    }
                    Err(e) => {
                        s.push_toast(e.to_string(), ToastKind::Error, cx);
                    }
                }
                cx.notify();
            },
        );
    }

    pub fn save_profile_editor(&mut self, id: String, content: String, cx: &mut Context<Self>) {
        if self.profiles_ui.editor_saving {
            return;
        }
        self.profiles_ui.editor_saving = true;
        cx.notify();
        let id_done = id.clone();
        let content_c = content.clone();
        self.spawn_tokio_ok(
            cx,
            move |services| async move {
                let custom_rules = services
                    .profiles
                    .get_profile_by_id(&id)
                    .await
                    .map(|p| p.custom_rules)
                    .unwrap_or_default();
                services
                    .hooks
                    .validate_profile_yaml(content_c.clone(), custom_rules)
                    .await?;
                services
                    .profiles
                    .save_profile_content(&id, &content_c)
                    .await
            },
            move |res, s, cx| {
                s.profiles_ui.editor_saving = false;
                if res.is_some() {
                    if s.profiles_ui.editor_dialog_id.as_deref() == Some(id_done.as_str()) {
                        s.finish_close("file-editor-backdrop");
                    }
                    if s.profiles_ui.active_id.as_deref() == Some(id_done.as_str()) {
                        s.apply_active_profile_yaml(content, cx);
                    }
                    let msg = cx.t("profiles", "profileYamlSaved");
                    s.push_toast(msg, ToastKind::Success, cx);
                }
                cx.notify();
            },
        );
    }

    pub fn open_profile_diff(&mut self, id: String, cx: &mut Context<Self>) {
        self.modal_open_gen = self.modal_open_gen.wrapping_add(1);
        let gen = self.modal_open_gen;
        let id_c = id.clone();
        let render_err_tpl = cx.t("networksettings", "yamlRenderError");
        self.spawn_tokio(
            cx,
            move |services| async move {
                let raw = services.profiles.get_profile_content(&id_c).await?;
                let custom_rules = services
                    .profiles
                    .get_profile_by_id(&id_c)
                    .await
                    .map(|p| p.custom_rules)
                    .unwrap_or_default();
                let settings = services.settings.get_value().await;
                let builder = ActiveConfigBuilder::from_settings(settings);
                let rendered = builder
                    .render_with_rules(&raw, &custom_rules)
                    .map(|yaml| qzyrium_core::backup::redact_yaml_secrets(&yaml))
                    .unwrap_or_else(|e| render_err_tpl.replace("{error}", &e.to_string()));
                Ok((qzyrium_core::backup::redact_yaml_secrets(&raw), rendered))
            },
            move |res, s, cx| {
                if s.modal_open_gen != gen
                    || s.active_tab != NavTab::Profiles
                    || !s.profiles_ui.items.iter().any(|p| p.id == id)
                {
                    return;
                }
                match res {
                    Ok((raw, rendered)) => {
                        s.closing_dialog = None;
                        s.profiles_ui.diff_raw = raw;
                        s.profiles_ui.diff_rendered = rendered;
                        s.profiles_ui.diff_dialog_id = Some(id);
                    }
                    Err(e) => {
                        s.push_toast(e.to_string(), ToastKind::Error, cx);
                    }
                }
                cx.notify();
            },
        );
    }
}
