//! Modal dialogs, toast notifications, tab navigation, and window view suspension.

use super::{AppState, CoreState, NavTab, ToastKind, ToastMessage};
use crate::i18n::ActiveI18n;
use gpui::Context;
use qzyrium_core::geo::LocalGeoIp;
use serde_json::json;
use std::collections::HashMap;
use std::sync::Arc;

const PAGE_DIALOG_IDS: &[&str] = &[
    "bg-crop-backdrop",
    "pack-delete-backdrop",
    "cfg-prev-backdrop",
    "split-tunnel-backdrop",
    "rule-matcher-backdrop",
    "providers-dialog-backdrop",
    "service-check-backdrop",
    "quick-rule-backdrop",
    "conn-details-backdrop",
    "prof-rule-ed-backdrop",
    "file-editor-backdrop",
    "prof-settings-backdrop",
    "prof-qr-backdrop",
    "diff-backdrop",
    "del-prof-backdrop",
    "add-prof-backdrop",
];

impl AppState {
    pub(super) fn close_all_page_modals(&mut self) {
        self.modal_open_gen = self.modal_open_gen.wrapping_add(1);
        for &id in PAGE_DIALOG_IDS {
            self.finish_close(id);
        }
        if !self.whats_new_open && !self.sysproxy_tun_warning_open {
            self.closing_dialog = None;
        }
    }

    fn clear_page_modals_for_tab(&mut self, target_tab: NavTab) {
        self.modal_open_gen = self.modal_open_gen.wrapping_add(1);
        let preserve_deep_link_add =
            target_tab == NavTab::Profiles && self.profiles_ui.add_prefill_url.is_some();
        for &id in PAGE_DIALOG_IDS {
            if preserve_deep_link_add && id == "add-prof-backdrop" {
                continue;
            }
            self.finish_close(id);
        }
        if !self.whats_new_open && !self.sysproxy_tun_warning_open {
            self.closing_dialog = None;
        }
    }

