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

impl AppState {
    pub fn active_profile(&self) -> Option<&ProfileItem> {
        if let Some(ref id) = self.profiles_ui.active_id {
            self.profiles_ui.items.iter().find(|p| p.id == *id)
        } else {
            self.profiles_ui.items.first()
        }
    }

    pub fn ensure_profile_logos_cached(&mut self, cx: &mut Context<Self>) {
        let logos_dir = self.services.data_dir.join("logos");
        let mut to_download: Vec<String> = Vec::new();
        for prof in &self.profiles_ui.items {
            let Some(url) = prof
                .logo
                .as_deref()
                .map(str::trim)
                .filter(|u| !u.is_empty())
            else {
                continue;
            };
            if self.profiles_ui.logo_paths.contains_key(url) {
                continue;
            }
            let cached = logo_cache_path(url, &logos_dir);
            if cached.exists()
                && std::fs::metadata(&cached)
                    .map(|m| m.len() > 0)
                    .unwrap_or(false)
            {
                self.profiles_ui.logo_paths.insert(url.to_string(), cached);
            } else if !to_download.iter().any(|x| x == url) {
                to_download.push(url.to_string());
            }
        }
        if to_download.is_empty() {
            return;
        }
        self.spawn_tokio_default(
            cx,
            move |_| async move {
                let mut out: Vec<(String, PathBuf)> = Vec::new();
                for url in to_download {
                    if let Ok(path) = download_profile_logo(&url, &logos_dir).await {
                        out.push((url, path));
                    }
                }
                out
            },
            |downloaded, s, cx| {
                if downloaded.is_empty() {
                    return;
                }
                for (url, path) in downloaded {
                    s.profiles_ui.logo_paths.insert(url, path);
                }
                cx.notify();
            },
        );
    }

    pub fn set_active_profile_yaml(&mut self, yaml: &str) {
        self.cached_profile_header = parse_profile_header_fast(yaml);
        self.active_profile_yaml_cache.clear();
        self.active_profile_yaml_cache.shrink_to_fit();
        self.effective_core = ActiveConfigBuilder::from_settings(self.settings.clone())
            .resolve_effective_core_from_header(
                self.cached_profile_header.mixed_port,
                self.cached_profile_header.log_level.as_deref(),
            );
    }

