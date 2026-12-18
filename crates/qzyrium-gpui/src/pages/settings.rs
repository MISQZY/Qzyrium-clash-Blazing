//! NetworkSettingsPage adapted from `QzyriumVPN/src/renderer/src/pages/NetworkSettingsPage.tsx`.
//! Hub-and-spoke layout:
//! - Settings Hub: Connection Modes 3-way card + AdminElevationNotice, Network Links (SysProxy/TUN/DNS/Sniffer/Resources/Mihomo),
//!   Collapsible General Settings groups (Interface + Custom Themes, Startup, Subscriptions, Connection & Latency,
//!   Service Checks CRUD, Performance & Log Storage, Global Shortcuts, Custom Localizations),
//!   SettingsOverview (Tour Mascot, App Version + Update, Core Version, 4 Folder Openers, Backup/Restore, Diagnostics).
//! - Dedicated Sub-Pages: `NavTab::SysProxy`, `NavTab::Tun`, `NavTab::Mihomo` (with CoreVersionSection, EffectiveCoreSummary, ConfigPreviewDialog).

use crate::components::tour::{MascotPose, render_tour_mascot};
use crate::components::{
    app_tooltip, lucide_icon, modal_backdrop, render_switch_visual, tour_target_probe,
};
use crate::components::{page_heading, page_spacing};
use crate::i18n::ActiveI18n;
use crate::state::{AppState, NavTab, SidebarPosition, ToastKind};
use crate::theme::{ActiveQzyriumPalette, QzyriumPalette};
use gpui::{
    Animation, AnimationExt as _, App, AppContext, Context, Entity, FocusHandle, InteractiveElement,
    IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ObjectFit, ParentElement, Pixels, Point, Render, ScrollHandle, SharedString,
    StatefulInteractiveElement, Styled, StyledImage, Subscription, UniformListScrollHandle, Window,
    div, img, point, prelude::FluentBuilder as _, px, uniform_list,
};
use gpui_component::{Sizable, StyledExt};
use gpui_component::button::Button;
use gpui_component::menu::{DropdownMenu, PopupMenuItem};
use gpui_component::input::{Input, InputState, Textarea, TextareaState};
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::slider::{Slider, SliderEvent, SliderState};
use qzyrium_core::ServiceCheckTarget;
use qzyrium_core::background::{BackgroundCropRect, MAX_BACKGROUND_BLUR, PreparedBackgroundCrop};
use qzyrium_core::service_check::{default_service_check_targets, validate_service_check_targets};
use serde_json::{Value, json};
use similar::ChangeTag;
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::rc::Rc;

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

fn diff_fp(a: &str, b: &str) -> u64 {
    let mut h = DefaultHasher::new();
    a.len().hash(&mut h);
    b.len().hash(&mut h);
    a.hash(&mut h);
    b.hash(&mut h);
    h.finish()
}

type NetworkRow = (&'static str, String, String, NavTab, &'static str, Option<(&'static str, bool)>);

pub struct SettingsPageView {
    state: Entity<AppState>,
    expanded_groups: HashSet<&'static str>,
    loaded_tab: Option<NavTab>,
    tun_admin_prompt: bool,
    hub_scroll: ScrollHandle,
    last_tour_scroll_step: Option<usize>,
    preview_yaml_key: u64,
    preview_yaml_lines: Rc<Vec<SharedString>>,
    preview_yaml_scroll: UniformListScrollHandle,
    preview_diff_key: u64,
    preview_diff_lines: Rc<Vec<(ChangeTag, SharedString)>>,
    preview_diff_paired: Rc<Vec<(super::DiffCell, super::DiffCell)>>,
    preview_diff_scroll: UniformListScrollHandle,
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

        Self {
            state,
            expanded_groups,
            loaded_tab: None,
            tun_admin_prompt: false,
            hub_scroll: ScrollHandle::new(),
            last_tour_scroll_step: None,
            preview_yaml_key: 0,
            preview_yaml_lines: Rc::new(Vec::new()),
            preview_yaml_scroll: UniformListScrollHandle::new(),
            preview_diff_key: 0,
            preview_diff_lines: Rc::new(Vec::new()),
            preview_diff_paired: Rc::new(Vec::new()),
            preview_diff_scroll: UniformListScrollHandle::new(),
            sp_host_input: cx.new(|cx| InputState::new(window, cx).placeholder("127.0.0.1")),
            sp_bypass_input: cx.new(|cx| TextareaState::new(window, cx).placeholder("localhost\n127.*\n192.168.*\n<local>")),
            sp_pac_input: cx.new(|cx| TextareaState::new(window, cx).placeholder(pac_ph)),
            tun_mtu_input: cx.new(|cx| InputState::new(window, cx).placeholder("9000")),
            tun_hijack_input: cx.new(|cx| TextareaState::new(window, cx).placeholder("any:53\ntcp://any:53")),
            mixed_port_input: cx.new(|cx| InputState::new(window, cx).placeholder("7895")),
            ctrl_port_input: cx.new(|cx| InputState::new(window, cx).placeholder("9095")),
            ctrl_secret_input: cx.new(|cx| InputState::new(window, cx).masked(true)),
            mirror_input: cx.new(|cx| InputState::new(window, cx).placeholder("https://gh-proxy.com")),
            sub_timeout_input: cx.new(|cx| InputState::new(window, cx).placeholder("60")),
            ua_input: cx.new(|cx| InputState::new(window, cx).placeholder("clash.meta/qzyrium")),
            delay_url_input: cx.new(|cx| InputState::new(window, cx).placeholder("https://www.gstatic.com/generate_204")),
            delay_timeout_input: cx.new(|cx| InputState::new(window, cx).placeholder("5000")),
            delay_conc_input: cx.new(|cx| InputState::new(window, cx).placeholder("6")),
            conn_interval_input: cx.new(|cx| InputState::new(window, cx).placeholder("2000")),
            max_logs_input: cx.new(|cx| InputState::new(window, cx).placeholder("500")),
            auto_release_mins_input: cx.new(|cx| InputState::new(window, cx).placeholder("10")),
            prof_upd_interval_input: cx.new(|cx| InputState::new(window, cx).placeholder("60")),
            prof_stale_hours_input: cx.new(|cx| InputState::new(window, cx).placeholder("24")),
            resume_delay_input: cx.new(|cx| InputState::new(window, cx).placeholder("5")),
            restart_delay_input: cx.new(|cx| InputState::new(window, cx).placeholder("3")),
            restart_max_input: cx.new(|cx| InputState::new(window, cx).placeholder("3")),
            app_log_mb_input: cx.new(|cx| InputState::new(window, cx).placeholder("10")),
            app_log_arch_input: cx.new(|cx| InputState::new(window, cx).placeholder("20")),
            app_log_days_input: cx.new(|cx| InputState::new(window, cx).placeholder("30")),
            conn_log_mb_input: cx.new(|cx| InputState::new(window, cx).placeholder("10")),
            conn_log_arch_input: cx.new(|cx| InputState::new(window, cx).placeholder("20")),
            conn_log_days_input: cx.new(|cx| InputState::new(window, cx).placeholder("30")),
            tun_device_input: cx.new(|cx| InputState::new(window, cx).placeholder("Qzyrium")),
            tun_udp_timeout_input: cx.new(|cx| InputState::new(window, cx).placeholder("300")),
            tun_route_addr_input: cx.new(|cx| TextareaState::new(window, cx).placeholder("0.0.0.0/1\n128.0.0.0/1")),
            tun_route_excl_input: cx.new(|cx| TextareaState::new(window, cx).placeholder("192.168.0.0/16\n10.0.0.0/8")),
            core_iface_input: cx.new(|cx| InputState::new(window, cx).placeholder("Ethernet")),
            core_fp_input: cx.new(|cx| InputState::new(window, cx).placeholder("chrome")),
            core_ka_idle_input: cx.new(|cx| InputState::new(window, cx).placeholder("600")),
            core_ka_interval_input: cx.new(|cx| InputState::new(window, cx).placeholder("15")),
            core_http_port_input: cx.new(|cx| InputState::new(window, cx).placeholder("0")),
            core_socks_port_input: cx.new(|cx| InputState::new(window, cx).placeholder("0")),
            core_bind_addr_input: cx.new(|cx| InputState::new(window, cx).placeholder("127.0.0.1")),
            svc_name_input: cx.new(|cx| InputState::new(window, cx).placeholder(svc_name_ph)),
            svc_url_input: cx.new(|cx| InputState::new(window, cx).placeholder("https://example.com/")),
            svc_codes_input: cx.new(|cx| InputState::new(window, cx).placeholder("200-399")),
            shortcut_inputs,
            recording_shortcut: None,
            shortcut_focus: cx.focus_handle(),
            reset_confirm: false,
            crop_session_preview: None,
            crop_rect: [0.0, 0.0, 1.0, 1.0],
            crop_aspect: None,
            crop_drag: None,
            bg_blur_slider,
            _bg_blur_sub: bg_blur_sub,
            _sub: sub,
        }
    }

    fn sync_inputs_from_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cur_blur = self.state.read(cx).background_blur.min(MAX_BACKGROUND_BLUR) as f32;
        if (self.bg_blur_slider.read(cx).value().end() - cur_blur).abs() > 0.01 {
            self.bg_blur_slider
                .update(cx, |sl, cx| sl.set_value(cur_blur, window, cx));
        }
        let s = self.state.read(cx).settings.clone();
        self.sp_host_input.update(cx, |i, cx| {
            i.set_value(s["sysProxy"]["host"].as_str().unwrap_or("127.0.0.1"), window, cx);
        });
        let bypass_str = s["sysProxy"]["bypass"]
            .as_array()
            .map(|a| a.iter().filter_map(|v| v.as_str()).collect::<Vec<_>>().join("\n"))
            .unwrap_or_default();
        self.sp_bypass_input.update(cx, |i, cx| i.set_value(bypass_str, window, cx));
        self.sp_pac_input.update(cx, |i, cx| {
            i.set_value(s["sysProxy"]["pacScript"].as_str().unwrap_or(""), window, cx);
        });

        self.tun_mtu_input.update(cx, |i, cx| {
            i.set_value(s["kernel"]["tun"]["mtu"].as_u64().unwrap_or(9000).to_string(), window, cx);
        });
        let hijack_str = s["kernel"]["tun"]["dnsHijack"]
            .as_array()
            .map(|a| a.iter().filter_map(|v| v.as_str()).collect::<Vec<_>>().join("\n"))
            .unwrap_or_else(|| "any:53\ntcp://any:53".into());
        self.tun_hijack_input.update(cx, |i, cx| i.set_value(hijack_str, window, cx));

        self.mixed_port_input.update(cx, |i, cx| {
            i.set_value(s["kernel"]["mixedPort"].as_u64().unwrap_or(7895).to_string(), window, cx);
        });
        self.ctrl_port_input.update(cx, |i, cx| {
            i.set_value(s["kernel"]["controllerPort"].as_u64().unwrap_or(9095).to_string(), window, cx);
        });
        self.ctrl_secret_input.update(cx, |i, cx| {
            i.set_value(s["kernel"]["controllerSecret"].as_str().unwrap_or(""), window, cx);
        });
        self.mirror_input.update(cx, |i, cx| {
            i.set_value(s["kernel"]["coreDownloadMirror"].as_str().unwrap_or(""), window, cx);
        });
        self.sub_timeout_input.update(cx, |i, cx| {
            i.set_value(s["kernel"]["subscriptionTimeoutSeconds"].as_u64().unwrap_or(60).to_string(), window, cx);
        });
        self.ua_input.update(cx, |i, cx| {
            i.set_value(s["general"]["userAgent"].as_str().unwrap_or("clash.meta/qzyrium"), window, cx);
        });
        self.delay_url_input.update(cx, |i, cx| {
            i.set_value(
                s["general"]["delayTestUrl"].as_str().unwrap_or("https://www.gstatic.com/generate_204"),
                window,
                cx,
            );
        });
        self.delay_timeout_input.update(cx, |i, cx| {
            i.set_value(s["general"]["delayTestTimeout"].as_u64().unwrap_or(5000).to_string(), window, cx);
        });
        self.delay_conc_input.update(cx, |i, cx| {
            i.set_value(s["general"]["delayTestConcurrency"].as_u64().unwrap_or(6).to_string(), window, cx);
        });
        let g = &s["general"];
        self.conn_interval_input.update(cx, |i, cx| {
            i.set_value(g["connectionInterval"].as_u64().unwrap_or(2000).to_string(), window, cx);
        });
        self.max_logs_input.update(cx, |i, cx| {
            i.set_value(g["maxLogs"].as_u64().unwrap_or(500).to_string(), window, cx);
        });
        self.auto_release_mins_input.update(cx, |i, cx| {
            i.set_value(g["autoReleaseWindowMinutes"].as_u64().unwrap_or(5).to_string(), window, cx);
        });
        self.prof_upd_interval_input.update(cx, |i, cx| {
            i.set_value(g["profileUpdateInterval"].as_u64().unwrap_or(60).to_string(), window, cx);
        });
        self.prof_stale_hours_input.update(cx, |i, cx| {
            i.set_value(g["profileStartupMaxAgeHours"].as_u64().unwrap_or(24).to_string(), window, cx);
        });
        self.resume_delay_input.update(cx, |i, cx| {
            i.set_value(g["resumeDelaySeconds"].as_u64().unwrap_or(5).to_string(), window, cx);
        });
        self.restart_delay_input.update(cx, |i, cx| {
            i.set_value(g["coreRestartDelaySeconds"].as_u64().unwrap_or(3).to_string(), window, cx);
        });
        self.restart_max_input.update(cx, |i, cx| {
            i.set_value(g["coreRestartMaxAttempts"].as_u64().unwrap_or(3).to_string(), window, cx);
        });
        self.app_log_mb_input.update(cx, |i, cx| {
            i.set_value(g["appLogMaxSizeMb"].as_u64().unwrap_or(10).to_string(), window, cx);
        });
        self.app_log_arch_input.update(cx, |i, cx| {
            i.set_value(g["appLogArchives"].as_u64().unwrap_or(20).to_string(), window, cx);
        });
        self.app_log_days_input.update(cx, |i, cx| {
            i.set_value(g["appLogRetentionDays"].as_u64().unwrap_or(30).to_string(), window, cx);
        });
        self.conn_log_mb_input.update(cx, |i, cx| {
            i.set_value(g["connectionLogMaxSizeMb"].as_u64().unwrap_or(10).to_string(), window, cx);
        });
        self.conn_log_arch_input.update(cx, |i, cx| {
            i.set_value(g["connectionLogArchives"].as_u64().unwrap_or(20).to_string(), window, cx);
        });
        self.conn_log_days_input.update(cx, |i, cx| {
            i.set_value(g["connectionLogRetentionDays"].as_u64().unwrap_or(30).to_string(), window, cx);
        });

        let topts = &s["kernel"]["tun"]["options"];
        self.tun_device_input.update(cx, |i, cx| {
            i.set_value(topts["device"].as_str().unwrap_or(""), window, cx);
        });
        self.tun_udp_timeout_input.update(cx, |i, cx| {
            i.set_value(topts["udp-timeout"].as_u64().map(|v| v.to_string()).unwrap_or_default(), window, cx);
        });
        let join_arr = |v: &Value| {
            v.as_array()
                .map(|a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join("\n"))
                .unwrap_or_default()
        };
        self.tun_route_addr_input.update(cx, |i, cx| {
            i.set_value(join_arr(&topts["route-address"]), window, cx);
        });
        self.tun_route_excl_input.update(cx, |i, cx| {
            i.set_value(join_arr(&topts["route-exclude-address"]), window, cx);
        });

        let kopts = &s["kernel"]["options"];
        self.core_iface_input.update(cx, |i, cx| {
            i.set_value(kopts["interface-name"].as_str().unwrap_or(""), window, cx);
        });
        self.core_fp_input.update(cx, |i, cx| {
            i.set_value(kopts["global-client-fingerprint"].as_str().unwrap_or(""), window, cx);
        });
        self.core_ka_idle_input.update(cx, |i, cx| {
            i.set_value(kopts["keep-alive-idle"].as_u64().map(|v| v.to_string()).unwrap_or_default(), window, cx);
        });
        self.core_ka_interval_input.update(cx, |i, cx| {
            i.set_value(kopts["keep-alive-interval"].as_u64().map(|v| v.to_string()).unwrap_or_default(), window, cx);
        });
        self.core_http_port_input.update(cx, |i, cx| {
            i.set_value(kopts["port"].as_u64().map(|v| v.to_string()).unwrap_or_default(), window, cx);
        });
        self.core_socks_port_input.update(cx, |i, cx| {
            i.set_value(kopts["socks-port"].as_u64().map(|v| v.to_string()).unwrap_or_default(), window, cx);
        });
        self.core_bind_addr_input.update(cx, |i, cx| {
            i.set_value(kopts["bind-address"].as_str().unwrap_or(""), window, cx);
        });

        for (key, inp) in &self.shortcut_inputs {
            let val = s["general"]["shortcuts"][*key].as_str().unwrap_or("").to_string();
            inp.update(cx, |i, cx| i.set_value(val, window, cx));
        }
    }
}

impl Render for SettingsPageView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = self.state.read(cx).active_tab;
        if self.loaded_tab != Some(tab) {
            self.loaded_tab = Some(tab);
            self.sync_inputs_from_settings(window, cx);
        }

        let (preview_open, crop_session) = {
            let s = self.state.read(cx);
            (s.config_preview_open, s.bg_crop_session.clone())
        };
        if !preview_open
            && (!self.preview_diff_lines.is_empty() || !self.preview_yaml_lines.is_empty())
        {
            self.preview_yaml_key = 0;
            self.preview_yaml_lines = Rc::default();
            self.preview_diff_key = 0;
            self.preview_diff_lines = Rc::default();
            self.preview_diff_paired = Rc::default();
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
                el.child(self.render_config_preview_dialog(cx))
            })
            .when_some(crop_session, |el, session| {
                el.child(self.render_background_crop_dialog(session, window, cx))
            })
    }
}

impl SettingsPageView {