    pub fn set_tab(&mut self, tab: NavTab, cx: &mut Context<Self>) {
        if self.active_tab != tab {
            self.clear_page_modals_for_tab(tab);
            if self.active_tab == NavTab::Rules {
                self.release_rules();
            }
            if self.active_tab == NavTab::Settings {
                qzyrium_core::background::clear_background_memory_cache();
            }
            self.active_tab = tab;
            if tab != NavTab::Dashboard {
                self.globe_chains = HashMap::new();
                #[cfg(windows)]
                LocalGeoIp::clear_cache();
                #[cfg(not(windows))]
                if self.is_low_memory_mode() {
                    LocalGeoIp::clear_cache();
                }
            }
            if !self.needs_connection_rows() && !self.connections_ui.paused {
                self.connections_ui.items = Arc::default();
                self.connections_version = self.connections_version.wrapping_add(1);
            }
            if tab == NavTab::Dashboard {
                self.ensure_globe_origin(cx);
                self.recompute_globe_locations(cx);
                if self.core_status == CoreState::Running {
                    self.fetch_connections(cx);
                }
            } else if tab == NavTab::Proxies && self.core_status == CoreState::Running {
                self.fetch_proxies(cx);
            } else if tab == NavTab::Rules && self.core_status == CoreState::Running {
                self.fetch_rules(cx);
            } else if tab == NavTab::Connections && self.core_status == CoreState::Running {
                self.fetch_connections(cx);
            }
            cx.notify();
        }
    }

    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.sidebar_open = !self.sidebar_open;
        let collapsed = !self.sidebar_open;
        if let Some(gen) = self
            .settings
            .get_mut("general")
            .and_then(|v| v.as_object_mut())
        {
            gen.insert("sidebarCollapsed".to_string(), json!(collapsed));
        }
        self.save_settings_patch(json!({ "general": { "sidebarCollapsed": collapsed } }), cx);
        cx.notify();
    }

    pub fn is_copied(&self, key: &str) -> bool {
        self.copied_feedback_key.as_deref() == Some(key)
    }

    pub fn mark_copied(&mut self, key: impl Into<String>, cx: &mut Context<Self>) {
        self.copied_feedback_gen = self.copied_feedback_gen.wrapping_add(1);
        let gen = self.copied_feedback_gen;
        self.copied_feedback_key = Some(key.into());
        cx.notify();
        self.spawn_after(cx, std::time::Duration::from_millis(1500), move |s, cx| {
            if s.copied_feedback_gen == gen {
                s.copied_feedback_key = None;
                cx.notify();
            }
        });
    }

    pub fn push_toast(
        &mut self,
        message: impl Into<String>,
        kind: ToastKind,
        cx: &mut Context<Self>,
    ) {
        self.push_rich_toast(None, message.into(), None, false, kind, cx);
    }

    pub fn push_rich_toast(
        &mut self,
        title: Option<String>,
        message: String,
        details: Option<String>,
        show_admin_restart: bool,
        kind: ToastKind,
        cx: &mut Context<Self>,
    ) {
        let message = crate::error_i18n::localize_error_message(&message, cx.i18n());
        let id = self.next_toast_id;
        self.next_toast_id += 1;
        let duration_ms = if kind == ToastKind::Error || show_admin_restart {
            10_000
        } else {
            4_000
        };
        self.toasts.push(ToastMessage {
            id,
            title,
            message,
            details,
            details_expanded: false,
            show_admin_restart,
            kind,
            duration_ms,
            remaining_ms: duration_ms,
            started_at: std::time::Instant::now(),
            anim_epoch: 0,
            hovered: false,
        });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
        self.schedule_toast_dismiss(id, 0, duration_ms, cx);
        cx.notify();
    }

    fn schedule_toast_dismiss(&self, id: u64, epoch: u64, delay_ms: u64, cx: &mut Context<Self>) {
        self.spawn_after(
            cx,
            std::time::Duration::from_millis(delay_ms),
            move |s, cx| {
                if s.toasts.iter().any(|t| {
                    t.id == id && t.anim_epoch == epoch && !t.hovered && !t.details_expanded
                }) {
                    s.toasts.retain(|t| t.id != id);
                    cx.notify();
                }
            },
        );
    }

    pub fn set_toast_hovered(&mut self, id: u64, hovered: bool, cx: &mut Context<Self>) {
        let now = std::time::Instant::now();
        let mut reschedule: Option<(u64, u64)> = None;
        let mut remove = false;
        let mut changed = false;
        if let Some(t) = self.toasts.iter_mut().find(|t| t.id == id) {
            if t.hovered != hovered {
                changed = true;
                if hovered {
                    if !t.details_expanded {
                        let elapsed = now.duration_since(t.started_at).as_millis() as u64;
                        t.remaining_ms = t.remaining_ms.saturating_sub(elapsed);
                    }
                    t.hovered = true;
                    t.anim_epoch = t.anim_epoch.wrapping_add(1);
                } else {
                    t.hovered = false;
                    if !t.details_expanded {
                        if t.remaining_ms == 0 {
                            remove = true;
                        } else {
                            t.started_at = now;
                            t.anim_epoch = t.anim_epoch.wrapping_add(1);
                            reschedule = Some((t.anim_epoch, t.remaining_ms));
                        }
                    }
                }
            }
        }
        if remove {
            self.toasts.retain(|t| t.id != id);
            cx.notify();
        } else if changed {
            if let Some((epoch, rem)) = reschedule {
                self.schedule_toast_dismiss(id, epoch, rem, cx);
            }
            cx.notify();
        }
    }

    pub fn toggle_toast_details(&mut self, id: u64, cx: &mut Context<Self>) {
        let now = std::time::Instant::now();
        let mut reschedule: Option<(u64, u64)> = None;
        let mut remove = false;
        let mut changed = false;
        if let Some(t) = self.toasts.iter_mut().find(|t| t.id == id) {
            changed = true;
            t.details_expanded = !t.details_expanded;
            if t.details_expanded {
                if !t.hovered {
                    let elapsed = now.duration_since(t.started_at).as_millis() as u64;
                    t.remaining_ms = t.remaining_ms.saturating_sub(elapsed);
                }
                t.anim_epoch = t.anim_epoch.wrapping_add(1);
            } else if !t.hovered {
                if t.remaining_ms == 0 {
                    remove = true;
                } else {
                    t.started_at = now;
                    t.anim_epoch = t.anim_epoch.wrapping_add(1);
                    reschedule = Some((t.anim_epoch, t.remaining_ms));
                }
            }
        }
        if remove {
            self.toasts.retain(|t| t.id != id);
            cx.notify();
        } else if changed {
            if let Some((epoch, rem)) = reschedule {
                self.schedule_toast_dismiss(id, epoch, rem, cx);
            }
            cx.notify();
        }
    }

    pub fn dismiss_toast(&mut self, id: u64, cx: &mut Context<Self>) {
        self.toasts.retain(|t| t.id != id);
        cx.notify();
    }

    /// The core-only tray mode has no page to display rule or connection rows.
    pub fn set_view_suspended(&mut self, suspended: bool, cx: &mut Context<Self>) {
        if self.view_suspended == suspended {
            return;
        }
        self.view_suspended = suspended;
        if suspended {
            self.release_rules();
            LocalGeoIp::clear_cache();
            self.bg_blur_gen = self.bg_blur_gen.wrapping_add(1);
            self.clear_active_background_image(cx);
            qzyrium_core::background::clear_background_memory_cache();
            self.globe_chains = HashMap::new();
            self.globe_locations = Arc::default();
            self.clear_traffic_history();
            self.proxies_ui.service_check_geo_cache = None;
            self.proxies_ui.service_check_custom_cache = None;
            self.proxies_ui.service_check_results.clear();
            self.proxies_ui.service_check_results.shrink_to_fit();
            self.whats_new_releases.clear();
            self.whats_new_releases.shrink_to_fit();
            const SUSPENDED_LOG_RETAIN: usize = 150;
            if self.logs.len() > SUSPENDED_LOG_RETAIN {
                let drop_count = self.logs.len() - SUSPENDED_LOG_RETAIN;
                self.logs.drain(..drop_count);
                self.logs_version = self.logs_version.wrapping_add(1);
            }
            if self.app_logs.len() > SUSPENDED_LOG_RETAIN {
                let drop_count = self.app_logs.len() - SUSPENDED_LOG_RETAIN;
                self.app_logs.drain(..drop_count);
                self.logs_version = self.logs_version.wrapping_add(1);
            }
            self.logs.shrink_to_fit();
            self.app_logs.shrink_to_fit();
            let low_memory = self.settings["general"]["lowMemoryMode"]
                .as_bool()
                .unwrap_or(false);
            if !self.connections_ui.paused || low_memory {
                self.connections_ui.items = Arc::default();
                if low_memory {
                    self.connections_ui.paused = false;
                }
                self.connections_version = self.connections_version.wrapping_add(1);
            }
        } else {
            self.window_minimized = false;
            self.ensure_background_blur_ready(0, cx);
            if self.active_tab == NavTab::Dashboard {
                self.ensure_globe_origin(cx);
                self.recompute_globe_locations(cx);
            }
            if self.core_status == CoreState::Running {
                match self.active_tab {
                    NavTab::Rules => self.fetch_rules(cx),
                    NavTab::Dashboard | NavTab::Connections => self.fetch_connections(cx),
                    _ => {}
                }
            }
        }
        cx.notify();
    }

    /// Pause live timers and polling while the window is minimized to the taskbar
    /// without tearing down view trees or evicting background blur caches.
    pub fn set_window_minimized(&mut self, minimized: bool, cx: &mut Context<Self>) {
        if self.window_minimized == minimized {
            return;
        }
        self.window_minimized = minimized;
        if !minimized && !self.view_suspended {
            if self.active_tab == NavTab::Dashboard {
                self.ensure_globe_origin(cx);
                self.recompute_globe_locations(cx);
            }
            if self.core_status == CoreState::Running {
                match self.active_tab {
                    NavTab::Rules => self.fetch_rules(cx),
                    NavTab::Dashboard | NavTab::Connections => self.fetch_connections(cx),
                    _ => {}
                }
            }
        }
        cx.notify();
    }

    /// Returns true if any page-level modal is currently open (used to dim & block sidebar/header).
    pub fn has_page_modal_open(&self) -> bool {
        self.page_dialog().is_some()
    }

    fn page_dialog(&self) -> Option<&'static str> {
        if self.bg_crop_session.is_some() {
            return Some("bg-crop-backdrop");
        }
        if self.pending_delete_pack.is_some() {
            return Some("pack-delete-backdrop");
        }
        if self.config_preview_open {
            return Some("cfg-prev-backdrop");
        }
        if self.split_tunnel_open {
            return Some("split-tunnel-backdrop");
        }
        if self.rule_matcher_open {
            return Some("rule-matcher-backdrop");
        }
        if self.proxies_ui.providers_open {
            return Some("providers-dialog-backdrop");
        }
        if self.proxies_ui.service_check_node.is_some() {
            return Some("service-check-backdrop");
        }
        if self.connections_ui.quick_rule_target.is_some() {
            return Some("quick-rule-backdrop");
        }
        if self.connections_ui.selected_id.is_some() {
            return Some("conn-details-backdrop");
        }
        if self.profiles_ui.rule_editor_profile_id.is_some() {
            return Some("prof-rule-ed-backdrop");
        }
        if self.profiles_ui.editor_dialog_id.is_some() {
            return Some("file-editor-backdrop");
        }
        if self.profiles_ui.info_dialog_id.is_some() {
            return Some("prof-settings-backdrop");
        }
        if self.profiles_ui.qr_dialog_id.is_some() {
            return Some("prof-qr-backdrop");
        }
        if self.profiles_ui.diff_dialog_id.is_some() {
            return Some("diff-backdrop");
        }
        if self.profiles_ui.delete_confirm_id.is_some() {
            return Some("del-prof-backdrop");
        }
        if self.profiles_ui.add_dialog_open {
            return Some("add-prof-backdrop");
        }
        None
    }

    fn active_dialog(&self) -> Option<&'static str> {
        if self.whats_new_open {
            Some("whats-new-backdrop")
        } else if self.sysproxy_tun_warning_open {
            Some("sysproxy-tun-warning-backdrop")
        } else {
            self.page_dialog()
        }
    }

    pub fn open_delete_pack_dialog(
        &mut self,
        themes: bool,
        id: String,
        name: String,
        cx: &mut Context<Self>,
    ) {
        self.pending_delete_pack = Some((themes, id, name));
        self.closing_dialog = None;
        self.modal_open_gen = self.modal_open_gen.wrapping_add(1);
        cx.notify();
    }

    pub fn close_active_modal(&mut self, cx: &mut Context<Self>) {
        if self.tour_open {
            self.modal_open_gen = self.modal_open_gen.wrapping_add(1);
            self.tour_open = false;
            self.save_settings_patch(json!({ "general": { "tourCompleted": true } }), cx);
            cx.notify();
            return;
        }
        let Some(id) = self.active_dialog() else {
            return;
        };
        if let Some(close_gen) =
            begin_modal_close_gen(&mut self.modal_open_gen, self.closing_dialog)
        {
            if crate::components::reduced_motion() {
                self.finish_close(id);
            } else {
                self.closing_dialog = Some(id);
                self.spawn_after(cx, crate::components::DIALOG_DURATION, move |s, cx| {
                    if s.modal_open_gen != close_gen || s.closing_dialog != Some(id) {
                        return;
                    }
                    s.closing_dialog = None;
                    // A different dialog may have been opened by an asynchronous action.
                    if s.active_dialog() == Some(id) {
                        s.finish_close(id);
                    }
                    cx.notify();
                });
            }
            cx.notify();
        }
    }

    /// Cancels any in-flight modal close animation so reopening a modal within
    /// `DIALOG_DURATION` is never immediately dismissed by the stale timer.
    pub fn prepare_open_modal(&mut self) {
        self.closing_dialog = None;
        self.modal_open_gen = self.modal_open_gen.wrapping_add(1);
    }

    pub(super) fn finish_close(&mut self, id: &str) {
        match id {
            "whats-new-backdrop" => self.whats_new_open = false,
            "sysproxy-tun-warning-backdrop" => self.sysproxy_tun_warning_open = false,
            "bg-crop-backdrop" => {
                if let Some(session) = self.bg_crop_session.take() {
                    let _ = std::fs::remove_file(session.preview_path);
                }
            }
            "pack-delete-backdrop" => self.pending_delete_pack = None,
            "cfg-prev-backdrop" => {
                self.config_preview_open = false;
                self.config_preview_raw = Default::default();
                self.config_preview_yaml = Default::default();
            }
            "split-tunnel-backdrop" => self.split_tunnel_open = false,
            "rule-matcher-backdrop" => self.rule_matcher_open = false,
            "providers-dialog-backdrop" => {
                self.proxies_ui.providers_open = false;
                self.proxies_ui.providers_fetch_gen =
                    self.proxies_ui.providers_fetch_gen.wrapping_add(1);
                self.proxies_ui.providers_loading = false;
                self.proxies_ui.providers_error = None;
                self.proxies_ui.providers_list = Default::default();
            }
            "service-check-backdrop" => {
                if self.proxies_ui.service_check_node.is_some()
                    || self.proxies_ui.service_check_running
                {
                    self.proxies_ui.service_check_node = None;
                    self.proxies_ui.service_check_running = false;
                    self.proxies_ui.service_check_gen =
                        self.proxies_ui.service_check_gen.wrapping_add(1);
                }
            }
            "quick-rule-backdrop" => self.connections_ui.quick_rule_target = None,
            "conn-details-backdrop" => {
                self.connections_ui.selected_id = None;
                self.connections_ui.selected_snapshot = None;
            }
            "prof-rule-ed-backdrop" => {
                self.rule_editor_session_gen = self.rule_editor_session_gen.wrapping_add(1);
                self.profiles_ui.rule_editor_profile_id = None;
                self.visual_base_rules = Default::default();
                self.visual_rules = Arc::default();
                self.visual_rules_version = self.visual_rules_version.wrapping_add(1);
                self.visual_rules_initial_fingerprint = 0;
                self.rule_editor_targets = Arc::default();
                self.rule_editor_dirty = false;
                self.rule_editor_error = None;
            }
            "file-editor-backdrop" => {
                self.profiles_ui.editor_dialog_id = None;
                self.profiles_ui.editor_original = Default::default();
            }
            "prof-settings-backdrop" => self.profiles_ui.info_dialog_id = None,
            "prof-qr-backdrop" => self.profiles_ui.qr_dialog_id = None,
            "diff-backdrop" => {
                self.profiles_ui.diff_dialog_id = None;
                self.profiles_ui.diff_raw = Default::default();
                self.profiles_ui.diff_rendered = Default::default();
            }
            "del-prof-backdrop" => self.profiles_ui.delete_confirm_id = None,
            "add-prof-backdrop" => {
                self.profiles_ui.add_dialog_open = false;
                self.profiles_ui.add_prefill_url = None;
                self.profiles_ui.add_prefill_name = None;
                self.profiles_ui.add_error = None;
            }
            _ => {}
        }
    }
}