    pub fn check_clipboard(&mut self, cx: &mut Context<Self>) {
        if let Some(item) = cx.read_from_clipboard() {
            if let Some(text) = item.text() {
                let trimmed = text.trim();
                if !is_probable_subscription_url(trimmed) {
                    return;
                }
                let (url, name) = parse_clash_deep_link(trimmed)
                    .unwrap_or_else(|| (trimmed.to_string(), None));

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
            self.clipboard_dismissed.insert(url);
        }
        self.clipboard_name = None;
        cx.notify();
    }

    pub fn import_from_clipboard_banner(&mut self, cx: &mut Context<Self>) {
        let url = self.clipboard_url.take();
        let name = self.clipboard_name.take();
        if let Some(u) = url {
            self.clipboard_dismissed.insert(u.clone());
            self.set_tab(NavTab::Profiles, cx);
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
                cx.notify();
            },
        );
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
                let res = services.profiles.update_all_remote_profiles(opts).await;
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
                            if let Some(p) = s.profiles_ui.items.iter_mut().find(|p| p.id == id) {
                                *p = updated;
                            }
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
                s.ensure_proxy_icons_and_emojis_cached(cx);
                if active_updated {
                    s.set_active_profile_yaml(&active_yaml);
                    if s.core_status == CoreState::Running {
                        s.reload_core_if_running(cx);
                    } else {
                        s.load_offline_proxies_from_yaml(&active_yaml);
                    }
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
        self.spawn_tokio(
            cx,
            move |services| async move {
                let item = services.profiles.add_profile_with_options(dto, opts).await?;
                let active = services.profiles.get_active_profile_id().await;
                if let Some(ref aid) = active {
                    let _ = services
                        .settings
                        .update_value(json!({ "activeProfileId": aid }))
                        .await;
                }
                let active_yaml = services
                    .profiles
                    .get_active_profile_content()
                    .await
                    .unwrap_or_default();
                Ok((item, active, active_yaml))
            },
            |res, s, cx| {
                s.profiles_ui.add_submitting = false;
                match res {
                    Ok((item, active, active_yaml)) => {
                        s.profiles_ui.items.push(item.clone());
                        s.profiles_ui.active_id = active;
                        s.profiles_ui.add_dialog_open = false;
                        s.profiles_ui.add_prefill_url = None;
                        s.profiles_ui.add_prefill_name = None;
                        s.set_active_profile_yaml(&active_yaml);
                        if s.core_status != CoreState::Running {
                            s.load_offline_proxies_from_yaml(&active_yaml);
                        }
                        s.ensure_profile_logos_cached(cx);
                        s.ensure_backgrounds_cached(cx);
                        s.ensure_proxy_icons_and_emojis_cached(cx);
                        let msg = cx.t_args("profiles", "profileAdded", &[("name", &item.name)]);
                        s.push_toast(msg, ToastKind::Success, cx);
                    }
                    Err(e) => {
                        let localized = Self::localize_error(&e, cx);
                        s.profiles_ui.add_error = Some(localized.clone());
                        s.push_toast(localized, ToastKind::Error, cx);
                    }
                }
                cx.notify();
            },
        );
    }

    pub fn activate_profile(&mut self, id: String, cx: &mut Context<Self>) {
        if self.busy || self.profiles_ui.activating_id.is_some() {
            return;
        }
        self.busy = true;
        self.profiles_ui.activating_id = Some(id.clone());
        cx.notify();

        let running = self.core_status == CoreState::Running;
        self.spawn_tokio(
            cx,
            move |services| async move {
                let yaml = services.profiles.get_profile_content(&id).await?;
                let previous = services.profiles.get_active_profile_id().await;
                let old_setting = services.settings.get_value().await["activeProfileId"].clone();
                services
                    .settings
                    .update_value(json!({ "activeProfileId": id }))
                    .await?;
                services.profiles.set_active_profile_id(Some(id.clone())).await;
                if running {
                    if let Err(err) = services.hooks.reload_core().await {
                        services.profiles.set_active_profile_id(previous).await;
                        services
                            .settings
                            .update_value(json!({ "activeProfileId": old_setting }))
                            .await
                            .map_err(|rollback| {
                                anyhow::anyhow!("{err}. Profile rollback: {rollback}")
                            })?;
                        services
                            .hooks
                            .reload_core()
                            .await
                            .map_err(|rollback| {
                                anyhow::anyhow!("{err}. Core rollback: {rollback}")
                            })?;
                        return Err(err);
                    }
                }
                Ok((id, yaml))
            },
            |res, s, cx| {
                s.busy = false;
                s.profiles_ui.activating_id = None;
                match res {
                    Ok((aid, yaml)) => {
                        s.settings["activeProfileId"] = json!(aid);
                        s.profiles_ui.active_id = Some(aid);
                        s.set_active_profile_yaml(&yaml);
                        s.proxies_ui.expanded_groups.clear();
                        s.load_offline_proxies_from_yaml(&yaml);
                        s.ensure_backgrounds_cached(cx);
                        s.ensure_proxy_icons_and_emojis_cached(cx);
                        if s.core_status == CoreState::Running {
                            s.fetch_proxies(cx);
                            s.fetch_rules(cx);
                            s.recompute_globe_locations();
                        }
                    }
                    Err(e) => {
                        s.push_toast(e.to_string(), ToastKind::Error, cx);
                    }
                }
                s.drain_pending_reload(cx);
                cx.notify();
            },
        );
    }

    pub fn update_profile(&mut self, id: String, cx: &mut Context<Self>) {
        self.profiles_ui.updating_ids.insert(id.clone());
        cx.notify();

        let opts = self.build_fetch_options();
        let id_c = id.clone();
        self.spawn_tokio(
            cx,
            move |services| async move {
                let updated = services
                    .profiles
                    .update_profile_with_options(&id_c, opts)
                    .await?;
                let yaml = services
                    .profiles
                    .get_profile_content(&id_c)
                    .await
                    .unwrap_or_default();
                Ok((updated, yaml))
            },
            move |res, s, cx| {
                s.profiles_ui.updating_ids.remove(&id);
                match res {
                    Ok((updated, yaml)) => {
                        let is_active = s.profiles_ui.active_id.as_deref() == Some(id.as_str());
                        if let Some(p) = s.profiles_ui.items.iter_mut().find(|p| p.id == id) {
                            *p = updated.clone();
                        }
                        s.ensure_profile_logos_cached(cx);
                        s.ensure_backgrounds_cached(cx);
                        let msg = cx.t_args("profiles", "profileUpdated", &[("name", &updated.name)]);
                        s.push_toast(msg, ToastKind::Success, cx);
                        if is_active {
                            s.set_active_profile_yaml(&yaml);
                            if s.core_status == CoreState::Running {
                                s.reload_core_if_running(cx);
                            } else {
                                s.load_offline_proxies_from_yaml(&yaml);
                            }
                        }
                        s.ensure_proxy_icons_and_emojis_cached(cx);
                    }
                    Err(e) => s.push_toast(e.to_string(), ToastKind::Error, cx),
                }
                cx.notify();
            },
        );
    }

    pub fn delete_profile(&mut self, id: String, cx: &mut Context<Self>) {
        let was_active = self.profiles_ui.active_id.as_deref() == Some(id.as_str());
        let id_c = id.clone();
        self.spawn_tokio(
            cx,
            move |services| async move {
                services.profiles.delete_profile(&id_c).await?;
                let active = services.profiles.get_active_profile_id().await;
                let _ = services
                    .settings
                    .update_value(json!({ "activeProfileId": active }))
                    .await;
                let active_yaml = services
                    .profiles
                    .get_active_profile_content()
                    .await
                    .unwrap_or_default();
                Ok((active, active_yaml))
            },
            move |res, s, cx| {
                s.profiles_ui.delete_confirm_id = None;
                match res {
                    Ok((active, active_yaml)) => {
                        s.profiles_ui.items.retain(|p| p.id != id);
                        s.profiles_ui.active_id = active;
                        s.modal_open_gen = s.modal_open_gen.wrapping_add(1);
                        if s.profiles_ui.info_dialog_id.as_deref() == Some(id.as_str()) {
                            s.profiles_ui.info_dialog_id = None;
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
                        if was_active {
                            s.set_active_profile_yaml(&active_yaml);
                            if s.core_status == CoreState::Running {
                                if s.profiles_ui.active_id.is_some() {
                                    s.reload_core_if_running(cx);
                                } else {
                                    s.toggle_kernel(cx);
                                }
                            } else {
                                s.load_offline_proxies_from_yaml(&active_yaml);
                            }
                        }
                        let msg = cx.t("profiles", "profileDeleted");
                        s.push_toast(msg, ToastKind::Info, cx);
                    }
                    Err(e) => s.push_toast(e.to_string(), ToastKind::Error, cx),
                }
                cx.notify();
            },
        );
    }

    pub fn save_profile_item(&mut self, updated: ProfileItem, cx: &mut Context<Self>) {
        self.spawn_tokio(
            cx,
            move |services| async move { services.profiles.update_profile_item(updated).await },
            |res, s, cx| {
                match res {
                    Ok(item) => {
                        if let Some(p) = s.profiles_ui.items.iter_mut().find(|p| p.id == item.id) {
                            *p = item;
                        }
                        s.profiles_ui.info_dialog_id = None;
                        let msg = cx.t("profiles", "profileSettingsSaved");
                        s.push_toast(msg, ToastKind::Success, cx);
                    }
                    Err(e) => s.push_toast(e.to_string(), ToastKind::Error, cx),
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
        let is_active = self.profiles_ui.active_id.as_deref() == Some(id.as_str());
        let content_c = content.clone();
        self.spawn_tokio(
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
                services.profiles.save_profile_content(&id, &content_c).await
            },
            move |res, s, cx| {
                match res {
                    Ok(()) => {
                        s.finish_close("file-editor-backdrop");
                        if is_active {
                            s.set_active_profile_yaml(&content);
                            if s.core_status == CoreState::Running {
                                s.reload_core_if_running(cx);
                            } else {
                                s.load_offline_proxies_from_yaml(&content);
                            }
                        }
                        let msg = cx.t("profiles", "profileYamlSaved");
                        s.push_toast(msg, ToastKind::Success, cx);
                    }
                    Err(e) => s.push_toast(e.to_string(), ToastKind::Error, cx),
                }
                cx.notify();
            },
        );
    }

    pub fn open_profile_diff(&mut self, id: String, cx: &mut Context<Self>) {
        self.modal_open_gen = self.modal_open_gen.wrapping_add(1);
        let gen = self.modal_open_gen;
        let id_c = id.clone();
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
                    .unwrap_or_else(|e| format!("# Render error: {}", e));
                Ok((raw, rendered))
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