    fn render_settings_hub(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let appearance = window.appearance();
        let s = self.state.read(cx);
        let settings = s.settings.clone();
        let tun_en = s.tun_enabled;
        let sp_en = s.sys_proxy_enabled;
        let is_elevated = s.is_elevated;
        let lang = settings["general"]["language"].as_str().unwrap_or("ru").to_string();
        let theme_pref = settings["general"]["theme"].as_str().unwrap_or("dark").to_string();
        let sb_pos = s.sidebar_position;
        let lite_dash = s.lite_dashboard;
        let tray_hover = settings["general"]["trayHoverMode"].as_str().unwrap_or("window").to_string();
        let close_action = settings["general"]["closeAction"].as_str().unwrap_or("tray").to_string();
        let auto_start = settings["general"]["autoStart"].as_bool().unwrap_or(false);
        let auto_start_admin = settings["general"]["autoStartAsAdmin"].as_bool().unwrap_or(false);
        let auto_connect = settings["general"]["autoConnect"].as_bool().unwrap_or(false);
        let silent_start = settings["general"]["silentStart"].as_bool().unwrap_or(false);
        let auto_upd_profs = settings["general"]["autoUpdateProfiles"].as_bool().unwrap_or(false);
        let upd_on_start = settings["general"]["updateProfilesOnStart"].as_bool().unwrap_or(false);
        let sub_notifs = settings["general"]["subscriptionNotifications"].as_bool().unwrap_or(true);
        let only_vpn = s.only_vpn_traffic;
        let auto_close_conn = settings["general"]["autoCloseConnection"].as_bool().unwrap_or(false);
        let reconnect_sleep = settings["general"]["reconnectAfterSleep"].as_bool().unwrap_or(false);
        let auto_restart = settings["general"]["autoRestartCore"].as_bool().unwrap_or(false);
        let auto_check_upd = settings["general"]["autoCheckUpdates"].as_bool().unwrap_or(true);
        let app_log_en = settings["general"]["appLogEnabled"].as_bool().unwrap_or(true);
        let conn_log_en = settings["general"]["connectionLogEnabled"].as_bool().unwrap_or(true);
        let low_mem_mode = settings["general"]["lowMemoryMode"].as_bool().unwrap_or(false);
        let auto_release = settings["general"]["autoReleaseWindow"].as_bool().unwrap_or(true);
        let custom_themes = s.custom_themes.iter().map(|theme| (theme.id.clone(), theme.name.clone())).collect::<Vec<_>>();
        let custom_locs = s.custom_localizations.iter().map(|loc| (format!("custom:{}", loc.id), loc.name.clone())).collect::<Vec<_>>();
        let selected_loc = settings["general"]["customLocalization"].as_str().map(String::from);
        let core_ver = s.core_version.clone();
        let core_channel = settings["kernel"]["channel"].as_str().unwrap_or("stable").to_string();
        let app_checking = s.app_checking_update;
        let app_downloading = s.app_downloading_update;
        let app_dl_progress = s.app_update_progress;
        let app_upd_ver = s.app_update_version.clone();
        let data_dir = s.services.data_dir.clone();

        let svc_targets: Vec<ServiceCheckTarget> = s.cached_service_check_targets.clone();

        let cur_routing = if tun_en {
            "tun"
        } else if sp_en {
            "sysproxy"
        } else {
            "off"
        };

        let st_off = self.state.clone();
        let st_sp = self.state.clone();
        let st_tun = self.state.clone();
        let st_admin = self.state.clone();
        let st_tour = self.state.clone();
        let st_wnew = self.state.clone();
        let st_upd_app = self.state.clone();
        let st_exp_bak = self.state.clone();
        let st_imp_bak = self.state.clone();
        let st_diag = self.state.clone();
        let st_core_nav = self.state.clone();

        let sp_host = settings["sysProxy"]["host"]
            .as_str()
            .unwrap_or("127.0.0.1")
            .to_string();
        let mixed_port = s.effective_core.mixed_port;
        let tun_stack = settings["kernel"]["tun"]["stack"]
            .as_str()
            .unwrap_or("gvisor")
            .to_string();
        let dns_overridden = !settings["kernel"]["dns"].is_null();
        let sniffer_overridden = !settings["kernel"]["sniffer"].is_null();
        let resources_overridden = !settings["kernel"]["resources"].is_null();

        let enabled_str = cx.t("networksettings", "enabledValue");
        let disabled_str = cx.t("networksettings", "disabledValue");
        let overridden_str = cx.t("networksettings", "overridden");
        let from_sub_str = cx.t("networksettings", "fromSubscription");
        let configure_lbl = cx.t("networksettings", "configure");

        let sysproxy_status = format!(
            "{} • {}:{}",
            if sp_en { &enabled_str } else { &disabled_str },
            sp_host,
            mixed_port
        );
        let tun_status = format!(
            "{} • {}",
            if tun_en { &enabled_str } else { &disabled_str },
            tun_stack
        );

        let network_rows: Vec<NetworkRow> = vec![
            (
                "sysproxy",
                cx.t("networksettings", "systemProxy"),
                sysproxy_status,
                NavTab::SysProxy,
                "tabler/device-desktop-cog",
                None,
            ),
            (
                "tun",
                cx.t("networksettings", "tUNInterface"),
                tun_status,
                NavTab::Tun,
                "tabler/network",
                None,
            ),
            (
                "dns",
                cx.t("common", "dns"),
                if dns_overridden { overridden_str.clone() } else { from_sub_str.clone() },
                NavTab::Dns,
                "tabler/world-search",
                Some(("dns", dns_overridden)),
            ),
            (
                "sniffer",
                cx.t("common", "sniffer"),
                if sniffer_overridden { overridden_str.clone() } else { from_sub_str.clone() },
                NavTab::Sniffer,
                "tabler/radar",
                Some(("sniffer", sniffer_overridden)),
            ),
            (
                "resources",
                cx.t("common", "resources"),
                if resources_overridden { overridden_str } else { from_sub_str },
                NavTab::Resources,
                "tabler/database",
                Some(("resources", resources_overridden)),
            ),
        ];
        let sub_hint_lbl = cx.t("networksettings", "subscriptionSettingsHint");

        let (tour_open, tour_step) = {
            let s = self.state.read(cx);
            (s.tour_open, s.tour_step)
        };
        if tour_open {
            if self.last_tour_scroll_step != Some(tour_step) {
                self.last_tour_scroll_step = Some(tour_step);
                if tour_step == 4 {
                    self.hub_scroll.set_offset(point(px(0.0), px(0.0)));
                } else if tour_step == 8 {
                    self.hub_scroll.scroll_to_bottom();
                }
            }
        } else {
            self.last_tour_scroll_step = None;
        }

        div()
            .relative()
            .size_full()
            .child(
                div()
                    .id("settings-hub-scroll")
                    .track_scroll(&self.hub_scroll)
                    .size_full()
                    .overflow_y_scroll()
                    .p(page_spacing(window).0)
                    .child(
                        div()
                            .w_full()
                            .when_some(crate::components::page_content_max_width(window), |el, mw| {
                                el.max_w(mw).mx_auto()
                            })
                            .flex()
                            .flex_col()
                            .gap(px(10.0))
            // Page Header: 20px h1 left + outline Reset Section button right (exact Electron NetworkSettingsPage.tsx)
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_between()
                    .flex_wrap()
                    .gap(px(14.0))
                    .child(page_heading(cx.t("networksettings", "settings"), &p))
                    .child({
                        let confirming = self.reset_confirm;
                        if confirming {
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .id("settings-reset-cancel")
                                        .h(px(30.0))
                                        .px(px(10.0))
                                        .rounded(px(8.0))
                                        .bg(p.card.opacity(0.88))
                                        .border_1()
                                        .border_color(p.border)
                                        .flex()
                                        .items_center()
                                        .text_xs()
                                        .text_color(p.muted_foreground)
                                        .cursor_pointer()
                                        .hover(move |st| st.bg(p.muted).text_color(p.foreground))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.reset_confirm = false;
                                            cx.notify();
                                        }))
                                        .child(cx.t("networksettings", "cancel")),
                                )
                                .child(
                                    div()
                                        .id("settings-reset-confirm")
                                        .h(px(30.0))
                                        .px(px(10.0))
                                        .rounded(px(8.0))
                                        .bg(crate::theme::mix_hsla(p.destructive, 0.18, p.card))
                                        .border_1()
                                        .border_color(p.destructive.opacity(0.45))
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .text_xs()
                                        .font_medium()
                                        .text_color(p.destructive)
                                        .cursor_pointer()
                                        .hover(move |st| {
                                            st.bg(crate::theme::mix_hsla(
                                                p.destructive,
                                                0.30,
                                                p.card,
                                            ))
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.reset_confirm = false;
                                            let st = this.state.clone();
                                            let page_entity = cx.entity().downgrade();
                                            st.update(cx, |s, cx| {
                                                let defaults = qzyrium_core::settings::default_app_config_json();
                                                let gen_def = defaults["general"].clone();
                                                s.save_settings_patch_then(json!({ "general": gen_def }), cx, move |saved, s, cx| {
                                                    if saved {
                                                        let snapshot = s.settings.clone();
                                                        s.apply_settings_snapshot(&snapshot, appearance, cx);
                                                        let _ = page_entity.update(cx, |page, cx| {
                                                            page.loaded_tab = None;
                                                            cx.notify();
                                                        });
                                                        s.push_toast(cx.t("networksettings", "changesSaved"), ToastKind::Success, cx);
                                                    }
                                                });
                                            });
                                        }))
                                        .child(lucide_icon("triangle-alert", px(13.0), p.destructive))
                                        .child(cx.t("networksettings", "resetSection")),
                                )
                                .into_any_element()
                        } else {
                            div()
                                .id("settings-reset-section")
                                .h(px(30.0))
                                .px(px(10.0))
                                .rounded(px(8.0))
                                .bg(p.card.opacity(0.88))
                                .border_1()
                                .border_color(p.border)
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .text_xs()
                                .text_color(p.muted_foreground)
                                .cursor_pointer()
                                .hover(move |st| st.bg(p.muted).text_color(p.foreground))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.reset_confirm = true;
                                    cx.notify();
                                }))
                                .child(lucide_icon("rotate-ccw", px(13.0), p.muted_foreground))
                                .child(cx.t("networksettings", "resetSection"))
                                .into_any_element()
                        }
                    }),
            )
            // 1. Compact single-row Connection Modes Card (NO extra subtitle) + conditional AdminElevationNotice
            .child(
                div()
                    .flex_shrink_0()
                    .relative()
                    .p(px(16.0))
                    .rounded(px(12.0))
                    .bg(p.card)
                    .border_1()
                    .border_color(p.border)
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(tour_target_probe("capture", tour_open))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between().flex_wrap()
                            .gap(px(14.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(lucide_icon("tabler/device-desktop-cog", px(16.0), p.primary))
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_semibold()
                                            .text_color(p.foreground)
                                            .child(cx.t("networksettings", "connectionModes")),
                                    ),
                            )
                            // Inline muted 3-way segmented control (`bg-muted/40`)
                            .child(
                                div()
                                    .flex()
                                    .flex_shrink_0()
                                    .p(px(2.0))
                                    .rounded(px(8.0))
                                    .bg(p.muted.opacity(0.75))
                                    .border_1()
                                    .border_color(p.border.opacity(0.8))
                                    .child(mode_card(
                                        &p,
                                        "cm-off",
                                        None,
                                        cx.t("networksettings", "captureModeDisabled"),
                                        cur_routing == "off",
                                        false,
                                        cx.listener(move |this, _, _, cx| {
                                            this.tun_admin_prompt = false;
                                            st_off.update(cx, |s, cx| s.set_connection_routing("off", cx));
                                        }),
                                    ))
                                    .child(mode_card(
                                        &p,
                                        "cm-sysproxy",
                                        Some("tabler/device-desktop-cog"),
                                        cx.t("networksettings", "systemProxy"),
                                        cur_routing == "sysproxy",
                                        true,
                                        cx.listener(move |this, _, _, cx| {
                                            this.tun_admin_prompt = false;
                                            st_sp.update(cx, |s, cx| s.set_connection_routing("sysproxy", cx));
                                        }),
                                    ))
                                    .child(mode_card(
                                        &p,
                                        "cm-tun",
                                        Some("tabler/network"),
                                        "TUN".into(),
                                        cur_routing == "tun",
                                        true,
                                        cx.listener(move |this, _, _, cx| {
                                            if !is_elevated {
                                                this.tun_admin_prompt = true;
                                                cx.notify();
                                            }
                                            st_tun.update(cx, |s, cx| s.set_connection_routing("tun", cx));
                                        }),
                                    )),
                            ),
                    )
                    .when(!is_elevated && (tun_en || self.tun_admin_prompt), |card| {
                        card.child(
                            div()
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
                                                .child(cx.t("networksettings", "tunRequiresAdmin")),
                                        ),
                                )
                                .child(
                                    div()
                                        .id("settings-restart-admin")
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
                                        .hover(move |st| st.bg(p.warning.opacity(0.86)))
                                        .on_click(move |_, _, cx| {
                                            st_admin.update(cx, |s, cx| s.restart_as_admin(cx));
                                        })
                                        .child(cx.t("common", "restartAsAdministrator")),
                                ),
                        )
                    }),
            )
            // 2. Unified Network Links Card with Header + Live Status + Inline Override Switches + Configure > (exact SettingsNetworkLinks.tsx)
            .child(
                div()
                    .flex_shrink_0()
                    .rounded(px(12.0))
                    .bg(p.card)
                    .border_1()
                    .border_color(p.border)
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .px(px(16.0))
                            .py(px(13.0))
                            .border_b_1()
                            .border_color(p.border)
                            .flex()
                            .flex_col()
                            .gap(px(3.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(lucide_icon("tabler/device-desktop-cog", px(16.0), p.primary))
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_semibold()
                                            .text_color(p.foreground)
                                            .child(cx.t("networksettings", "networkSection")),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(p.muted_foreground)
                                    .child(cx.t("networksettings", "networkSectionDescription")),
                            ),
                    )
                    .children(network_rows.into_iter().enumerate().map(|(idx, (key, label, status_desc, target_tab, icon, override_opt))| {
                        let st_nav = self.state.clone();
                        let st_ovr = self.state.clone();
                        let p_h = p.clone();
                        let cfg_lbl = configure_lbl.clone();
                        let hint_lbl = sub_hint_lbl.clone();
                        let p_row_h = p.clone();
                        div()
                            .id(SharedString::from(format!("net-link-{}", key)))
                            .w_full()
                            .px(px(16.0))
                            .py(px(11.0))
                            .when(idx > 0, |row| row.border_t_1().border_color(p.border))
                            .hover(move |st| {
                                st.bg(crate::theme::mix_hsla(p_row_h.muted, 0.35, p_row_h.card))
                            })
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(12.0))
                                    .min_w(px(0.0))
                                    .flex_1()
                                    .child(
                                        div()
                                            .size(px(32.0))
                                            .flex_shrink_0()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(lucide_icon(icon, px(19.0), p.primary)),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w(px(0.0))
                                            .flex()
                                            .flex_col()
                                            .gap(px(1.0))
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .font_medium()
                                                    .text_color(p.foreground)
                                                    .child(label),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(11.0))
                                                    .text_color(p.muted_foreground)
                                                    .overflow_hidden()
                                                    .whitespace_nowrap()
                                                    .child(status_desc),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(10.0))
                                    .flex_shrink_0()
                                    .when_some(override_opt, |bar, (ovr_key, is_on)| {
                                        bar.when(!is_on, |bar| {
                                            let hint = hint_lbl.clone();
                                            bar.child(
                                                div()
                                                    .id(SharedString::from(format!("net-hint-{}", ovr_key)))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .cursor_pointer()
                                                    .tooltip(app_tooltip(hint))
                                                    .child(lucide_icon(
                                                        "circle-question-mark",
                                                        px(15.0),
                                                        p.muted_foreground,
                                                    )),
                                            )
                                        })
                                        .child(
                                            div()
                                                .id(SharedString::from(format!("net-ovr-{}", ovr_key)))
                                                .cursor_pointer()
                                                .on_click(move |_, _, cx| {
                                                    st_ovr.update(cx, |s, cx| {
                                                        let val = if is_on { Value::Null } else { json!({}) };
                                                        persist_capture_settings(s,
                                                            json!({ "kernel": { ovr_key: val } }),
                                                            cx,
                                                        );
                                                    });
                                                })
                                                .child(render_switch_visual(is_on, &p)),
                                        )
                                    })
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("net-cfg-{}", key)))
                                            .h(px(28.0))
                                            .px(px(10.0))
                                            .rounded(px(7.0))
                                            .bg(p.card.opacity(0.88))
                                            .border_1()
                                            .border_color(p.border)
                                            .flex()
                                            .items_center()
                                            .gap(px(4.0))
                                            .text_xs()
                                            .text_color(p.foreground)
                                            .cursor_pointer()
                                            .hover(move |st| st.bg(p_h.muted))
                                            .on_click(move |_, _, cx| {
                                                st_nav.update(cx, |s, cx| s.set_tab(target_tab, cx));
                                            })
                                            .child(cfg_lbl)
                                            .child(lucide_icon("chevron-right", px(13.0), p.muted_foreground)),
                                    ),
                            )
                    })),
            )
            // 3. Collapsible General Preference Groups
            .child(self.render_group_card(
                "interface",
                cx.t("networksettings", "interfaceGroup"),
                cx.t("networksettings", "interfaceDescription"),
                cx,
                |this, cx| {
                    let st_lang = this.state.clone();
                    let st_theme = this.state.clone();
                    let st_pos = this.state.clone();
                    let st_lite = this.state.clone();
                    let st_thover = this.state.clone();
                    let mut languages = vec![("ru".to_owned(), "Русский".to_owned()), ("en".to_owned(), "English".to_owned())];
                    languages.extend(custom_locs);
                    let mut themes = vec![
                        ("dark".to_owned(), cx.t("networksettings", "dark")),
                        ("light".to_owned(), cx.t("networksettings", "light")),
                        ("system".to_owned(), cx.t("networksettings", "system")),
                    ];
                    themes.extend(custom_themes);

                    div().flex().flex_col().gap(px(6.))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(setting_row(&p, cx.t("networksettings", "language"), cx.t("networksettings", "languageHint"),
                                    settings_select("set-lang", selected_loc.map(|id| format!("custom:{id}")).unwrap_or(lang),
                                        languages, move |val, cx| {
                                            st_lang.update(cx, |s, cx| {
                                                let id = val.strip_prefix("custom:");
                                                let base = s.custom_localizations.iter().find(|pack| Some(pack.id.as_str()) == id)
                                                    .map(|pack| pack.base_language.as_str()).unwrap_or(&val);
                                                let mut next = s.settings.clone();
                                                next["general"]["language"] = json!(base);
                                                next["general"]["customLocalization"] = json!(id);
                                                let patch = json!({"general":{"language":base, "customLocalization":id}});
                                                s.apply_settings_snapshot(&next, appearance, cx);
                                                s.save_settings_patch(patch, cx);
                                            });
                                        })))
                                .child(this.pack_manager(false, appearance, cx)),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(setting_row(&p, cx.t("networksettings", "themeLabel"),
                                    cx.t("networksettings", "followYourSystemThemeOrChooseOneExplicitly"),
                                    settings_select("set-theme", theme_pref.clone(), themes, move |val, cx| {
                                        st_theme.update(cx, |s, cx| {
                                            let mut next = s.settings.clone();
                                            next["general"]["theme"] = json!(val);
                                            s.apply_settings_snapshot(&next, appearance, cx);
                                            s.save_settings_patch(json!({"general":{"theme":val}}), cx);
                                        });
                                    })))
                                .child(this.pack_manager(true, appearance, cx)),
                        )
                        // Page Background: file picker + reset icon + pre-baked blur slider + display toggle
                        .child({
                            let s_bg = this.state.read(cx);
                            let has_custom_bg = s_bg.custom_background_path.is_some();
                            let bg_loading = s_bg.background_loading;
                            let bg_enabled = s_bg.background_enabled;
                            let bg_blur = s_bg.background_blur;
                            let st_pick = this.state.clone();
                            let st_clear = this.state.clone();
                            let st_toggle = this.state.clone();
                            let blur_tip = cx.t("networksettings", "backgroundBlur");

                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .justify_between()
                                .gap(px(12.0))
                                .py(px(8.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(160.0))
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.0))
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_medium()
                                                .text_color(p.foreground)
                                                .child(cx.t("networksettings", "pageBackground")),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(p.muted_foreground)
                                                .child(cx.t("networksettings", "pageBackgroundHint")),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .max_w_full()
                                        .flex()
                                        .flex_wrap()
                                        .items_center()
                                        .justify_end()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .id("set-bg-pick")
                                                .flex_shrink_0()
                                                .whitespace_nowrap()
                                                .h(px(30.0))
                                                .px(px(9.0))
                                                .rounded(px(7.0))
                                                .bg(p.card.opacity(0.88))
                                                .border_1()
                                                .border_color(p.border)
                                                .flex()
                                                .items_center()
                                                .gap(px(6.0))
                                                .text_xs()
                                                .text_color(p.foreground)
                                                .when(bg_loading, |b| b.opacity(0.5))
                                                .when(!bg_loading, |b| {
                                                    b.cursor_pointer()
                                                        .hover(move |st| st.bg(p.muted))
                                                        .on_click(move |_, _, cx| {
                                                            st_pick.update(cx, |s, cx| {
                                                                s.pick_custom_background_file(cx);
                                                            });
                                                        })
                                                })
                                                .child(lucide_icon("image", px(13.0), p.muted_foreground))
                                                .child(cx.t("networksettings", "chooseBackgroundImage")),
                                        )
                                        .when(has_custom_bg, |row| {
                                            let clear_tip = cx.t("networksettings", "clearBackground");
                                            row.child(
                                                div()
                                                    .id("set-bg-clear")
                                                    .flex_shrink_0()
                                                    .size(px(30.0))
                                                    .rounded(px(7.0))
                                                    .bg(crate::theme::mix_hsla(
                                                        p.destructive,
                                                        0.18,
                                                        p.card,
                                                    ))
                                                    .border_1()
                                                    .border_color(p.destructive.opacity(0.4))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .cursor_pointer()
                                                    .tooltip(app_tooltip(clear_tip))
                                                    .hover(move |st| {
                                                        st.bg(crate::theme::mix_hsla(
                                                            p.destructive,
                                                            0.30,
                                                            p.card,
                                                        ))
                                                    })
                                                    .on_click(move |_, _, cx| {
                                                        st_clear.update(cx, |s, cx| {
                                                            s.clear_custom_background(cx);
                                                        });
                                                    })
                                                    .child(lucide_icon("trash", px(14.0), p.destructive)),
                                            )
                                        })
                                        .child(
                                            div()
                                                .id("set-bg-blur")
                                                .flex_shrink_0()
                                                .h(px(30.0))
                                                .px(px(10.0))
                                                .rounded(px(7.0))
                                                .bg(p.card.opacity(0.88))
                                                .border_1()
                                                .border_color(p.border)
                                                .flex()
                                                .items_center()
                                                .gap(px(6.0))
                                                .tooltip(app_tooltip(blur_tip))
                                                .when(!bg_enabled, |el| el.opacity(0.45))
                                                .child(
                                                    div()
                                                        .flex_shrink_0()
                                                        .flex()
                                                        .items_center()
                                                        .child(lucide_icon(
                                                            "sparkles",
                                                            px(12.0),
                                                            p.muted_foreground,
                                                        )),
                                                )
                                                .child(
                                                    div()
                                                        .pl(px(10.0))
                                                        .pr(px(10.0))
                                                        .flex()
                                                        .items_center()
                                                        .child(
                                                            Slider::new(&this.bg_blur_slider)
                                                                .w(px(88.0))
                                                                .disabled(!bg_enabled),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .min_w(px(28.0))
                                                        .flex_shrink_0()
                                                        .text_right()
                                                        .font_family("Consolas")
                                                        .text_size(px(11.0))
                                                        .text_color(p.muted_foreground)
                                                        .child(format!("{bg_blur}px")),
                                                ),
                                        )
                                        .child(toggle_pill(&p, "set-bg-enabled", bg_enabled, move |cx| {
                                            st_toggle.update(cx, |s, cx| {
                                                s.set_background_enabled(!s.background_enabled, cx);
                                            });
                                        })),
                                )
                        })
                        // Sidebar Position
                        .child(setting_row(
                            &p,
                            cx.t("networksettings", "sidebarPosition"),
                            cx.t("networksettings", "sidebarPositionHint"),
                            settings_select(
                                "set-sidebar-pos",
                                match sb_pos {
                                    SidebarPosition::Left => "left",
                                    SidebarPosition::Right => "right",
                                    SidebarPosition::Top => "top",
                                    SidebarPosition::Bottom => "bottom",
                                }.to_string(),
                                vec![
                                    ("left", cx.t("networksettings", "sidebarPositionLeft")),
                                    ("right", cx.t("networksettings", "sidebarPositionRight")),
                                    ("top", cx.t("networksettings", "sidebarPositionTop")),
                                    ("bottom", cx.t("networksettings", "sidebarPositionBottom")),
                                ],
                                move |val, cx| {
                                    let pos = match val {
                                        "right" => SidebarPosition::Right,
                                        "top" => SidebarPosition::Top,
                                        "bottom" => SidebarPosition::Bottom,
                                        _ => SidebarPosition::Left,
                                    };
                                    st_pos.update(cx, |s, cx| {
                                        s.sidebar_position = pos;
                                        s.save_settings_patch(json!({ "general": { "sidebarPosition": val } }), cx);
                                        cx.notify();
                                    });
                                },
                            ),
                        ))
                        // Lite Dashboard + Tray Hover Mode
                        .child(setting_row(
                            &p,
                            cx.t("networksettings", "liteDashboard"),
                            cx.t("networksettings", "liteDashboardDescription"),
                            toggle_pill(&p, "set-lite", lite_dash, move |cx| {
                                st_lite.update(cx, |s, cx| {
                                    let next = !s.lite_dashboard;
                                    s.lite_dashboard = next;
                                    s.save_settings_patch(json!({ "general": { "liteDashboard": next } }), cx);
                                    cx.notify();
                                });
                            }),
                        ))
                        .child(setting_row(
                            &p,
                            cx.t("networksettings", "trayHoverMode"),
                            cx.t("networksettings", "trayHoverModeDescription"),
                            settings_select(
                                "set-tray-hover",
                                tray_hover.clone(),
                                vec![
                                    ("window", cx.t("networksettings", "trayHoverWindow")),
                                    ("tooltip", cx.t("networksettings", "trayHoverTooltip")),
                                ],
                                move |val, cx| {
                                    st_thover.update(cx, |s, cx| {
                                        s.save_settings_patch(json!({ "general": { "trayHoverMode": val } }), cx);
                                    });
                                },
                            ),
                        ))
                },
            ))
            // Startup & System Tray Group
            .child(self.render_group_card(
                "startup",
                cx.t("networksettings", "startupGroup"),
                cx.t("networksettings", "startupDescription"),
                cx,
                |this, cx| {
                    let st_as = this.state.clone();
                    let st_asa = this.state.clone();
                    let st_ac = this.state.clone();
                    let st_sil = this.state.clone();

                    div()
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .child(setting_row(
                            &p,
                            cx.t("networksettings", "autoStart"),
                            cx.t("networksettings", "autoStartDescription"),
                            toggle_pill(&p, "set-autostart", auto_start, move |cx| {
                                st_as.update(cx, |s, cx| {
                                    persist_startup(s, !auto_start, auto_start_admin, silent_start, cx);
                                });
                            }),
                        ))
                        .child(setting_row(
                            &p,
                            cx.t("networksettings", "autoStartAsAdmin"),
                            cx.t("networksettings", "autoStartAsAdminDescription"),
                            toggle_pill(&p, "set-autostart-adm", auto_start_admin, move |cx| {
                                st_asa.update(cx, |s, cx| {
                                    persist_startup(s, auto_start, !auto_start_admin, silent_start, cx);
                                });
                            }),
                        ))
                        .child(setting_row(
                            &p,
                            cx.t("networksettings", "startCoreOnLaunch"),
                            cx.t("networksettings", "automaticallyStartMihomoWhenQzyriumOpens"),
                            toggle_pill(&p, "set-autoconn", auto_connect, move |cx| {
                                st_ac.update(cx, |s, cx| {
                                    s.save_settings_patch(json!({ "general": { "autoConnect": !auto_connect } }), cx);
                                });
                            }),
                        ))
                        .child(setting_row(
                            &p,
                            cx.t("networksettings", "silentStart"),
                            cx.t("networksettings", "silentStartDescription"),
                            toggle_pill(&p, "set-silent", silent_start, move |cx| {
                                st_sil.update(cx, |s, cx| {
                                    persist_startup(s, auto_start, auto_start_admin, !silent_start, cx);
                                });
                            }),
                        ))
                        .child(setting_row(
                            &p,
                            cx.t("networksettings", "closeAction"),
                            cx.t("networksettings", "closeActionDescription"),
                            {
                                let st_ca = this.state.clone();
                                settings_select(
                                    "set-close-action",
                                    close_action.clone(),
                                    vec![
                                        ("tray", cx.t("networksettings", "closeToTray")),
                                        ("quit", cx.t("networksettings", "closeQuit")),
                                        ("core-only", cx.t("networksettings", "closeCoreOnly")),
                                    ],
                                    move |val, cx| {
                                        st_ca.update(cx, |s, cx| {
                                            s.save_settings_patch(json!({ "general": { "closeAction": val } }), cx);
                                        });
                                    },
                                )
                            },
                        ))
                },
            ))
            // Performance Group (lowMemoryMode, connectionInterval, maxLogs, autoReleaseWindow, Core-Only button)
            .child(self.render_group_card(
                "performance",
                cx.t("networksettings", "performanceGroup"),
                cx.t("networksettings", "performanceDescription"),
                cx,
                |this, cx| {
                    let st_lm = this.state.clone();
                    let st_ar = this.state.clone();
                    let st_co = this.state.clone();
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(setting_row(
                            &p,
                            cx.t("networksettings", "lowMemoryMode"),
                            cx.t("networksettings", "lowMemoryModeDescription"),
                            toggle_pill(&p, "set-lowmem", low_mem_mode, move |cx| {
                                st_lm.update(cx, |s, cx| {
                                    s.save_settings_patch(json!({ "general": { "lowMemoryMode": !low_mem_mode } }), cx);
                                });
                            }),
                        ))
                        .child(setting_row(
                            &p,
                            cx.t("networksettings", "autoReleaseWindow"),
                            cx.t("networksettings", "autoReleaseWindowDescription"),
                            toggle_pill(&p, "set-autorelease", auto_release, move |cx| {
                                st_ar.update(cx, |s, cx| {
                                    s.save_settings_patch(json!({ "general": { "autoReleaseWindow": !auto_release } }), cx);
                                });
                            }),
                        ))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_end()
                                .gap(px(8.0))
                                .child(div().w(px(190.0)).child(field_block(&p, cx.t("networksettings", "connectionInterval"), &this.conn_interval_input)))
                                .child(div().w(px(160.0)).child(field_block(&p, cx.t("networksettings", "maxLogs"), &this.max_logs_input)))
                                .child(div().w(px(160.0)).child(field_block(&p, cx.t("networksettings", "autoReleaseWindowMinutes"), &this.auto_release_mins_input)))
                                .child(
                                    div()
                                        .id("save-perf-nums")
                                        .px(px(12.0))
                                        .py(px(7.0))
                                        .rounded(px(7.0))
                                        .bg(p.primary)
                                        .text_xs()
                                        .font_medium()
                                        .text_color(p.primary_foreground)
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            let ci = this.conn_interval_input.read(cx).value().trim().parse::<u64>().unwrap_or(2000).clamp(500, 15000);
                                            let ml = this.max_logs_input.read(cx).value().trim().parse::<u64>().unwrap_or(500).clamp(100, 10000);
                                            let arm = this.auto_release_mins_input.read(cx).value().trim().parse::<u64>().unwrap_or(10).clamp(1, 240);
                                            this.state.update(cx, |s, cx| {
                                                s.save_settings_patch_then(json!({
                                                    "general": {
                                                        "connectionInterval": ci,
                                                        "maxLogs": ml,
                                                        "autoReleaseWindowMinutes": arm
                                                    }
                                                }), cx, |saved, s, cx| {
                                                    if saved { s.push_toast(cx.t("networksettings", "changesSaved"), ToastKind::Success, cx); }
                                                });
                                            });
                                        }))
                                        .child(cx.t("common", "save")),
                                ),
                        )
                        .child(setting_row(
                            &p,
                            cx.t("networksettings", "coreOnlyMode"),
                            cx.t("networksettings", "coreOnlyDescription"),
                            div()
                                .id("btn-enter-core-only")
                                .px(px(12.0))
                                .py(px(6.0))
                                .rounded(px(7.0))
                                .bg(p.muted)
                                .border_1()
                                .border_color(p.border)
                                .text_xs()
                                .font_medium()
                                .text_color(p.foreground)
                                .cursor_pointer()
                                .on_click(move |_, _, cx| {
                                    st_co.update(cx, |s, cx| s.enter_core_only(cx));
                                })
                                .child(cx.t("networksettings", "enableCoreOnly")),
                        ))
                },
            ))
            // Subscriptions, Connection & Latency Group
            .child(self.render_group_card(
                "subscriptions",
                cx.t("networksettings", "subscriptionsGroup"),
                cx.t("networksettings", "subscriptionsDescription"),
                cx,
                |this, cx| {
                    let st1 = this.state.clone();
                    let st2 = this.state.clone();
                    let st3 = this.state.clone();

                    div()
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .child(setting_row(&p, cx.t("networksettings", "autoUpdateProfiles"), cx.t("networksettings", "autoUpdateProfilesDescription"), toggle_pill(&p, "set-aup", auto_upd_profs, move |cx| {
                            st1.update(cx, |s, cx| s.save_settings_patch(json!({ "general": { "autoUpdateProfiles": !auto_upd_profs } }), cx));
                        })))
                        .child(setting_row(&p, cx.t("networksettings", "updateProfilesOnStart"), cx.t("networksettings", "updateProfilesOnStartDescription"), toggle_pill(&p, "set-uos", upd_on_start, move |cx| {
                            st2.update(cx, |s, cx| s.save_settings_patch(json!({ "general": { "updateProfilesOnStart": !upd_on_start } }), cx));
                        })))
                        .child(setting_row(&p, cx.t("networksettings", "subscriptionNotifications"), cx.t("networksettings", "subscriptionNotificationsDescription"), toggle_pill(&p, "set-snot", sub_notifs, move |cx| {
                            st3.update(cx, |s, cx| s.save_settings_patch(json!({ "general": { "subscriptionNotifications": !sub_notifs } }), cx));
                        })))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_end()
                                .gap(px(8.0))
                                .child(div().w(px(210.0)).child(field_block(&p, cx.t("networksettings", "profileUpdateInterval"), &this.prof_upd_interval_input)))
                                .child(div().w(px(210.0)).child(field_block(&p, cx.t("networksettings", "profileStartupMaxAgeHours"), &this.prof_stale_hours_input)))
                                .child(
                                    div()
                                        .id("save-sub-nums")
                                        .px(px(12.0))
                                        .py(px(7.0))
                                        .rounded(px(7.0))
                                        .bg(p.primary)
                                        .text_xs()
                                        .font_medium()
                                        .text_color(p.primary_foreground)
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            let iv = this.prof_upd_interval_input.read(cx).value().trim().parse::<u64>().unwrap_or(60).clamp(5, 10080);
                                            let mh = this.prof_stale_hours_input.read(cx).value().trim().parse::<u64>().unwrap_or(24).clamp(1, 720);
                                            this.state.update(cx, |s, cx| {
                                                s.save_settings_patch_then(json!({
                                                    "general": {
                                                        "profileUpdateInterval": iv,
                                                        "profileStartupMaxAgeHours": mh
                                                    }
                                                }), cx, |saved, s, cx| {
                                                    if saved { s.push_toast(cx.t("networksettings", "changesSaved"), ToastKind::Success, cx); }
                                                });
                                            });
                                        }))
                                        .child(cx.t("common", "save")),
                                ),
                        )
                },
            ))
            .child(self.render_group_card(
                "connection",
                cx.t("networksettings", "connectionGroup"),
                cx.t("networksettings", "connectionDescription"),
                cx,
                |this, cx| {
                    let st4 = this.state.clone();
                    let st5 = this.state.clone();
                    let st6 = this.state.clone();
                    let st7 = this.state.clone();
                    div().flex().flex_col().gap(px(6.0))
                        .child(setting_row(&p, cx.t("networksettings", "onlyVpnTraffic"), cx.t("networksettings", "onlyVpnTrafficDescription"), toggle_pill(&p, "set-ovpn", only_vpn, move |cx| {
                            st4.update(cx, |s, cx| {
                                s.only_vpn_traffic = !only_vpn;
                                s.save_settings_patch(json!({ "general": { "onlyVpnTraffic": !only_vpn } }), cx);
                            });
                        })))
                        .child(setting_row(&p, cx.t("networksettings", "autoCloseConnection"), cx.t("networksettings", "autoCloseConnectionDescription"), toggle_pill(&p, "set-acc", auto_close_conn, move |cx| {
                            st5.update(cx, |s, cx| s.save_settings_patch(json!({ "general": { "autoCloseConnection": !auto_close_conn } }), cx));
                        })))
                        .child(setting_row(&p, cx.t("networksettings", "reconnectAfterSleep"), cx.t("networksettings", "reconnectAfterSleepDescription"), toggle_pill(&p, "set-ras", reconnect_sleep, move |cx| {
                            st6.update(cx, |s, cx| s.save_settings_patch(json!({ "general": { "reconnectAfterSleep": !reconnect_sleep } }), cx));
                        })))
                        .child(setting_row(&p, cx.t("networksettings", "autoRestartCore"), cx.t("networksettings", "autoRestartCoreDescription"), toggle_pill(&p, "set-arc", auto_restart, move |cx| {
                            st7.update(cx, |s, cx| s.save_settings_patch(json!({ "general": { "autoRestartCore": !auto_restart } }), cx));
                        })))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_end()
                                .gap(px(8.0))
                                .pt(px(4.0))
                                .child(div().w(px(175.0)).child(field_block(&p, cx.t("networksettings", "resumeDelaySeconds"), &this.resume_delay_input)))
                                .child(div().w(px(195.0)).child(field_block(&p, cx.t("networksettings", "coreRestartDelaySeconds"), &this.restart_delay_input)))
                                .child(div().w(px(185.0)).child(field_block(&p, cx.t("networksettings", "coreRestartMaxAttempts"), &this.restart_max_input)))
                                .child(
                                    div()
                                        .id("save-conn-nums")
                                        .px(px(12.0))
                                        .py(px(7.0))
                                        .rounded(px(7.0))
                                        .bg(p.primary)
                                        .text_xs()
                                        .font_medium()
                                        .text_color(p.primary_foreground)
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            let rd = this.resume_delay_input.read(cx).value().trim().parse::<u64>().unwrap_or(5).clamp(0, 30);
                                            let cd = this.restart_delay_input.read(cx).value().trim().parse::<u64>().unwrap_or(3).clamp(1, 60);
                                            let ma = this.restart_max_input.read(cx).value().trim().parse::<u64>().unwrap_or(3).clamp(1, 20);
                                            this.state.update(cx, |s, cx| {
                                                s.save_settings_patch_then(json!({
                                                    "general": {
                                                        "resumeDelaySeconds": rd,
                                                        "coreRestartDelaySeconds": cd,
                                                        "coreRestartMaxAttempts": ma
                                                    }
                                                }), cx, |saved, s, cx| {
                                                    if saved { s.push_toast(cx.t("networksettings", "changesSaved"), ToastKind::Success, cx); }
                                                });
                                            });
                                        }))
                                        .child(cx.t("common", "save")),
                                ),
                        )
                },
            ))
            .child(self.render_group_card(
                "latency",
                cx.t("networksettings", "latencyGroup"),
                cx.t("networksettings", "latencyDescription"),
                cx,
                |this, cx| {
                    div().flex().flex_col()
                        .child(
                            div()
                                .flex_wrap().items_end().flex()
                                .gap(px(8.0))
                                .child(div().flex_1().min_w(px(200.)).child(field_block(&p, cx.t("networksettings", "userAgentLabel"), &this.ua_input)))
                                .child(div().flex_1().min_w(px(200.)).child(field_block(&p, cx.t("networksettings", "delayTestUrlLabel"), &this.delay_url_input)))
                                .child(div().w(px(120.)).child(field_block(&p, cx.t("networksettings", "delayTestTimeoutLabel"), &this.delay_timeout_input)))
                                .child(div().w(px(110.)).child(field_block(&p, cx.t("networksettings", "delayTestConcurrencyLabel"), &this.delay_conc_input)))
                                .child(
                                    div()
                                        .id("save-latency-ua")
                                        .px(px(12.0))
                                        .py(px(7.0))
                                        .rounded(px(7.0))
                                        .bg(p.primary)
                                        .text_xs()
                                        .font_medium()
                                        .text_color(p.primary_foreground)
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            let ua = this.ua_input.read(cx).value().trim().to_string();
                                            let url = this.delay_url_input.read(cx).value().trim().to_string();
                                            let to_raw = this.delay_timeout_input.read(cx).value().trim().to_string();
                                            let Ok(to_parsed) = to_raw.parse::<u64>() else {
                                                this.state.update(cx, |s, cx| {
                                                    s.push_toast(cx.t("networksettings", "delayTestTimeoutInvalid"), ToastKind::Error, cx);
                                                });
                                                return;
                                            };
                                            let conc_raw = this.delay_conc_input.read(cx).value().trim().to_string();
                                            let Ok(conc_parsed) = conc_raw.parse::<u64>() else {
                                                this.state.update(cx, |s, cx| {
                                                    s.push_toast(cx.t("networksettings", "delayTestConcurrencyInvalid"), ToastKind::Error, cx);
                                                });
                                                return;
                                            };
                                            let to = to_parsed.clamp(500, 30000);
                                            let conc = conc_parsed.clamp(1, 32);
                                            this.delay_timeout_input.update(cx, |i, cx| i.set_value(to.to_string(), window, cx));
                                            this.delay_conc_input.update(cx, |i, cx| i.set_value(conc.to_string(), window, cx));
                                            this.state.update(cx, |s, cx| {
                                                s.save_settings_patch_then(json!({
                                                    "general": {
                                                        "userAgent": ua,
                                                        "delayTestUrl": url,
                                                        "delayTestTimeout": to,
                                                        "delayTestConcurrency": conc
                                                    }
                                                }), cx, |saved,s,cx| {
                                                    if saved { s.push_toast(cx.t("networksettings", "changesSaved"), ToastKind::Success, cx); }
                                                });
                                            });
                                        }))
                                        .child(cx.t("common", "save")),
                                ),
                        )
                },
            ))
            // Service Checks CRUD Group
            .child(self.render_group_card(
                "service_checks",
                cx.t("networksettings", "serviceChecksGroup"),
                cx.t("networksettings", "serviceChecksDescription"),
                cx,
                |this, cx| {
                    let targets_clone = svc_targets.clone();
                    let st_reset = this.state.clone();
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .children(svc_targets.iter().enumerate().map(|(idx, t)| {
                            let mut next_list = targets_clone.clone();
                            next_list.remove(idx);
                            let st_rm = this.state.clone();
                            div()
                                .px(px(10.0))
                                .py(px(6.0))
                                .rounded(px(7.0))
                                .bg(p.background)
                                .border_1()
                                .border_color(p.border)
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(div().text_xs().font_medium().text_color(p.foreground).child(crate::components::flag_text(&t.name)))
                                        .child(div().text_size(px(10.5)).font_family("Consolas").text_color(p.muted_foreground).child(t.url.clone()))
                                        .child(div().px(px(5.0)).py(px(1.0)).rounded(px(4.0)).bg(p.muted).text_size(px(10.0)).font_family("Consolas").text_color(p.primary).child(t.expected.clone())),
                                )
                                .child(
                                    div()
                                        .id(("rm-svc", idx))
                                        .p(px(4.0))
                                        .cursor_pointer()
                                        .on_click(move |_, _, cx| {
                                            st_rm.update(cx, |s, cx| {
                                                s.save_settings_patch(json!({ "general": { "serviceCheckTargets": next_list } }), cx);
                                            });
                                        })
                                        .child(lucide_icon("trash", px(13.0), p.destructive)),
                                )
                        }))
                        .child(
                            div()
                                .flex_wrap().items_center().flex()
                                .gap(px(6.0))
                                .child(div().w(px(140.0)).child(settings_input(&this.svc_name_input)))
                                .child(div().flex_1().min_w(px(200.)).child(settings_input(&this.svc_url_input)))
                                .child(div().w(px(120.)).child(settings_input(&this.svc_codes_input)))
                                .child(
                                    div()
                                        .id("add-svc-target")
                                        .px(px(10.0))
                                        .py(px(7.0))
                                        .rounded(px(7.0))
                                        .bg(p.primary)
                                        .text_xs()
                                        .font_medium()
                                        .text_color(p.primary_foreground)
                                        .cursor_pointer()
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            let name = this.svc_name_input.read(cx).value().trim().to_string();
                                            let url = this.svc_url_input.read(cx).value().trim().to_string();
                                            let expected = this.svc_codes_input.read(cx).value().trim().to_string();
                                            let id = name.to_ascii_lowercase().replace(|c: char| !c.is_ascii_alphanumeric(), "-");
                                            let mut list = targets_clone.clone();
                                            list.push(ServiceCheckTarget {
                                                id: if id.is_empty() { format!("svc-{}", list.len()) } else { id },
                                                name,
                                                url,
                                                expected: if expected.is_empty() { "200-399".into() } else { expected },
                                                kind: Some("http".into()),
                                                preset: None,
                                                content: None,
                                            });
                                            if let Err(e) = validate_service_check_targets(&list) {
                                                this.state.update(cx, |s, cx| s.push_toast(e.to_string(), ToastKind::Error, cx));
                                                return;
                                            }
                                            this.state.update(cx, |s, cx| {
                                                s.save_settings_patch_then(json!({ "general": { "serviceCheckTargets": list } }), cx, |saved,s,cx| {
                                                    if saved { s.push_toast(cx.t("networksettings", "serviceTargetAdded"), ToastKind::Success, cx); }
                                                });
                                            });
                                            this.svc_name_input.update(cx, |i, cx| i.set_value("", window, cx));
                                            this.svc_url_input.update(cx, |i, cx| i.set_value("", window, cx));
                                        }))
                                        .child(cx.t("networksettings", "addService")),
                                )
                                .child(
                                    div()
                                        .id("reset-svc-targets")
                                        .px(px(10.0))
                                        .py(px(7.0))
                                        .rounded(px(7.0))
                                        .bg(p.muted)
                                        .text_xs()
                                        .text_color(p.foreground)
                                        .cursor_pointer()
                                        .on_click(move |_, _, cx| {
                                            let def = default_service_check_targets();
                                            st_reset.update(cx, |s, cx| {
                                                s.save_settings_patch(json!({ "general": { "serviceCheckTargets": def } }), cx);
                                            });
                                        })
                                        .child(cx.t("networksettings", "resetServices")),
                                ),
                        )
                },
            ))
            // Log Storage & Updates Group
            .child(self.render_group_card(
                "updates",
                cx.t("networksettings", "updatesGroup"),
                cx.t("networksettings", "updatesDescription"),
                cx,
                |this, cx| {
                    let st4 = this.state.clone();
                    div().flex().flex_col()
                        .child(setting_row(&p, cx.t("networksettings", "autoCheckUpdates"), cx.t("networksettings", "autoCheckUpdatesDescription"), toggle_pill(&p, "set-acu", auto_check_upd, move |cx| {
                            st4.update(cx, |s, cx| s.save_settings_patch(json!({ "general": { "autoCheckUpdates": !auto_check_upd } }), cx));
                        })))
                },
            ))
            .child(self.render_group_card(
                "logStorage",
                cx.t("networksettings", "logStorageGroup"),
                cx.t("networksettings", "logStorageDescription"),
                cx,
                |this, cx| {
                    let st2 = this.state.clone();
                    let st3 = this.state.clone();
                    div().flex().flex_col().gap(px(8.0))
                        .child(setting_row(&p, cx.t("networksettings", "appLogEnabled"), cx.t("networksettings", "appLogEnabledDescription"), toggle_pill(&p, "set-ale", app_log_en, move |cx| {
                            st2.update(cx, |s, cx| s.save_settings_patch(json!({ "general": { "appLogEnabled": !app_log_en } }), cx));
                        })))
                        .when(app_log_en, |col| {
                            col.child(
                                div().flex().flex_wrap().gap(px(8.0))
                                    .child(div().w(px(140.0)).child(field_block(&p, cx.t("networksettings", "logMaxSizeMb"), &this.app_log_mb_input)))
                                    .child(div().w(px(120.0)).child(field_block(&p, cx.t("networksettings", "logArchives"), &this.app_log_arch_input)))
                                    .child(div().w(px(130.0)).child(field_block(&p, cx.t("networksettings", "logRetentionDays"), &this.app_log_days_input))),
                            )
                        })
                        .child(setting_row(&p, cx.t("networksettings", "connectionLogEnabled"), cx.t("networksettings", "connectionLogEnabledDescription"), toggle_pill(&p, "set-cle", conn_log_en, move |cx| {
                            st3.update(cx, |s, cx| s.save_settings_patch(json!({ "general": { "connectionLogEnabled": !conn_log_en } }), cx));
                        })))
                        .when(conn_log_en, |col| {
                            col.child(
                                div().flex().flex_wrap().gap(px(8.0))
                                    .child(div().w(px(140.0)).child(field_block(&p, cx.t("networksettings", "logMaxSizeMb"), &this.conn_log_mb_input)))
                                    .child(div().w(px(120.0)).child(field_block(&p, cx.t("networksettings", "logArchives"), &this.conn_log_arch_input)))
                                    .child(div().w(px(130.0)).child(field_block(&p, cx.t("networksettings", "logRetentionDays"), &this.conn_log_days_input))),
                            )
                        })
                        .child(
                            div().flex().justify_end().child(
                                div()
                                    .id("save-log-limits")
                                    .px(px(12.0))
                                    .py(px(6.0))
                                    .rounded(px(7.0))
                                    .bg(p.primary)
                                    .text_xs()
                                    .font_medium()
                                    .text_color(p.primary_foreground)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let amb = this.app_log_mb_input.read(cx).value().trim().parse::<u64>().unwrap_or(10).clamp(1, 500);
                                        let aar = this.app_log_arch_input.read(cx).value().trim().parse::<u64>().unwrap_or(20).clamp(1, 100);
                                        let ady = this.app_log_days_input.read(cx).value().trim().parse::<u64>().unwrap_or(30).clamp(1, 365);
                                        let cmb = this.conn_log_mb_input.read(cx).value().trim().parse::<u64>().unwrap_or(10).clamp(1, 500);
                                        let car = this.conn_log_arch_input.read(cx).value().trim().parse::<u64>().unwrap_or(20).clamp(1, 100);
                                        let cdy = this.conn_log_days_input.read(cx).value().trim().parse::<u64>().unwrap_or(30).clamp(1, 365);
                                        this.state.update(cx, |s, cx| {
                                            s.save_settings_patch_then(json!({
                                                "general": {
                                                    "appLogMaxSizeMb": amb,
                                                    "appLogArchives": aar,
                                                    "appLogRetentionDays": ady,
                                                    "connectionLogMaxSizeMb": cmb,
                                                    "connectionLogArchives": car,
                                                    "connectionLogRetentionDays": cdy
                                                }
                                            }), cx, |saved, s, cx| {
                                                if saved { s.push_toast(cx.t("networksettings", "changesSaved"), ToastKind::Success, cx); }
                                            });
                                        });
                                    }))
                                    .child(cx.t("common", "save")),
                            ),
                        )
                },
            ))
            // Global Shortcuts Group (all 6 configurable actions with Click-to-Record capture)
            .child(self.render_group_card(
                "shortcuts",
                cx.t("networksettings", "shortcutsGroup"),
                cx.t("networksettings", "shortcutsDescription"),
                cx,
                |this, cx| {
                    let rec_active = this.recording_shortcut;
                    div()
                        .when(rec_active.is_some(), |el| {
                            let mut key_ctx = gpui::KeyContext::default();
                            key_ctx.add("Input");
                            key_ctx.add("ShortcutRecorder");
                            el.key_context(key_ctx)
                        })
                        .track_focus(&this.shortcut_focus)
                        .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                            let Some(target_key) = this.recording_shortcut else {
                                return;
                            };
                            cx.stop_propagation();
                            let k = ev.keystroke.key.as_str();
                            if k.eq_ignore_ascii_case("escape") {
                                this.recording_shortcut = None;
                                cx.notify();
                                return;
                            }
                            if matches!(
                                k.to_ascii_lowercase().as_str(),
                                "control" | "shift" | "alt" | "meta" | "super" | "command"
                            ) {
                                return;
                            }
                            let mut parts: Vec<String> = Vec::new();
                            if ev.keystroke.modifiers.control {
                                parts.push("Ctrl".into());
                            }
                            if ev.keystroke.modifiers.alt {
                                parts.push("Alt".into());
                            }
                            if ev.keystroke.modifiers.shift {
                                parts.push("Shift".into());
                            }
                            if ev.keystroke.modifiers.platform {
                                parts.push("Super".into());
                            }
                            let key_up = if k.len() == 1 {
                                k.to_ascii_uppercase()
                            } else {
                                let mut chars = k.chars();
                                match chars.next() {
                                    Some(c) => format!("{}{}", c.to_ascii_uppercase(), chars.as_str()),
                                    None => return,
                                }
                            };
                            let is_fn = key_up.starts_with('F')
                                && key_up[1..].parse::<u8>().is_ok_and(|n| (1..=24).contains(&n));
                            if parts.is_empty() && !is_fn {
                                return;
                            }
                            parts.push(key_up);
                            let combo = parts.join("+");
                            if let Some(inp) = this.shortcut_inputs.get(target_key) {
                                inp.update(cx, |i, cx| i.set_value(combo.clone(), window, cx));
                            }
                            this.recording_shortcut = None;
                            cx.notify();
                        }))
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.muted_foreground)
                                .child(if rec_active.is_some() {
                                    cx.t("networksettings", "shortcutRecordingHint")
                                } else {
                                    cx.t("networksettings", "shortcutSaveHint")
                                }),
                        )
                        .children(SHORTCUT_ACTIONS.iter().filter_map(|(key, i18n_k)| {
                            let inp = this.shortcut_inputs.get(key)?.clone();
                            let inp_clr = inp.clone();
                            let st_clr = this.state.clone();
                            let k_s = (*key).to_string();
                            let key_static = *key;
                            let is_rec = rec_active == Some(key_static);
                            let current_val = inp.read(cx).value().trim().to_string();
                            let action_lbl = cx.t("networksettings", i18n_k);
                            let clear_tip = cx.t_args("networksettings", "shortcutClear", &[("action", &action_lbl)]);
                            Some(div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(10.0))
                                .child(div().text_xs().text_color(p.foreground).child(action_lbl))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .id(SharedString::from(format!("rec-sc-{}", key_static)))
                                                .min_w(px(160.0))
                                                .h(px(30.0))
                                                .px(px(10.0))
                                                .rounded(px(6.0))
                                                .bg(if is_rec { p.primary.opacity(0.16) } else { p.background })
                                                .border_1()
                                                .border_color(if is_rec { p.primary } else { p.border })
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_xs()
                                                .font_family("Consolas")
                                                .text_color(if is_rec {
                                                    p.primary
                                                } else if current_val.is_empty() {
                                                    p.muted_foreground
                                                } else {
                                                    p.foreground
                                                })
                                                .cursor_pointer()
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    if this.recording_shortcut == Some(key_static) {
                                                        this.recording_shortcut = None;
                                                    } else {
                                                        this.recording_shortcut = Some(key_static);
                                                        window.focus(&this.shortcut_focus, cx);
                                                    }
                                                    cx.notify();
                                                }))
                                                .child(if is_rec {
                                                    cx.t("networksettings", "shortcutListening")
                                                } else if current_val.is_empty() {
                                                    cx.t("networksettings", "shortcutUnassigned")
                                                } else {
                                                    current_val
                                                }),
                                        )
                                        .child(
                                            div()
                                                .id(SharedString::from(format!("clr-sc-{}", *key)))
                                                .px(px(8.0))
                                                .py(px(5.0))
                                                .rounded(px(6.0))
                                                .bg(p.muted)
                                                .text_size(px(11.0))
                                                .text_color(p.muted_foreground)
                                                .cursor_pointer()
                                                .tooltip(app_tooltip(clear_tip))
                                                .on_click(move |_, window, cx| {
                                                    inp_clr.update(cx, |i, cx| i.set_value("", window, cx));
                                                    let mut map = st_clr.read(cx).settings["general"]["shortcuts"]
                                                        .as_object()
                                                        .cloned()
                                                        .unwrap_or_default();
                                                    map.remove(&k_s);
                                                    st_clr.update(cx, |s, cx| {
                                                        s.save_settings_patch(json!({ "general": { "shortcuts": map } }), cx);
                                                    });
                                                })
                                                .child(cx.t("common", "clear")),
                                        ),
                                ))
                        }))
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .child(
                                    div()
                                        .id("save-shortcuts")
                                        .px(px(14.0))
                                        .py(px(6.0))
                                        .rounded(px(7.0))
                                        .bg(p.primary)
                                        .text_xs()
                                        .font_medium()
                                        .text_color(p.primary_foreground)
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.recording_shortcut = None;
                                            let mut map = serde_json::Map::new();
                                            for (k, inp) in &this.shortcut_inputs {
                                                let v = inp.read(cx).value().trim().to_string();
                                                if !v.is_empty() {
                                                    map.insert((*k).to_string(), json!(v));
                                                }
                                            }
                                            this.state.update(cx, |s, cx| {
                                                s.save_settings_patch_then(
                                                    json!({ "general": { "shortcuts": map } }),
                                                    cx,
                                                    |saved, s, cx| {
                                                        if saved {
                                                            s.push_toast(cx.t("networksettings", "changesSaved"), ToastKind::Success, cx);
                                                        }
                                                    },
                                                );
                                            });
                                        }))
                                        .child(cx.t("common", "save")),
                                ),
                        )
                },
            ))
            // 4. SettingsOverview: Full-width horizontal Tour Mascot Card + 50/50 App & Core Version Grid
            .child(
                div()
                    .flex_shrink_0()
                    .relative()
                    .w_full()
                    .p(px(16.0))
                    .rounded(px(12.0))
                    .bg(p.card)
                    .border_1()
                    .border_color(p.border)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(14.0))
                    .child(tour_target_probe("restart-tour", tour_open))
                    .child(
                        div()
                            .flex_1().min_w(px(0.))
                            .flex()
                            .items_center()
                            .gap(px(14.0))
                            .child(render_tour_mascot(
                                &p,
                                MascotPose::Smirk,
                                &cx.t("app", "tourMascotName"),
                                68.0,
                            ))
                            .child(
                                div()
                                    .flex_1().min_w(px(0.))
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_semibold()
                                            .text_color(p.foreground)
                                            .child(cx.t("app", "tourSettingsTitle")),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(p.muted_foreground)
                                            .child(cx.t("app", "tourSettingsDescription")),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .id("overview-restart-tour")
                            .flex_shrink_0()
                            .h(px(32.0))
                            .px(px(12.0))
                            .rounded(px(8.0))
                            .bg(p.card.opacity(0.88))
                            .border_1()
                            .border_color(p.border)
                            .flex()
                            .items_center()
                            .text_xs()
                            .font_medium()
                            .text_color(p.foreground)
                            .cursor_pointer()
                            .hover(move |st| st.bg(p.muted))
                            .on_click(move |_, _, cx| {
                                st_tour.update(cx, |s, cx| {
                                    s.set_tab(NavTab::Dashboard, cx);
                                    s.tour_step = 0;
                                    s.tour_open = true;
                                    cx.notify();
                                });
                            })
                            .child(cx.t("app", "tourRestart")),
                    ),
            )
            // 50/50 2-Column App Version & Mihomo Core Version Grid (matching Electron)
            .child(
                div()
                    .flex_shrink_0()
                    .w_full()
                    .flex()
                    .flex_row()
                    .gap(px(12.0))
                    // App Version Card (28px brand/druse.png + inline 26x26 sparkles + outline Check for updates on right — exact SettingsOverview.tsx)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .p(px(16.0))
                            .rounded(px(12.0))
                            .bg(p.card)
                            .border_1()
                            .border_color(p.border)
                            .flex()
                            .flex_col()
                            .justify_between()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .flex_1()
                                            .flex()
                                            .items_center()
                                            .gap(px(6.0))
                                            .min_w(px(0.0))
                                            .child(img("brand/druse.png").size(px(20.0)).flex_shrink_0())
                                            .child(
                                                div()
                                                    .text_size(px(11.5))
                                                    .font_semibold()
                                                    .text_color(p.foreground)
                                                    .truncate()
                                                    .child(cx.t("networksettings", "appVersionTitle")),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .px(px(6.0))
                                            .py(px(1.0))
                                            .rounded(px(4.0))
                                            .bg(p.primary.opacity(0.14))
                                            .text_size(px(10.0))
                                            .font_medium()
                                            .text_color(p.primary)
                                            .child("Blaze"),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_family("Consolas")
                                            .text_color(p.muted_foreground)
                                            .child(format!(
                                                "v{}",
                                                self.state.read(cx).services.app_version
                                            )),
                                    )
                                    .child(
                                        div()
                                            .id("overview-whats-new")
                                            .size(px(26.0))
                                            .rounded(px(6.0))
                                            .bg(p.card.opacity(0.88))
                                            .border_1()
                                            .border_color(p.border)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor_pointer()
                                            .hover(move |st| st.bg(p.muted))
                                            .on_click(move |_, _, cx| {
                                                st_wnew.update(cx, |s, cx| s.open_whats_new(cx));
                                            })
                                            .child(lucide_icon("sparkles", px(13.0), p.primary)),
                                    ),
                            )
                            .when_some(app_upd_ver, |c, v| {
                                let st_dl = self.state.clone();
                                c.child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .text_size(px(11.0))
                                                .text_color(p.success)
                                                .child(cx.t_args("networksettings", "updateAvailable", &[("version", &v)])),
                                        )
                                        .child(
                                            div()
                                                .id("overview-dl-app-upd")
                                                .px(px(8.0))
                                                .py(px(3.0))
                                                .rounded(px(5.0))
                                                .bg(p.primary)
                                                .text_size(px(11.0))
                                                .font_medium()
                                                .text_color(p.primary_foreground)
                                                .cursor_pointer()
                                                .on_click(move |_, _, cx| {
                                                    st_dl.update(cx, |s, cx| s.download_and_launch_app_update(cx));
                                                })
                                                .child(if app_downloading {
                                                    match app_dl_progress {
                                                        Some(pct) => format!("{} {}%", cx.t("networksettings", "updateDownloading"), pct),
                                                        None => cx.t("networksettings", "updateDownloading"),
                                                    }
                                                } else {
                                                    cx.t("networksettings", "downloadUpdate")
                                                }),
                                        ),
                                )
                            })
                            .child(
                                div()
                                    .id("overview-check-upd").mt_auto().flex_shrink_0()
                                    .h(px(30.0))
                                    .px(px(10.0))
                                    .rounded(px(7.0))
                                    .bg(p.card.opacity(0.88))
                                    .border_1()
                                    .border_color(p.border)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .gap(px(6.0))
                                    .text_xs()
                                    .text_color(p.foreground)
                                    .cursor_pointer()
                                    .hover(move |st| st.bg(p.muted))
                                    .on_click(move |_, _, cx| {
                                        st_upd_app.update(cx, |s, cx| s.check_for_app_updates(true, cx));
                                    })
                                    .child(update_icon("app-update-spin", app_checking, &p))
                                    .child(if app_checking {
                                        cx.t("networksettings", "checkingForUpdates")
                                    } else {
                                        cx.t("networksettings", "checkForUpdates")
                                    }),
                            ),
                    )
                    // Mihomo Core Version Card
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .p(px(16.0))
                            .rounded(px(12.0))
                            .bg(p.card)
                            .border_1()
                            .border_color(p.border)
                            .flex()
                            .flex_col()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(div().text_xs().font_semibold().text_color(p.foreground).child(cx.t("networksettings", "mihomoCoreVersion")))
                                    .child(div().px(px(6.0)).py(px(1.0)).rounded(px(4.0)).bg(p.muted).text_size(px(10.0)).text_color(p.muted_foreground).child(core_channel)),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .font_family("Consolas")
                                    .text_color(p.muted_foreground)
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .child(if core_ver.is_empty() {
                                        cx.t("profiles", "notProvided")
                                    } else {
                                        core_ver
                                    }),
                            )
                            .child(
                                div()
                                    .id("overview-open-core").mt_auto().flex_shrink_0()
                                    .h(px(30.0))
                                    .px(px(10.0))
                                    .rounded(px(7.0))
                                    .bg(p.card.opacity(0.88))
                                    .border_1()
                                    .border_color(p.border)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_xs()
                                    .text_color(p.foreground)
                                    .cursor_pointer()
                                    .hover(move |st| st.bg(p.muted))
                                    .on_click(move |_, _, cx| {
                                        st_core_nav.update(cx, |s, cx| s.set_tab(NavTab::Mihomo, cx));
                                    })
                                    .child(cx.t("networksettings", "coreSettings")),
                            ),
                    ),
            )
            // Unified Maintenance Card: 4-Column Equal Folder Grid + Backup/Restore + Diagnostics
            .child(
                div()
                    .flex_shrink_0()
                    .p(px(16.0))
                    .rounded(px(12.0))
                    .bg(p.card)
                    .border_1()
                    .border_color(p.border)
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(div().text_sm().font_semibold().text_color(p.foreground).child(cx.t("networksettings", "applicationFiles")))
                    .child({
                        let render_dir_btn = |key: &'static str, path: std::path::PathBuf, cx: &mut Context<Self>| {
                            let st_open = self.state.clone();
                            let p_h = p.clone();
                            div()
                                .id(SharedString::from(format!("open-dir-{}", key)))
                                .flex_1()
                                .min_w(px(0.0))
                                .h(px(32.0))
                                .px(px(10.0))
                                .rounded(px(8.0))
                                .bg(p.card.opacity(0.88))
                                .border_1()
                                .border_color(p.border)
                                .flex()
                                .items_center()
                                .justify_center()
                                .gap(px(6.0))
                                .text_xs()
                                .text_color(p.muted_foreground)
                                .cursor_pointer()
                                .hover(move |st| st.bg(p_h.muted).text_color(p_h.foreground))
                                .on_click(move |_, _, cx| {
                                    let _ = std::fs::create_dir_all(&path);
                                    if let Err(e) = st_open.read(cx).services.hooks.open_path(path.clone()) {
                                        st_open.update(cx, |s, cx| s.push_toast(e.to_string(), ToastKind::Error, cx));
                                    }
                                })
                                .child(lucide_icon("folder-open", px(13.0), p.muted_foreground))
                                .child(
                                    div()
                                        .truncate()
                                        .child(cx.t("networksettings", key)),
                                )
                        };
                        div()
                            .w_full()
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .w_full()
                                    .flex()
                                    .gap(px(8.0))
                                    .child(render_dir_btn("dataFolder", data_dir.clone(), cx))
                                    .child(render_dir_btn("profilesFolder", data_dir.join("profiles"), cx)),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .flex()
                                    .gap(px(8.0))
                                    .child(render_dir_btn("appLogsFolder", data_dir.join("logs").join("app"), cx))
                                    .child(render_dir_btn("connectionLogsFolder", data_dir.join("logs").join("connections"), cx)),
                            )
                    })
                    .child(
                        div()
                            .pt(px(2.0))
                            .w_full()
                            .flex()
                            .flex_wrap()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("btn-export-backup")
                                    .flex_1()
                                    .min_w(px(185.0))
                                    .h(px(32.0))
                                    .px(px(12.0))
                                    .rounded(px(8.0))
                                    .bg(p.card.opacity(0.88))
                                    .border_1()
                                    .border_color(p.border)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .gap(px(6.0))
                                    .text_xs()
                                    .font_medium()
                                    .text_color(p.foreground)
                                    .cursor_pointer()
                                    .hover(move |st| st.bg(p.muted))
                                    .on_click(move |_, _, cx| {
                                        st_exp_bak.update(cx, |s, cx| s.export_backup(cx));
                                    })
                                    .child(lucide_icon("download", px(13.0), p.muted_foreground))
                                    .child(div().truncate().child(cx.t("networksettings", "exportBackup"))),
                            )
                            .child(
                                div()
                                    .id("btn-import-backup")
                                    .flex_1()
                                    .min_w(px(185.0))
                                    .h(px(32.0))
                                    .px(px(12.0))
                                    .rounded(px(8.0))
                                    .bg(p.card.opacity(0.88))
                                    .border_1()
                                    .border_color(p.border)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .gap(px(6.0))
                                    .text_xs()
                                    .text_color(p.foreground)
                                    .cursor_pointer()
                                    .hover(move |st| st.bg(p.muted))
                                    .on_click(move |_, _, cx| {
                                        st_imp_bak.update(cx, |s, cx| s.import_backup(appearance, cx));
                                    })
                                    .child(lucide_icon("upload", px(13.0), p.muted_foreground))
                                    .child(div().truncate().child(cx.t("networksettings", "importBackup"))),
                            )
                            .child(
                                div()
                                    .id("btn-export-diag")
                                    .flex_1()
                                    .min_w(px(185.0))
                                    .h(px(32.0))
                                    .px(px(12.0))
                                    .rounded(px(8.0))
                                    .bg(p.card.opacity(0.88))
                                    .border_1()
                                    .border_color(p.border)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .gap(px(6.0))
                                    .text_xs()
                                    .text_color(p.foreground)
                                    .cursor_pointer()
                                    .hover(move |st| st.bg(p.muted))
                                    .on_click(move |_, _, cx| {
                                        st_diag.update(cx, |s, cx| s.export_diagnostics(cx));
                                    })
                                    .child(lucide_icon("bug", px(13.0), p.muted_foreground))
                                    .child(div().truncate().child(cx.t("networksettings", "exportDiagnostics"))),
                            ),
                    ),
                        ),
                    ),
            )
            .vertical_scrollbar(&self.hub_scroll)
    }

    fn render_sysproxy_subpage(&mut self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let appearance = window.appearance();
        let s = self.state.read(cx);
        let sp_en = s.sys_proxy_enabled;
        let tun_en = s.tun_enabled;
        let sp_mode = s.settings["sysProxy"]["mode"].as_str().unwrap_or("manual").to_string();
        let mixed_port = s.effective_core.mixed_port;

        let st_back = self.state.clone();
        let st_toggle = self.state.clone();
        let st_mode = self.state.clone();
        let host = s.settings["sysProxy"]["host"].as_str().unwrap_or("127.0.0.1").to_owned();
        let disabled = tun_en || s.busy;

        let (pad, _gap) = page_spacing(window);
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("sp-sub-scroll")
                    .flex_1()
                    .min_h(px(0.0))
                    .p(pad)
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .when_some(crate::components::page_content_max_width(window), |el, mw| {
                        el.w_full().max_w(mw).mx_auto()
                    })
                    .overflow_y_scrollbar()
                    .child(subpage_header(&p, cx.t("networksettings", "systemProxy"), cx.t("networksettings", "backToSettings"), move |cx| {
                        st_back.update(cx, |s, cx| s.set_tab(NavTab::Settings, cx));
                    }))
                    .child(
                        div()
                            .flex_shrink_0()
                            .p(px(18.0))
                            .rounded(px(12.0))
                            .bg(p.card)
                            .border_1()
                            .border_color(p.border)
                            .flex()
                            .flex_col()
                            .gap(px(14.0))
                            .child(setting_row(
                                &p,
                                cx.t("networksettings", "systemProxy"),
                                if tun_en { cx.t("networksettings","sysProxyDisabledDueToTun") } else {
                                    cx.t_args("networksettings", "endpoint", &[("host", &host), ("port", &mixed_port.to_string())])
                                },
                                div().id("sp-en-tog")
                                    .when(disabled, |el| el.opacity(0.5))
                                    .when(!disabled, |el| el.cursor_pointer().on_click(move |_, _, cx| {
                                        st_toggle.update(cx, |s, cx| s.set_connection_routing(if sp_en { "off" } else { "sysproxy" }, cx));
                                    }))
                                    .child(render_switch_visual(sp_en, &p)),
                            ))
                            .child(setting_row(
                                &p,
                                cx.t("networksettings", "proxyMode"),
                                String::new(),
                                settings_select("sp-mode", sp_mode.clone(), vec![("manual", cx.t("networksettings", "manualProxy")), ("pac", "PAC".into())],
                                    move |mode, cx| st_mode.update(cx, |s, cx| persist_proxy_settings(s, json!({"sysProxy":{"mode":mode}}), cx))),
                            ))
                            .child(field_block(&p, cx.t("networksettings", "proxyHost"), &self.sp_host_input))
                            .when(sp_mode == "pac", |c| {
                                c.child(multiline_field(&p, cx.t("networksettings", "pacScript"),
                                    cx.t("networksettings", "pacScriptHint"), &self.sp_pac_input, 7))
                            })
                            .child(div().text_xs().text_color(p.muted_foreground).child(cx.t("networksettings",
                                "applicationsThatHonorWindowsProxySettingsWillUseThisEndpointTUNCanCaptureTrafficFromOtherApplications")))
                            .child(multiline_field(&p, cx.t("networksettings", "bypassList"),
                                cx.t("networksettings", "oneHostOrWildcardPerLineLocalDestinationsAreExcludedByDefault"),
                                &self.sp_bypass_input, 9)),
                    ),
            )
            // Sticky footer Save/Reset bar
            .child(
                div()
                    .flex_shrink_0()
                    .px(pad)
                    .py(px(10.0))
                    .border_t_1()
                    .border_color(p.border)
                    .bg(p.card)
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .id("sp-reset-btn")
                            .px(px(12.0))
                            .py(px(7.0))
                            .rounded(px(8.0))
                            .bg(p.muted)
                            .text_xs()
                            .text_color(p.muted_foreground)
                            .cursor_pointer()
                            .hover(move |st| st.text_color(p.foreground))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let page_e = cx.entity().downgrade();
                                let def_sp = qzyrium_core::settings::default_app_config_json()["sysProxy"].clone();
                                this.state.update(cx, |s, cx| {
                                    let was_sp = s.sys_proxy_enabled;
                                    s.save_settings_patch_then(json!({ "sysProxy": def_sp }), cx, move |saved, s, cx| {
                                        if saved {
                                            let snapshot = s.settings.clone();
                                            s.apply_settings_snapshot(&snapshot, appearance, cx);
                                            if was_sp && !s.sys_proxy_enabled && s.core_status == crate::state::CoreState::Running {
                                                let services = s.services.clone();
                                                cx.spawn(async move |_, _| {
                                                    let _ = services.tokio.clone().spawn(async move {
                                                        services.hooks.set_sys_proxy(false).await
                                                    }).await;
                                                }).detach();
                                            } else {
                                                s.reapply_sys_proxy_if_active(cx);
                                            }
                                            let _ = page_e.update(cx, |page, cx| { page.loaded_tab = None; cx.notify(); });
                                            s.push_toast(cx.t("networksettings", "changesSaved"), ToastKind::Success, cx);
                                        }
                                    });
                                });
                            }))
                            .child(cx.t("networksettings", "resetSection")),
                    )
                    .child(
                        div()
                            .id("sp-save-btn")
                            .px(px(16.0))
                            .py(px(7.0))
                            .rounded(px(8.0))
                            .bg(p.primary)
                            .text_xs()
                            .font_medium()
                            .text_color(p.primary_foreground)
                            .cursor_pointer()
                            .hover(move |st| st.bg(p.primary.opacity(0.9)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                let host = this.sp_host_input.read(cx).value().trim().to_string();
                                let bypass: Vec<String> = this
                                    .sp_bypass_input
                                    .read(cx)
                                    .value()
                                    .split([',', ';', '\n'])
                                    .map(|x| x.trim().to_string())
                                    .filter(|x| !x.is_empty())
                                    .collect();
                                let pac = this.sp_pac_input.read(cx).value().to_string();
                                this.state.update(cx, |s, cx| {
                                    persist_proxy_settings(s, json!({
                                        "sysProxy": { "host": host, "bypass": bypass, "pacScript": pac }
                                    }), cx);
                                });
                            }))
                            .child(cx.t("networksettings", "saveChanges")),
                    ),
            )
    }

    fn render_tun_subpage(&mut self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let appearance = window.appearance();
        let s = self.state.read(cx);
        let sp_en = s.sys_proxy_enabled;
        let tun_en = s.tun_enabled;
        let is_elevated = s.is_elevated;
        let tun_disabled = sp_en || s.busy;
        let stack = s.settings["kernel"]["tun"]["stack"].as_str().unwrap_or("gvisor").to_string();
        let auto_route = s.settings["kernel"]["tun"]["autoRoute"].as_bool().unwrap_or(true);
        let strict_route = s.settings["kernel"]["tun"]["strictRoute"].as_bool().unwrap_or(true);
        let tun_ipv6 = s.settings["kernel"]["tun"]["ipv6"].as_bool().unwrap_or(false);
        let topts = s.settings["kernel"]["tun"]["options"].clone();
        let tun_auto_detect = topts["auto-detect-interface"].as_bool().unwrap_or(true);
        let tun_eim = topts["endpoint-independent-nat"].as_bool().unwrap_or(false);
        let tun_no_icmp = topts["disable-icmp-forwarding"].as_bool().unwrap_or(false);
        let adv_tun_open = self.expanded_groups.contains("adv_tun");

        let st_back = self.state.clone();
        let st_tog = self.state.clone();
        let st_admin = self.state.clone();
        let st_ar = self.state.clone();
        let st_sr = self.state.clone();
        let st_v6 = self.state.clone();
        let st_ad = self.state.clone();
        let st_eim = self.state.clone();
        let st_icmp = self.state.clone();
        let topts_ad = topts.clone();
        let topts_eim = topts.clone();
        let topts_icmp = topts.clone();

        let (pad, _gap) = page_spacing(window);
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("tun-sub-scroll")
                    .flex_1()
                    .min_h(px(0.0))
                    .p(pad)
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .when_some(crate::components::page_content_max_width(window), |el, mw| {
                        el.w_full().max_w(mw).mx_auto()
                    })
                    .overflow_y_scrollbar()
            .child(subpage_header(&p, cx.t("networksettings", "tUNInterface"), cx.t("networksettings", "backToSettings"), move |cx| {
                st_back.update(cx, |s, cx| s.set_tab(NavTab::Settings, cx));
            }))
            .when(!is_elevated, |col| {
                col.child(
                    div()
                        .flex_shrink_0()
                        .w_full()
                        .px(px(12.0))
                        .py(px(10.0))
                        .rounded(px(10.0))
                        .bg(p.warning.opacity(0.12))
                        .border_1()
                        .border_color(p.warning.opacity(0.35))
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
                                        .child(cx.t("networksettings", "tunRequiresAdmin")),
                                ),
                        )
                        .child(
                            div()
                                .id("tun-admin-btn")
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
                                .on_click(move |_, _, cx| st_admin.update(cx, |s, cx| s.restart_as_admin(cx)))
                                .child(cx.t("common", "restartAsAdministrator")),
                        ),
                )
            })
            .child(
                div()
                    .flex_shrink_0()
                    .p(px(18.0))
                    .rounded(px(12.0))
                    .bg(p.card)
                    .border_1()
                    .border_color(p.border)
                    .flex()
                    .flex_col()
                    .gap(px(14.0))
                    .child(setting_row(
                        &p,
                        cx.t("networksettings", "enableTUN"),
                        if sp_en {
                            cx.t("networksettings", "tunDisabledDueToSysProxy")
                        } else {
                            cx.t("networksettings", "capturesTrafficFromApplicationsThatDoNotUseTheSystemProxy")
                        },
                        div()
                            .id("tun-en-tog")
                            .when(tun_disabled, |el| el.opacity(0.5))
                            .when(!tun_disabled, |el| {
                                el.cursor_pointer().on_click(move |_, _, cx| {
                                    st_tog.update(cx, |s, cx| {
                                        s.set_connection_routing(if tun_en { "off" } else { "tun" }, cx);
                                    });
                                })
                            })
                            .child(render_switch_visual(tun_en, &p)),
                    ))
                    .child(setting_row(
                        &p,
                        cx.t("networksettings", "networkStack"),
                        cx.t("networksettings", "chooseHowTheVirtualInterfaceHandlesPackets"),
                        settings_select("tun-stack", stack, vec![("system",cx.t("networksettings","system")),
                            ("gvisor","gVisor".into()), ("mixed",cx.t("networksettings","mixed"))], {
                            let state = self.state.clone();
                            move |stack, cx| state.update(cx, |s, cx| persist_capture_settings(s, json!({"kernel":{"tun":{"stack":stack}}}), cx))
                        }),
                    ))
                    .child(setting_row(&p, cx.t("networksettings", "automaticRouting"), cx.t("networksettings", "createRoutesForTheVirtualInterface"), toggle_pill(&p, "tun-ar", auto_route, move |cx| {
                        st_ar.update(cx, |s, cx| persist_capture_settings(s, json!({ "kernel": { "tun": { "autoRoute": !auto_route } } }), cx));
                    })))
                    .child(setting_row(&p, cx.t("networksettings", "strictRouting"), cx.t("networksettings", "restrictTrafficThatCouldBypassTheVirtualInterface"), toggle_pill(&p, "tun-sr", strict_route, move |cx| {
                        st_sr.update(cx, |s, cx| persist_capture_settings(s, json!({ "kernel": { "tun": { "strictRoute": !strict_route } } }), cx));
                    })))
                    .child(setting_row(&p, cx.t("networksettings", "tunIpv6Routing"), cx.t("networksettings", "tunIpv6RoutingDescription"), toggle_pill(&p, "tun-v6", tun_ipv6, move |cx| {
                        st_v6.update(cx, |s, cx| persist_capture_settings(s, json!({ "kernel": { "tun": { "ipv6": !tun_ipv6 } } }), cx));
                    })))
                    .child(field_block(&p, "MTU".into(), &self.tun_mtu_input))
                    .child(multiline_field(&p, cx.t("networksettings", "dNSHijackDestinations"),
                        cx.t("networksettings", "oneEntryPerLineForExampleAny53"), &self.tun_hijack_input, 3))
                    // Collapsible Advanced TUN (kernel.tun.options)
                    .child(
                        div()
                            .rounded(px(8.0))
                            .border_1()
                            .border_color(p.border.opacity(0.7))
                            .bg(p.muted.opacity(0.2))
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .id("toggle-adv-tun")
                                    .px(px(12.0))
                                    .py(px(10.0))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if !this.expanded_groups.remove("adv_tun") {
                                            this.expanded_groups.insert("adv_tun");
                                        }
                                        cx.notify();
                                    }))
                                    .child(div().text_xs().font_semibold().text_color(p.foreground).child(cx.t("networksettings", "advancedTun")))
                                    .child(lucide_icon(if adv_tun_open { "chevron-down" } else { "chevron-right" }, px(14.0), p.muted_foreground)),
                            )
                            .when(adv_tun_open, |box_el| {
                                box_el.child(
                                    div()
                                        .px(px(12.0))
                                        .pb(px(12.0))
                                        .flex()
                                        .flex_col()
                                        .gap(px(10.0))
                                        .child(setting_row(&p, cx.t("networksettings", "tunAutoDetectInterface"), String::new(), toggle_pill(&p, "tun-opt-ad", tun_auto_detect, move |cx| {
                                            let mut opts = topts_ad.as_object().cloned().unwrap_or_default();
                                            opts.insert("auto-detect-interface".into(), json!(!tun_auto_detect));
                                            st_ad.update(cx, |s, cx| persist_capture_settings(s, json!({ "kernel": { "tun": { "options": opts } } }), cx));
                                        })))
                                        .child(setting_row(&p, cx.t("networksettings", "tunEndpointIndependentNat"), String::new(), toggle_pill(&p, "tun-opt-eim", tun_eim, move |cx| {
                                            let mut opts = topts_eim.as_object().cloned().unwrap_or_default();
                                            opts.insert("endpoint-independent-nat".into(), json!(!tun_eim));
                                            st_eim.update(cx, |s, cx| persist_capture_settings(s, json!({ "kernel": { "tun": { "options": opts } } }), cx));
                                        })))
                                        .child(setting_row(&p, cx.t("networksettings", "tunDisableIcmpForwarding"), String::new(), toggle_pill(&p, "tun-opt-icmp", tun_no_icmp, move |cx| {
                                            let mut opts = topts_icmp.as_object().cloned().unwrap_or_default();
                                            opts.insert("disable-icmp-forwarding".into(), json!(!tun_no_icmp));
                                            st_icmp.update(cx, |s, cx| persist_capture_settings(s, json!({ "kernel": { "tun": { "options": opts } } }), cx));
                                        })))
                                        .child(
                                            div().flex().gap(px(10.0))
                                                .child(div().flex_1().child(field_block(&p, cx.t("networksettings", "tunDevice"), &self.tun_device_input)))
                                                .child(div().w(px(160.0)).child(field_block(&p, cx.t("networksettings", "tunUdpTimeout"), &self.tun_udp_timeout_input))),
                                        )
                                        .child(multiline_field(&p, cx.t("networksettings", "tunRouteAddress"), cx.t("networksettings", "onePerLine"), &self.tun_route_addr_input, 3))
                                        .child(multiline_field(&p, cx.t("networksettings", "tunRouteExcludeAddress"), cx.t("networksettings", "onePerLine"), &self.tun_route_excl_input, 3)),
                                )
                            }),
                    ),
                ),
            )
            // Sticky footer Save/Reset bar
            .child(
                div()
                    .flex_shrink_0()
                    .px(pad)
                    .py(px(10.0))
                    .border_t_1()
                    .border_color(p.border)
                    .bg(p.card)
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .id("tun-reset-btn")
                            .px(px(12.0))
                            .py(px(7.0))
                            .rounded(px(8.0))
                            .bg(p.muted)
                            .text_xs()
                            .text_color(p.muted_foreground)
                            .cursor_pointer()
                            .hover(move |st| st.text_color(p.foreground))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let page_e = cx.entity().downgrade();
                                let def_tun = qzyrium_core::settings::default_app_config_json()["kernel"]["tun"].clone();
                                this.state.update(cx, |s, cx| {
                                    s.save_settings_patch_then(json!({ "kernel": { "tun": def_tun } }), cx, move |saved, s, cx| {
                                        if saved {
                                            let snapshot = s.settings.clone();
                                            s.apply_settings_snapshot(&snapshot, appearance, cx);
                                            s.reload_core_if_running(cx);
                                            let _ = page_e.update(cx, |page, cx| { page.loaded_tab = None; cx.notify(); });
                                            s.push_toast(cx.t("networksettings", "changesSaved"), ToastKind::Success, cx);
                                        }
                                    });
                                });
                            }))
                            .child(cx.t("networksettings", "resetSection")),
                    )
                    .child(
                        div()
                            .id("tun-save-btn")
                            .px(px(16.0))
                            .py(px(7.0))
                            .rounded(px(8.0))
                            .bg(p.primary)
                            .text_xs()
                            .font_medium()
                            .text_color(p.primary_foreground)
                            .cursor_pointer()
                            .hover(move |st| st.bg(p.primary.opacity(0.9)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                let mtu = this.tun_mtu_input.read(cx).value().trim().parse::<u64>().unwrap_or(9000).clamp(1280, 65535);
                                let hijack: Vec<String> = this.tun_hijack_input.read(cx).value().split([',', '\n']).map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
                                let mut opts = this.state.read(cx).settings["kernel"]["tun"]["options"]
                                    .as_object()
                                    .cloned()
                                    .unwrap_or_default();
                                let dev = this.tun_device_input.read(cx).value().trim().to_string();
                                if dev.is_empty() { opts.remove("device"); } else { opts.insert("device".into(), json!(dev)); }
                                let udp_to = this.tun_udp_timeout_input.read(cx).value().trim().to_string();
                                if let Ok(v) = udp_to.parse::<u64>() { opts.insert("udp-timeout".into(), json!(v)); } else if udp_to.is_empty() { opts.remove("udp-timeout"); }
                                let ra: Vec<String> = this.tun_route_addr_input.read(cx).value().split([',', '\n']).map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
                                if ra.is_empty() { opts.remove("route-address"); } else { opts.insert("route-address".into(), json!(ra)); }
                                let rx: Vec<String> = this.tun_route_excl_input.read(cx).value().split([',', '\n']).map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
                                if rx.is_empty() { opts.remove("route-exclude-address"); } else { opts.insert("route-exclude-address".into(), json!(rx)); }
                                this.state.update(cx, |s, cx| {
                                    s.save_and_reload(json!({ "kernel": { "tun": { "mtu": mtu, "dnsHijack": hijack, "options": opts } } }), cx);
                                });
                            }))
                            .child(cx.t("networksettings", "saveChanges")),
                    ),
            )
    }

    fn render_mihomo_subpage(&mut self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let appearance = window.appearance();
        let s = self.state.read(cx);
        let channel = s.settings["kernel"]["channel"].as_str().unwrap_or("stable").to_string();
        let log_level = s.settings["kernel"]["logLevel"].as_str().unwrap_or("info").to_string();
        let allow_lan = s.settings["kernel"]["allowLan"].as_bool().unwrap_or(false);
        let ipv6 = s.settings["kernel"]["ipv6"].as_bool().unwrap_or(false);
        let inherit_mp = s.settings["kernel"]["inheritMixedPort"].as_bool().unwrap_or(false);
        let inherit_ll = s.settings["kernel"]["inheritLogLevel"].as_bool().unwrap_or(false);
        let mirror_rp = s.settings["kernel"]["mirrorRuleProviders"].as_bool().unwrap_or(false);
        let geo_auto_upd = s.settings["kernel"]["geoAutoUpdate"].as_bool().unwrap_or(true);
        let kopts = s.settings["kernel"]["options"].clone();
        let k_unified_delay = kopts["unified-delay"].as_bool().unwrap_or(false);
        let k_tcp_conc = kopts["tcp-concurrent"].as_bool().unwrap_or(false);
        let k_find_proc = kopts["find-process-mode"].as_str().unwrap_or("strict").to_string();
        let adv_core_open = self.expanded_groups.contains("adv_core");
        let core_ver = s.core_version.clone();
        let core_info = s.core_update_info.clone();
        let checking = s.core_checking;
        let installing = s.core_installing;
        let eff = s.effective_core.clone();

        let st_back = self.state.clone();
        let st_chk = self.state.clone();
        let st_inst = self.state.clone();
        let st_prev = self.state.clone();
        let st_lan = self.state.clone();
        let st_v6 = self.state.clone();
        let st_imp = self.state.clone();
        let st_ill = self.state.clone();
        let st_mrp = self.state.clone();
        let st_gau = self.state.clone();
        let st_ud = self.state.clone();
        let st_tc = self.state.clone();
        let st_fp = self.state.clone();
        let kopts_ud = kopts.clone();
        let kopts_tc = kopts.clone();
        let kopts_fp = kopts.clone();

        let (pad, _gap) = page_spacing(window);
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("mihomo-sub-scroll")
                    .flex_1()
                    .min_h(px(0.0))
                    .p(pad)
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .when_some(crate::components::page_content_max_width(window), |el, mw| {
                        el.w_full().max_w(mw).mx_auto()
                    })
                    .overflow_y_scrollbar()
            .child(subpage_header(&p, cx.t("networksettings", "mihomoCore"), cx.t("networksettings", "backToSettings"), move |cx| {
                st_back.update(cx, |s, cx| s.set_tab(NavTab::Settings, cx));
            }))
            // CoreVersionSection Card
            .child(
                div()
                    .flex_shrink_0()
                    .p(px(16.0))
                    .rounded(px(12.0))
                    .bg(p.card)
                    .border_1()
                    .border_color(p.border)
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .child(div().text_sm().font_semibold().text_color(p.foreground).child(cx.t("networksettings", "coreChannelTitle")))
                                    .child(div().text_xs().font_family("Consolas").text_color(p.muted_foreground).child(core_ver)),
                            )
                            .child({
                                let st_c = self.state.clone();
                                settings_select(
                                    "set-core-channel",
                                    channel.clone(),
                                    vec![
                                        ("stable", cx.t("networksettings", "channelStable")),
                                        ("alpha", cx.t("networksettings", "channelAlpha")),
                                    ],
                                    move |val, cx| {
                                        st_c.update(cx, |s, cx| s.switch_core_channel(val.to_string(), cx));
                                    },
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("core-check-upd")
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(update_icon("core-update-spin", checking || installing, &p))
                                    .px(px(12.0))
                                    .py(px(6.0))
                                    .rounded(px(7.0))
                                    .bg(p.muted)
                                    .text_xs()
                                    .text_color(p.foreground)
                                    .cursor_pointer()
                                    .on_click(move |_, _, cx| st_chk.update(cx, |s, cx| s.check_for_core_updates(cx)))
                                    .child(if checking {
                                        cx.t("networksettings", "checkingForCoreUpdates")
                                    } else {
                                        cx.t("networksettings", "checkForCoreUpdates")
                                    }),
                            )
                            .when_some(core_info, |row, info| {
                                if info.update_available && info.download_url.is_some() {
                                    row.child(
                                        div()
                                            .id("core-install-upd")
                                            .px(px(12.0))
                                            .py(px(6.0))
                                            .rounded(px(7.0))
                                            .bg(p.primary)
                                            .text_xs()
                                            .font_medium()
                                            .text_color(p.primary_foreground)
                                            .cursor_pointer()
                                            .on_click(move |_, _, cx| st_inst.update(cx, |s, cx| s.install_core_update(cx)))
                                            .child(if installing {
                                                cx.t("networksettings", "downloadingCoreBinary")
                                            } else {
                                                format!("{} ({})", cx.t("networksettings", "downloadAndInstallCore"), info.latest_version.unwrap_or_default())
                                            }),
                                    )
                                } else {
                                    row
                                }
                            }),
                    ),
            )
            // EffectiveCoreSummary + ConfigPreviewDialog Trigger
            .child({
                let fmt_source = |src: &str, cx: &App| match src {
                    "profile" => cx.t("networksettings", "valueFromProfile"),
                    "override" => cx.t("networksettings", "valueOverride"),
                    _ => cx.t("networksettings", "valueFallback"),
                };
                let mp_src_lbl = fmt_source(&eff.mixed_port_source, cx);
                let ll_src_lbl = fmt_source(&eff.log_level_source, cx);
                div()
                    .flex_shrink_0()
                    .p(px(16.0))
                    .rounded(px(12.0))
                    .bg(p.card)
                    .border_1()
                    .border_color(p.border)
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(240.0))
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(div().text_sm().font_semibold().text_color(p.foreground).child(cx.t("networksettings", "effectiveCoreTitle")))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_x(px(8.0))
                                    .gap_y(px(2.0))
                                    .text_xs()
                                    .font_family("Consolas")
                                    .text_color(p.muted_foreground)
                                    .child(div().whitespace_nowrap().child(format!(
                                        "mixed-port: {} ({})",
                                        eff.mixed_port, mp_src_lbl
                                    )))
                                    .child(div().whitespace_nowrap().child(format!(
                                        "· controller: {}",
                                        eff.controller_port
                                    )))
                                    .child(div().whitespace_nowrap().child(format!(
                                        "· log-level: {} ({})",
                                        eff.log_level, ll_src_lbl
                                    ))),
                            ),
                    )
                    .child(
                        div()
                            .id("open-config-preview")
                            .flex_shrink_0()
                            .px(px(12.0))
                            .py(px(7.0))
                            .rounded(px(8.0))
                            .bg(p.primary.opacity(0.15))
                            .text_xs()
                            .font_medium()
                            .whitespace_nowrap()
                            .text_color(p.primary)
                            .cursor_pointer()
                            .on_click(move |_, _, cx| st_prev.update(cx, |s, cx| s.open_config_preview(cx)))
                            .child(cx.t("networksettings", "configPreviewTitle")),
                    )
            })
            // Core Ports, Secret, Log Level, Mirrors
            .child(
                div()
                    .flex_shrink_0()
                    .p(px(18.0))
                    .rounded(px(12.0))
                    .bg(p.card)
                    .border_1()
                    .border_color(p.border)
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .gap(px(10.0))
                            .child(div().flex_1().min_w(px(0.)).when(inherit_mp, |el| el.opacity(0.5)).child(field_block(&p, cx.t("networksettings", "mixedPortHTTPSOCKS5"), &self.mixed_port_input)))
                            .child(div().flex_1().min_w(px(0.)).child(field_block(&p, cx.t("networksettings", "controllerPort"), &self.ctrl_port_input))),
                    )
                    .child(div().flex().flex_col().gap(px(4.))
                        .child(div().text_xs().text_color(p.muted_foreground).child(cx.t("networksettings", "controllerSecret")))
                        .child(settings_input(&self.ctrl_secret_input).mask_toggle()))
                    .child(setting_row(
                        &p,
                        cx.t("networksettings", "logLevel"),
                        cx.t("networksettings", "controlsTheVerbosityOfTheCoreLogStream"),
                        div().when(inherit_ll, |el| el.opacity(0.5)).child({
                            let st_l = self.state.clone();
                            settings_select(
                                "set-log-level",
                                log_level.clone(),
                                vec![
                                    ("debug", cx.t("common", "debug")),
                                    ("info", cx.t("common", "info")),
                                    ("warning", cx.t("common", "warning")),
                                    ("error", cx.t("common", "error")),
                                    ("silent", cx.t("common", "silent")),
                                ],
                                move |val, cx| {
                                    if !inherit_ll {
                                        st_l.update(cx, |s, cx| persist_capture_settings(s, json!({ "kernel": { "logLevel": val } }), cx));
                                    }
                                },
                            )
                        }),
                    ))
                    .child(setting_row(&p, cx.t("networksettings", "allowLANAccess"), cx.t("networksettings", "letOtherDevicesConnectToTheLocalProxy"), toggle_pill(&p, "k-lan", allow_lan, move |cx| {
                        st_lan.update(cx, |s, cx| persist_capture_settings(s, json!({ "kernel": { "allowLan": !allow_lan } }), cx));
                    })))
                    .child(setting_row(&p, "IPv6".into(), cx.t("profileconfig", "dnsIpv6"), toggle_pill(&p, "k-v6", ipv6, move |cx| {
                        st_v6.update(cx, |s, cx| persist_capture_settings(s, json!({ "kernel": { "ipv6": !ipv6 } }), cx));
                    })))
                    .child(setting_row(&p, cx.t("networksettings", "inheritProfile") + " (mixed-port)", "".into(), toggle_pill(&p, "k-imp", inherit_mp, move |cx| {
                        st_imp.update(cx, |s, cx| persist_capture_settings(s, json!({ "kernel": { "inheritMixedPort": !inherit_mp } }), cx));
                    })))
                    .child(setting_row(&p, cx.t("networksettings", "inheritProfile") + " (log-level)", "".into(), toggle_pill(&p, "k-ill", inherit_ll, move |cx| {
                        st_ill.update(cx, |s, cx| persist_capture_settings(s, json!({ "kernel": { "inheritLogLevel": !inherit_ll } }), cx));
                    })))
                    .child(setting_row(&p, cx.t("networksettings", "mirrorRuleProviders"), cx.t("networksettings", "mirrorRuleProvidersDescription"), toggle_pill(&p, "k-mrp", mirror_rp, move |cx| {
                        st_mrp.update(cx, |s, cx| persist_capture_settings(s, json!({ "kernel": { "mirrorRuleProviders": !mirror_rp } }), cx));
                    })))
                    .child(setting_row(&p, cx.t("networksettings", "geoAutoUpdate"), cx.t("networksettings", "geoAutoUpdateDescription"), toggle_pill(&p, "k-gau", geo_auto_upd, move |cx| {
                        st_gau.update(cx, |s, cx| persist_capture_settings(s, json!({ "kernel": { "geoAutoUpdate": !geo_auto_upd } }), cx));
                    })))
                    .child(
                        div()
                            .flex()
                            .gap(px(10.0))
                            .child(div().flex_1().min_w(px(0.)).child(field_block(&p, cx.t("networksettings", "coreDownloadMirror"), &self.mirror_input)))
                            .child(div().w(px(180.0)).child(field_block(&p, cx.t("networksettings", "subscriptionTimeout"), &self.sub_timeout_input))),
                    )
                    // Mirror preset chips
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(6.0))
                            .children([
                                ("direct", cx.t("networksettings", "coreMirrorDirect"), ""),
                                ("ghfast", "ghfast.top".to_string(), "https://ghfast.top"),
                                ("ghproxy", "ghproxy.net".to_string(), "https://ghproxy.net"),
                            ].into_iter().map(|(id, label, url)| {
                                let url_s = url.to_string();
                                div()
                                    .id(SharedString::from(format!("mirror-pre-{}", id)))
                                    .px(px(8.0))
                                    .py(px(3.0))
                                    .rounded(px(5.0))
                                    .bg(p.muted.opacity(0.6))
                                    .border_1()
                                    .border_color(p.border)
                                    .text_size(px(11.0))
                                    .text_color(p.foreground)
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.mirror_input.update(cx, |i, cx| i.set_value(url_s.clone(), window, cx));
                                        cx.notify();
                                    }))
                                    .child(label)
                            })),
                    )
                    // Collapsible Advanced Core (kernel.options)
                    .child(
                        div()
                            .rounded(px(8.0))
                            .border_1()
                            .border_color(p.border.opacity(0.7))
                            .bg(p.muted.opacity(0.2))
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .id("toggle-adv-core")
                                    .px(px(12.0))
                                    .py(px(10.0))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if !this.expanded_groups.remove("adv_core") {
                                            this.expanded_groups.insert("adv_core");
                                        }
                                        cx.notify();
                                    }))
                                    .child(div().text_xs().font_semibold().text_color(p.foreground).child(cx.t("networksettings", "advancedCore")))
                                    .child(lucide_icon(if adv_core_open { "chevron-down" } else { "chevron-right" }, px(14.0), p.muted_foreground)),
                            )
                            .when(adv_core_open, |box_el| {
                                box_el.child(
                                    div()
                                        .px(px(12.0))
                                        .pb(px(12.0))
                                        .flex()
                                        .flex_col()
                                        .gap(px(10.0))
                                        .child(setting_row(&p, cx.t("networksettings", "coreUnifiedDelay"), String::new(), toggle_pill(&p, "kopt-ud", k_unified_delay, move |cx| {
                                            let mut opts = kopts_ud.as_object().cloned().unwrap_or_default();
                                            opts.insert("unified-delay".into(), json!(!k_unified_delay));
                                            st_ud.update(cx, |s, cx| persist_capture_settings(s, json!({ "kernel": { "options": opts } }), cx));
                                        })))
                                        .child(setting_row(&p, cx.t("networksettings", "coreTcpConcurrent"), String::new(), toggle_pill(&p, "kopt-tc", k_tcp_conc, move |cx| {
                                            let mut opts = kopts_tc.as_object().cloned().unwrap_or_default();
                                            opts.insert("tcp-concurrent".into(), json!(!k_tcp_conc));
                                            st_tc.update(cx, |s, cx| persist_capture_settings(s, json!({ "kernel": { "options": opts } }), cx));
                                        })))
                                        .child(setting_row(
                                            &p,
                                            cx.t("networksettings", "coreFindProcessMode"),
                                            String::new(),
                                            settings_select(
                                                "kopt-fp",
                                                k_find_proc.clone(),
                                                vec![
                                                    ("strict", cx.t("networksettings", "optionStrict")),
                                                    ("always", cx.t("networksettings", "optionAlways")),
                                                    ("off", cx.t("networksettings", "optionOff")),
                                                ],
                                                move |val, cx| {
                                                    let mut opts = kopts_fp.as_object().cloned().unwrap_or_default();
                                                    opts.insert("find-process-mode".into(), json!(val));
                                                    st_fp.update(cx, |s, cx| persist_capture_settings(s, json!({ "kernel": { "options": opts } }), cx));
                                                },
                                            ),
                                        ))
                                        .child(
                                            div().flex().flex_wrap().gap(px(8.0))
                                                .child(div().flex_1().min_w(px(150.0)).child(field_block(&p, cx.t("networksettings", "coreInterfaceName"), &self.core_iface_input)))
                                                .child(div().flex_1().min_w(px(150.0)).child(field_block(&p, cx.t("networksettings", "coreClientFingerprint"), &self.core_fp_input)))
                                                .child(div().flex_1().min_w(px(140.0)).child(field_block(&p, cx.t("networksettings", "coreBindAddress"), &self.core_bind_addr_input))),
                                        )
                                        .child(
                                            div().flex().flex_wrap().gap(px(8.0))
                                                .child(div().w(px(135.0)).child(field_block(&p, cx.t("networksettings", "coreHttpPort"), &self.core_http_port_input)))
                                                .child(div().w(px(135.0)).child(field_block(&p, cx.t("networksettings", "coreSocksPort"), &self.core_socks_port_input)))
                                                .child(div().w(px(145.0)).child(field_block(&p, cx.t("networksettings", "coreKeepAliveIdle"), &self.core_ka_idle_input)))
                                                .child(div().w(px(155.0)).child(field_block(&p, cx.t("networksettings", "coreKeepAliveInterval"), &self.core_ka_interval_input))),
                                        ),
                                )
                            }),
                    ),
            )
            )
            // Sticky footer Save/Reset bar
            .child(
                div()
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
                    .gap(px(10.0))
                    .child(div().flex_1().min_w(px(180.0)).text_size(px(11.0)).text_color(p.muted_foreground).child(cx.t("networksettings", "savingCoreSettingsRestartsMihomoExistingSessionsWillReconnect")))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("core-reset-btn")
                                    .px(px(12.0))
                                    .py(px(7.0))
                                    .rounded(px(8.0))
                                    .bg(p.muted)
                                    .text_xs()
                                    .text_color(p.muted_foreground)
                                    .cursor_pointer()
                                    .hover(move |st| st.text_color(p.foreground))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let page_e = cx.entity().downgrade();
                                        let def_k = qzyrium_core::settings::default_app_config_json()["kernel"].clone();
                                        this.state.update(cx, |s, cx| {
                                            s.save_settings_patch_then(json!({ "kernel": def_k }), cx, move |saved, s, cx| {
                                                if saved {
                                                    let snapshot = s.settings.clone();
                                                    s.apply_settings_snapshot(&snapshot, appearance, cx);
                                                    s.reload_core_if_running(cx);
                                                    let _ = page_e.update(cx, |page, cx| { page.loaded_tab = None; cx.notify(); });
                                                    s.push_toast(cx.t("networksettings", "changesSaved"), ToastKind::Success, cx);
                                                }
                                            });
                                        });
                                    }))
                                    .child(cx.t("networksettings", "resetSection")),
                            )
                            .child(
                                div()
                                    .id("core-save-btn")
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
                                    .hover(move |st| st.bg(p.primary.opacity(0.9)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let mp_raw = this.mixed_port_input.read(cx).value().trim().to_string();
                                        let Some(mp) = mp_raw.parse::<u16>().ok().filter(|&p| p >= 1) else {
                                            this.state.update(cx, |s, cx| {
                                                s.push_toast(cx.t("networksettings", "mixedPortInvalid"), ToastKind::Error, cx);
                                            });
                                            return;
                                        };
                                        let cp_raw = this.ctrl_port_input.read(cx).value().trim().to_string();
                                        let Some(cp) = cp_raw.parse::<u16>().ok().filter(|&p| p >= 1) else {
                                            this.state.update(cx, |s, cx| {
                                                s.push_toast(cx.t("networksettings", "controllerPortInvalid"), ToastKind::Error, cx);
                                            });
                                            return;
                                        };
                                        if mp == cp {
                                            this.state.update(cx, |s, cx| {
                                                s.push_toast(cx.t("networksettings", "mixedAndControllerPortsMustBeDifferent"), ToastKind::Error, cx);
                                            });
                                            return;
                                        }
                                        let sec = this.ctrl_secret_input.read(cx).value().to_string();
                                        let mir = this.mirror_input.read(cx).value().trim().to_string();
                                        let to_raw = this.sub_timeout_input.read(cx).value().trim().to_string();
                                        let to = if to_raw.is_empty() {
                                            60
                                        } else if let Ok(v) = to_raw.parse::<u64>() {
                                            v.clamp(5, 300)
                                        } else {
                                            this.state.update(cx, |s, cx| {
                                                s.push_toast(cx.t("networksettings", "subscriptionTimeoutInvalid"), ToastKind::Error, cx);
                                            });
                                            return;
                                        };
                                        let mut opts = this.state.read(cx).settings["kernel"]["options"]
                                            .as_object()
                                            .cloned()
                                            .unwrap_or_default();
                                        let set_opt_str = |map: &mut serde_json::Map<String, Value>, k: &str, v: String| {
                                            if v.is_empty() { map.remove(k); } else { map.insert(k.into(), json!(v)); }
                                        };
                                        let http_port_raw = this.core_http_port_input.read(cx).value().trim().to_string();
                                        if http_port_raw.is_empty() {
                                            opts.remove("port");
                                        } else if let Ok(p) = http_port_raw.parse::<u16>() {
                                            opts.insert("port".into(), json!(p));
                                        } else {
                                            this.state.update(cx, |s, cx| {
                                                s.push_toast(cx.t("networksettings", "httpPortInvalid"), ToastKind::Error, cx);
                                            });
                                            return;
                                        }
                                        let socks_port_raw = this.core_socks_port_input.read(cx).value().trim().to_string();
                                        if socks_port_raw.is_empty() {
                                            opts.remove("socks-port");
                                        } else if let Ok(p) = socks_port_raw.parse::<u16>() {
                                            opts.insert("socks-port".into(), json!(p));
                                        } else {
                                            this.state.update(cx, |s, cx| {
                                                s.push_toast(cx.t("networksettings", "socksPortInvalid"), ToastKind::Error, cx);
                                            });
                                            return;
                                        }
                                        let set_opt_u64 = |map: &mut serde_json::Map<String, Value>, k: &'static str, raw: String| -> Result<(), &'static str> {
                                            if raw.is_empty() {
                                                map.remove(k);
                                                Ok(())
                                            } else if let Ok(n) = raw.parse::<u64>() {
                                                map.insert(k.into(), json!(n));
                                                Ok(())
                                            } else {
                                                Err(k)
                                            }
                                        };
                                        if let Err(field) = set_opt_u64(&mut opts, "keep-alive-idle", this.core_ka_idle_input.read(cx).value().trim().to_string())
                                            .and_then(|_| set_opt_u64(&mut opts, "keep-alive-interval", this.core_ka_interval_input.read(cx).value().trim().to_string()))
                                        {
                                            this.state.update(cx, |s, cx| {
                                                let msg = cx.t_args("networksettings", "invalidNumericOption", &[("field", field)]);
                                                s.push_toast(msg, ToastKind::Error, cx);
                                            });
                                            return;
                                        }
                                        set_opt_str(&mut opts, "interface-name", this.core_iface_input.read(cx).value().trim().to_string());
                                        set_opt_str(&mut opts, "global-client-fingerprint", this.core_fp_input.read(cx).value().trim().to_string());
                                        set_opt_str(&mut opts, "bind-address", this.core_bind_addr_input.read(cx).value().trim().to_string());
                                        this.state.update(cx, |s, cx| {
                                            s.save_and_reload(json!({
                                                "kernel": {
                                                    "mixedPort": mp,
                                                    "controllerPort": cp,
                                                    "controllerSecret": sec,
                                                    "coreDownloadMirror": mir,
                                                    "subscriptionTimeoutSeconds": to,
                                                    "options": opts
                                                }
                                            }), cx);
                                        });
                                    }))
                                    .child(cx.t("networksettings", "saveChanges")),
                            ),
                    ),
            )
    }

    fn pack_manager(
        &self,
        themes: bool,
        appearance: gpui::WindowAppearance,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let key = if themes {
            "customThemesTitle"
        } else {
            "customLocalizationTitle"
        };
        let open = self.expanded_groups.contains(key);
        let p = cx.palette().clone();
        let (count, active_theme_id, active_loc_id) = {
            let st = self.state.read(cx);
            let cnt = if themes {
                st.custom_themes.len()
            } else {
                st.custom_localizations.len()
            };
            let cur_theme = st.settings["general"]["theme"]
                .as_str()
                .unwrap_or("dark")
                .to_string();
            let cur_loc = st.settings["general"]["customLocalization"]
                .as_str()
                .map(String::from);
            (cnt, cur_theme, cur_loc)
        };
        let container = div()
            .flex()
            .flex_col()
            .ml(px(12.))
            .pl(px(12.))
            .mb(px(4.))
            .border_l_2()
            .border_color(if open {
                p.primary.opacity(0.45)
            } else {
                p.border.opacity(0.75)
            })
            .text_xs()
            .text_color(p.muted_foreground)
            .child(
                div()
                    .id(key)
                    .flex()
                    .items_center()
                    .justify_between()
                    .py(px(5.))
                    .px(px(6.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(move |el| {
                        el.bg(crate::theme::mix_hsla(p.muted, 0.45, p.card))
                            .text_color(p.foreground)
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.expanded_groups.remove(key) {
                            this.expanded_groups.insert(key);
                        }
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(cx.t("networksettings", key))
                            .when(count > 0, |el| {
                                el.child(
                                    div()
                                        .px(px(6.))
                                        .py(px(1.))
                                        .rounded(px(999.))
                                        .bg(p.muted)
                                        .text_size(px(10.))
                                        .text_color(p.muted_foreground)
                                        .child(count.to_string()),
                                )
                            }),
                    )
                    .child(lucide_icon(
                        if open { "chevron-down" } else { "chevron-right" },
                        px(14.),
                        p.muted_foreground,
                    )),
            );
        if !open {
            return container;
        }

        let mut actions = div().flex().flex_wrap().gap(px(8.));
        for upload in [false, true] {
            let state = self.state.clone();
            let label = if !upload {
                "downloadExample"
            } else if themes {
                "upload"
            } else {
                "uploadLocalization"
            };
            actions = actions.child(
                div()
                    .id(SharedString::from(format!("{key}-{label}")))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .h(px(28.))
                    .px(px(10.))
                    .rounded(px(6.))
                    .bg(p.card)
                    .border_1()
                    .border_color(p.border)
                    .text_color(p.foreground)
                    .cursor_pointer()
                    .hover(move |el| el.bg(p.muted))
                    .on_click(move |_, _, cx| {
                        state.update(cx, |s, cx| match (themes, upload) {
                            (true, true) => s.import_custom_theme(appearance, cx),
                            (true, false) => s.download_theme_example(cx),
                            (false, true) => s.import_custom_localization(appearance, cx),
                            (false, false) => s.download_localization_example(cx),
                        })
                    })
                    .child(lucide_icon(
                        if upload { "upload" } else { "download" },
                        px(13.),
                        p.foreground,
                    ))
                    .child(cx.t("networksettings", label)),
            );
        }
        let mut body = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .pt(px(6.))
            .pb(px(4.))
            .px(px(6.))
            .when(!themes, |el| {
                el.child(
                    div()
                        .line_height(px(18.))
                        .child(cx.t("networksettings", "customLocalizationHint")),
                )
            })
            .child(actions);
        let state = self.state.read(cx);
        let mut list = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(5.));
        let row = |id: &str, name: &str, active: bool, base_lang: Option<String>, detail: gpui::Div| {
            let state_sel = self.state.clone();
            let state_del = self.state.clone();
            let id_sel = id.to_owned();
            let id_del = id.to_owned();
            let prompt = cx.t_args("networksettings", "deleteConfirm", &[("name", name)]);
            let p_row = p.clone();
            div()
                .id(SharedString::from(format!("select-{key}-{id}")))
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap(px(8.))
                .px(px(10.))
                .py(px(5.))
                .bg(if active {
                    crate::theme::mix_hsla(p.primary, 0.14, p.card)
                } else {
                    p.card
                })
                .rounded(px(6.))
                .border_1()
                .border_color(if active {
                    p.primary.opacity(0.6)
                } else {
                    p.border
                })
                .cursor_pointer()
                .hover(move |el| {
                    el.bg(crate::theme::mix_hsla(p_row.muted, 0.65, p_row.card))
                })
                .on_click(move |_, _, cx| {
                    state_sel.update(cx, |s, cx| {
                        let mut next = s.settings.clone();
                        if themes {
                            next["general"]["theme"] = json!(id_sel);
                            s.apply_settings_snapshot(&next, appearance, cx);
                            s.save_settings_patch(json!({ "general": { "theme": id_sel } }), cx);
                        } else {
                            let base = base_lang.as_deref().unwrap_or("ru");
                            next["general"]["language"] = json!(base);
                            next["general"]["customLocalization"] = json!(id_sel);
                            let patch = json!({ "general": { "language": base, "customLocalization": id_sel } });
                            s.apply_settings_snapshot(&next, appearance, cx);
                            s.save_settings_patch(patch, cx);
                        }
                    });
                })
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .truncate()
                        .font_medium()
                        .text_color(if active { p.primary } else { p.foreground })
                        .child(name.to_owned()),
                )
                .child(detail)
                .child(
                    div()
                        .id(SharedString::from(format!("delete-{key}-{id}")))
                        .p(px(4.))
                        .rounded(px(4.))
                        .cursor_pointer()
                        .hover(move |el| el.bg(p.destructive.opacity(0.15)))
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            if !themes {
                                state_del.update(cx, |s, cx| {
                                    s.delete_custom_localization(id_del.clone(), appearance, cx);
                                });
                                return;
                            }
                            let st = state_del.clone();
                            let id_for_del = id_del.clone();
                            let prompt_c = prompt.clone();
                            let tokio_rt = st.read(cx).services.tokio.clone();
                            cx.spawn(async move |cx| {
                                let confirmed = tokio_rt
                                    .spawn_blocking(move || {
                                        rfd::MessageDialog::new()
                                            .set_description(&prompt_c)
                                            .set_buttons(rfd::MessageButtons::OkCancel)
                                            .show()
                                            == rfd::MessageDialogResult::Ok
                                    })
                                    .await
                                    .unwrap_or(false);
                                if confirmed {
                                    st.update(cx, |s, cx| {
                                        s.delete_custom_theme(id_for_del, appearance, cx);
                                    });
                                }
                            })
                            .detach();
                        })
                        .child(lucide_icon("trash", px(13.), p.destructive)),
                )
        };
        if themes && !state.custom_themes.is_empty() {
            let item_count = state.custom_themes.len();
            for theme in &state.custom_themes {
                let colors = QzyriumPalette::from_pack(theme);
                let preview = div().flex().gap(px(4.)).children(
                    [colors.background, colors.card, colors.primary, colors.foreground].map(|color| {
                        div()
                            .size(px(14.))
                            .rounded_full()
                            .bg(color)
                            .border_1()
                            .border_color(p.border)
                    }),
                );
                let is_active = active_theme_id == theme.id;
                list = list.child(row(&theme.id, &theme.name, is_active, None, preview));
            }
            if item_count > 6 {
                let list_h = px(220.);
                body = body.child(
                    div()
                        .id(SharedString::from(format!("{key}-list-wrap")))
                        .w_full()
                        .h(list_h)
                        .occlude()
                        .child(
                            list.h(list_h)
                                .pr(px(10.))
                                .overflow_y_scrollbar()
                                .id(SharedString::from(format!("{key}-list"))),
                        ),
                );
            } else {
                body = body.child(list);
            }
        } else if !themes && !state.custom_localizations.is_empty() {
            let item_count = state.custom_localizations.len();
            for loc in &state.custom_localizations {
                let locale = if loc.locale.is_empty() {
                    &loc.base_language
                } else {
                    &loc.locale
                };
                let is_active = active_loc_id.as_deref() == Some(loc.id.as_str());
                list = list.child(row(
                    &loc.id,
                    &loc.name,
                    is_active,
                    Some(loc.base_language.clone()),
                    div().text_size(px(10.)).child(locale.clone()),
                ));
            }
            if item_count > 6 {
                let list_h = px(220.);
                body = body.child(
                    div()
                        .id(SharedString::from(format!("{key}-list-wrap")))
                        .w_full()
                        .h(list_h)
                        .occlude()
                        .child(
                            list.h(list_h)
                                .pr(px(10.))
                                .overflow_y_scrollbar()
                                .id(SharedString::from(format!("{key}-list"))),
                        ),
                );
            } else {
                body = body.child(list);
            }
        }
        container.child(body)
    }

    fn render_group_card<E: IntoElement>(
        &mut self,
        key: &'static str,
        title: String,
        desc: String,
        cx: &mut Context<Self>,
        content: impl FnOnce(&mut Self, &mut Context<Self>) -> E,
    ) -> impl IntoElement {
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
                        }
                        cx.notify();
                    }))
                    .child(lucide_icon(if open { "chevron-down" } else { "chevron-right" },
                        px(16.0), p.muted_foreground))
            });
        let card = div().flex_shrink_0().rounded(px(12.0)).px(px(18.0)).py(px(16.0))
            .bg(p.card).border_1().border_color(p.border).flex().flex_col().child(header);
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

    fn render_config_preview_dialog(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let (show_diff, side_by_side, yaml, raw) = {
            let s = self.state.read(cx);
            (
                s.config_preview_diff,
                s.config_preview_side_by_side,
                s.config_preview_yaml.clone(),
                s.config_preview_raw.clone(),
            )
        };
        let st_close = self.state.clone();
        let st_tab1 = self.state.clone();
        let st_tab2 = self.state.clone();
        let st_sbs = self.state.clone();
        let st_copy = self.state.clone();
        let st_line_copy = self.state.clone();
        let copied_msg = cx.t("connections", "copied");
        let yaml_for_copy = yaml.clone();

        if show_diff {
            let fp = diff_fp(&raw, yaml.as_ref());
            if self.preview_diff_key != fp {
                let (unified, paired) = super::compute_normalized_diff(&raw, yaml.as_ref());
                self.preview_diff_key = fp;
                self.preview_diff_lines = Rc::new(unified);
                self.preview_diff_paired = Rc::new(paired);
            }
        } else {
            let yfp = diff_fp(yaml.as_ref(), "");
            if self.preview_yaml_key != yfp {
                let lines: Vec<SharedString> = yaml
                    .lines()
                    .map(|l| SharedString::from(l.trim_end_matches('\r').to_owned()))
                    .collect();
                self.preview_yaml_key = yfp;
                self.preview_yaml_lines = Rc::new(lines);
            }
        }
        let cached_yaml = self.preview_yaml_lines.clone();
        let cached_diff = self.preview_diff_lines.clone();
        let cached_paired = self.preview_diff_paired.clone();
        let diff_count = cached_diff.len();
        let p_d = p.clone();

        modal_backdrop("cfg-prev-backdrop", self.state.read(cx).closing_dialog,
                div()
                    .w(px(860.0))
                    .max_w_full()
                    .h(px(620.0))
                    .max_h_full()
                    .overflow_hidden()
                    .p(px(20.0))
                    .rounded(px(14.0))
                    .bg(p.card)
                    .border_1()
                    .border_color(p.border)
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .text_base()
                                    .font_semibold()
                                    .text_color(p.foreground)
                                    .child(cx.t("networksettings", "configPreviewTitle")),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(pill_btn(&p, "cp-copy", cx.t("connections", "copy"), false, move |cx| {
                                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                            yaml_for_copy.to_string(),
                                        ));
                                        let copied = cx.t("connections", "copied");
                                        st_copy.update(cx, |s, cx| {
                                            s.push_toast(copied, ToastKind::Info, cx);
                                        });
                                    }))
                                    .child(pill_btn(&p, "cp-yaml", cx.t("networksettings", "configPreviewYaml"), !show_diff, move |cx| {
                                        st_tab1.update(cx, |s, cx| { s.config_preview_diff = false; cx.notify(); });
                                    }))
                                    .child(pill_btn(&p, "cp-diff", cx.t("networksettings", "configPreviewDiff"), show_diff, move |cx| {
                                        st_tab2.update(cx, |s, cx| { s.config_preview_diff = true; cx.notify(); });
                                    }))
                                    .when(show_diff, |bar| {
                                        bar.child(pill_btn(&p, "cp-sbs", cx.t("profiles", "sideBySide"), side_by_side, move |cx| {
                                            st_sbs.update(cx, |s, cx| {
                                                s.config_preview_side_by_side = !s.config_preview_side_by_side;
                                                cx.notify();
                                            });
                                        }))
                                    })
                                    .child(
                                        div()
                                            .id("cp-close")
                                            .flex_shrink_0()
                                            .p(px(6.0))
                                            .rounded(px(6.0))
                                            .cursor_pointer()
                                            .hover(move |st| st.bg(p.muted))
                                            .on_click(move |_, _, cx| st_close.update(cx, |s, cx| { s.close_active_modal(cx); }))
                                            .child(lucide_icon("x", px(16.0), p.muted_foreground)),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h(px(0.0))
                            .p(px(10.0))
                            .rounded(px(9.0))
                            .bg(p.background)
                            .border_1()
                            .border_color(p.border)
                            .overflow_hidden()
                            .when(!show_diff, |c| {
                                let yaml_lines = cached_yaml.clone();
                                let line_count = yaml_lines.len();
                                let fg = p.foreground;
                                let muted = p.muted_foreground;
                                let hover_bg = p.muted.opacity(0.45);
                                let st_cp = st_line_copy.clone();
                                let cp_msg = copied_msg.clone();
                                c.child(
                                    uniform_list("cp-yaml-list", line_count, move |range, _, _| {
                                        range
                                            .filter_map(|i| yaml_lines.get(i).map(|l| (i, l)))
                                            .map(|(i, line)| {
                                                let long = line.len() > 80;
                                                let tip = line.clone();
                                                let line_cp = line.clone();
                                                let st_row = st_cp.clone();
                                                let msg_row = cp_msg.clone();
                                                div()
                                                    .id(("cp-yl", i))
                                                    .h(px(19.0))
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(10.0))
                                                    .px(px(6.0))
                                                    .hover(move |st| st.bg(hover_bg))
                                                    .cursor_pointer()
                                                    .font_family("Consolas")
                                                    .text_size(px(11.5))
                                                    .overflow_x_scroll()
                                                    .whitespace_nowrap()
                                                    .on_click(move |_, _, cx| {
                                                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(line_cp.to_string()));
                                                        let m = msg_row.clone();
                                                        st_row.update(cx, |s, cx| s.push_toast(m, ToastKind::Info, cx));
                                                    })
                                                    .when(long, |el| el.tooltip(app_tooltip(tip)))
                                                    .child(
                                                        div()
                                                            .w(px(36.0))
                                                            .flex_shrink_0()
                                                            .text_right()
                                                            .text_color(muted.opacity(0.6))
                                                            .child(format!("{}", i + 1)),
                                                    )
                                                    .child(div().text_color(fg).child(line.clone()))
                                            })
                                            .collect()
                                    })
                                    .track_scroll(&self.preview_yaml_scroll)
                                    .size_full()
                                    .pr(px(10.0)),
                                )
                                .vertical_scrollbar(&self.preview_yaml_scroll)
                            })
                            .when(show_diff && !side_by_side, |c| {
                                let p_u = p_d.clone();
                                let cd_u = cached_diff.clone();
                                let st_cp = st_line_copy.clone();
                                let cp_msg = copied_msg.clone();
                                c.child(
                                    uniform_list("cp-diff-list", diff_count, move |range, _, _| {
                                        range
                                            .filter_map(|i| cd_u.get(i).map(|row| (i, row)))
                                            .map(|(i, (tag, txt))| {
                                                let (bg, fg, pre) = match tag {
                                                    ChangeTag::Insert => (p_u.success.opacity(0.14), p_u.success, "+ "),
                                                    ChangeTag::Delete => (p_u.destructive.opacity(0.14), p_u.destructive, "- "),
                                                    ChangeTag::Equal => (gpui::transparent_black(), p_u.muted_foreground, "  "),
                                                };
                                                let long = txt.len() > 80;
                                                let tip = txt.clone();
                                                let line_cp = txt.clone();
                                                let st_row = st_cp.clone();
                                                let msg_row = cp_msg.clone();
                                                let hover_bg = p_u.muted.opacity(0.45);
                                                div()
                                                    .id(("cp-dl", i))
                                                    .h(px(20.0))
                                                    .px(px(6.0))
                                                    .bg(bg)
                                                    .hover(move |st| st.bg(hover_bg))
                                                    .cursor_pointer()
                                                    .font_family("Consolas")
                                                    .text_size(px(11.5))
                                                    .text_color(fg)
                                                    .overflow_x_scroll()
                                                    .whitespace_nowrap()
                                                    .on_click(move |_, _, cx| {
                                                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(line_cp.to_string()));
                                                        let m = msg_row.clone();
                                                        st_row.update(cx, |s, cx| s.push_toast(m, ToastKind::Info, cx));
                                                    })
                                                    .when(long, |el| el.tooltip(app_tooltip(tip)))
                                                    .child(format!("{}{}", pre, txt))
                                            })
                                            .collect()
                                    })
                                    .track_scroll(&self.preview_diff_scroll)
                                    .size_full()
                                    .pr(px(10.0)),
                                )
                                .vertical_scrollbar(&self.preview_diff_scroll)
                            })
                            .when(show_diff && side_by_side, |c| {
                                let paired = cached_paired.clone();
                                let p_cnt = paired.len();
                                let st_cp = st_line_copy.clone();
                                let cp_msg = copied_msg.clone();
                                c.child(
                                    uniform_list("cp-diff-sbs", p_cnt, move |range, _, _| {
                                        range
                                            .filter_map(|i| paired.get(i).map(|row| (i, row)))
                                            .map(|(i, (left, right))| {
                                                let render_cell = |side: &'static str, opt: &super::DiffCell| {
                                                    let (bg, fg, text, tip) = match opt {
                                                        Some((ChangeTag::Delete, t)) => (p_d.destructive.opacity(0.14), p_d.destructive, format!("- {t}"), Some(t.clone())),
                                                        Some((ChangeTag::Insert, t)) => (p_d.success.opacity(0.14), p_d.success, format!("+ {t}"), Some(t.clone())),
                                                        Some((ChangeTag::Equal, t)) => (gpui::transparent_black(), p_d.muted_foreground, format!("  {t}"), Some(t.clone())),
                                                        None => (p_d.muted.opacity(0.18), p_d.muted_foreground, String::new(), None),
                                                    };
                                                    let long = tip.as_ref().is_some_and(|t| t.len() > 45);
                                                    let copy_txt = tip.clone();
                                                    let st_row = st_cp.clone();
                                                    let msg_row = cp_msg.clone();
                                                    div()
                                                        .id((side, i))
                                                        .flex_1()
                                                        .min_w(px(0.0))
                                                        .h(px(20.0))
                                                        .px(px(6.0))
                                                        .bg(bg)
                                                        .font_family("Consolas")
                                                        .text_size(px(11.0))
                                                        .text_color(fg)
                                                        .overflow_x_scroll()
                                                        .whitespace_nowrap()
                                                        .when_some(copy_txt, |el, raw_t| {
                                                            el.cursor_pointer().on_click(move |_, _, cx| {
                                                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(raw_t.to_string()));
                                                                let m = msg_row.clone();
                                                                st_row.update(cx, |s, cx| s.push_toast(m, ToastKind::Info, cx));
                                                            })
                                                        })
                                                        .when(long, |el| {
                                                            if let Some(t) = tip {
                                                                el.tooltip(app_tooltip(t))
                                                            } else {
                                                                el
                                                            }
                                                        })
                                                        .child(text)
                                                };
                                                div()
                                                    .w_full()
                                                    .h(px(20.0))
                                                    .flex()
                                                    .gap(px(4.0))
                                                    .child(render_cell("cp-sbs-l", left))
                                                    .child(render_cell("cp-sbs-r", right))
                                            })
                                            .collect()
                                    })
                                    .track_scroll(&self.preview_diff_scroll)
                                    .size_full()
                                    .pr(px(10.0)),
                                )
                                .vertical_scrollbar(&self.preview_diff_scroll)
                            }),
                    ),
            )
    }

    fn apply_crop_aspect_preset(&mut self, aspect: Option<f32>, img_w: f32, img_h: f32) {
        self.crop_aspect = aspect;
        let Some(target_ar) = aspect else {
            return;
        };
        let img_ar = (img_w / img_h.max(1.0)).max(0.01);
        let norm_ar = (target_ar / img_ar).max(0.01);
        let (nw, nh) = if norm_ar >= 1.0 {
            (1.0_f32, (1.0 / norm_ar).min(1.0))
        } else {
            (norm_ar.min(1.0), 1.0_f32)
        };
        let nx = ((1.0 - nw) * 0.5).clamp(0.0, 1.0 - nw);
        let ny = ((1.0 - nh) * 0.5).clamp(0.0, 1.0 - nh);
        self.crop_rect = [nx, ny, nw, nh];
    }

    fn update_crop_from_drag(&mut self, pos: Point<Pixels>) {
        let Some(drag) = self.crop_drag else {
            return;
        };
        let dx = (f32::from(pos.x) - f32::from(drag.start_pos.x)) / drag.stage_w.max(1.0);
        let dy = (f32::from(pos.y) - f32::from(drag.start_pos.y)) / drag.stage_h.max(1.0);
        let [sx, sy, sw, sh] = drag.start_rect;
        let min_w = (32.0 / drag.img_w.max(32.0)).clamp(0.05, 0.25);
        let min_h = (32.0 / drag.img_h.max(32.0)).clamp(0.05, 0.25);

        if drag.kind == CropDragKind::Move {
            let nx = (sx + dx).clamp(0.0, (1.0 - sw).max(0.0));
            let ny = (sy + dy).clamp(0.0, (1.0 - sh).max(0.0));
            self.crop_rect = [nx, ny, sw, sh];
            return;
        }

        let (ax, ay, raw_w, raw_h, max_w, max_h, anchor_left, anchor_top) = match drag.kind {
            CropDragKind::TopLeft => (sx + sw, sy + sh, sw - dx, sh - dy, sx + sw, sy + sh, false, false),
            CropDragKind::TopRight => (sx, sy + sh, sw + dx, sh - dy, 1.0 - sx, sy + sh, true, false),
            CropDragKind::BottomLeft => (sx + sw, sy, sw - dx, sh + dy, sx + sw, 1.0 - sy, false, true),
            CropDragKind::BottomRight => (sx, sy, sw + dx, sh + dy, 1.0 - sx, 1.0 - sy, true, true),
            CropDragKind::Move => unreachable!(),
        };

        let (nw, nh) = if let Some(target_ar) = self.crop_aspect {
            let img_ar = (drag.img_w / drag.img_h.max(1.0)).max(0.01);
            let norm_ar = (target_ar / img_ar).max(0.01);
            let max_w_eff = max_w.min(max_h * norm_ar).max(0.01);
            let min_w_eff = min_w.max(min_h * norm_ar).min(max_w_eff);
            let w_from_x = raw_w;
            let w_from_y = raw_h * norm_ar;
            let chosen_w = if (w_from_x - sw).abs() >= (w_from_y - sw).abs() {
                w_from_x
            } else {
                w_from_y
            };
            let nw = chosen_w.clamp(min_w_eff, max_w_eff);
            let nh = (nw / norm_ar).clamp(0.01, max_h);
            (nw, nh)
        } else {
            (
                raw_w.clamp(min_w.min(max_w), max_w),
                raw_h.clamp(min_h.min(max_h), max_h),
            )
        };

        let nx = if anchor_left { ax } else { ax - nw }.clamp(0.0, (1.0 - nw).max(0.0));
        let ny = if anchor_top { ay } else { ay - nh }.clamp(0.0, (1.0 - nh).max(0.0));
        self.crop_rect = [nx, ny, nw, nh];
    }

    fn render_background_crop_dialog(
        &mut self,
        session: PreparedBackgroundCrop,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        if self.crop_session_preview.as_ref() != Some(&session.preview_path) {
            self.crop_session_preview = Some(session.preview_path.clone());
            self.crop_rect = [0.0, 0.0, 1.0, 1.0];
            self.crop_aspect = None;
            self.crop_drag = None;
        }

        let p = cx.palette().clone();
        let vp = window.viewport_size();
        let win_w = f32::from(vp.width).max(320.0);
        let win_h = f32::from(vp.height).max(240.0);
        let win_aspect = (win_w / win_h).clamp(0.4, 3.5);
        let (sb_pos, sb_collapsed) = {
            let s = self.state.read(cx);
            (s.sidebar_position, !s.sidebar_open)
        };
        let sidebar_w = match sb_pos {
            SidebarPosition::Left | SidebarPosition::Right => {
                if sb_collapsed { 72.0 } else { 228.0 }
            }
            SidebarPosition::Top | SidebarPosition::Bottom => 0.0,
        };
        let avail_w = (win_w - sidebar_w - 32.0).max(380.0);
        let avail_h = (win_h - 112.0).max(360.0);

        let img_w = session.width.max(1) as f32;
        let img_h = session.height.max(1) as f32;
        let max_stage_w = (avail_w - 72.0).clamp(240.0, 580.0);
        let max_stage_h = (avail_h - 210.0).clamp(150.0, 340.0);
        let scale = (max_stage_w / img_w).min(max_stage_h / img_h);
        let stage_w = (img_w * scale).max(60.0);
        let stage_h = (img_h * scale).max(60.0);

        let [rx, ry, rw, rh] = self.crop_rect;
        let sel_l = rx * stage_w;
        let sel_t = ry * stage_h;
        let sel_w = (rw * stage_w).max(16.0).min(stage_w - sel_l);
        let sel_h = (rh * stage_h).max(16.0).min(stage_h - sel_t);
        let sel_r = (stage_w - sel_l - sel_w).max(0.0);
        let sel_b = (stage_h - sel_t - sel_h).max(0.0);

        let px_x = (rx * img_w).round().clamp(0.0, (session.width.saturating_sub(1)) as f32) as u32;
        let px_y = (ry * img_h).round().clamp(0.0, (session.height.saturating_sub(1)) as f32) as u32;
        let px_w = (rw * img_w).round().max(1.0).min((session.width.saturating_sub(px_x)) as f32) as u32;
        let px_h = (rh * img_h).round().max(1.0).min((session.height.saturating_sub(px_y)) as f32) as u32;
        let full_selected = px_x == 0 && px_y == 0 && px_w == session.width && px_h == session.height;
        let crop_rect_px = if full_selected {
            None
        } else {
            Some(BackgroundCropRect {
                x: px_x,
                y: px_y,
                width: px_w,
                height: px_h,
            })
        };

        let active_aspect = self.crop_aspect;
        let is_aspect_eq = |target: f32| active_aspect.is_some_and(|a| (a - target).abs() < 0.01);
        let dragging = self.crop_drag.is_some();

        let st_cancel_hdr = self.state.clone();
        let st_cancel_btn = self.state.clone();
        let st_apply = self.state.clone();

        let make_handle = |id: &'static str,
                           kind: CropDragKind,
                           left: f32,
                           top: f32,
                           cx: &mut Context<Self>| {
            let cur_rect = [rx, ry, rw, rh];
            div()
                .id(id)
                .absolute()
                .left(px(left - 11.0))
                .top(px(top - 11.0))
                .size(px(22.0))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.crop_drag = Some(CropDragState {
                            kind,
                            start_pos: ev.position,
                            start_rect: cur_rect,
                            stage_w,
                            stage_h,
                            img_w,
                            img_h,
                        });
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .size(px(12.0))
                        .rounded(px(3.5))
                        .bg(p.primary)
                        .border_2()
                        .border_color(p.primary_foreground)
                        .shadow_sm(),
                )
        };

        let aspect_pill = |id: &'static str,
                           label: String,
                           active: bool,
                           target: Option<f32>,
                           cx: &mut Context<Self>| {
            let p_c = p.clone();
            div()
                .id(id)
                .h(px(26.0))
                .px(px(9.0))
                .rounded(px(6.0))
                .bg(if active { p_c.primary } else { p_c.muted.opacity(0.6) })
                .text_xs()
                .font_medium()
                .text_color(if active {
                    p_c.primary_foreground
                } else {
                    p_c.muted_foreground
                })
                .flex()
                .items_center()
                .cursor_pointer()
                .when(!active, |b| b.hover(move |st| st.bg(p_c.muted).text_color(p_c.foreground)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.apply_crop_aspect_preset(target, img_w, img_h);
                    cx.notify();
                }))
                .child(label)
        };

        let cur_rect_move = [rx, ry, rw, rh];
        let panel_w = (stage_w + 64.0).clamp(440.0, (avail_w - 8.0).max(440.0));
        let panel = div()
            .w(px(panel_w))
            .max_w_full()
            .max_h_full()
            .overflow_hidden()
            .p(px(16.0))
            .rounded(px(14.0))
            .bg(p.card)
            .border_1()
            .border_color(p.border)
            .shadow_lg()
            .flex()
            .flex_col()
            .gap(px(10.0))
            // Header
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_base()
                                    .font_semibold()
                                    .text_color(p.foreground)
                                    .child(cx.t("networksettings", "cropBackgroundTitle")),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(p.muted_foreground)
                                    .child(cx.t("networksettings", "cropBackgroundHint")),
                            ),
                    )
                    .child(
                        div()
                            .id("bg-crop-close")
                            .size(px(28.0))
                            .rounded(px(7.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(move |st| st.bg(p.muted))
                            .on_click(move |_, _, cx| {
                                st_cancel_hdr.update(cx, |s, cx| s.cancel_background_crop(cx));
                            })
                            .child(lucide_icon("x", px(15.0), p.muted_foreground)),
                    ),
            )
            // Aspect presets + pixel readout
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_between()
                    .flex_wrap()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .gap(px(6.0))
                            .child(aspect_pill(
                                "crop-ar-free",
                                cx.t("networksettings", "cropAspectFree"),
                                active_aspect.is_none(),
                                None,
                                cx,
                            ))
                            .child(aspect_pill(
                                "crop-ar-window",
                                cx.t("networksettings", "cropAspectWindow"),
                                is_aspect_eq(win_aspect),
                                Some(win_aspect),
                                cx,
                            ))
                            .child(aspect_pill(
                                "crop-ar-16-9",
                                "16:9".to_string(),
                                is_aspect_eq(16.0 / 9.0),
                                Some(16.0 / 9.0),
                                cx,
                            ))
                            .child(aspect_pill(
                                "crop-ar-4-3",
                                "4:3".to_string(),
                                is_aspect_eq(4.0 / 3.0),
                                Some(4.0 / 3.0),
                                cx,
                            ))
                            .child(aspect_pill(
                                "crop-ar-1-1",
                                "1:1".to_string(),
                                is_aspect_eq(1.0),
                                Some(1.0),
                                cx,
                            ))
                            .child({
                                let reset_lbl = cx.t("networksettings", "cropResetArea");
                                div()
                                    .id("crop-ar-reset")
                                    .h(px(26.0))
                                    .px(px(8.0))
                                    .rounded(px(6.0))
                                    .bg(p.muted.opacity(0.4))
                                    .border_1()
                                    .border_color(p.border)
                                    .flex()
                                    .items_center()
                                    .gap(px(4.0))
                                    .text_xs()
                                    .text_color(p.muted_foreground)
                                    .cursor_pointer()
                                    .hover(move |st| st.bg(p.muted).text_color(p.foreground))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.crop_aspect = None;
                                        this.crop_rect = [0.0, 0.0, 1.0, 1.0];
                                        cx.notify();
                                    }))
                                    .child(lucide_icon("maximize-2", px(11.0), p.muted_foreground))
                                    .child(reset_lbl)
                            }),
                    )
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(3.0))
                            .rounded(px(6.0))
                            .bg(p.muted.opacity(0.5))
                            .font_family("Consolas")
                            .text_size(px(11.0))
                            .text_color(p.muted_foreground)
                            .child(format!("{px_w} × {px_h}")),
                    ),
            )
            // Interactive crop stage
            .child(
                div()
                    .w_full()
                    .p(px(14.0))
                    .rounded(px(10.0))
                    .bg(p.background.opacity(0.85))
                    .border_1()
                    .border_color(p.border)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .id("bg-crop-stage")
                            .relative()
                            .w(px(stage_w))
                            .h(px(stage_h))
                            .rounded(px(4.0))
                            .bg(p.muted.opacity(0.35))
                            .child(
                                img(session.preview_path)
                                    .size_full()
                                    .object_fit(ObjectFit::Fill),
                            )
                            // Dimmed masks outside crop rect (top, bottom, left, right)
                            .child(
                                div()
                                    .absolute()
                                    .left(px(0.0))
                                    .top(px(0.0))
                                    .w(px(stage_w))
                                    .h(px(sel_t))
                                    .bg(gpui::black().opacity(0.56)),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .left(px(0.0))
                                    .top(px(sel_t + sel_h))
                                    .w(px(stage_w))
                                    .h(px(sel_b))
                                    .bg(gpui::black().opacity(0.56)),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .left(px(0.0))
                                    .top(px(sel_t))
                                    .w(px(sel_l))
                                    .h(px(sel_h))
                                    .bg(gpui::black().opacity(0.56)),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .left(px(sel_l + sel_w))
                                    .top(px(sel_t))
                                    .w(px(sel_r))
                                    .h(px(sel_h))
                                    .bg(gpui::black().opacity(0.56)),
                            )
                            // Draggable selection frame + rule-of-thirds grid
                            .child(
                                div()
                                    .id("bg-crop-selection")
                                    .absolute()
                                    .left(px(sel_l))
                                    .top(px(sel_t))
                                    .w(px(sel_w))
                                    .h(px(sel_h))
                                    .border_2()
                                    .border_color(p.primary)
                                    .when(dragging, |el| el.cursor_grabbing())
                                    .when(!dragging, |el| el.cursor_grab())
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                            cx.stop_propagation();
                                            this.crop_drag = Some(CropDragState {
                                                kind: CropDragKind::Move,
                                                start_pos: ev.position,
                                                start_rect: cur_rect_move,
                                                stage_w,
                                                stage_h,
                                                img_w,
                                                img_h,
                                            });
                                            cx.notify();
                                        }),
                                    )
                                    // Rule-of-thirds guides
                                    .child(
                                        div()
                                            .absolute()
                                            .left(px(sel_w / 3.0))
                                            .top(px(0.0))
                                            .w(px(1.0))
                                            .h_full()
                                            .bg(gpui::white().opacity(0.24)),
                                    )
                                    .child(
                                        div()
                                            .absolute()
                                            .left(px(sel_w * 2.0 / 3.0))
                                            .top(px(0.0))
                                            .w(px(1.0))
                                            .h_full()
                                            .bg(gpui::white().opacity(0.24)),
                                    )
                                    .child(
                                        div()
                                            .absolute()
                                            .left(px(0.0))
                                            .top(px(sel_h / 3.0))
                                            .w_full()
                                            .h(px(1.0))
                                            .bg(gpui::white().opacity(0.24)),
                                    )
                                    .child(
                                        div()
                                            .absolute()
                                            .left(px(0.0))
                                            .top(px(sel_h * 2.0 / 3.0))
                                            .w_full()
                                            .h(px(1.0))
                                            .bg(gpui::white().opacity(0.24)),
                                    ),
                            )
                            // 4 corner resize handles
                            .child(make_handle("crop-h-tl", CropDragKind::TopLeft, sel_l, sel_t, cx))
                            .child(make_handle("crop-h-tr", CropDragKind::TopRight, sel_l + sel_w, sel_t, cx))
                            .child(make_handle("crop-h-bl", CropDragKind::BottomLeft, sel_l, sel_t + sel_h, cx))
                            .child(make_handle(
                                "crop-h-br",
                                CropDragKind::BottomRight,
                                sel_l + sel_w,
                                sel_t + sel_h,
                                cx,
                            )),
                    ),
            )
            // Footer buttons
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id("bg-crop-cancel")
                            .h(px(32.0))
                            .px(px(14.0))
                            .rounded(px(8.0))
                            .bg(p.muted.opacity(0.6))
                            .border_1()
                            .border_color(p.border)
                            .flex()
                            .items_center()
                            .text_xs()
                            .font_medium()
                            .text_color(p.foreground)
                            .cursor_pointer()
                            .hover(move |st| st.bg(p.muted))
                            .on_click(move |_, _, cx| {
                                st_cancel_btn.update(cx, |s, cx| s.cancel_background_crop(cx));
                            })
                            .child(cx.t("networksettings", "cancel")),
                    )
                    .child(
                        div()
                            .id("bg-crop-apply")
                            .h(px(32.0))
                            .px(px(16.0))
                            .rounded(px(8.0))
                            .bg(p.primary)
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .text_xs()
                            .font_medium()
                            .text_color(p.primary_foreground)
                            .cursor_pointer()
                            .hover(move |st| st.bg(p.primary.opacity(0.9)))
                            .on_click(move |_, _, cx| {
                                st_apply.update(cx, |s, cx| {
                                    s.apply_cropped_background(crop_rect_px, cx);
                                });
                            })
                            .child(lucide_icon("check", px(13.0), p.primary_foreground))
                            .child(cx.t("networksettings", "cropApply")),
                    ),
            );

        modal_backdrop("bg-crop-backdrop", None, panel)
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                if this.crop_drag.is_some() {
                    this.update_crop_from_drag(ev.position);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, cx| {
                    if this.crop_drag.take().is_some() {
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, cx| {
                    if this.crop_drag.take().is_some() {
                        cx.notify();
                    }
                }),
            )
    }
}

