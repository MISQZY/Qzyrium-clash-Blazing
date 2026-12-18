//! Proxy groups/nodes, delay testing, providers, service checks, offline proxies, and globe routes.

use super::{AppState, CoreState, NavTab, ProviderItem, ServiceCheckTab, ToastKind};
use crate::i18n::ActiveI18n;
use gpui::Context;
use qzyrium_core::converter::{
    download_emoji_svg, download_profile_logo, emoji_cache_path, logo_cache_path,
    parse_offline_proxies, split_emoji_segments,
};
use qzyrium_core::geo::{LocalGeoIp, fetch_direct_origin, resolve_globe_chains};
use qzyrium_core::service_check::{
    default_service_check_targets, remnawave_geocheck_targets, run_service_checks_for_node,
};
use qzyrium_core::ServiceCheckTarget;
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

impl AppState {
    pub fn refresh_globe_origin(&mut self, cx: &mut Context<Self>) {
        self.spawn_tokio_default(
            cx,
            |_| async move { fetch_direct_origin().await },
            |origin, s, cx| {
                s.globe_origin = origin;
                s.recompute_globe_locations();
                cx.notify();
            },
        );
    }

    pub fn load_offline_proxies_from_active_yaml(&mut self) {
        let yaml = self
            .profiles_ui
            .active_id
            .as_deref()
            .and_then(|id| {
                std::fs::read_to_string(self.services.profiles.profile_yaml_path(id)).ok()
            })
            .unwrap_or_default();
        self.load_offline_proxies_from_yaml(&yaml);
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
        if self.proxies_ui.expanded_groups.is_empty() {
            if let Some(first) = groups
                .iter()
                .find(|g| !g.hidden && !g.name.eq_ignore_ascii_case("GLOBAL"))
            {
                self.proxies_ui.expanded_groups.insert(first.name.clone());
            }
        }
        self.proxies_ui.nodes = nodes.into_iter().map(|n| (n.name.clone(), n)).collect();
        self.proxies_ui.groups = groups;
        self.proxies_version = self.proxies_version.wrapping_add(1);
    }

