//! NetworkSettingsPage adapted from `QzyriumVPN/src/renderer/src/pages/NetworkSettingsPage.tsx`.
//! Hub-and-spoke layout:
//! - Settings Hub: Connection Modes 3-way card + AdminElevationNotice, Network Links (SysProxy/TUN/DNS/Sniffer/Resources/Mihomo),
//!   Collapsible General Settings groups (Interface + Custom Themes, Startup, Subscriptions, Connection & Latency,
//!   Service Checks CRUD, Performance & Log Storage, Global Shortcuts, Custom Localizations),
//!   SettingsOverview (Tour Mascot, App Version + Update, Core Version, 4 Folder Openers, Backup/Restore, Diagnostics).
//! - Dedicated Sub-Pages: `NavTab::SysProxy`, `NavTab::Tun`, `NavTab::Mihomo` (with CoreVersionSection, EffectiveCoreSummary, ConfigPreviewDialog).

mod background_crop;
mod config_preview;
mod hub;
mod hub_general;
mod hub_network_general;
mod hub_overview;
mod hub_shortcuts;
mod mihomo;
mod packs;
mod sysproxy;
mod tun;

use crate::components::diff_viewer::{DiffCache, YamlLinesCache};
use crate::components::form::{join_json_string_list, warning_callout};
use crate::components::toolbar::toolbar_btn;
use crate::components::{card_frame, lucide_icon, page_heading, page_spacing};
use crate::i18n::ActiveI18n;
use crate::state::{AppState, NavTab, ToastKind};
use crate::theme::{ActiveQzyriumPalette, QzyriumPalette};
use gpui::{
    Animation, AnimationExt as _, AnyElement, App, AppContext, ClickEvent, Context, Div, Entity,
    FocusHandle, InteractiveElement, IntoElement, ParentElement, Pixels, Point, Render,
    ScrollHandle, SharedString, Stateful, StatefulInteractiveElement, Styled, Subscription, Window,
    div, prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use gpui_component::input::{InputEvent, InputState, TextareaState};
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::slider::{SliderEvent, SliderState};
use qzyrium_core::background::MAX_BACKGROUND_BLUR;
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
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let expanded_groups = HashSet::new();

        let shortcut_ph = cx.t("networksettings", "shortcutPlaceholder");
        let pac_ph = cx.t("networksettings", "pacScriptPlaceholder");
        let svc_name_ph = cx.t("networksettings", "serviceName");
        let backup_pw_ph = cx.t("networksettings", "backupPasswordPlaceholder");

        let mut shortcut_inputs = HashMap::new();
        for (key, _) in SHORTCUT_ACTIONS {
            let ph = shortcut_ph.clone();
            shortcut_inputs.insert(
                *key,
                cx.new(|cx| InputState::new(window, cx).placeholder(ph)),
            );
        }

        let sub = cx.observe(&state, |_, _, cx| cx.notify());
        let init_blur = state.read(cx).background_blur.min(MAX_BACKGROUND_BLUR) as f32;
        let bg_blur_slider = cx.new(|_| {
            SliderState::new()
                .min(0.0)
                .max(MAX_BACKGROUND_BLUR as f32)
                .step(1.0)
                .default_value(init_blur)
        });
        let st_blur = state.clone();
        let bg_blur_sub = cx.subscribe(&bg_blur_slider, move |_this, _slider, ev: &SliderEvent, cx| {
            match ev {
                SliderEvent::Change(val) => {
                    let blur = val.end().round().clamp(0.0, MAX_BACKGROUND_BLUR as f32) as u32;
                    st_blur.update(cx, |s, cx| s.set_background_blur(blur, false, cx));
                }
                SliderEvent::Release(val) => {
                    let blur = val.end().round().clamp(0.0, MAX_BACKGROUND_BLUR as f32) as u32;
                    st_blur.update(cx, |s, cx| s.set_background_blur(blur, true, cx));
                }
            }
        });

        let sp_host_input = cx.new(|cx| InputState::new(window, cx).placeholder("127.0.0.1"));
        let sp_bypass_input = cx.new(|cx| TextareaState::new(window, cx).placeholder("localhost\n127.*\n192.168.*\n<local>"));
        let sp_pac_input = cx.new(|cx| TextareaState::new(window, cx).placeholder(pac_ph));
        let tun_mtu_input = cx.new(|cx| InputState::new(window, cx).placeholder("9000"));
        let tun_hijack_input = cx.new(|cx| TextareaState::new(window, cx).placeholder("any:53\ntcp://any:53"));
        let mixed_port_input = cx.new(|cx| InputState::new(window, cx).placeholder("7895"));
        let ctrl_port_input = cx.new(|cx| InputState::new(window, cx).placeholder("9095"));
        let ctrl_secret_input = cx.new(|cx| InputState::new(window, cx).masked(true));
        let mirror_input = cx.new(|cx| InputState::new(window, cx).placeholder("https://gh-proxy.com"));
        let core_custom_repo_input = cx.new(|cx| InputState::new(window, cx).placeholder("legiz-ru/Prizrak-Core"));
        let core_custom_prefix_input = cx.new(|cx| InputState::new(window, cx).placeholder("prizrak-core"));
        let core_custom_tag_input = cx.new(|cx| InputState::new(window, cx).placeholder("latest"));
        let sub_timeout_input = cx.new(|cx| InputState::new(window, cx).placeholder("60"));
        let tun_device_input = cx.new(|cx| InputState::new(window, cx).placeholder("Qzyrium"));
        let tun_udp_timeout_input = cx.new(|cx| InputState::new(window, cx).placeholder("300"));
        let tun_route_addr_input = cx.new(|cx| TextareaState::new(window, cx).placeholder("0.0.0.0/1\n128.0.0.0/1"));
        let tun_route_excl_input = cx.new(|cx| TextareaState::new(window, cx).placeholder("192.168.0.0/16\n10.0.0.0/8"));
        let core_iface_input = cx.new(|cx| InputState::new(window, cx).placeholder("Ethernet"));
        let core_fp_input = cx.new(|cx| InputState::new(window, cx).placeholder("chrome"));
        let core_ka_idle_input = cx.new(|cx| InputState::new(window, cx).placeholder("600"));
        let core_ka_interval_input = cx.new(|cx| InputState::new(window, cx).placeholder("15"));
        let core_http_port_input = cx.new(|cx| InputState::new(window, cx).placeholder("0"));
        let core_socks_port_input = cx.new(|cx| InputState::new(window, cx).placeholder("0"));
        let core_bind_addr_input = cx.new(|cx| InputState::new(window, cx).placeholder("127.0.0.1"));

        let mut input_subs: Vec<Subscription> = Vec::new();
        for inp in [
            &sp_host_input,
            &tun_mtu_input,
            &mixed_port_input,
            &ctrl_port_input,
            &ctrl_secret_input,
            &mirror_input,
            &core_custom_repo_input,
            &core_custom_prefix_input,
            &core_custom_tag_input,
            &sub_timeout_input,
            &tun_device_input,
            &tun_udp_timeout_input,
            &core_iface_input,
            &core_fp_input,
            &core_ka_idle_input,
            &core_ka_interval_input,
            &core_http_port_input,
            &core_socks_port_input,
            &core_bind_addr_input,
        ] {
            input_subs.push(cx.subscribe(inp, |_, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    cx.notify();
                }
            }));
        }
        for ta in [
            &sp_bypass_input,
            &sp_pac_input,
            &tun_hijack_input,
            &tun_route_addr_input,
            &tun_route_excl_input,
        ] {
            input_subs.push(cx.subscribe(ta, |_, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    cx.notify();
                }
            }));
        }

        let last_placeholder_locale = (
            cx.locale().to_string(),
            state.read(cx).localization_gen,
        );
        let shortcut_focus = cx.focus_handle();
        input_subs.push(cx.on_blur(&shortcut_focus, window, |this, _, cx| {
            if this.recording_shortcut.take().is_some() {
                cx.notify();
            }
        }));

        Self {
            state,
            expanded_groups,
            loaded_tab: None,
            last_snapshot_gen: 0,
            last_placeholder_locale,
            tun_admin_prompt: false,
            hub_scroll: ScrollHandle::new(),
            last_tour_scroll_step: None,
            preview_yaml_cache: YamlLinesCache::new(),
            preview_diff_cache: DiffCache::new(),
            sp_host_input,
            sp_bypass_input,
            sp_pac_input,
            tun_mtu_input,
            tun_hijack_input,
            mixed_port_input,
            ctrl_port_input,
            ctrl_secret_input,
            mirror_input,
            core_custom_repo_input,
            core_custom_prefix_input,
            core_custom_tag_input,
            sub_timeout_input,
            ua_input: cx.new(|cx| InputState::new(window, cx).placeholder("clash.meta/qzyrium")),
            delay_url_input: cx.new(|cx| InputState::new(window, cx).placeholder("https://www.gstatic.com/generate_204")),
            delay_timeout_input: cx.new(|cx| InputState::new(window, cx).placeholder("5000")),
            delay_conc_input: cx.new(|cx| InputState::new(window, cx).placeholder("6")),
            conn_interval_input: cx.new(|cx| InputState::new(window, cx).placeholder("2000")),
            max_logs_input: cx.new(|cx| InputState::new(window, cx).placeholder("300")),
            auto_release_mins_input: cx.new(|cx| InputState::new(window, cx).placeholder("5")),
            prof_upd_interval_input: cx.new(|cx| InputState::new(window, cx).placeholder("60")),
            prof_stale_hours_input: cx.new(|cx| InputState::new(window, cx).placeholder("24")),
            resume_delay_input: cx.new(|cx| InputState::new(window, cx).placeholder("5")),
            restart_delay_input: cx.new(|cx| InputState::new(window, cx).placeholder("5")),
            restart_max_input: cx.new(|cx| InputState::new(window, cx).placeholder("3")),
            app_log_mb_input: cx.new(|cx| InputState::new(window, cx).placeholder("10")),
            app_log_arch_input: cx.new(|cx| InputState::new(window, cx).placeholder("20")),
            app_log_days_input: cx.new(|cx| InputState::new(window, cx).placeholder("30")),
            conn_log_mb_input: cx.new(|cx| InputState::new(window, cx).placeholder("10")),
            conn_log_arch_input: cx.new(|cx| InputState::new(window, cx).placeholder("20")),
            conn_log_days_input: cx.new(|cx| InputState::new(window, cx).placeholder("30")),
            tun_device_input,
            tun_udp_timeout_input,
            tun_route_addr_input,
            tun_route_excl_input,
            core_iface_input,
            core_fp_input,
            core_ka_idle_input,
            core_ka_interval_input,
            core_http_port_input,
            core_socks_port_input,
            core_bind_addr_input,
            svc_name_input: cx.new(|cx| InputState::new(window, cx).placeholder(svc_name_ph)),
            svc_url_input: cx.new(|cx| InputState::new(window, cx).placeholder("https://example.com/")),
            svc_codes_input: cx.new(|cx| InputState::new(window, cx).placeholder("200-399")),
            backup_password_input: cx.new(|cx| {
                InputState::new(window, cx)
                    .masked(true)
                    .placeholder(backup_pw_ph)
            }),
            shortcut_inputs,
            recording_shortcut: None,
            shortcut_focus,
            reset_confirm: false,
            crop_session_preview: None,
            crop_rect: [0.0, 0.0, 1.0, 1.0],
            crop_aspect: None,
            crop_drag: None,
            bg_blur_slider,
            _bg_blur_sub: bg_blur_sub,
            _input_subs: input_subs,
            _sub: sub,
        }
    }

    pub fn discard_unsaved(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_inputs_from_settings(window, cx);
        cx.notify();
    }

    pub fn sp_host_input(&self) -> &Entity<InputState> {
        &self.sp_host_input
    }

    pub fn sp_pac_input(&self) -> &Entity<TextareaState> {
        &self.sp_pac_input
    }

    pub fn tun_mtu_input(&self) -> &Entity<InputState> {
        &self.tun_mtu_input
    }

    pub fn mixed_port_input(&self) -> &Entity<InputState> {
        &self.mixed_port_input
    }

    pub fn sub_timeout_input(&self) -> &Entity<InputState> {
        &self.sub_timeout_input
    }

    pub(super) fn sync_inputs_from_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cur_blur = self.state.read(cx).background_blur.min(MAX_BACKGROUND_BLUR) as f32;
        if (self.bg_blur_slider.read(cx).value().end() - cur_blur).abs() > 0.01 {
            self.bg_blur_slider
                .update(cx, |sl, cx| sl.set_value(cur_blur, window, cx));
        }
        let s = self.state.read(cx).settings.clone();
        set_input_str(&self.sp_host_input, &s["sysProxy"]["host"], "127.0.0.1", window, cx);
        let bypass_str = join_json_string_list(&s["sysProxy"]["bypass"]);
        self.sp_bypass_input.update(cx, |i, cx| i.set_value(bypass_str, window, cx));
        self.sp_pac_input.update(cx, |i, cx| {
            i.set_value(s["sysProxy"]["pacScript"].as_str().unwrap_or(""), window, cx);
        });

        set_input_u64(&self.tun_mtu_input, &s["kernel"]["tun"]["mtu"], 9000, window, cx);
        let hijack_str = if s["kernel"]["tun"]["dnsHijack"].is_array() {
            join_json_string_list(&s["kernel"]["tun"]["dnsHijack"])
        } else {
            "any:53\ntcp://any:53".into()
        };
        self.tun_hijack_input.update(cx, |i, cx| i.set_value(hijack_str, window, cx));

        let k = &s["kernel"];
        set_input_u64(&self.mixed_port_input, &k["mixedPort"], 7895, window, cx);
        set_input_u64(&self.ctrl_port_input, &k["controllerPort"], 9095, window, cx);
        set_input_str(&self.ctrl_secret_input, &k["controllerSecret"], "", window, cx);
        set_input_str(&self.mirror_input, &k["coreDownloadMirror"], "", window, cx);
        set_input_str(&self.core_custom_repo_input, &k["coreCustomRepo"], "", window, cx);
        set_input_str(&self.core_custom_prefix_input, &k["coreCustomAssetPrefix"], "", window, cx);
        set_input_str(&self.core_custom_tag_input, &k["coreCustomTag"], "", window, cx);
        set_input_u64(&self.sub_timeout_input, &k["subscriptionTimeoutSeconds"], 60, window, cx);

        let g = &s["general"];
        set_input_str(&self.ua_input, &g["userAgent"], "clash.meta/qzyrium", window, cx);
        set_input_str(&self.delay_url_input, &g["delayTestUrl"], "https://www.gstatic.com/generate_204", window, cx);
        set_input_u64(&self.delay_timeout_input, &g["delayTestTimeout"], 5000, window, cx);
        set_input_u64(&self.delay_conc_input, &g["delayTestConcurrency"], 6, window, cx);
        set_input_u64(&self.conn_interval_input, &g["connectionInterval"], 2000, window, cx);
        set_input_u64(&self.max_logs_input, &g["maxLogs"], 300, window, cx);
        set_input_u64(&self.auto_release_mins_input, &g["autoReleaseWindowMinutes"], 5, window, cx);
        set_input_u64(&self.prof_upd_interval_input, &g["profileUpdateInterval"], 60, window, cx);
        set_input_u64(&self.prof_stale_hours_input, &g["profileStartupMaxAgeHours"], 24, window, cx);
        set_input_u64(&self.resume_delay_input, &g["resumeDelaySeconds"], 5, window, cx);
        set_input_u64(&self.restart_delay_input, &g["coreRestartDelaySeconds"], 5, window, cx);
        set_input_u64(&self.restart_max_input, &g["coreRestartMaxAttempts"], 3, window, cx);
        set_input_u64(&self.app_log_mb_input, &g["appLogMaxSizeMb"], 10, window, cx);
        set_input_u64(&self.app_log_arch_input, &g["appLogArchives"], 20, window, cx);
        set_input_u64(&self.app_log_days_input, &g["appLogRetentionDays"], 30, window, cx);
        set_input_u64(&self.conn_log_mb_input, &g["connectionLogMaxSizeMb"], 10, window, cx);
        set_input_u64(&self.conn_log_arch_input, &g["connectionLogArchives"], 20, window, cx);
        set_input_u64(&self.conn_log_days_input, &g["connectionLogRetentionDays"], 30, window, cx);

        let topts = &k["tun"]["options"];
        set_input_str(&self.tun_device_input, &topts["device"], "", window, cx);
        set_input_opt_u64(&self.tun_udp_timeout_input, &topts["udp-timeout"], window, cx);
        self.tun_route_addr_input.update(cx, |i, cx| {
            i.set_value(join_json_string_list(&topts["route-address"]), window, cx);
        });
        self.tun_route_excl_input.update(cx, |i, cx| {
            i.set_value(join_json_string_list(&topts["route-exclude-address"]), window, cx);
        });

        let kopts = &k["options"];
        set_input_str(&self.core_iface_input, &kopts["interface-name"], "", window, cx);
        set_input_str(&self.core_fp_input, &kopts["global-client-fingerprint"], "", window, cx);
        set_input_opt_u64(&self.core_ka_idle_input, &kopts["keep-alive-idle"], window, cx);
        set_input_opt_u64(&self.core_ka_interval_input, &kopts["keep-alive-interval"], window, cx);
        set_input_opt_u64(&self.core_http_port_input, &kopts["port"], window, cx);
        set_input_opt_u64(&self.core_socks_port_input, &kopts["socks-port"], window, cx);
        set_input_str(&self.core_bind_addr_input, &kopts["bind-address"], "", window, cx);

        for (key, inp) in &self.shortcut_inputs {
            set_input_str(inp, &g["shortcuts"][*key], "", window, cx);
        }
        self.backup_password_input
            .update(cx, |i, cx| i.set_value("", window, cx));
    }

    fn sync_localized_placeholders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shortcut_ph = cx.t("networksettings", "shortcutPlaceholder");
        let pac_ph = cx.t("networksettings", "pacScriptPlaceholder");
        let svc_name_ph = cx.t("networksettings", "serviceName");
        let backup_pw_ph = cx.t("networksettings", "backupPasswordPlaceholder");

        for inp in self.shortcut_inputs.values() {
            let ph = shortcut_ph.clone();
            inp.update(cx, |i, cx| i.set_placeholder(ph, window, cx));
        }
        self.sp_pac_input
            .update(cx, |i, cx| i.set_placeholder(pac_ph, window, cx));
        self.svc_name_input
            .update(cx, |i, cx| i.set_placeholder(svc_name_ph, window, cx));
        self.backup_password_input
            .update(cx, |i, cx| i.set_placeholder(backup_pw_ph, window, cx));
    }

    fn render_group_card<E: IntoElement>(
        &mut self,
        key: &'static str,
        title: String,
        desc: String,
        cx: &mut Context<Self>,
        content: impl FnOnce(&mut Self, &mut Context<Self>) -> E,
    ) -> gpui::Div {
        let p = cx.palette().clone();
        let collapsible = !matches!(key, "interface" | "startup");
        let open = !collapsible || self.expanded_groups.contains(key);
        let icon = match key {
            "interface" => "palette",
            "startup" => "power",
            "subscriptions" | "logStorage" => "file-text",
            "connection" => "activity",
            "service_checks" => "globe",
            "shortcuts" => "keyboard",
            "updates" => "refresh-cw",
            _ => "gauge",
        };
        let header = div()
            .id(SharedString::from(format!("set-grp-{key}")))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .child(
                div().flex_1().min_w(px(0.0)).flex().flex_col().gap(px(4.0))
                    .child(div().flex().items_center().gap(px(8.0))
                        .child(lucide_icon(icon, px(16.0), p.primary))
                        .child(div().text_sm().font_semibold().text_color(p.foreground).child(title)))
                    .child(div().text_xs().line_height(px(19.5)).text_color(p.muted_foreground).child(desc)),
            )
            .when(collapsible, |header| {
                let p_gh = p.clone();
                header
                    .rounded(px(8.0))
                    .mx(px(-6.0))
                    .px(px(6.0))
                    .py(px(4.0))
                    .cursor_pointer()
                    .hover(move |style| {
                        style
                            .bg(crate::theme::mix_hsla(p_gh.muted, 0.45, p_gh.card))
                            .text_color(p_gh.foreground)
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.expanded_groups.remove(key) {
                            this.expanded_groups.insert(key);
                        } else if key == "shortcuts" {
                            this.recording_shortcut = None;
                        }
                        cx.notify();
                    }))
                    .child(lucide_icon(if open { "chevron-down" } else { "chevron-right" },
                        px(16.0), p.muted_foreground))
            });
        let card = card_frame(&p)
            .flex_shrink_0()
            .px(px(18.0))
            .py(px(16.0))
            .child(header);
        if !open {
            return card;
        }
        let body = div().relative().mt(px(10.0)).child(content(self, cx));
        if collapsible && !crate::components::reduced_motion() {
            card.child(body.with_animation(
                SharedString::from(format!("settings-reveal-{key}")),
                Animation::new(std::time::Duration::from_millis(200))
                    .with_easing(crate::components::ease_ui),
                |el, t| el.top(px(-4.0 * (1.0 - t))).opacity(t),
            ))
        } else {
            card.child(body)
        }
    }

    pub(super) fn render_advanced_box(
        &self,
        key: &'static str,
        title: String,
        cx: &Context<Self>,
        body: impl FnOnce(Div) -> Div,
    ) -> Div {
        let p = cx.palette().clone();
        let open = self.expanded_groups.contains(key);
        let toggle_id = SharedString::from(format!("toggle-{}", key.replace('_', "-")));
        div()
            .rounded(px(8.0))
            .border_1()
            .border_color(p.border.opacity(0.7))
            .bg(p.muted.opacity(0.2))
            .flex()
            .flex_col()
            .child(
                div()
                    .id(toggle_id)
                    .px(px(12.0))
                    .py(px(10.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.expanded_groups.remove(key) {
                            this.expanded_groups.insert(key);
                        } else if key == "shortcuts" {
                            this.recording_shortcut = None;
                        }
                        cx.notify();
                    }))
                    .child(div().text_xs().font_semibold().text_color(p.foreground).child(title))
                    .child(lucide_icon(
                        if open { "chevron-down" } else { "chevron-right" },
                        px(14.0),
                        p.muted_foreground,
                    )),
            )
            .when(open, |box_el| {
                box_el.child(body(
                    div()
                        .px(px(12.0))
                        .pb(px(12.0))
                        .flex()
                        .flex_col()
                        .gap(px(10.0)),
                ))
            })
    }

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