pub(super) fn subpage_header(
    p: &QzyriumPalette,
    title: String,
    back_label: String,
    on_back: impl Fn(&mut App) + 'static,
) -> impl IntoElement {
    let hover_bg = p.muted;
    div()
        .flex_shrink_0()
        .flex()
        .items_center()
        .flex_wrap().justify_between().gap(px(14.0))
        .child(page_heading(title, p))
        .child(
            div()
                .id("subpage-back-btn")
                .flex_shrink_0()
                .px(px(10.0))
                .h(px(32.0))
                .rounded(px(8.0))
                .bg(p.card)
                .border_1()
                .border_color(p.border)
                .flex()
                .items_center()
                .gap(px(6.0))
                .text_xs()
                .whitespace_nowrap()
                .text_color(p.foreground)
                .cursor_pointer()
                .hover(move |st| st.bg(hover_bg))
                .on_click(move |_, _, cx| on_back(cx))
                .child(lucide_icon("arrow-left", px(14.0), p.foreground))
                .child(back_label),
        )
}

fn update_icon(id: &'static str, busy: bool, p: &QzyriumPalette) -> gpui::AnyElement {
    if busy {
        crate::components::rotating_icon(id, "refresh-cw", px(14.0), p.muted_foreground).into_any_element()
    } else {
        lucide_icon("refresh-cw", px(14.0), p.muted_foreground).into_any_element()
    }
}

