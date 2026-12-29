//! Proxy groups/nodes, delay testing, providers, service checks, offline proxies, and globe routes.

use super::{AppState, CoreState, NavTab, ProviderItem, ServiceCheckTab, ToastKind};
use crate::i18n::ActiveI18n;
use gpui::Context;
use qzyrium_core::converter::{
    download_emoji_svg, download_profile_logo, emoji_cache_path, logo_cache_path,
    parse_offline_proxies, split_emoji_segments,
};
use qzyrium_core::geo::{
    fetch_direct_origin_via, resolve_globe_chains, save_cached_globe_origin, LocalGeoIp,
};
use qzyrium_core::service_check::{
    default_service_check_targets, remnawave_geocheck_targets, run_service_checks_for_node,
};
use qzyrium_core::settings::DEFAULT_DELAY_TEST_URL;
use qzyrium_core::{ProxyGroup, ServiceCheckTarget};
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

impl AppState {
    pub fn selectable_proxy_groups(&self) -> impl Iterator<Item = &ProxyGroup> {
        self.proxies_ui.groups.iter().filter(|g| {
            !g.hidden
                && !g.name.eq_ignore_ascii_case("GLOBAL")
                && !g.name.eq_ignore_ascii_case("DIRECT")
                && !g.name.eq_ignore_ascii_case("REJECT")
        })
    }

    pub(super) fn mark_tun_activation(&mut self) {
        self.globe_origin_direct_gen = self.globe_origin_direct_gen.wrapping_add(1);
    }

    fn is_tun_active_or_starting(&self) -> bool {
        self.tun_enabled && matches!(self.core_status, CoreState::Starting | CoreState::Running)
    }

    fn resolve_safe_globe_origin_transport(&self) -> Option<Option<String>> {
        if self.is_tun_active_or_starting() {
            // Never perform a plain `no_proxy` origin lookup while TUN is active/starting:
            // OS packets still enter TUN and get routed through a proxy node in Rule/Global mode.
            // Require the core's authenticated loopback `proxy: DIRECT` probe listener instead.
            self.services.hooks.direct_probe_proxy_url().map(Some)
        } else {
            Some(None)
        }
    }

