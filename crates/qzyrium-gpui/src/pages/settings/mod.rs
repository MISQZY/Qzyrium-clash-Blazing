//! NetworkSettingsPage adapted from `QzyriumVPN/src/renderer/src/pages/NetworkSettingsPage.tsx`.
//! Hub-and-spoke layout:
//! - Settings Hub: Connection Modes 3-way card + AdminElevationNotice, Network Links (SysProxy/TUN/DNS/Sniffer/Resources/Mihomo),
//!   Collapsible General Settings groups (Interface + Custom Themes, Startup, Subscriptions, Connection & Latency,
//!   Service Checks CRUD, Performance & Log Storage, Global Shortcuts, Custom Localizations),
//!   SettingsOverview (Tour Mascot, App Version + Update, Core Version, 4 Folder Openers, Backup/Restore, Diagnostics).
//! - Dedicated Sub-Pages: `NavTab::SysProxy`, `NavTab::Tun`, `NavTab::Mihomo` (with CoreVersionSection, EffectiveCoreSummary, ConfigPreviewDialog).

mod background_crop;
mod banners;
mod config_preview;
mod hub;
mod hub_general;
mod hub_network_general;
mod hub_overview;
mod hub_shortcuts;
mod inputs;
mod mihomo;
mod packs;
mod sysproxy;
mod tun;

use banners::{
    admin_elevation_banner, inline_save_btn, subpage_footer_bar, subpage_header_with_reset,
    subpage_shell,
};
pub(super) use banners::subpage_header;
use inputs::parse_u64_field;

use crate::components::diff_viewer::{DiffCache, YamlLinesCache};
use crate::i18n::ActiveI18n;
use crate::state::{AppState, NavTab, ToastKind};
use gpui::{
    App, Context, Entity, FocusHandle, IntoElement, ParentElement, Pixels, Point, Render,
    ScrollHandle, Styled, Subscription, Window, div, prelude::FluentBuilder as _,
};
use gpui_component::input::{InputState, TextareaState};
use gpui_component::slider::SliderState;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq)]
enum CropDragKind {
    Move,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Clone, Copy)]
struct CropDragState {
    kind: CropDragKind,
    start_pos: Point<Pixels>,
    start_rect: [f32; 4],
    stage_w: f32,
    stage_h: f32,
    img_w: f32,
    img_h: f32,
}