fn mode_card(
    p: &QzyriumPalette,
    id: &'static str,
    icon: Option<&'static str>,
    label: String,
    active: bool,
    accent_when_active: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let fg = if active {
        if accent_when_active {
            p.primary
        } else {
            p.foreground
        }
    } else {
        p.muted_foreground
    };
    let ic = if active { p.primary } else { p.muted_foreground };
    let p_h = p.clone();
    div()
        .id(id)
        .px(px(10.0))
        .py(px(4.0))
        .rounded(px(6.0))
        .when(active, |el| el.bg(p.background).shadow_sm())
        .when(!active, |el| {
            el.hover(move |st| {
                st.bg(crate::theme::mix_hsla(p_h.background, 0.55, p_h.muted))
                    .text_color(p_h.foreground)
            })
        })
        .flex()
        .items_center()
        .gap(px(6.0))
        .cursor_pointer()
        .on_click(on_click)
        .when_some(icon, |el, ic_name| el.child(lucide_icon(ic_name, px(12.0), ic)))
        .child(
            div()
                .text_size(px(11.0))
                .font_medium()
                .when(active, |el| el.font_semibold())
                .text_color(fg)
                .child(label),
        )
}

fn setting_row<E: IntoElement>(
    p: &QzyriumPalette,
    title: String,
    desc: String,
    control: E,
) -> impl IntoElement {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .py(px(8.0))
        .child(
            div()
                .flex_1()
                .min_w(px(200.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(div().text_xs().font_medium().text_color(p.foreground).child(title))
                .when(!desc.is_empty(), |c| {
                    c.child(div().text_xs().text_color(p.muted_foreground).child(desc))
                }),
        )
        .child(div().max_w_full().min_w(px(0.)).child(control))
}

fn pill_btn(
    p: &QzyriumPalette,
    id: impl Into<gpui::ElementId>,
    label: impl Into<String>,
    active: bool,
    on_click: impl Fn(&mut App) + 'static,
) -> impl IntoElement {
    let hover_bg = p.muted;
    let hover_fg = p.foreground;
    div()
        .id(id)
        .px(px(10.0))
        .py(px(5.0))
        .rounded(px(6.0))
        .bg(if active {
            p.background
        } else {
            crate::theme::mix_hsla(p.muted, 0.68, p.card)
        })
        .border_1()
        .border_color(if active { p.primary.opacity(0.65) } else { p.border })
        .text_xs()
        .when(active, |el| el.font_medium())
        .text_color(if active { p.foreground } else { p.muted_foreground })
        .cursor_pointer()
        .hover(move |st| st.bg(hover_bg).text_color(hover_fg))
        .on_click(move |_, _, cx| on_click(cx))
        .child(label.into())
}

fn toggle_pill(
    p: &QzyriumPalette,
    id: &'static str,
    on: bool,
    on_click: impl Fn(&mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .cursor_pointer()
        .on_click(move |_, _, cx| on_click(cx))
        .child(render_switch_visual(on, p))
}

fn settings_input(input: &Entity<InputState>) -> Input {
    // Input::h only sizes multi-line editors. Set the single-line frame through Styled.
    Input::new(input).text_xs().py(px(4.)).min_h(px(32.)).flex_shrink_0()
}

fn field_block(p: &QzyriumPalette, label: String, input: &Entity<InputState>) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(div().text_xs().text_color(p.muted_foreground).child(label))
        .child(settings_input(input))
}


pub(super) fn multiline_field(
    p: &QzyriumPalette, label: String, hint: String, input: &Entity<TextareaState>, rows: u16,
) -> impl IntoElement {
    div().flex().flex_col().flex_shrink_0().min_w(px(0.)).gap(px(8.))
        .text_xs().text_color(p.foreground)
        .child(div().font_medium().child(label.clone()))
        .when(!hint.is_empty(), |el| el.child(div().text_color(p.muted_foreground).child(hint)))
        .child(div().font_family("Consolas").text_xs()
            .child(Textarea::new(input).text_xs().line_height(px(18.)).aria_label(label).h(px(16. + 18.*f32::from(rows)))))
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

fn persist_startup(s: &mut AppState, enabled: bool, as_admin: bool, silent: bool, cx: &mut Context<AppState>) {
    let general = &s.settings["general"];
    let previous = (
        general["autoStart"].as_bool().unwrap_or(false),
        general["autoStartAsAdmin"].as_bool().unwrap_or(false),
        general["silentStart"].as_bool().unwrap_or(false),
    );
    let update_registration = previous.0 || enabled;
    let services = s.services.clone();
    cx.spawn(async move |this, cx| {
        if update_registration {
            let hooks = services.hooks.clone();
            let reg_res = services
                .tokio
                .clone()
                .spawn_blocking(move || hooks.set_auto_start(enabled, as_admin, silent))
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));
            if let Err(err) = reg_res {
                let raw = err.to_string();
                let needs_admin = crate::error_i18n::is_admin_required_error(&raw);
                let _ = this.update(cx, |s, cx| {
                    if needs_admin {
                        let title = cx.t("app", "adminPrivilegesRequired");
                        s.push_rich_toast(Some(title), raw, None, true, ToastKind::Warning, cx);
                    } else {
                        s.push_toast(raw, ToastKind::Error, cx);
                    }
                });
                return;
            }
        }
        let _ = this.update(cx, |s, cx| {
            let patch = json!({"general": {"autoStart": enabled, "autoStartAsAdmin": as_admin, "silentStart": silent}});
            s.save_settings_patch_then(patch, cx, move |saved, s, cx| {
                if !saved && update_registration {
                    let hooks = s.services.hooks.clone();
                    let tokio_rt = s.services.tokio.clone();
                    cx.spawn(async move |this, cx| {
                        let rb = tokio_rt
                            .spawn_blocking(move || {
                                hooks.set_auto_start(previous.0, previous.1, previous.2)
                            })
                            .await
                            .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));
                        if let Err(err) = rb {
                            let _ = this.update(cx, |s, cx| {
                                s.push_toast(err.to_string(), ToastKind::Error, cx);
                            });
                        }
                    })
                    .detach();
                }
            });
        });
    })
    .detach();
}


fn settings_select<T: AsRef<str> + Clone + 'static>(
    id: &'static str,
    selected: String,
    items: Vec<(T, String)>,
    on_change: impl Fn(T, &mut App) + 'static,
) -> impl IntoElement {
    let label = items.iter().find(|(value,_)| value.as_ref() == selected)
        .map(|(_, label)| label.clone()).unwrap_or_else(|| selected.clone());
    let on_change = Rc::new(on_change);
    Button::new(id).xsmall().w(px(220.)).h(px(32.)).px(px(10.)).outline().dropdown_caret(true)
        .label(label).dropdown_menu(move |mut menu, _, _| {
            menu = menu.min_w(px(220.)).max_h(px(340.)).scrollable(true);
            for (value, label) in &items {
                let value = value.clone();
                let on_change = on_change.clone();
                menu = menu.item(PopupMenuItem::new(label.clone()).checked(value.as_ref() == selected)
                    .on_click(move |_,_,cx| on_change(value.clone(), cx)));
            }
            menu
        })
}