fn set_input_str(
    input: &Entity<InputState>,
    val: &Value,
    default: &str,
    window: &mut Window,
    cx: &mut App,
) {
    let text = val.as_str().unwrap_or(default);
    input.update(cx, |i, cx| i.set_value(text, window, cx));
}

fn set_input_u64(
    input: &Entity<InputState>,
    val: &Value,
    default: u64,
    window: &mut Window,
    cx: &mut App,
) {
    let text = val.as_u64().unwrap_or(default).to_string();
    input.update(cx, |i, cx| i.set_value(text, window, cx));
}

fn set_input_opt_u64(
    input: &Entity<InputState>,
    val: &Value,
    window: &mut Window,
    cx: &mut App,
) {
    let text = val.as_u64().map(|v| v.to_string()).unwrap_or_default();
    input.update(cx, |i, cx| i.set_value(text, window, cx));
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

pub(super) fn subpage_shell(
    scroll_id: &'static str,
    window: &Window,
    content: impl FnOnce(Stateful<Div>) -> Stateful<Div>,
    footer: Option<Div>,
) -> Div {
    let (pad, _gap) = page_spacing(window);
    let body = div()
        .id(scroll_id)
        .flex_1()
        .min_h(px(0.0))
        .p(pad)
        .flex()
        .flex_col()
        .gap(px(12.0))
        .when_some(crate::components::page_content_max_width(window), |el, mw| {
            el.w_full().max_w(mw).mx_auto()
        });
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(content(body).overflow_y_scrollbar())
        .when_some(footer, |page, bar| page.child(bar))
}

pub(super) fn admin_elevation_banner(
    p: &QzyriumPalette,
    state: Entity<AppState>,
    id: &'static str,
    cx: &App,
) -> Div {
    #[cfg(windows)]
    let (banner_text, restart_btn) = {
        let warn_hover = p.warning.opacity(0.86);
        let btn = div()
            .id(id)
            .flex_shrink_0()
            .px(px(10.0))
            .py(px(5.0))
            .rounded(px(6.0))
            .bg(p.warning)
            .text_xs()
            .font_medium()
            .whitespace_nowrap()
            .text_color(p.warning_foreground)
            .cursor_pointer()
            .hover(move |st| st.bg(warn_hover))
            .on_click(move |_, _, cx| {
                state.update(cx, |s, cx| s.restart_as_admin(cx));
            })
            .child(cx.t("common", "restartAsAdministrator"));
        (cx.t("networksettings", "tunRequiresAdmin"), Some(btn))
    };
    #[cfg(not(windows))]
    let (banner_text, restart_btn): (String, Option<Stateful<Div>>) = {
        let _ = (state, id);
        (cx.t("networksettings", "tunRequiresPrivilegesUnix"), None)
    };

    div()
        .flex_shrink_0()
        .w_full()
        .px(px(12.0))
        .py(px(10.0))
        .rounded(px(9.0))
        .bg(crate::theme::mix_hsla(p.warning, 0.15, p.card))
        .border_1()
        .border_color(p.warning.opacity(0.38))
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .child(
            div()
                .flex_1()
                .min_w(px(220.0))
                .flex()
                .items_center()
                .gap(px(8.0))
                .text_xs()
                .text_color(p.warning)
                .child(
                    div()
                        .flex_shrink_0()
                        .child(lucide_icon("shield-alert", px(15.0), p.warning)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(banner_text),
                ),
        )
        .when_some(restart_btn, |el, btn| el.child(btn))
}

fn subpage_header_inner(
    p: &QzyriumPalette,
    title: String,
    extra_action: Option<AnyElement>,
    back_label: String,
    on_back: impl Fn(&mut App) + 'static,
) -> Div {
    let back_btn = toolbar_btn(p, "subpage-back-btn", Some("arrow-left"), back_label)
        .on_click(move |_, _, cx| on_back(cx));
    div()
        .flex_shrink_0()
        .flex()
        .items_center()
        .flex_wrap()
        .justify_between()
        .gap(px(14.0))
        .child(page_heading(title, p))
        .child(match extra_action {
            Some(act) => div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .child(act)
                .child(back_btn)
                .into_any_element(),
            None => back_btn.into_any_element(),
        })
}

pub(super) fn subpage_header(
    p: &QzyriumPalette,
    title: String,
    back_label: String,
    on_back: impl Fn(&mut App) + 'static,
) -> impl IntoElement {
    subpage_header_inner(p, title, None, back_label, on_back)
}

pub(super) fn subpage_header_with_reset(
    p: &QzyriumPalette,
    title: String,
    reset_id: &'static str,
    reset_label: String,
    on_reset: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    back_label: String,
    on_back: impl Fn(&mut App) + 'static,
) -> impl IntoElement {
    let reset_btn = toolbar_btn(p, reset_id, Some("rotate-ccw"), reset_label)
        .on_click(on_reset)
        .into_any_element();
    subpage_header_inner(p, title, Some(reset_btn), back_label, on_back)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn subpage_footer_bar(
    p: &QzyriumPalette,
    pad: Pixels,
    notice: Option<String>,
    reset_id: &'static str,
    reset_label: String,
    on_reset: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    save_id: &'static str,
    save_label: String,
    on_save: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    let fg = p.foreground;
    let prim_hover = p.primary.opacity(0.9);
    let reset_btn = div()
        .id(reset_id)
        .px(px(12.0))
        .py(px(7.0))
        .rounded(px(8.0))
        .bg(p.muted)
        .text_xs()
        .text_color(p.muted_foreground)
        .cursor_pointer()
        .hover(move |st| st.text_color(fg))
        .on_click(on_reset)
        .child(reset_label);
    let save_btn = div()
        .id(save_id)
        .flex_shrink_0()
        .px(px(16.0))
        .py(px(7.0))
        .rounded(px(8.0))
        .bg(p.primary)
        .text_xs()
        .font_medium()
        .whitespace_nowrap()
        .text_color(p.primary_foreground)
        .cursor_pointer()
        .hover(move |st| st.bg(prim_hover))
        .on_click(on_save)
        .child(save_label);
    let bar = div()
        .flex_shrink_0()
        .px(pad)
        .py(px(10.0))
        .border_t_1()
        .border_color(p.border)
        .bg(p.card)
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(10.0));
    if let Some(text) = notice {
        bar.child(warning_callout(p, text, true)).child(
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(reset_btn)
                .child(save_btn),
        )
    } else {
        bar.child(reset_btn).child(save_btn)
    }
}

pub(super) fn inline_save_btn(
    p: &QzyriumPalette,
    id: &'static str,
    label: String,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let hover_bg = p.primary.opacity(0.9);
    div()
        .id(id)
        .px(px(12.0))
        .py(px(7.0))
        .rounded(px(7.0))
        .bg(p.primary)
        .text_xs()
        .font_medium()
        .text_color(p.primary_foreground)
        .cursor_pointer()
        .hover(move |st| st.bg(hover_bg))
        .on_click(on_click)
        .child(label)
}

fn persist_capture_settings(s: &mut AppState, patch: Value, cx: &mut Context<AppState>) {
    s.save_settings_patch_then(patch, cx, |saved, s, cx| {
        if saved { s.reload_core_if_running(cx); }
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

pub(super) fn parse_u64_field(
    input: &Entity<InputState>,
    min: u64,
    max: u64,
    field_label: &str,
    state: &Entity<AppState>,
    cx: &mut App,
) -> Option<u64> {
    let raw = input.read(cx).value().trim().to_string();
    let Ok(parsed) = raw.parse::<u64>() else {
        let msg = cx.t_args(
            "networksettings",
            "invalidNumericOption",
            &[("field", field_label)],
        );
        state.update(cx, |s, cx| s.push_toast(msg, ToastKind::Error, cx));
        return None;
    };
    Some(parsed.clamp(min, max))
}