pub struct SettingsPageView {
    state: Entity<AppState>,
    expanded_groups: HashSet<&'static str>,
    loaded_tab: Option<NavTab>,
    last_snapshot_gen: u64,
    last_placeholder_locale: (String, u64),
    tun_admin_prompt: bool,
    hub_scroll: ScrollHandle,
    last_tour_scroll_step: Option<usize>,
    preview_yaml_cache: YamlLinesCache,
    preview_diff_cache: DiffCache,
    // SysProxy inputs
    sp_host_input: Entity<InputState>,
    sp_bypass_input: Entity<TextareaState>,
    sp_pac_input: Entity<TextareaState>,
    // TUN inputs
    tun_mtu_input: Entity<InputState>,
    tun_hijack_input: Entity<TextareaState>,
    // Mihomo Core inputs
    mixed_port_input: Entity<InputState>,
    ctrl_port_input: Entity<InputState>,
    ctrl_secret_input: Entity<InputState>,
    mirror_input: Entity<InputState>,
    core_custom_repo_input: Entity<InputState>,
    core_custom_prefix_input: Entity<InputState>,
    core_custom_tag_input: Entity<InputState>,
    sub_timeout_input: Entity<InputState>,
    // General inputs
    ua_input: Entity<InputState>,
    delay_url_input: Entity<InputState>,
    delay_timeout_input: Entity<InputState>,
    delay_conc_input: Entity<InputState>,
    // Performance / Subscriptions / Connection / Log Storage numeric inputs
    conn_interval_input: Entity<InputState>,
    max_logs_input: Entity<InputState>,
    auto_release_mins_input: Entity<InputState>,
    prof_upd_interval_input: Entity<InputState>,
    prof_stale_hours_input: Entity<InputState>,
    resume_delay_input: Entity<InputState>,
    restart_delay_input: Entity<InputState>,
    restart_max_input: Entity<InputState>,
    app_log_mb_input: Entity<InputState>,
    app_log_arch_input: Entity<InputState>,
    app_log_days_input: Entity<InputState>,
    conn_log_mb_input: Entity<InputState>,
    conn_log_arch_input: Entity<InputState>,
    conn_log_days_input: Entity<InputState>,
    // Advanced TUN inputs (kernel.tun.options)
    tun_device_input: Entity<InputState>,
    tun_udp_timeout_input: Entity<InputState>,
    tun_route_addr_input: Entity<TextareaState>,
    tun_route_excl_input: Entity<TextareaState>,
    // Advanced Core inputs (kernel.options)
    core_iface_input: Entity<InputState>,
    core_fp_input: Entity<InputState>,
    core_ka_idle_input: Entity<InputState>,
    core_ka_interval_input: Entity<InputState>,
    core_http_port_input: Entity<InputState>,
    core_socks_port_input: Entity<InputState>,
    core_bind_addr_input: Entity<InputState>,
    // Service Check add inputs
    svc_name_input: Entity<InputState>,
    svc_url_input: Entity<InputState>,
    svc_codes_input: Entity<InputState>,
    // Optional password input for AES-256-GCM encrypted backup export/import
    backup_password_input: Entity<InputState>,
    // Shortcut inputs (6 global shortcuts) + click-to-record state
    shortcut_inputs: HashMap<&'static str, Entity<InputState>>,
    recording_shortcut: Option<&'static str>,
    shortcut_focus: FocusHandle,
    reset_confirm: bool,
    // Interactive local background crop modal state (normalized [x, y, w, h] in 0..=1)
    crop_session_preview: Option<PathBuf>,
    crop_rect: [f32; 4],
    crop_aspect: Option<f32>,
    crop_drag: Option<CropDragState>,
    bg_blur_slider: Entity<SliderState>,
    _bg_blur_sub: Subscription,
    _input_subs: Vec<Subscription>,
    _sub: Subscription,
}

const SHORTCUT_ACTIONS: &[(&str, &str)] = &[
    ("showWindow", "shortcutShowWindow"),
    ("sysProxy", "shortcutSysProxy"),
    ("tun", "shortcutTun"),
    ("ruleMode", "shortcutRuleMode"),
    ("globalMode", "shortcutGlobalMode"),
    ("directMode", "shortcutDirectMode"),
];

impl SettingsPageView {
    pub(super) fn reset_settings_section(
        &mut self,
        patch: Value,
        appearance: gpui::WindowAppearance,
        cx: &mut Context<Self>,
        on_applied: impl FnOnce(&mut AppState, &mut Context<AppState>) + 'static,
    ) {
        let page_e = cx.entity().downgrade();
        self.state.update(cx, |s, cx| {
            s.save_settings_patch_then(patch, cx, move |saved, s, cx| {
                if saved {
                    let snapshot = s.settings.clone();
                    s.apply_settings_snapshot(&snapshot, appearance, cx);
                    on_applied(s, cx);
                    let _ = page_e.update(cx, |page, cx| {
                        page.loaded_tab = None;
                        cx.notify();
                    });
                    s.push_toast(cx.t("networksettings", "changesSaved"), ToastKind::Success, cx);
                }
            });
        });
    }
}