    pub fn ensure_proxy_icons_and_emojis_cached(&mut self, cx: &mut Context<Self>) {
        let logos_dir = self.services.data_dir.join("logos");
        let emoji_dir = self.services.data_dir.join("emoji");
        let mut icons_to_dl: Vec<String> = Vec::new();
        let mut emojis_to_dl: Vec<String> = Vec::new();

        let mut collect_icon = |url_opt: Option<&str>| {
            let Some(url) = url_opt.map(str::trim).filter(|u| !u.is_empty()) else {
                return;
            };
            if self.profiles_ui.logo_paths.contains_key(url) {
                return;
            }
            let cached = logo_cache_path(url, &logos_dir);
            if cached.exists()
                && std::fs::metadata(&cached)
                    .map(|m| m.len() > 0)
                    .unwrap_or(false)
            {
                self.profiles_ui.logo_paths.insert(url.to_string(), cached);
            } else if !icons_to_dl.iter().any(|x| x == url) {
                icons_to_dl.push(url.to_string());
            }
        };

        let mut collect_emojis = |text: &str| {
            for (is_emoji, seg) in split_emoji_segments(text) {
                if !is_emoji
                    || crate::assets::bundled_flag(&seg).is_some()
                    || self.emoji_paths.contains_key(&seg)
                {
                    continue;
                }
                let cached = emoji_cache_path(&seg, &emoji_dir);
                if cached.exists()
                    && std::fs::metadata(&cached)
                        .map(|m| m.len() > 0)
                        .unwrap_or(false)
                {
                    self.emoji_paths.insert(seg, cached);
                } else if !emojis_to_dl.iter().any(|x| x == &seg) {
                    emojis_to_dl.push(seg);
                }
            }
        };

        for g in &self.proxies_ui.groups {
            collect_icon(g.icon.as_deref());
            collect_emojis(&g.name);
            collect_emojis(&g.now);
            for m in &g.all {
                collect_emojis(m);
            }
        }
        for n in self.proxies_ui.nodes.values() {
            collect_icon(n.icon.as_deref());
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

        if icons_to_dl.is_empty() && emojis_to_dl.is_empty() {
            return;
        }
        self.spawn_tokio_default(
            cx,
            move |_| async move {
                let mut out_i: Vec<(String, PathBuf)> = Vec::new();
                for url in icons_to_dl {
                    if let Ok(path) = download_profile_logo(&url, &logos_dir).await {
                        out_i.push((url, path));
                    }
                }
                let mut out_e: Vec<(String, PathBuf)> = Vec::new();
                for em in emojis_to_dl {
                    if let Ok(path) = download_emoji_svg(&em, &emoji_dir).await {
                        out_e.push((em, path));
                    }
                }
                (out_i, out_e)
            },
            |(dl_icons, dl_emojis), s, cx| {
                if dl_icons.is_empty() && dl_emojis.is_empty() {
                    return;
                }
                for (url, path) in dl_icons {
                    s.profiles_ui.logo_paths.insert(url, path);
                }
                for (em, path) in dl_emojis {
                    s.emoji_paths.insert(em, path);
                }
                cx.notify();
            },
        );
    }

    pub(super) fn refresh_service_check_targets(&mut self) {
        self.cached_service_check_targets =
            serde_json::from_value(self.settings["general"]["serviceCheckTargets"].clone())
                .ok()
                .filter(|v: &Vec<ServiceCheckTarget>| !v.is_empty())
                .unwrap_or_else(default_service_check_targets);
    }

    pub fn recompute_globe_locations(&mut self) {
        if self.view_suspended || self.active_tab != NavTab::Dashboard || self.lite_dashboard {
            return;
        }
        let mmdb_path = {
            let p1 = self.services.data_dir.join("run").join("Country.mmdb");
            let p2 = self.services.data_dir.join("run").join("country.mmdb");
            if p1.exists() {
                Some(p1)
            } else if p2.exists() {
                Some(p2)
            } else {
                None
            }
        };
        let geoip = mmdb_path.as_deref().map(LocalGeoIp::open_cached);
        let next = resolve_globe_chains(
            self.globe_origin.clone(),
            geoip.as_deref(),
            &self.cached_profile_header.server_map,
            &self.proxies_ui.groups,
            &self.proxies_ui.nodes,
            self.globe_chains
                .iter()
                .map(|(path, count)| (path.as_slice(), *count)),
            (self.core_status == CoreState::Running).then_some(self.mode.to_vpn_mode()),
        );
        if *self.globe_locations == next {
            return;
        }
        self.globe_locations = Arc::new(next);
        self.globe_version = self.globe_version.wrapping_add(1);
    }

    pub fn fetch_proxies(&mut self, cx: &mut Context<Self>) {
        self.spawn_tokio(
            cx,
            |services| async move { services.api_client.get_proxies().await },
            |res, s, cx| {
                if let Ok((groups, nodes)) = res {
                    if s.proxies_ui.expanded_groups.is_empty() {
                        if let Some(first) = groups
                            .iter()
                            .find(|g| !g.hidden && !g.name.eq_ignore_ascii_case("GLOBAL"))
                        {
                            s.proxies_ui.expanded_groups.insert(first.name.clone());
                        }
                    }
                    for node in &nodes {
                        if let Some(d) = node.delay {
                            s.proxies_ui.delays.insert(node.name.clone(), d as i64);
                        }
                    }
                    s.proxies_ui.nodes = nodes.into_iter().map(|n| (n.name.clone(), n)).collect();
                    s.proxies_ui.groups = groups;
                    s.proxies_version = s.proxies_version.wrapping_add(1);
                    s.ensure_proxy_icons_and_emojis_cached(cx);
                    s.recompute_globe_locations();
                    cx.notify();
                } else if s.core_status != CoreState::Running {
                    s.load_offline_proxies_from_active_yaml();
                    s.ensure_proxy_icons_and_emojis_cached(cx);
                    cx.notify();
                }
            },
        );
    }

    pub fn select_proxy(&mut self, group: String, proxy: String, cx: &mut Context<Self>) {
        let prev_now = self
            .proxies_ui
            .groups
            .iter()
            .find(|g| g.name == group)
            .map(|g| g.now.clone());
        let prev_setting = self.settings["selectedGroupProxies"].get(&group).cloned();
        if let Some(g) = self.proxies_ui.groups.iter_mut().find(|g| g.name == group) {
            g.now = proxy.clone();
        }
        if let Some(map) = self.settings["selectedGroupProxies"].as_object_mut() {
            map.insert(group.clone(), json!(proxy));
        } else {
            self.settings["selectedGroupProxies"] = json!({ group.clone(): proxy });
        }
        cx.notify();

        let auto_close = self.settings["general"]["autoCloseConnection"]
            .as_bool()
            .unwrap_or(false);
        let running = self.core_status == CoreState::Running;
        let group_c = group.clone();
        let proxy_c = proxy.clone();
        let group_rb = group.clone();
        let proxy_rb = proxy.clone();
        self.spawn_tokio(
            cx,
            move |services| async move {
                if running {
                    services.api_client.select_proxy(&group, &proxy).await?;
                    if auto_close {
                        let _ = services.api_client.close_all_connections().await;
                    }
                }
                // Persist selection in selectedGroupProxies
                let current = services.settings.get_value().await;
                let mut map = current["selectedGroupProxies"]
                    .as_object()
                    .cloned()
                    .unwrap_or_default();
                map.insert(group_c, json!(proxy_c));
                let _ = services
                    .settings
                    .update_value(json!({ "selectedGroupProxies": map }))
                    .await;
                Ok(())
            },
            move |res, s, cx| {
                if let Err(e) = res {
                    if let Some(prev) = prev_now {
                        if let Some(g) = s
                            .proxies_ui
                            .groups
                            .iter_mut()
                            .find(|g| g.name == group_rb && g.now == proxy_rb)
                        {
                            g.now = prev;
                        }
                    }
                    if let Some(map) = s.settings["selectedGroupProxies"].as_object_mut() {
                        if map.get(&group_rb).and_then(|v| v.as_str()) == Some(proxy_rb.as_str()) {
                            match prev_setting {
                                Some(v) => {
                                    map.insert(group_rb.clone(), v);
                                }
                                None => {
                                    map.remove(&group_rb);
                                }
                            }
                        }
                    }
                    s.push_toast(e.to_string(), ToastKind::Error, cx);
                }
                s.recompute_globe_locations();
                cx.notify();
            },
        );
    }

    pub fn test_node_delay(&mut self, node: String, cx: &mut Context<Self>) {
        let session_gen = self.session_gen;
        self.proxies_ui.testing_nodes.insert(node.clone());
        cx.notify();

        let test_url = self.settings["general"]["delayTestUrl"]
            .as_str()
            .unwrap_or("https://www.gstatic.com/generate_204")
            .to_string();
        let timeout = self.settings["general"]["delayTestTimeout"]
            .as_u64()
            .unwrap_or(5000);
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
                s.recompute_globe_locations();
                cx.notify();
            },
        );
    }

    pub fn test_group_delay(&mut self, group_name: String, cx: &mut Context<Self>) {
        let Some(group) = self.proxies_ui.groups.iter().find(|g| g.name == group_name) else {
            return;
        };
        let session_gen = self.session_gen;
        let nodes: Vec<String> = group.all.clone();
        let requested_nodes = nodes.clone();
        self.proxies_ui.testing_groups.insert(group_name.clone());
        for n in &nodes {
            self.proxies_ui.testing_nodes.insert(n.clone());
        }
        cx.notify();

        let test_url = self.settings["general"]["delayTestUrl"]
            .as_str()
            .unwrap_or("https://www.gstatic.com/generate_204")
            .to_string();
        let timeout = self.settings["general"]["delayTestTimeout"]
            .as_u64()
            .unwrap_or(5000);
        let concurrency = self.settings["general"]["delayTestConcurrency"]
            .as_u64()
            .unwrap_or(6) as usize;

        self.spawn_tokio_default(
            cx,
            move |services| async move {
                services
                    .api_client
                    .test_delays_concurrent(nodes, Some(test_url), Some(timeout), concurrency)
                    .await
            },
            move |results, s, cx| {
                if s.session_gen != session_gen {
                    return;
                }
                s.proxies_ui.testing_groups.remove(&group_name);
                for n in &requested_nodes {
                    s.proxies_ui.testing_nodes.remove(n);
                }
                for (name, delay) in results {
                    s.proxies_ui
                        .delays
                        .insert(name, if delay > 0 { delay as i64 } else { -1 });
                }
                s.recompute_globe_locations();
                cx.notify();
            },
        );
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
        for g in &self.proxies_ui.groups {
            if g.hidden || g.name.eq_ignore_ascii_case("GLOBAL") {
                continue;
            }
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
        let session_gen = self.session_gen;
        let requested_nodes = nodes.clone();
        self.proxies_ui.testing_all = true;
        for n in &nodes {
            self.proxies_ui.testing_nodes.insert(n.clone());
        }
        cx.notify();

        let test_url = self.settings["general"]["delayTestUrl"]
            .as_str()
            .unwrap_or("https://www.gstatic.com/generate_204")
            .to_string();
        let timeout = self.settings["general"]["delayTestTimeout"]
            .as_u64()
            .unwrap_or(5000);
        let concurrency = self.settings["general"]["delayTestConcurrency"]
            .as_u64()
            .unwrap_or(6) as usize;

        self.spawn_tokio_default(
            cx,
            move |services| async move {
                services
                    .api_client
                    .test_delays_concurrent(nodes, Some(test_url), Some(timeout), concurrency)
                    .await
            },
            move |results, s, cx| {
                if s.session_gen != session_gen {
                    return;
                }
                s.proxies_ui.testing_all = false;
                for n in &requested_nodes {
                    s.proxies_ui.testing_nodes.remove(n);
                }
                for (name, delay) in results {
                    s.proxies_ui
                        .delays
                        .insert(name, if delay > 0 { delay as i64 } else { -1 });
                }
                s.recompute_globe_locations();
                cx.notify();
            },
        );
    }

    pub fn open_providers_dialog(&mut self, is_proxy: bool, cx: &mut Context<Self>) {
        self.proxies_ui.providers_open = true;
        self.proxies_ui.providers_is_proxy = is_proxy;
        self.fetch_providers(cx);
        cx.notify();
    }

    pub fn fetch_providers(&mut self, cx: &mut Context<Self>) {
        let want_proxy = self.proxies_ui.providers_is_proxy;
        self.spawn_tokio_default(
            cx,
            move |services| async move {
                let mut list = Vec::new();
                if want_proxy {
                    if let Ok(val) = services.api_client.get_proxy_providers().await {
                        if let Some(map) = val.get("providers").and_then(|v| v.as_object()) {
                            for (name, data) in map {
                                let vtype = data["vehicleType"]
                                    .as_str()
                                    .unwrap_or("Compatible")
                                    .to_string();
                                if vtype.eq_ignore_ascii_case("Compatible") {
                                    continue;
                                }
                                let count =
                                    data["proxies"].as_array().map(|a| a.len()).unwrap_or(0);
                                let updated =
                                    data["updatedAt"].as_str().unwrap_or("").to_string();
                                list.push(ProviderItem {
                                    name: name.clone(),
                                    vehicle_type: vtype,
                                    count,
                                    updated_at: updated,
                                    is_proxy: true,
                                });
                            }
                        }
                    }
                } else if let Ok(val) = services.api_client.get_rule_providers().await {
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
                list
            },
            |items, s, cx| {
                s.proxies_ui.providers_list = items;
                cx.notify();
            },
        );
    }

    pub fn update_provider(&mut self, name: String, is_proxy: bool, cx: &mut Context<Self>) {
        let session_gen = self.session_gen;
        self.proxies_ui.updating_providers.insert(name.clone());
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
                s.proxies_ui.updating_providers.remove(&name);
                if s.session_gen != session_gen {
                    cx.notify();
                    return;
                }
                match res {
                    Ok(()) => {
                        let msg = cx.t_args("profiles", "profileUpdated", &[("name", &name)]);
                        s.push_toast(msg, ToastKind::Success, cx);
                        s.fetch_providers(cx);
                        if is_proxy {
                            s.fetch_proxies(cx);
                        } else {
                            s.fetch_rules(cx);
                        }
                    }
                    Err(e) => s.push_toast(e.to_string(), ToastKind::Error, cx),
                }
                cx.notify();
            },
        );
    }

    pub fn run_service_check(&mut self, node: String, tab: ServiceCheckTab, cx: &mut Context<Self>) {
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
