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
mod hub_overview;
mod hub_shortcuts;
mod mihomo;
mod packs;
mod sysproxy;
mod tun;

use crate::components::diff_viewer::{DiffCache, YamlLinesCache};
use crate::components::{lucide_icon, page_heading};
use crate::i18n::ActiveI18n;
use crate::state::{AppState, NavTab, ToastKind};
use crate::theme::{ActiveQzyriumPalette, QzyriumPalette};
use gpui::{
    Animation, AnimationExt as _, App, AppContext, Context, Entity, FocusHandle,
    InteractiveElement, IntoElement, ParentElement, Pixels, Point, Render, ScrollHandle,
    SharedString, StatefulInteractiveElement, Styled, Subscription, Window, div,
    prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use gpui_component::input::{InputState, TextareaState};
use gpui_component::slider::{SliderEvent, SliderState};
use qzyrium_core::background::MAX_BACKGROUND_BLUR;
use serde_json::{Value, json};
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
            preview_yaml_cache: YamlLinesCache::new(),
            preview_diff_cache: DiffCache::new(),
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
                el.child(self.render_config_preview_dialog(cx))
            })
            .when_some(crop_session, |el, session| {
                el.child(self.render_background_crop_dialog(session, window, cx))
            })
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