impl Render for SettingsPageView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (tab, snap_gen, loc_gen) = {
            let s = self.state.read(cx);
            (s.active_tab, s.settings_snapshot_gen, s.localization_gen)
        };
        if self.loaded_tab != Some(tab) || self.last_snapshot_gen != snap_gen {
            if self.loaded_tab != Some(tab) {
                self.recording_shortcut = None;
            }
            self.loaded_tab = Some(tab);
            self.last_snapshot_gen = snap_gen;
            self.sync_inputs_from_settings(window, cx);
        }
        let cur_placeholder_locale = (cx.locale().to_string(), loc_gen);
        if self.last_placeholder_locale != cur_placeholder_locale {
            self.last_placeholder_locale = cur_placeholder_locale;
            self.sync_localized_placeholders(window, cx);
        }

        let (preview_open, crop_session) = {
            let s = self.state.read(cx);
            (s.config_preview_open, s.bg_crop_session.clone())
        };
        if !preview_open
            && (!self.preview_diff_cache.is_empty() || !self.preview_yaml_cache.is_empty())
        {
            self.preview_yaml_cache.clear();
            self.preview_diff_cache.clear();
        }
        if crop_session.is_none() && self.crop_session_preview.is_some() {
            self.crop_session_preview = None;
            self.crop_drag = None;
        }
        let content = match tab {
            NavTab::SysProxy => self.render_sysproxy_subpage(window, cx).into_any_element(),
            NavTab::Tun => self.render_tun_subpage(window, cx).into_any_element(),
            NavTab::Mihomo => self.render_mihomo_subpage(window, cx).into_any_element(),
            _ => self.render_settings_hub(window, cx).into_any_element(),
        };

        div()
            .relative()
            .size_full()
            .child(content)
            .when(preview_open, |el| {
                el.child(self.render_config_preview_dialog(window, cx))
            })
            .when_some(crop_session, |el, session| {
                el.child(self.render_background_crop_dialog(session, window, cx))
            })
    }
}

pub(super) fn format_core_channel_label(channel: &str, cx: &App) -> String {
    match channel {
        "alpha" => format!(
            "{} · {}",
            cx.t("networksettings", "coreTypeMihomo"),
            cx.t("networksettings", "coreVariantAlpha")
        ),
        "prizrak" => cx.t("networksettings", "coreTypePrizrak"),
        "custom" => cx.t("networksettings", "coreTypeCustom"),
        "local" => cx.t("networksettings", "coreTypeLocal"),
        _ => format!(
            "{} · {}",
            cx.t("networksettings", "coreTypeMihomo"),
            cx.t("networksettings", "coreVariantStable")
        ),
    }
}

/// Optimistically update `s.settings`, notify immediately, and persist `patch`.
/// On persistence failure, rolls back `s.settings` and bumps `settings_snapshot_gen`
/// so inputs resync cleanly; on success, invokes `on_saved`.
pub(super) fn apply_optimistic_settings_patch(
    s: &mut AppState,
    patch: Value,
    cx: &mut Context<AppState>,
    apply_optimistic: impl FnOnce(&mut Value),
    on_saved: impl FnOnce(&mut AppState, &mut Context<AppState>) + 'static,
) {
    let prev = s.settings.clone();
    apply_optimistic(&mut s.settings);
    cx.notify();
    s.save_settings_patch_then(patch, cx, move |saved, s, cx| {
        if saved {
            on_saved(s, cx);
        } else {
            s.settings = prev;
            s.settings_snapshot_gen = s.settings_snapshot_gen.wrapping_add(1);
        }
    });
}

fn persist_capture_settings(s: &mut AppState, patch: Value, cx: &mut Context<AppState>) {
    s.save_settings_patch_then(patch, cx, |saved, s, cx| {
        if saved {
            s.reload_core_if_running(cx);
        }
    });
}

fn persist_proxy_settings(s: &mut AppState, patch: Value, cx: &mut Context<AppState>) {
    s.save_settings_patch_then(patch, cx, |saved, s, cx| {
        if saved {
            s.reapply_sys_proxy_if_active(cx);
            s.push_toast(cx.t("networksettings", "changesSaved"), ToastKind::Success, cx);
        }
    });
}