    pub fn ensure_globe_origin(&mut self, cx: &mut Context<Self>) {
        if self.is_view_inactive()
            || self.active_tab != NavTab::Dashboard
            || self.lite_dashboard
            || self.globe_origin_inflight
            || (self.globe_origin.is_some() && !self.globe_origin_stale)
        {
            return;
        }
        let Some(direct_probe) = self.resolve_safe_globe_origin_transport() else {
            return;
        };
        if self
            .globe_origin_last_attempt
            .is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(60))
        {
            return;
        }
        self.refresh_globe_origin_with(direct_probe, cx);
    }

    pub fn refresh_globe_origin(&mut self, cx: &mut Context<Self>) {
        if self.globe_origin_inflight {
            return;
        }
        let Some(direct_probe) = self.resolve_safe_globe_origin_transport() else {
            return;
        };
        self.refresh_globe_origin_with(direct_probe, cx);
    }

    fn refresh_globe_origin_with(&mut self, direct_probe: Option<String>, cx: &mut Context<Self>) {
        if self.globe_origin_inflight {
            return;
        }
        let used_direct_probe = direct_probe.is_some();
        let expected_direct_gen = self.globe_origin_direct_gen;
        self.globe_origin_inflight = true;
        self.globe_origin_last_attempt = Some(std::time::Instant::now());
        self.spawn_tokio_default(
            cx,
            move |services| async move {
                let origin = fetch_direct_origin_via(direct_probe.as_deref()).await;
                (origin, services.data_dir.clone())
            },
            move |(origin, data_dir), s, cx| {
                s.globe_origin_inflight = false;
                if !used_direct_probe
                    && (s.globe_origin_direct_gen != expected_direct_gen
                        || s.is_tun_active_or_starting())
                {
                    // TUN started while an unproxied `no_proxy` origin check was in flight;
                    // discard the potentially TUN-routed result and allow an immediate retry
                    // via the authenticated `DIRECT` probe once TUN is ready.
                    s.globe_origin_last_attempt = None;
                    s.ensure_globe_origin(cx);
                    return;
                }
                if let Some(pt) = origin {
                    let pt_for_save = pt.clone();
                    s.globe_origin = Some(pt);
                    s.globe_origin_stale = false;
                    s.recompute_globe_locations(cx);
                    s.services.tokio.spawn_blocking(move || {
                        if let Err(err) = save_cached_globe_origin(&data_dir, &pt_for_save) {
                            tracing::warn!("Failed to save globe origin cache: {err}");
                        }
                    });
                    cx.notify();
                }
            },
        );
    }

    pub(super) fn apply_offline_proxies(
        &mut self,
        groups: Vec<ProxyGroup>,
        nodes: Vec<qzyrium_core::ProxyNode>,
    ) {
        self.proxies_ui.nodes = Arc::new(nodes.into_iter().map(|n| (n.name.clone(), n)).collect());
        self.proxies_ui.groups = Arc::new(groups);
        if self.proxies_ui.expanded_groups.is_empty() {
            let first =
                qzyrium_core::resolve_primary_proxy_group(&self.proxies_ui.groups, self.mode)
                    .map(|g| g.name.clone())
                    .or_else(|| {
                        self.selectable_proxy_groups()
                            .next()
                            .map(|g| g.name.clone())
                    });
            if let Some(name) = first {
                self.proxies_ui.expanded_groups.insert(name);
            }
        }
        self.proxies_version = self.proxies_version.wrapping_add(1);
    }

    pub fn load_offline_proxies_from_active_yaml(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.profiles_ui.active_id.clone() else {
            self.load_offline_proxies_from_yaml("");
            return;
        };
        let expected_session = self.session_gen;
        let selected: HashMap<String, String> = self.settings["selectedGroupProxies"]
            .as_object()
            .map(|m| {
                m.iter()
                    .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                    .collect()
            })
            .unwrap_or_default();
        let run_dir = self.services.data_dir.join("run");
        let id_for_read = id.clone();
        self.spawn_tokio_blocking(
            cx,
            move |services| {
                let yaml =
                    std::fs::read_to_string(services.profiles.profile_yaml_path(&id_for_read))
                        .unwrap_or_default();
                Ok(parse_offline_proxies(&yaml, &run_dir, &selected))
            },
            move |res, s, cx| {
                if s.core_status == CoreState::Running
                    || s.session_gen != expected_session
                    || s.profiles_ui.active_id.as_deref() != Some(id.as_str())
                {
                    return;
                }
                if let Ok((groups, nodes)) = res {
                    s.apply_offline_proxies(groups, nodes);
                    s.ensure_proxy_icons_and_emojis_cached(cx);
                    s.recompute_globe_locations(cx);
                    cx.notify();
                }
            },
        );
    }

    pub fn load_offline_proxies_from_yaml(&mut self, yaml: &str) {
        let selected: HashMap<String, String> = self.settings["selectedGroupProxies"]
            .as_object()
            .map(|m| {
                m.iter()
                    .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                    .collect()
            })
            .unwrap_or_default();
        let run_dir = self.services.data_dir.join("run");
        let (groups, nodes) = parse_offline_proxies(yaml, &run_dir, &selected);
        self.apply_offline_proxies(groups, nodes);
    }

    fn insert_emoji_path(&mut self, em: String, path: PathBuf) {
        const MAX_EMOJI_PATHS: usize = 512;
        let map = Arc::make_mut(&mut self.emoji_paths);
        if !map.contains_key(&em) {
            while map.len() >= MAX_EMOJI_PATHS {
                let Some(oldest) = self.emoji_paths_order.pop_front() else {
                    map.clear();
                    break;
                };
                map.remove(&oldest);
            }
            self.emoji_paths_order.push_back(em.clone());
        }
        map.insert(em, path);
    }

    pub fn ensure_proxy_icons_and_emojis_cached(&mut self, cx: &mut Context<Self>) {
        let logos_dir = self.services.data_dir.join("logos");
        let emoji_dir = self.services.data_dir.join("emoji");

        let icon_urls: Vec<String> = self
            .proxies_ui
            .groups
            .iter()
            .filter_map(|g| g.icon.as_deref())
            .chain(
                self.proxies_ui
                    .nodes
                    .values()
                    .filter_map(|n| n.icon.as_deref()),
            )
            .map(str::to_owned)
            .collect();
        let pending_icons = self.collect_pending_logo_urls(&icon_urls);

        let mut pending_emojis: Vec<String> = Vec::new();
        let mut seen_texts: HashSet<u64> = HashSet::new();
        let mut collect_emojis = |text: &str| {
            if text.is_empty() {
                return;
            }
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            text.hash(&mut h);
            if !seen_texts.insert(h.finish()) {
                return;
            }
            for (is_emoji, seg) in split_emoji_segments(text) {
                if !is_emoji
                    || crate::assets::bundled_flag(&seg).is_some()
                    || self.emoji_paths.contains_key(&seg)
                    || self.emoji_cache_inflight.contains(&seg)
                {
                    continue;
                }
                self.emoji_cache_inflight.insert(seg.clone());
                pending_emojis.push(seg);
            }
        };

        for g in self.proxies_ui.groups.iter() {
            collect_emojis(&g.name);
            collect_emojis(&g.now);
            for m in &g.all {
                collect_emojis(m);
            }
        }
        for n in self.proxies_ui.nodes.values() {
            collect_emojis(&n.name);
        }
        for prof in &self.profiles_ui.items {
            collect_emojis(&prof.name);
        }
        for r in self.rules.iter() {
            collect_emojis(&r.proxy);
        }
        for c in self.connections_ui.items.iter() {
            for ch in &c.chains {
                collect_emojis(ch);
            }
        }

        if pending_icons.is_empty() && pending_emojis.is_empty() {
            return;
        }
        let tokio = self.services.tokio.clone();
        let (hit_tx, hit_rx) = tokio::sync::oneshot::channel();
        let (dl_tx, mut dl_rx) = tokio::sync::mpsc::channel::<(
            Option<(String, PathBuf)>,
            Option<(String, PathBuf)>,
            Option<String>,
            Option<String>,
        )>(64);

        let pending_icons_cleanup = pending_icons.clone();
        let pending_emojis_cleanup = pending_emojis.clone();
        let pending_icons_guard = pending_icons.clone();
        let pending_emojis_guard = pending_emojis.clone();
        tokio.spawn(async move {
            use futures_util::stream::{self, StreamExt};
            let (
                cached_icons,
                icons_to_dl,
                cached_emojis,
                emojis_to_dl,
                failed_icons,
                failed_emojis,
            ) = match tokio::task::spawn_blocking({
                let logos_dir = logos_dir.clone();
                let emoji_dir = emoji_dir.clone();
                move || {
                    let mut hit_i: Vec<(String, PathBuf)> = Vec::new();
                    let mut miss_i: Vec<String> = Vec::new();
                    for url in pending_icons {
                        let cached = logo_cache_path(&url, &logos_dir);
                        if cached.exists()
                            && std::fs::metadata(&cached)
                                .map(|m| m.len() > 0)
                                .unwrap_or(false)
                        {
                            hit_i.push((url, cached));
                        } else {
                            miss_i.push(url);
                        }
                    }
                    let mut hit_e: Vec<(String, PathBuf)> = Vec::new();
                    let mut miss_e: Vec<String> = Vec::new();
                    for em in pending_emojis {
                        let cached = emoji_cache_path(&em, &emoji_dir);
                        if cached.exists()
                            && std::fs::metadata(&cached)
                                .map(|m| m.len() > 0)
                                .unwrap_or(false)
                        {
                            hit_e.push((em, cached));
                        } else {
                            miss_e.push(em);
                        }
                    }
                    (hit_i, miss_i, hit_e, miss_e)
                }
            })
            .await
            {
                Ok((hi, mi, he, me)) => (hi, mi, he, me, Vec::new(), Vec::new()),
                Err(_) => (
                    Vec::new(),
                    Vec::new(),
                    Vec::new(),
                    Vec::new(),
                    pending_icons_cleanup,
                    pending_emojis_cleanup,
                ),
            };

            // Phase 1: publish local disk hits immediately before any network I/O begins.
            let _ = hit_tx.send((cached_icons, cached_emojis, failed_icons, failed_emojis));

            if icons_to_dl.is_empty() && emojis_to_dl.is_empty() {
                return;
            }
            // Phase 2: download misses with bounded concurrency (4) and stream partial updates.
            let sem = Arc::new(tokio::sync::Semaphore::new(4));
            let dl_icons = stream::iter(icons_to_dl).for_each_concurrent(4, |url| {
                let sem = sem.clone();
                let logos_dir = logos_dir.clone();
                let dl_tx = dl_tx.clone();
                async move {
                    let _permit = sem.acquire().await.ok();
                    let ok = download_profile_logo(&url, &logos_dir)
                        .await
                        .ok()
                        .map(|p| (url.clone(), p));
                    let _ = dl_tx.send((ok, None, Some(url), None)).await;
                }
            });
            let dl_emojis = stream::iter(emojis_to_dl).for_each_concurrent(4, |em| {
                let sem = sem.clone();
                let emoji_dir = emoji_dir.clone();
                let dl_tx = dl_tx.clone();
                async move {
                    let _permit = sem.acquire().await.ok();
                    let ok = download_emoji_svg(&em, &emoji_dir)
                        .await
                        .ok()
                        .map(|p| (em.clone(), p));
                    let _ = dl_tx.send((None, ok, None, Some(em))).await;
                }
            });
            tokio::join!(dl_icons, dl_emojis);
        });

        cx.spawn(async move |this, cx| {
            if let Ok((hit_i, hit_e, fail_i, fail_e)) = hit_rx.await {
                let _ = this.update(cx, |s, cx| {
                    let changed = !hit_i.is_empty() || !hit_e.is_empty();
                    for url in fail_i {
                        s.logo_cache_inflight.remove(&url);
                    }
                    for em in fail_e {
                        s.emoji_cache_inflight.remove(&em);
                    }
                    for (url, path) in hit_i {
                        s.logo_cache_inflight.remove(&url);
                        s.insert_logo_path(url, path);
                    }
                    for (em, path) in hit_e {
                        s.emoji_cache_inflight.remove(&em);
                        s.insert_emoji_path(em, path);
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
                        for (icon_hit, emoji_hit, done_icon, done_emoji) in batch {
                            if let Some(u) = done_icon {
                                s.logo_cache_inflight.remove(&u);
                            }
                            if let Some(e) = done_emoji {
                                s.emoji_cache_inflight.remove(&e);
                            }
                            if let Some((u, p)) = icon_hit {
                                s.insert_logo_path(u, p);
                                changed = true;
                            }
                            if let Some((e, p)) = emoji_hit {
                                s.insert_emoji_path(e, p);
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
            // Ensure no inflight keys stay stranded if the Tokio task panicked or exited early.
            let _ = this.update(cx, |s, _| {
                for u in pending_icons_guard {
                    s.logo_cache_inflight.remove(&u);
                }
                for e in pending_emojis_guard {
                    s.emoji_cache_inflight.remove(&e);
                }
            });
        })
        .detach();
    }

    pub(crate) fn refresh_service_check_targets(&mut self) {
        self.cached_service_check_targets =
            serde_json::from_value(self.settings["general"]["serviceCheckTargets"].clone())
                .ok()
                .filter(|v: &Vec<ServiceCheckTarget>| !v.is_empty())
                .unwrap_or_else(default_service_check_targets);
    }

    pub fn recompute_globe_locations(&mut self, cx: &mut Context<Self>) {
        if self.is_view_inactive() || self.active_tab != NavTab::Dashboard || self.lite_dashboard {
            return;
        }
        self.globe_compute_gen = self.globe_compute_gen.wrapping_add(1);
        let gen = self.globe_compute_gen;
        let data_dir = self.services.data_dir.clone();
        let origin = self.globe_origin.clone();
        let header = Arc::clone(&self.cached_profile_header);
        let groups = Arc::clone(&self.proxies_ui.groups);
        let nodes = Arc::clone(&self.proxies_ui.nodes);
        let chains: Vec<(Vec<String>, usize)> = self
            .globe_chains
            .iter()
            .map(|(path, count)| (path.clone(), *count))
            .collect();
        let active_mode = (self.core_status == CoreState::Running).then_some(self.mode);

        self.spawn_tokio_blocking(
            cx,
            move |_| {
                let mmdb_path = {
                    let p1 = data_dir.join("run").join("Country.mmdb");
                    let p2 = data_dir.join("run").join("country.mmdb");
                    if p1.exists() {
                        Some(p1)
                    } else if p2.exists() {
                        Some(p2)
                    } else {
                        None
                    }
                };
                let geoip = mmdb_path.as_deref().map(LocalGeoIp::open_cached);
                Ok(resolve_globe_chains(
                    origin,
                    geoip.as_deref(),
                    &header.server_map,
                    &groups,
                    &nodes,
                    chains.iter().map(|(path, count)| (path.as_slice(), *count)),
                    active_mode,
                ))
            },
            move |res, s, cx| {
                if s.globe_compute_gen != gen
                    || s.is_view_inactive()
                    || s.active_tab != NavTab::Dashboard
                    || s.lite_dashboard
                {
                    return;
                }
                if let Ok(next) = res {
                    if *s.globe_locations != next {
                        s.globe_locations = Arc::new(next);
                        s.globe_version = s.globe_version.wrapping_add(1);
                        cx.notify();
                    }
                }
            },
        );
    }

    pub fn fetch_proxies(&mut self, cx: &mut Context<Self>) {
        self.proxies_request = self.proxies_request.wrapping_add(1);
        let request = self.proxies_request;
        let session_gen = self.session_gen;
        self.spawn_tokio(
            cx,
            |services| async move { services.api_client.get_proxies().await },
            move |res, s, cx| {
                if s.session_gen != session_gen || s.proxies_request != request {
                    return;
                }
                if let Ok((mut groups, nodes)) = res {
                    if s.core_status != CoreState::Running {
                        return;
                    }
                    // Preserve optimistic `now`/`fixed` for proxy groups whose switch/reset request is still in flight.
                    if !s.proxy_select_inflight.is_empty() {
                        let sel_map = s.settings["selectedGroupProxies"].as_object();
                        for g in &mut groups {
                            if s.proxy_select_inflight.contains_key(&g.name) {
                                if let Some(opt_now) = sel_map
                                    .and_then(|m| m.get(&g.name))
                                    .and_then(|v| v.as_str())
                                {
                                    g.now = opt_now.to_string();
                                    if qzyrium_core::is_manual_override_group(&g.group_type) {
                                        g.fixed = Some(opt_now.to_string());
                                    }
                                } else if qzyrium_core::is_manual_override_group(&g.group_type) {
                                    g.fixed = None;
                                }
                            }
                        }
                    }
                    for node in &nodes {
                        if let Some(d) = node.delay {
                            s.proxies_ui.delays.insert(node.name.clone(), d as i64);
                        }
                    }
                    qzyrium_core::order_proxy_groups_by_profile(
                        &mut groups,
                        &s.cached_profile_header.proxy_group_order,
                    );
                    s.proxies_ui.nodes =
                        Arc::new(nodes.into_iter().map(|n| (n.name.clone(), n)).collect());
                    s.proxies_ui.groups = Arc::new(groups);
                    prune_proxy_delays(
                        &mut s.proxies_ui.delays,
                        &s.proxies_ui.nodes,
                        &s.proxies_ui.groups,
                    );
                    if s.proxies_ui.expanded_groups.is_empty() {
                        let first =
                            qzyrium_core::resolve_primary_proxy_group(&s.proxies_ui.groups, s.mode)
                                .map(|g| g.name.clone())
                                .or_else(|| {
                                    s.selectable_proxy_groups().next().map(|g| g.name.clone())
                                });
                        if let Some(name) = first {
                            s.proxies_ui.expanded_groups.insert(name);
                        }
                    }
                    s.proxies_version = s.proxies_version.wrapping_add(1);
                    s.ensure_proxy_icons_and_emojis_cached(cx);
                    s.recompute_globe_locations(cx);
                    cx.notify();
                } else if s.core_status != CoreState::Running {
                    s.load_offline_proxies_from_active_yaml(cx);
                    cx.notify();
                }
            },
        );
    }

    pub fn toggle_pin_proxy(&mut self, node_name: String, cx: &mut Context<Self>) {
        let trimmed = node_name.trim();
        if trimmed.is_empty() || trimmed.chars().count() > 256 {
            return;
        }
        let key = trimmed.to_string();
        let was_pinned = self.proxies_ui.pinned_nodes.remove(trimmed);
        if !was_pinned {
            if self.proxies_ui.pinned_nodes.len() >= 256 {
                let msg = cx.t("proxies", "pinLimitReached");
                self.push_toast(msg, ToastKind::Warning, cx);
                return;
            }
            self.proxies_ui.pinned_nodes.insert(key.clone());
        }
        self.proxies_version = self.proxies_version.wrapping_add(1);
        let mut list: Vec<String> = self.proxies_ui.pinned_nodes.iter().cloned().collect();
        list.sort();
        self.save_settings_patch_then(
            json!({ "general": { "pinnedProxies": list } }),
            cx,
            move |saved, s, _cx| {
                if !saved {
                    if was_pinned {
                        if s.proxies_ui.pinned_nodes.len() < 256 {
                            s.proxies_ui.pinned_nodes.insert(key);
                        }
                    } else {
                        s.proxies_ui.pinned_nodes.remove(&key);
                    }
                    s.proxies_version = s.proxies_version.wrapping_add(1);
                }
            },
        );
        cx.notify();
    }

    pub fn select_proxy(&mut self, group: String, proxy: String, cx: &mut Context<Self>) {
        let Some(target_group) = self.proxies_ui.groups.iter().find(|g| g.name == group) else {
            return;
        };
        if !qzyrium_core::is_manually_selectable_group(&target_group.group_type) {
            return;
        }
        let is_override = qzyrium_core::is_manual_override_group(&target_group.group_type);
        let already_inflight = self.proxy_select_inflight.contains_key(&group);
        let current_now = target_group.now.clone();
        let current_fixed = target_group.fixed.clone();
        let already_selected = if is_override {
            current_fixed.as_deref() == Some(proxy.as_str())
        } else {
            current_now == proxy
        };
        if !already_inflight && already_selected {
            return;
        }
        let prev_setting = self.settings["selectedGroupProxies"].get(&group).cloned();
        if let Some(g) = Arc::make_mut(&mut self.proxies_ui.groups)
            .iter_mut()
            .find(|g| g.name == group)
        {
            g.now = proxy.clone();
            if is_override {
                g.fixed = Some(proxy.clone());
            }
            self.proxies_version = self.proxies_version.wrapping_add(1);
        }
        self.settings_mutation_gen = self.settings_mutation_gen.wrapping_add(1);
        if let Some(map) = self.settings["selectedGroupProxies"].as_object_mut() {
            map.insert(group.clone(), json!(proxy));
        } else {
            self.settings["selectedGroupProxies"] = json!({ group.clone(): proxy });
        }
        cx.notify();

        if let Some(flight) = self.proxy_select_inflight.get_mut(&group) {
            flight.pending_intent = Some(super::ProxySelectIntent::Select(proxy));
            return;
        }
        self.proxy_select_inflight.insert(
            group.clone(),
            super::ProxySelectFlight {
                confirmed_now: current_now,
                confirmed_fixed: current_fixed,
                confirmed_setting: prev_setting,
                pending_intent: None,
            },
        );
        let session_gen = self.session_gen;
        self.dispatch_proxy_select(
            group,
            super::ProxySelectIntent::Select(proxy),
            session_gen,
            cx,
        );
    }

    pub fn clear_fixed_proxy(&mut self, group: String, cx: &mut Context<Self>) {
        let Some(target_group) = self.proxies_ui.groups.iter().find(|g| g.name == group) else {
            return;
        };
        if !qzyrium_core::is_manual_override_group(&target_group.group_type) {
            return;
        }
        let already_inflight = self.proxy_select_inflight.contains_key(&group);
        let current_now = target_group.now.clone();
        let current_fixed = target_group.fixed.clone();
        if !already_inflight && current_fixed.is_none() {
            return;
        }
        let prev_setting = self.settings["selectedGroupProxies"].get(&group).cloned();
        let running = self.core_status == CoreState::Running;
        if let Some(g) = Arc::make_mut(&mut self.proxies_ui.groups)
            .iter_mut()
            .find(|g| g.name == group)
        {
            g.fixed = None;
            if !running {
                if let Some(first) = g.all.first() {
                    g.now = first.clone();
                }
            }
            self.proxies_version = self.proxies_version.wrapping_add(1);
        }
        self.settings_mutation_gen = self.settings_mutation_gen.wrapping_add(1);
        if let Some(map) = self.settings["selectedGroupProxies"].as_object_mut() {
            map.remove(&group);
        }
        cx.notify();

        if let Some(flight) = self.proxy_select_inflight.get_mut(&group) {
            flight.pending_intent = Some(super::ProxySelectIntent::ClearFixed);
            return;
        }
        self.proxy_select_inflight.insert(
            group.clone(),
            super::ProxySelectFlight {
                confirmed_now: current_now,
                confirmed_fixed: current_fixed,
                confirmed_setting: prev_setting,
                pending_intent: None,
            },
        );
        let session_gen = self.session_gen;
        self.dispatch_proxy_select(group, super::ProxySelectIntent::ClearFixed, session_gen, cx);
    }

    fn dispatch_proxy_select(
        &mut self,
        group: String,
        intent: super::ProxySelectIntent,
        session_gen: u64,
        cx: &mut Context<Self>,
    ) {
        enum SelectOutcome {
            Ok(u64, serde_json::Value),
            PutOkSaveFailed(anyhow::Error),
            PutFailed(anyhow::Error),
        }

        let auto_close = self.settings["general"]["autoCloseConnection"]
            .as_bool()
            .unwrap_or(false);
        let running = self.core_status == CoreState::Running;
        let write_tx = self.settings_write_tx.clone();
        let group_c = group.clone();
        let group_cb = group.clone();
        let intent_for_task = match &intent {
            super::ProxySelectIntent::Select(p) => Some(p.clone()),
            super::ProxySelectIntent::ClearFixed => None,
        };
        let intent_for_cb = intent_for_task.clone();

        self.spawn_tokio(
            cx,
            move |services| async move {
                if running {
                    let api_res = match &intent_for_task {
                        Some(proxy) => services.api_client.select_proxy(&group, proxy).await,
                        None => services.api_client.clear_fixed_proxy(&group).await,
                    };
                    if let Err(e) = api_res {
                        return Ok(SelectOutcome::PutFailed(e));
                    }
                    if auto_close {
                        let _ = services.api_client.close_all_connections().await;
                    }
                }
                let patch_val = match intent_for_task {
                    Some(proxy) => json!(proxy),
                    None => serde_json::Value::Null,
                };
                match super::settings::write_settings_via_queue(
                    &write_tx,
                    json!({ "selectedGroupProxies": { group_c: patch_val } }),
                )
                .await
                {
                    Ok((seq, updated)) => Ok(SelectOutcome::Ok(seq, updated)),
                    Err(e) => Ok(SelectOutcome::PutOkSaveFailed(e)),
                }
            },
            move |res, s, cx| {
                let outcome = match res {
                    Ok(o) => o,
                    Err(e) => SelectOutcome::PutFailed(e),
                };
                if s.session_gen != session_gen {
                    return;
                }
                let is_override_group = s
                    .proxies_ui
                    .groups
                    .iter()
                    .find(|g| g.name == group_cb)
                    .is_some_and(|g| qzyrium_core::is_manual_override_group(&g.group_type));
                let next_pending = s
                    .proxy_select_inflight
                    .get_mut(&group_cb)
                    .and_then(|flight| {
                        match &outcome {
                            SelectOutcome::Ok(_, _) => match &intent_for_cb {
                                Some(proxy_cb) => {
                                    flight.confirmed_now = proxy_cb.clone();
                                    if is_override_group {
                                        flight.confirmed_fixed = Some(proxy_cb.clone());
                                    }
                                    flight.confirmed_setting = Some(json!(proxy_cb));
                                }
                                None => {
                                    flight.confirmed_fixed = None;
                                    flight.confirmed_setting = None;
                                }
                            },
                            SelectOutcome::PutOkSaveFailed(_) => match &intent_for_cb {
                                Some(proxy_cb) => {
                                    flight.confirmed_now = proxy_cb.clone();
                                    if is_override_group {
                                        flight.confirmed_fixed = Some(proxy_cb.clone());
                                    }
                                }
                                None => {
                                    flight.confirmed_fixed = None;
                                }
                            },
                            SelectOutcome::PutFailed(_) => {}
                        }
                        flight.pending_intent.take()
                    });

                if let Some(next_intent) = next_pending {
                    if let SelectOutcome::Ok(seq, updated) = outcome {
                        s.apply_persisted_settings(seq, updated);
                    }
                    s.dispatch_proxy_select(group_cb, next_intent, session_gen, cx);
                    return;
                }

                let flight = s.proxy_select_inflight.remove(&group_cb);
                match outcome {
                    SelectOutcome::Ok(seq, updated) => {
                        s.apply_persisted_settings(seq, updated);
                        if (intent_for_cb.is_none() || is_override_group)
                            && s.core_status == CoreState::Running
                        {
                            s.fetch_proxies(cx);
                        }
                    }
                    SelectOutcome::PutOkSaveFailed(e) => {
                        // Core already switched; keep UI selection intact and warn about persistence.
                        s.push_toast(e.to_string(), ToastKind::Warning, cx);
                        if (intent_for_cb.is_none() || is_override_group)
                            && s.core_status == CoreState::Running
                        {
                            s.fetch_proxies(cx);
                        }
                    }
                    SelectOutcome::PutFailed(e) => {
                        if let Some(flight) = flight {
                            if let Some(g) = Arc::make_mut(&mut s.proxies_ui.groups)
                                .iter_mut()
                                .find(|g| g.name == group_cb)
                            {
                                g.now = flight.confirmed_now;
                                g.fixed = flight.confirmed_fixed;
                                s.proxies_version = s.proxies_version.wrapping_add(1);
                            }
                            if let Some(map) = s.settings["selectedGroupProxies"].as_object_mut() {
                                match flight.confirmed_setting {
                                    Some(v) => {
                                        map.insert(group_cb.clone(), v);
                                    }
                                    None => {
                                        map.remove(&group_cb);
                                    }
                                }
                            }
                        }
                        s.push_toast(e.to_string(), ToastKind::Error, cx);
                        if s.core_status == CoreState::Running {
                            s.fetch_proxies(cx);
                        }
                    }
                }
                s.recompute_globe_locations(cx);
                cx.notify();
            },
        );
    }

    fn delay_test_config(&self) -> (String, u64, usize) {
        let general = &self.settings["general"];
        let test_url = general["delayTestUrl"]
            .as_str()
            .unwrap_or(DEFAULT_DELAY_TEST_URL)
            .to_string();
        let timeout = general["delayTestTimeout"].as_u64().unwrap_or(5000);
        let concurrency = general["delayTestConcurrency"].as_u64().unwrap_or(6) as usize;
        (test_url, timeout, concurrency)
    }

    fn shared_ping_semaphore(&mut self, concurrency: usize) -> Arc<tokio::sync::Semaphore> {
        let limit = concurrency.clamp(1, 32);
        if let Some((cur_limit, ref sem)) = self.ping_limiter {
            if cur_limit == limit {
                return sem.clone();
            }
        }
        let sem = Arc::new(tokio::sync::Semaphore::new(limit));
        self.ping_limiter = Some((limit, sem.clone()));
        sem
    }

    fn run_batch_delay_test(
        &mut self,
        nodes: Vec<String>,
        group_name: Option<String>,
        cx: &mut Context<Self>,
    ) {
        use futures_util::stream::{self, StreamExt};

        let total = nodes.len();
        if total == 0 {
            return;
        }
        let session_gen = self.session_gen;
        let requested_nodes = nodes.clone();
        match &group_name {
            Some(group) => {
                self.proxies_ui.testing_groups.insert(group.clone());
                self.proxies_ui
                    .testing_group_progress
                    .insert(group.clone(), (0, total));
            }
            None => {
                self.proxies_ui.testing_all = true;
            }
        }
        for n in &nodes {
            self.proxies_ui.testing_nodes.insert(n.clone());
        }
        self.delays_version = self.delays_version.wrapping_add(1);
        cx.notify();

        let (test_url, timeout, concurrency) = self.delay_test_config();
        let limit = concurrency.clamp(1, 32);
        let shared_sem = self.shared_ping_semaphore(limit);
        let api_client = self.services.api_client.clone();
        let tokio = self.services.tokio.clone();
        let (tx, mut rx) = tokio::sync::mpsc::channel::<(String, u32)>(256);

        tokio.spawn(async move {
            stream::iter(nodes)
                .for_each_concurrent(limit, |name| {
                    let permit_sem = shared_sem.clone();
                    let api = api_client.clone();
                    let u = test_url.clone();
                    let tx_i = tx.clone();
                    async move {
                        if tx_i.is_closed() {
                            return;
                        }
                        let delay_opt = tokio::select! {
                            biased;
                            _ = tx_i.closed() => return,
                            res = async {
                                let _permit = permit_sem.acquire().await.ok()?;
                                if tx_i.is_closed() {
                                    return None;
                                }
                                Some(
                                    api.test_delay(&name, Some(u.as_str()), Some(timeout))
                                        .await
                                        .unwrap_or(0),
                                )
                            } => res,
                        };
                        if let Some(delay) = delay_opt {
                            let _ = tx_i.send((name, delay)).await;
                        }
                    }
                })
                .await;
        });

        let flush_batch = move |batch: Vec<(String, u32)>,
                                group_ref: &Option<String>,
                                s: &mut AppState,
                                cx: &mut Context<AppState>| {
            if s.session_gen != session_gen {
                return false;
            }
            let done_inc = batch.len();
            for (name, delay) in batch {
                s.proxies_ui.testing_nodes.remove(&name);
                s.proxies_ui
                    .delays
                    .insert(name, if delay > 0 { delay as i64 } else { -1 });
            }
            if let Some(group) = group_ref {
                if let Some((done, tot)) = s.proxies_ui.testing_group_progress.get_mut(group) {
                    *done = (*done + done_inc).min(*tot);
                }
            }
            s.delays_version = s.delays_version.wrapping_add(1);
            cx.notify();
            true
        };

        cx.spawn(async move |this, cx| {
            let mut batch: Vec<(String, u32)> = Vec::new();
            let mut last_flush = std::time::Instant::now();
            const FLUSH_INTERVAL: std::time::Duration = std::time::Duration::from_millis(120);

            while let Some(first) = rx.recv().await {
                batch.push(first);
                while batch.len() < 256 {
                    match rx.try_recv() {
                        Ok(item) => batch.push(item),
                        Err(_) => break,
                    }
                }
                if last_flush.elapsed() >= FLUSH_INTERVAL || batch.len() >= 32 {
                    let to_flush = std::mem::take(&mut batch);
                    let group_ref = group_name.clone();
                    let keep_going = this
                        .update(cx, |s, cx| flush_batch(to_flush, &group_ref, s, cx))
                        .unwrap_or(false);
                    if !keep_going {
                        return;
                    }
                    last_flush = std::time::Instant::now();
                } else {
                    cx.background_executor()
                        .timer(FLUSH_INTERVAL.saturating_sub(last_flush.elapsed()))
                        .await;
                    while batch.len() < 256 {
                        match rx.try_recv() {
                            Ok(item) => batch.push(item),
                            Err(_) => break,
                        }
                    }
                    let to_flush = std::mem::take(&mut batch);
                    let group_ref = group_name.clone();
                    let keep_going = this
                        .update(cx, |s, cx| flush_batch(to_flush, &group_ref, s, cx))
                        .unwrap_or(false);
                    if !keep_going {
                        return;
                    }
                    last_flush = std::time::Instant::now();
                }
            }

            if !batch.is_empty() {
                let to_flush = std::mem::take(&mut batch);
                let group_ref = group_name.clone();
                let keep_going = this
                    .update(cx, |s, cx| flush_batch(to_flush, &group_ref, s, cx))
                    .unwrap_or(false);
                if !keep_going {
                    return;
                }
            }

            let _ = this.update(cx, |s, cx| {
                if s.session_gen != session_gen {
                    return;
                }
                match group_name {
                    Some(ref group) => {
                        s.proxies_ui.testing_groups.remove(group);
                        s.proxies_ui.testing_group_progress.remove(group);
                    }
                    None => {
                        s.proxies_ui.testing_all = false;
                    }
                }
                for n in &requested_nodes {
                    s.proxies_ui.testing_nodes.remove(n);
                }
                s.delays_version = s.delays_version.wrapping_add(1);
                if s.core_status == CoreState::Running {
                    // Refresh live groups so URLTest/Fallback `now` and `fixed` reflect Mihomo's latest health checks.
                    s.fetch_proxies(cx);
                } else {
                    s.recompute_globe_locations(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn test_node_delay(&mut self, node: String, cx: &mut Context<Self>) {
        if self.core_status != CoreState::Running || self.proxies_ui.testing_nodes.contains(&node) {
            return;
        }
        let session_gen = self.session_gen;
        self.proxies_ui.testing_nodes.insert(node.clone());
        cx.notify();

        let (test_url, timeout, _) = self.delay_test_config();
        let n = node.clone();
        self.spawn_tokio(
            cx,
            move |services| async move {
                services
                    .api_client
                    .test_delay(&n, Some(&test_url), Some(timeout))
                    .await
            },
            move |res, s, cx| {
                if s.session_gen != session_gen {
                    return;
                }
                s.proxies_ui.testing_nodes.remove(&node);
                let val = match res {
                    Ok(ms) if ms > 0 => ms as i64,
                    _ => -1,
                };
                s.proxies_ui.delays.insert(node, val);
                s.delays_version = s.delays_version.wrapping_add(1);
                s.recompute_globe_locations(cx);
                cx.notify();
            },
        );
    }

    pub fn test_group_delay(&mut self, group_name: String, cx: &mut Context<Self>) {
        if self.core_status != CoreState::Running
            || self.proxies_ui.testing_all
            || self.proxies_ui.testing_groups.contains(&group_name)
        {
            return;
        }
        let Some(raw_nodes) = self
            .proxies_ui
            .groups
            .iter()
            .find(|g| g.name == group_name)
            .map(|g| g.all.clone())
        else {
            return;
        };
        let mut unique = HashSet::new();
        let nodes: Vec<String> = raw_nodes
            .into_iter()
            .filter(|n| {
                let up = n.to_ascii_uppercase();
                !matches!(
                    up.as_str(),
                    "DIRECT" | "REJECT" | "REJECT-DROP" | "PASS" | "COMPATIBLE"
                ) && !self.proxies_ui.testing_nodes.contains(n)
                    && unique.insert(n.clone())
            })
            .collect();
        if nodes.is_empty() {
            return;
        }
        self.run_batch_delay_test(nodes, Some(group_name), cx);
    }

    pub fn test_all_proxies_delay(&mut self, cx: &mut Context<Self>) {
        if self.proxies_ui.testing_all
            || !self.proxies_ui.testing_groups.is_empty()
            || self.core_status != CoreState::Running
        {
            return;
        }
        let mut unique = HashSet::new();
        let mut nodes = Vec::new();
        for g in self.selectable_proxy_groups() {
            for n in &g.all {
                let up = n.to_ascii_uppercase();
                if !matches!(
                    up.as_str(),
                    "DIRECT" | "REJECT" | "REJECT-DROP" | "PASS" | "COMPATIBLE"
                ) && unique.insert(n.clone())
                {
                    nodes.push(n.clone());
                }
            }
        }
        if nodes.is_empty() {
            return;
        }
        self.run_batch_delay_test(nodes, None, cx);
    }

    pub fn open_providers_dialog(&mut self, is_proxy: bool, cx: &mut Context<Self>) {
        self.prepare_open_modal();
        self.proxies_ui.providers_open = true;
        self.proxies_ui.providers_is_proxy = is_proxy;
        self.proxies_ui.providers_list.clear();
        self.proxies_ui.providers_error = None;
        self.proxies_ui.providers_loading = true;
        self.fetch_providers(cx);
        cx.notify();
    }

    pub fn fetch_providers(&mut self, cx: &mut Context<Self>) {
        let want_proxy = self.proxies_ui.providers_is_proxy;
        let session_gen = self.session_gen;
        self.proxies_ui.providers_fetch_gen = self.proxies_ui.providers_fetch_gen.wrapping_add(1);
        let fetch_gen = self.proxies_ui.providers_fetch_gen;
        self.proxies_ui.providers_loading = true;
        self.proxies_ui.providers_error = None;
        self.spawn_tokio(
            cx,
            move |services| async move {
                let mut list = Vec::new();
                if want_proxy {
                    let val = services.api_client.get_proxy_providers().await?;
                    if let Some(map) = val.get("providers").and_then(|v| v.as_object()) {
                        for (name, data) in map {
                            let vtype = data["vehicleType"]
                                .as_str()
                                .unwrap_or("Compatible")
                                .to_string();
                            if vtype.eq_ignore_ascii_case("Compatible") {
                                continue;
                            }
                            let count = data["proxies"].as_array().map(|a| a.len()).unwrap_or(0);
                            let updated = data["updatedAt"].as_str().unwrap_or("").to_string();
                            list.push(ProviderItem {
                                name: name.clone(),
                                vehicle_type: vtype,
                                count,
                                updated_at: updated,
                                is_proxy: true,
                            });
                        }
                    }
                } else {
                    let val = services.api_client.get_rule_providers().await?;
                    if let Some(map) = val.get("providers").and_then(|v| v.as_object()) {
                        for (name, data) in map {
                            let vtype = data["vehicleType"].as_str().unwrap_or("File").to_string();
                            let count = data["ruleCount"].as_u64().unwrap_or(0) as usize;
                            let updated = data["updatedAt"].as_str().unwrap_or("").to_string();
                            list.push(ProviderItem {
                                name: name.clone(),
                                vehicle_type: vtype,
                                count,
                                updated_at: updated,
                                is_proxy: false,
                            });
                        }
                    }
                }
                list.sort_by(|a, b| a.name.cmp(&b.name));
                Ok::<Vec<ProviderItem>, anyhow::Error>(list)
            },
            move |res, s, cx| {
                if s.session_gen != session_gen
                    || s.proxies_ui.providers_fetch_gen != fetch_gen
                    || !s.proxies_ui.providers_open
                    || s.proxies_ui.providers_is_proxy != want_proxy
                {
                    return;
                }
                s.proxies_ui.providers_loading = false;
                match res {
                    Ok(items) => {
                        s.proxies_ui.providers_error = None;
                        s.proxies_ui.providers_list = items;
                    }
                    Err(err) => {
                        s.proxies_ui.providers_list.clear();
                        s.proxies_ui.providers_error = Some(Self::localize_error(&err, cx));
                    }
                }
                cx.notify();
            },
        );
    }

    pub fn update_provider(&mut self, name: String, is_proxy: bool, cx: &mut Context<Self>) {
        let session_gen = self.session_gen;
        let key = (is_proxy, name.clone());
        if !self.proxies_ui.updating_providers.insert(key.clone()) {
            return;
        }
        cx.notify();
        let n = name.clone();
        self.spawn_tokio(
            cx,
            move |services| async move {
                if is_proxy {
                    services.api_client.update_proxy_provider(&n).await
                } else {
                    services.api_client.update_rule_provider(&n).await
                }
            },
            move |res, s, cx| {
                s.proxies_ui.updating_providers.remove(&key);
                if s.session_gen != session_gen {
                    cx.notify();
                    return;
                }
                match res {
                    Ok(()) => {
                        let msg = cx.t_args("profiles", "profileUpdated", &[("name", &name)]);
                        s.push_toast(msg, ToastKind::Success, cx);
                        if s.proxies_ui.providers_open
                            && s.proxies_ui.providers_is_proxy == is_proxy
                        {
                            s.fetch_providers(cx);
                        }
                        if is_proxy {
                            s.fetch_proxies(cx);
                        } else {
                            s.providers_version = s.providers_version.wrapping_add(1);
                            s.fetch_rules(cx);
                        }
                    }
                    Err(e) => s.push_toast(e.to_string(), ToastKind::Error, cx),
                }
                cx.notify();
            },
        );
    }

    pub fn run_service_check(
        &mut self,
        node: String,
        tab: ServiceCheckTab,
        cx: &mut Context<Self>,
    ) {
        self.run_service_check_opts(node, tab, false, cx);
    }

    pub fn run_service_check_opts(
        &mut self,
        node: String,
        tab: ServiceCheckTab,
        force: bool,
        cx: &mut Context<Self>,
    ) {
        let same_node = self.proxies_ui.service_check_node.as_deref() == Some(node.as_str());
        if !same_node {
            self.proxies_ui.service_check_geo_cache = None;
            self.proxies_ui.service_check_custom_cache = None;
            self.proxies_ui.service_check_ip_info = None;
        }
        self.prepare_open_modal();
        self.proxies_ui.service_check_node = Some(node.clone());
        self.proxies_ui.service_check_tab = tab;

        if !force {
            let cached = match tab {
                ServiceCheckTab::GeoCheck => self
                    .proxies_ui
                    .service_check_geo_cache
                    .as_ref()
                    .filter(|(n, _)| n == &node)
                    .map(|(_, r)| r.clone()),
                ServiceCheckTab::Custom => self
                    .proxies_ui
                    .service_check_custom_cache
                    .as_ref()
                    .filter(|(n, _)| n == &node)
                    .map(|(_, r)| r.clone()),
            };
            if let Some(results) = cached {
                self.proxies_ui.service_check_running = false;
                self.proxies_ui.service_check_results = results;
                cx.notify();
                return;
            }
        }

        self.proxies_ui.service_check_gen = self.proxies_ui.service_check_gen.wrapping_add(1);
        let gen = self.proxies_ui.service_check_gen;
        self.proxies_ui.service_check_running = true;
        self.proxies_ui.service_check_results.clear();
        if force || !same_node {
            self.proxies_ui.service_check_ip_info = None;
        }
        cx.notify();

        let targets: Vec<ServiceCheckTarget> = match tab {
            ServiceCheckTab::GeoCheck => remnawave_geocheck_targets(),
            ServiceCheckTab::Custom => self.cached_service_check_targets.clone(),
        };

        let mixed_port = self.effective_core.mixed_port.max(1);
        let node_c = node.clone();
        self.spawn_tokio_default(
            cx,
            move |services| async move {
                if let Some(isolated) = services
                    .hooks
                    .run_isolated_service_check(node_c.clone(), targets.clone())
                    .await
                {
                    return isolated;
                }
                run_service_checks_for_node(&services.api_client, mixed_port, &node_c, &targets)
                    .await
            },
            move |(ip_info, results), s, cx| {
                // Ignore stale results if user closed modal or started a newer check
                if s.proxies_ui.service_check_gen != gen
                    || s.proxies_ui.service_check_node.as_deref() != Some(node.as_str())
                {
                    return;
                }
                s.proxies_ui.service_check_running = false;
                if ip_info.is_some() {
                    s.proxies_ui.service_check_ip_info = ip_info;
                }
                match tab {
                    ServiceCheckTab::GeoCheck => {
                        s.proxies_ui.service_check_geo_cache =
                            Some((node.clone(), results.clone()));
                    }
                    ServiceCheckTab::Custom => {
                        s.proxies_ui.service_check_custom_cache =
                            Some((node.clone(), results.clone()));
                    }
                }
                if s.proxies_ui.service_check_tab == tab {
                    s.proxies_ui.service_check_results = results;
                }
                cx.notify();
            },
        );
    }
}

/// Retain delay measurements belonging to any live proxy node OR proxy group.
/// Rust `get_proxies()` places groups only in `groups` (not `nodes`), so checking
/// only `nodes` would wipe latency badges for nested URLTest/Fallback/Smart/Relay groups.
fn prune_proxy_delays(
    delays: &mut std::collections::HashMap<String, i64>,
    nodes: &std::collections::HashMap<String, qzyrium_core::ProxyNode>,
    groups: &[qzyrium_core::ProxyGroup],
) {
    delays.retain(|k, _| nodes.contains_key(k) || groups.iter().any(|g| g.name == *k));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prune_proxy_delays_preserves_nested_group_delays_and_drops_stale() {
        let mut delays = std::collections::HashMap::new();
        delays.insert("Node-A".to_string(), 42);
        delays.insert("Auto-Best".to_string(), 55);
        delays.insert("Removed-Node".to_string(), 100);

        let mut nodes = std::collections::HashMap::new();
        nodes.insert(
            "Node-A".to_string(),
            qzyrium_core::ProxyNode {
                name: "Node-A".to_string(),
                node_type: "ss".to_string(),
                delay: Some(42),
                ..Default::default()
            },
        );
        let groups = vec![qzyrium_core::ProxyGroup {
            name: "Auto-Best".to_string(),
            group_type: "URLTest".to_string(),
            now: "Node-A".to_string(),
            all: vec!["Node-A".to_string()],
            ..Default::default()
        }];

        prune_proxy_delays(&mut delays, &nodes, &groups);
        assert_eq!(delays.get("Node-A"), Some(&42));
        assert_eq!(delays.get("Auto-Best"), Some(&55));
        assert!(!delays.contains_key("Removed-Node"));
    }
}