/// Advance `modal_open_gen` only when no modal close animation is already in flight.
/// Advancing while `closing_dialog.is_some()` invalidates the active close timer and
/// permanently soft-locks the modal overlay.
fn begin_modal_close_gen(modal_open_gen: &mut u64, closing_dialog: Option<&str>) -> Option<u64> {
    if closing_dialog.is_some() {
        return None;
    }
    *modal_open_gen = modal_open_gen.wrapping_add(1);
    Some(*modal_open_gen)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn begin_modal_close_gen_does_not_invalidate_in_flight_close() {
        let mut gen = 10u64;
        let first = begin_modal_close_gen(&mut gen, None);
        assert_eq!(first, Some(11));
        assert_eq!(gen, 11);
        // Second rapid Escape while closing_dialog is active must NOT bump gen.
        let second = begin_modal_close_gen(&mut gen, Some("add-prof-backdrop"));
        assert_eq!(second, None);
        assert_eq!(gen, 11);
    }

    #[test]
    fn page_dialog_ids_includes_pack_delete_and_has_no_duplicates() {
        let mut seen = std::collections::HashSet::new();
        for &id in PAGE_DIALOG_IDS {
            assert!(seen.insert(id), "duplicate PAGE_DIALOG_IDS entry: {id}");
        }
        assert!(seen.contains("pack-delete-backdrop"));
        // Verify source parity against page_dialog() return literals so future modals cannot drift.
        let src = include_str!("modals.rs");
        let start = src.find("fn page_dialog(&self)").expect("page_dialog fn");
        let end = src[start..]
            .find("fn active_dialog(&self)")
            .expect("active_dialog fn")
            + start;
        for chunk in src[start..end].split("return Some(\"").skip(1) {
            let id = chunk.split('"').next().unwrap();
            assert!(
                seen.contains(id),
                "page_dialog() returns {id:?} which is missing from PAGE_DIALOG_IDS"
            );
        }
    }
}
