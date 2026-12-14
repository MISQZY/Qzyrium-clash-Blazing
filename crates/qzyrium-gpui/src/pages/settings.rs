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
    Animation, AnimationExt as _, App, AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement, Render,
    ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Subscription, Window, div, img,
    point, prelude::FluentBuilder as _, px, uniform_list,
};
use gpui_component::StyledExt;
use gpui_component::button::Button;
use gpui_component::menu::{DropdownMenu, PopupMenuItem};
use gpui_component::input::{Input, InputState, Textarea, TextareaState};
use qzyrium_core::ServiceCheckTarget;
use qzyrium_core::service_check::{default_service_check_targets, validate_service_check_targets};
use serde_json::{Value, json};
use similar::{ChangeTag, TextDiff};
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::rc::Rc;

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
    preview_diff_key: u64,
    preview_diff_lines: Rc<Vec<(ChangeTag, SharedString)>>,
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
    // Service Check add inputs
    svc_name_input: Entity<InputState>,
    svc_url_input: Entity<InputState>,
    svc_codes_input: Entity<InputState>,
    // Shortcut inputs (6 global shortcuts)
    shortcut_inputs: HashMap<&'static str, Entity<InputState>>,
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

        Self {
            state,
            expanded_groups,
            loaded_tab: None,
            tun_admin_prompt: false,
            hub_scroll: ScrollHandle::new(),
            last_tour_scroll_step: None,
            preview_diff_key: 0,
            preview_diff_lines: Rc::new(Vec::new()),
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
            svc_name_input: cx.new(|cx| InputState::new(window, cx).placeholder(svc_name_ph)),
            svc_url_input: cx.new(|cx| InputState::new(window, cx).placeholder("https://example.com/")),
            svc_codes_input: cx.new(|cx| InputState::new(window, cx).placeholder("200-399")),
            shortcut_inputs,
            _sub: sub,
        }
    }

    fn sync_inputs_from_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

        let preview_open = self.state.read(cx).config_preview_open;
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
        let custom_themes = s.custom_themes.clone();
        let custom_locs = s.custom_localizations.clone();
        let selected_loc = settings["general"]["customLocalization"].as_str().map(String::from);
        let core_ver = s.core_version.clone();
        let core_channel = settings["kernel"]["channel"].as_str().unwrap_or("stable").to_string();
        let app_checking = s.app_checking_update;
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
        let st_reset = self.state.clone();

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
            .id("settings-hub-scroll")
            .track_scroll(&self.hub_scroll)
            .size_full()
            .overflow_y_scroll()
            .p(page_spacing(window).0)
            .flex()
            .flex_col()
            .gap(page_spacing(window).1)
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
                    .child(
                        div()
                            .id("settings-reset-section")
                            .h(px(30.0))
                            .px(px(10.0))
                            .rounded(px(8.0))
                            .bg(p.card.opacity(0.6))
                            .border_1()
                            .border_color(p.border)
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .text_xs()
                            .text_color(p.muted_foreground)
                            .cursor_pointer()
                            .hover(move |st| st.bg(p.muted).text_color(p.foreground))
                            .on_click(move |_, _, cx| {
                                st_reset.update(cx, |s, cx| {
                                    let defaults = qzyrium_core::settings::default_app_config_json();
                                    let gen_def = defaults["general"].clone();
                                    s.save_settings_patch_then(json!({ "general": gen_def }), cx, move |saved,s,cx| {
                                        if saved {
                                            let snapshot = s.settings.clone();
                                            s.apply_settings_snapshot(&snapshot, appearance, cx);
                                            s.push_toast(cx.t("networksettings", "changesSaved"), ToastKind::Success, cx);
                                        }
                                    });
                                });
                            })
                            .child(lucide_icon("rotate-ccw", px(13.0), p.muted_foreground))
                            .child(cx.t("networksettings", "resetSection")),
                    ),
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
                                    .bg(p.muted.opacity(0.4))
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
                                .bg(p.warning.opacity(0.11))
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
                                        .id("settings-restart-admin")
                                        .flex_shrink_0()
                                        .px(px(10.0))
                                        .py(px(5.0))
                                        .rounded(px(6.0))
                                        .bg(p.warning)
                                        .text_xs()
                                        .font_medium()
                                        .whitespace_nowrap()
                                        .text_color(gpui::black())
                                        .cursor_pointer()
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
                        let can_configure = override_opt.map(|(_, on)| on).unwrap_or(true);
                        div()
                            .id(SharedString::from(format!("net-link-{}", key)))
                            .w_full()
                            .px(px(16.0))
                            .py(px(11.0))
                            .when(idx > 0, |row| row.border_t_1().border_color(p.border))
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
                                            .bg(p.card.opacity(0.6))
                                            .border_1()
                                            .border_color(p.border)
                                            .flex()
                                            .items_center()
                                            .gap(px(4.0))
                                            .text_xs()
                                            .text_color(if can_configure {
                                                p.foreground
                                            } else {
                                                p.muted_foreground
                                            })
                                            .when(!can_configure, |b| b.opacity(0.45))
                                            .when(can_configure, |b| {
                                                b.cursor_pointer()
                                                    .hover(move |st| st.bg(p_h.muted))
                                                    .on_click(move |_, _, cx| {
                                                        st_nav.update(cx, |s, cx| s.set_tab(target_tab, cx));
                                                    })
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
                    let st_th_imp = this.state.clone();
                    let st_th_ex = this.state.clone();
                    let st_lite = this.state.clone();
                    let st_thover = this.state.clone();
                    let st_loc_imp = this.state.clone();
                    let st_loc_ex = this.state.clone();

                    div()
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        // Language
                        .child(
                            setting_row(
                                &p,
                                cx.t("networksettings", "language"),
                                cx.t("networksettings", "languageHint"),
                                settings_select(
                                    "set-lang",
                                    lang.clone(),
                                    vec![
                                        ("ru", "Русский".to_string()),
                                        ("en", "English".to_string()),
                                    ],
                                    move |val, cx| {
                                        st_lang.update(cx, |s, cx| {
                                            let mut next = s.settings.clone();
                                            next["general"]["language"] = json!(val);
                                            s.apply_settings_snapshot(&next, appearance, cx);
                                            s.save_settings_patch(json!({ "general": { "language": val } }), cx);
                                        });
                                    },
                                ),
                            ),
                        )
                        // Theme + Custom Themes Manager
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(8.0))
                                .child(setting_row(
                                    &p,
                                    cx.t("networksettings", "themeLabel"),
                                    cx.t("networksettings", "followYourSystemThemeOrChooseOneExplicitly"),
                                    settings_select(
                                        "set-theme",
                                        theme_pref.clone(),
                                        vec![
                                            ("dark", cx.t("networksettings", "dark")),
                                            ("light", cx.t("networksettings", "light")),
                                            ("system", cx.t("networksettings", "system")),
                                        ],
                                        move |val, cx| {
                                            st_theme.update(cx, |s, cx| {
                                                let mut next = s.settings.clone();
                                                next["general"]["theme"] = json!(val);
                                                s.apply_settings_snapshot(&next, appearance, cx);
                                                s.save_settings_patch(json!({ "general": { "theme": val } }), cx);
                                            });
                                        },
                                    ),
                                ))
                                // Custom themes list + Upload / Example buttons
                                .child(
                                    div()
                                        .p(px(10.0))
                                        .rounded(px(9.0))
                                        .bg(p.background)
                                        .border_1()
                                        .border_color(p.border)
                                        .flex()
                                        .flex_col()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_medium()
                                                        .text_color(p.foreground)
                                                        .child(cx.t("networksettings", "customThemesTitle")),
                                                )
                                                .child(
                                                    div()
                                                        .flex()
                                                        .gap(px(6.0))
                                                        .child(
                                                            div()
                                                                .id("th-dl-example")
                                                                .px(px(8.0))
                                                                .py(px(4.0))
                                                                .rounded(px(6.0))
                                                                .bg(p.muted)
                                                                .text_size(px(11.0))
                                                                .text_color(p.foreground)
                                                                .cursor_pointer()
                                                                .on_click(move |_, _, cx| {
                                                                    st_th_ex.update(cx, |s, cx| s.download_theme_example(cx));
                                                                })
                                                                .child(cx.t("networksettings", "downloadExample")),
                                                        )
                                                        .child(
                                                            div()
                                                                .id("th-upload")
                                                                .px(px(8.0))
                                                                .py(px(4.0))
                                                                .rounded(px(6.0))
                                                                .bg(p.primary)
                                                                .text_size(px(11.0))
                                                                .font_medium()
                                                                .text_color(p.primary_foreground)
                                                                .cursor_pointer()
                                                                .on_click(move |_, _, cx| {
                                                                    st_th_imp.update(cx, |s, cx| s.import_custom_theme(appearance, cx));
                                                                })
                                                                .child(cx.t("networksettings", "upload")),
                                                        ),
                                                ),
                                        )
                                        .when(!custom_themes.is_empty(), |col| {
                                            col.child(
                                                div()
                                                    .flex()
                                                    .flex_wrap()
                                                    .gap(px(6.0))
                                                    .children(custom_themes.iter().map(|ct| {
                                                        let active = theme_pref == ct.id;
                                                        let id_sel = ct.id.clone();
                                                        let id_del = ct.id.clone();
                                                        let st_sel = this.state.clone();
                                                        let st_del = this.state.clone();
                                                        div()
                                                            .px(px(8.0))
                                                            .py(px(4.0))
                                                            .rounded(px(6.0))
                                                            .bg(if active { p.primary.opacity(0.16) } else { p.card })
                                                            .border_1()
                                                            .border_color(if active { p.primary } else { p.border })
                                                            .flex()
                                                            .items_center()
                                                            .gap(px(6.0))
                                                            .child(
                                                                div()
                                                                    .id(SharedString::from(format!("ct-sel-{}", id_sel.clone())))
                                                                    .text_xs()
                                                                    .text_color(if active { p.primary } else { p.foreground })
                                                                    .cursor_pointer()
                                                                    .on_click(move |_, _, cx| {
                                                                        st_sel.update(cx, |s, cx| {
                                                                            let mut next = s.settings.clone();
                                                                            next["general"]["theme"] = json!(id_sel);
                                                                            s.apply_settings_snapshot(&next, appearance, cx);
                                                                            s.save_settings_patch(json!({ "general": { "theme": id_sel } }), cx);
                                                                        });
                                                                    })
                                                                    .child(crate::components::flag_text(&ct.name)),
                                                            )
                                                            .child(
                                                                div()
                                                                    .id(SharedString::from(format!("ct-del-{}", id_del.clone())))
                                                                    .cursor_pointer()
                                                                    .on_click(move |_, _, cx| {
                                                                        st_del.update(cx, |s, cx| s.delete_custom_theme(id_del.clone(), appearance, cx));
                                                                    })
                                                                    .child(lucide_icon("x", px(11.0), p.destructive)),
                                                            )
                                                    })),
                                            )
                                        }),
                                ),
                        )
                        // Custom Localizations
                        .child(
                            div()
                                .p(px(10.0))
                                .rounded(px(9.0))
                                .bg(p.background)
                                .border_1()
                                .border_color(p.border)
                                .flex()
                                .flex_col()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_medium()
                                                .text_color(p.foreground)
                                                .child(cx.t("networksettings", "customLocalizationTitle")),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .gap(px(6.0))
                                                .child(
                                                    div()
                                                        .id("loc-dl-example")
                                                        .px(px(8.0))
                                                        .py(px(4.0))
                                                        .rounded(px(6.0))
                                                        .bg(p.muted)
                                                        .text_size(px(11.0))
                                                        .text_color(p.foreground)
                                                        .cursor_pointer()
                                                        .on_click(move |_, _, cx| {
                                                            st_loc_ex.update(cx, |s, cx| s.download_localization_example(cx));
                                                        })
                                                        .child(cx.t("networksettings", "downloadExample")),
                                                )
                                                .child(
                                                    div()
                                                        .id("loc-upload")
                                                        .px(px(8.0))
                                                        .py(px(4.0))
                                                        .rounded(px(6.0))
                                                        .bg(p.primary)
                                                        .text_size(px(11.0))
                                                        .font_medium()
                                                        .text_color(p.primary_foreground)
                                                        .cursor_pointer()
                                                        .on_click(move |_, _, cx| {
                                                            st_loc_imp.update(cx, |s, cx| s.import_custom_localization(appearance, cx));
                                                        })
                                                        .child(cx.t("networksettings", "uploadLocalization")),
                                                ),
                                        ),
                                )
                                .when(!custom_locs.is_empty(), |col| {
                                    col.child(
                                        div()
                                            .flex()
                                            .flex_wrap()
                                            .gap(px(6.0))
                                            .children(custom_locs.iter().map(|loc| {
                                                let active = selected_loc.as_deref() == Some(loc.id.as_str());
                                                let id_sel = loc.id.clone();
                                                let id_del = loc.id.clone();
                                                let st_sel = this.state.clone();
                                                let st_del = this.state.clone();
                                                div()
                                                    .px(px(8.0))
                                                    .py(px(4.0))
                                                    .rounded(px(6.0))
                                                    .bg(if active { p.primary.opacity(0.16) } else { p.card })
                                                    .border_1()
                                                    .border_color(if active { p.primary } else { p.border })
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(6.0))
                                                    .child(
                                                        div()
                                                            .id(SharedString::from(format!("cloc-sel-{}", id_sel.clone())))
                                                            .text_xs()
                                                            .text_color(if active { p.primary } else { p.foreground })
                                                            .cursor_pointer()
                                                            .on_click(move |_, _, cx| {
                                                                st_sel.update(cx, |s, cx| {
                                                                    let val = if active { Value::Null } else { json!(id_sel) };
                                                                    let mut next = s.settings.clone();
                                                                    next["general"]["customLocalization"] = val.clone();
                                                                    s.apply_settings_snapshot(&next, appearance, cx);
                                                                    s.save_settings_patch(json!({ "general": { "customLocalization": val } }), cx);
                                                                });
                                                            })
                                                            .child(crate::components::flag_text(&loc.name)),
                                                    )
                                                    .child(
                                                        div()
                                                            .id(SharedString::from(format!("cloc-del-{}", id_del.clone())))
                                                            .cursor_pointer()
                                                            .on_click(move |_, _, cx| {
                                                                st_del.update(cx, |s, cx| s.delete_custom_localization(id_del.clone(), appearance, cx));
                                                            })
                                                            .child(lucide_icon("x", px(11.0), p.destructive)),
                                                    )
                                            })),
                                    )
                                }),
                        )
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
                    div().flex().flex_col()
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
                                .flex()
                                .gap(px(8.0))
                                .child(div().flex_1().child(Input::new(&this.ua_input)))
                                .child(div().flex_1().child(Input::new(&this.delay_url_input)))
                                .child(div().w(px(90.0)).child(Input::new(&this.delay_timeout_input)))
                                .child(div().w(px(70.0)).child(Input::new(&this.delay_conc_input)))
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
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            let ua = this.ua_input.read(cx).value().trim().to_string();
                                            let url = this.delay_url_input.read(cx).value().trim().to_string();
                                            let to = this.delay_timeout_input.read(cx).value().trim().parse::<u64>().unwrap_or(5000);
                                            let conc = this.delay_conc_input.read(cx).value().trim().parse::<u64>().unwrap_or(6);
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
                                .flex()
                                .gap(px(6.0))
                                .child(div().w(px(140.0)).child(Input::new(&this.svc_name_input)))
                                .child(div().flex_1().child(Input::new(&this.svc_url_input)))
                                .child(div().w(px(90.0)).child(Input::new(&this.svc_codes_input)))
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
                    div().flex().flex_col()
                        .child(setting_row(&p, cx.t("networksettings", "appLogEnabled"), cx.t("networksettings", "appLogEnabledDescription"), toggle_pill(&p, "set-ale", app_log_en, move |cx| {
                            st2.update(cx, |s, cx| s.save_settings_patch(json!({ "general": { "appLogEnabled": !app_log_en } }), cx));
                        })))
                        .child(setting_row(&p, cx.t("networksettings", "connectionLogEnabled"), cx.t("networksettings", "connectionLogEnabledDescription"), toggle_pill(&p, "set-cle", conn_log_en, move |cx| {
                            st3.update(cx, |s, cx| s.save_settings_patch(json!({ "general": { "connectionLogEnabled": !conn_log_en } }), cx));
                        })))
                },
            ))
            // Global Shortcuts Group (all 6 configurable actions)
            .child(self.render_group_card(
                "shortcuts",
                cx.t("networksettings", "shortcutsGroup"),
                cx.t("networksettings", "shortcutsDescription"),
                cx,
                |this, cx| {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .children(SHORTCUT_ACTIONS.iter().filter_map(|(key, i18n_k)| {
                            let inp = this.shortcut_inputs.get(key)?.clone();
                            let inp_clr = inp.clone();
                            let st_clr = this.state.clone();
                            let k_s = (*key).to_string();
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
                                        .child(div().w(px(180.0)).child(Input::new(&inp)))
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
                                            let mut map = serde_json::Map::new();
                                            for (k, inp) in &this.shortcut_inputs {
                                                let v = inp.read(cx).value().trim().to_string();
                                                if !v.is_empty() {
                                                    map.insert((*k).to_string(), json!(v));
                                                }
                                            }
                                            this.state.update(cx, |s, cx| {
                                                s.save_settings_patch(json!({ "general": { "shortcuts": map } }), cx);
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
                            .bg(p.card.opacity(0.6))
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
                                            .flex()
                                            .items_center()
                                            .gap(px(8.0))
                                            .min_w(px(0.0))
                                            .child(img("brand/druse.png").size(px(24.0)).flex_shrink_0())
                                            .child(
                                                div()
                                                    .text_xs()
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
                                            .child("Blazing"),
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
                                            .child(format!("v{}", env!("CARGO_PKG_VERSION"))),
                                    )
                                    .child(
                                        div()
                                            .id("overview-whats-new")
                                            .size(px(26.0))
                                            .rounded(px(6.0))
                                            .bg(p.card.opacity(0.6))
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
                            .child(
                                div()
                                    .id("overview-check-upd")
                                    .h(px(30.0))
                                    .px(px(10.0))
                                    .rounded(px(7.0))
                                    .bg(p.card.opacity(0.6))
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
                            )
                            .when_some(app_upd_ver, |c, v| {
                                c.child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(p.success)
                                        .child(cx.t_args("networksettings", "updateAvailable", &[("version", &v)])),
                                )
                            }),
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
                                    .id("overview-open-core")
                                    .h(px(30.0))
                                    .px(px(10.0))
                                    .rounded(px(7.0))
                                    .bg(p.card.opacity(0.6))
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
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .gap(px(8.0))
                            .children([
                                ("dataFolder", data_dir.clone()),
                                ("profilesFolder", data_dir.join("profiles")),
                                ("appLogsFolder", data_dir.join("logs").join("app")),
                                ("connectionLogsFolder", data_dir.join("logs").join("connections")),
                            ].into_iter().map(|(key, path)| {
                                let st_open = self.state.clone();
                                let p_h = p.clone();
                                div()
                                    .id(SharedString::from(format!("open-dir-{}", key)))
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .h(px(32.0))
                                    .px(px(10.0))
                                    .rounded(px(8.0))
                                    .bg(p.card.opacity(0.6))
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
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .child(cx.t("networksettings", key)),
                                    )
                            })),
                    )
                    .child(
                        div()
                            .pt(px(10.0))
                            .border_t_1()
                            .border_color(p.border)
                            .flex()
                            .flex_wrap()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("btn-export-backup")
                                    .h(px(32.0))
                                    .px(px(12.0))
                                    .rounded(px(8.0))
                                    .bg(p.card.opacity(0.6))
                                    .border_1()
                                    .border_color(p.border)
                                    .flex()
                                    .items_center()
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
                                    .child(cx.t("networksettings", "exportBackup")),
                            )
                            .child(
                                div()
                                    .id("btn-import-backup")
                                    .h(px(32.0))
                                    .px(px(12.0))
                                    .rounded(px(8.0))
                                    .bg(p.card.opacity(0.6))
                                    .border_1()
                                    .border_color(p.border)
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .text_xs()
                                    .text_color(p.foreground)
                                    .cursor_pointer()
                                    .hover(move |st| st.bg(p.muted))
                                    .on_click(move |_, _, cx| {
                                        st_imp_bak.update(cx, |s, cx| s.import_backup(appearance, cx));
                                    })
                                    .child(lucide_icon("upload", px(13.0), p.muted_foreground))
                                    .child(cx.t("networksettings", "importBackup")),
                            )
                            .child(
                                div()
                                    .id("btn-export-diag")
                                    .h(px(32.0))
                                    .px(px(12.0))
                                    .rounded(px(8.0))
                                    .bg(p.card.opacity(0.6))
                                    .border_1()
                                    .border_color(p.border)
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .text_xs()
                                    .text_color(p.foreground)
                                    .cursor_pointer()
                                    .hover(move |st| st.bg(p.muted))
                                    .on_click(move |_, _, cx| {
                                        st_diag.update(cx, |s, cx| s.export_diagnostics(cx));
                                    })
                                    .child(lucide_icon("bug", px(13.0), p.muted_foreground))
                                    .child(cx.t("networksettings", "exportDiagnostics")),
                            ),
                    ),
            )
    }

    fn render_sysproxy_subpage(&mut self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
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

        div()
            .id("sp-sub-scroll")
            .size_full()
            .overflow_y_scroll()
            .p(page_spacing(window).0)
            .flex()
            .flex_col()
            .gap(page_spacing(window).1)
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
                        &self.sp_bypass_input, 9))
                    .child(
                        div()
                            .flex()
                            .justify_end()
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
                    ),
            )
    }

    fn render_tun_subpage(&mut self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let s = self.state.read(cx);
        let tun_en = s.tun_enabled;
        let is_elevated = s.is_elevated;
        let stack = s.settings["kernel"]["tun"]["stack"].as_str().unwrap_or("gvisor").to_string();
        let auto_route = s.settings["kernel"]["tun"]["autoRoute"].as_bool().unwrap_or(true);
        let strict_route = s.settings["kernel"]["tun"]["strictRoute"].as_bool().unwrap_or(true);
        let tun_ipv6 = s.settings["kernel"]["tun"]["ipv6"].as_bool().unwrap_or(false);

        let st_back = self.state.clone();
        let st_tog = self.state.clone();
        let st_admin = self.state.clone();
        let st_ar = self.state.clone();
        let st_sr = self.state.clone();
        let st_v6 = self.state.clone();

        div()
            .id("tun-sub-scroll")
            .size_full()
            .overflow_y_scroll()
            .p(page_spacing(window).0)
            .flex()
            .flex_col()
            .gap(page_spacing(window).1)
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
                                .text_color(gpui::black())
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
                    .child(setting_row(&p, cx.t("networksettings", "enableTUN"), cx.t("networksettings", "capturesTrafficFromApplicationsThatDoNotUseTheSystemProxy"), toggle_pill(&p, "tun-en-tog", tun_en, move |cx| {
                        st_tog.update(cx, |s, cx| s.set_connection_routing(if tun_en { "off" } else { "tun" }, cx));
                    })))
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
                    .child(
                        div()
                            .flex()
                            .justify_end()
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
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let mtu = this.tun_mtu_input.read(cx).value().trim().parse::<u64>().unwrap_or(9000).clamp(1280, 65535);
                                        let hijack: Vec<String> = this.tun_hijack_input.read(cx).value().split([',', '\n']).map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
                                        this.state.update(cx, |s, cx| {
                                            s.save_and_reload(json!({ "kernel": { "tun": { "mtu": mtu, "dnsHijack": hijack } } }), cx);
                                        });
                                    }))
                                    .child(cx.t("networksettings", "saveChanges")),
                            ),
                    ),
            )
    }

    fn render_mihomo_subpage(&mut self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let s = self.state.read(cx);
        let channel = s.settings["kernel"]["channel"].as_str().unwrap_or("stable").to_string();
        let log_level = s.settings["kernel"]["logLevel"].as_str().unwrap_or("info").to_string();
        let allow_lan = s.settings["kernel"]["allowLan"].as_bool().unwrap_or(false);
        let ipv6 = s.settings["kernel"]["ipv6"].as_bool().unwrap_or(false);
        let inherit_mp = s.settings["kernel"]["inheritMixedPort"].as_bool().unwrap_or(false);
        let inherit_ll = s.settings["kernel"]["inheritLogLevel"].as_bool().unwrap_or(false);
        let mirror_rp = s.settings["kernel"]["mirrorRuleProviders"].as_bool().unwrap_or(false);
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

        div()
            .id("mihomo-sub-scroll")
            .size_full()
            .overflow_y_scroll()
            .p(page_spacing(window).0)
            .flex()
            .flex_col()
            .gap(page_spacing(window).1)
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
                                        st_c.update(cx, |s, cx| s.save_settings_patch(json!({ "kernel": { "channel": val } }), cx));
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
                                    .text_xs()
                                    .font_family("Consolas")
                                    .text_color(p.muted_foreground)
                                    .child(format!(
                                        "mixed-port: {} ({}) · controller: {} · log-level: {} ({})",
                                        eff.mixed_port, mp_src_lbl, eff.controller_port, eff.log_level, ll_src_lbl
                                    )),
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
                            .child(div().flex_1().child(field_block(&p, cx.t("networksettings", "mixedPortHTTPSOCKS5"), &self.mixed_port_input)))
                            .child(div().flex_1().child(field_block(&p, cx.t("networksettings", "controllerPort"), &self.ctrl_port_input))),
                    )
                    .child(div().flex().flex_col().gap(px(4.))
                        .child(div().text_xs().text_color(p.muted_foreground).child(cx.t("networksettings", "controllerSecret")))
                        .child(Input::new(&self.ctrl_secret_input).mask_toggle()))
                    .child(setting_row(
                        &p,
                        cx.t("networksettings", "logLevel"),
                        cx.t("networksettings", "controlsTheVerbosityOfTheCoreLogStream"),
                        {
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
                                    st_l.update(cx, |s, cx| persist_capture_settings(s, json!({ "kernel": { "logLevel": val } }), cx));
                                },
                            )
                        },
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
                    .child(
                        div()
                            .flex()
                            .gap(px(10.0))
                            .child(div().flex_1().child(field_block(&p, cx.t("networksettings", "coreDownloadMirror"), &self.mirror_input)))
                            .child(div().w(px(180.0)).child(field_block(&p, cx.t("networksettings", "subscriptionTimeout"), &self.sub_timeout_input))),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap(px(10.0))
                            .pt(px(6.0))
                            .child(div().flex_1().min_w(px(200.0)).text_size(px(11.0)).text_color(p.muted_foreground).child(cx.t("networksettings", "savingCoreSettingsRestartsMihomoExistingSessionsWillReconnect")))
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
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let mp = this.mixed_port_input.read(cx).value().trim().parse::<u16>().unwrap_or(7895);
                                        let cp = this.ctrl_port_input.read(cx).value().trim().parse::<u16>().unwrap_or(9095);
                                        if mp == cp {
                                            this.state.update(cx, |s, cx| {
                                                s.push_toast(cx.t("networksettings", "mixedAndControllerPortsMustBeDifferent"), ToastKind::Error, cx);
                                            });
                                            return;
                                        }
                                        let sec = this.ctrl_secret_input.read(cx).value().to_string();
                                        let mir = this.mirror_input.read(cx).value().trim().to_string();
                                        let to = this.sub_timeout_input.read(cx).value().trim().parse::<u64>().unwrap_or(60).clamp(5, 300);
                                        this.state.update(cx, |s, cx| {
                                            s.save_and_reload(json!({
                                                "kernel": {
                                                    "mixedPort": mp,
                                                    "controllerPort": cp,
                                                    "controllerSecret": sec,
                                                    "coreDownloadMirror": mir,
                                                    "subscriptionTimeoutSeconds": to
                                                }
                                            }), cx);
                                        });
                                    }))
                                    .child(cx.t("networksettings", "saveChanges")),
                            ),
                    ),
            )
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
                header.cursor_pointer()
                    .hover(move |style| style.text_color(p.foreground))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.expanded_groups.remove(key) {
                            this.expanded_groups.insert(key);
                        }
                        cx.notify();
                    }))
                    .child(lucide_icon(if open { "chevron-down" } else { "chevron-right" },
                        px(16.0), p.muted_foreground))
            });
        let card = div().flex_shrink_0().rounded(px(12.0)).p(px(20.0))
            .bg(p.card).border_1().border_color(p.border).flex().flex_col().child(header);
        if !open {
            return card;
        }
        let body = div().mt(px(12.0)).pt(px(12.0)).border_t_1()
            .border_color(p.border.opacity(0.6)).child(content(self, cx));
        if collapsible && !crate::components::reduced_motion() {
            card.child(body.with_animation(
                SharedString::from(format!("settings-reveal-{key}")),
                Animation::new(std::time::Duration::from_millis(150))
                    .with_easing(|t| crate::components::cubic_bezier(t, 0.25, 0.1, 0.25, 1.0)),
                |el, t| el.opacity(t),
            ))
        } else {
            card.child(body)
        }
    }

    fn render_config_preview_dialog(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let (show_diff, yaml, raw) = {
            let s = self.state.read(cx);
            (
                s.config_preview_diff,
                s.config_preview_yaml.clone(),
                s.config_preview_raw.clone(),
            )
        };
        let st_close = self.state.clone();
        let st_tab1 = self.state.clone();
        let st_tab2 = self.state.clone();

        if show_diff {
            let fp = diff_fp(&raw, &yaml);
            if self.preview_diff_key != fp {
                let diff = TextDiff::from_lines(&raw, &yaml);
                let lines: Vec<(ChangeTag, SharedString)> = diff
                    .iter_all_changes()
                    .map(|ch| {
                        (
                            ch.tag(),
                            SharedString::from(ch.to_string_lossy().trim_end().to_string()),
                        )
                    })
                    .collect();
                self.preview_diff_key = fp;
                self.preview_diff_lines = Rc::new(lines);
            }
        }
        let cached_diff = self.preview_diff_lines.clone();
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
                                    .child(pill_btn(&p, "cp-yaml", cx.t("networksettings", "configPreviewYaml"), !show_diff, move |cx| {
                                        st_tab1.update(cx, |s, cx| { s.config_preview_diff = false; cx.notify(); });
                                    }))
                                    .child(pill_btn(&p, "cp-diff", cx.t("networksettings", "configPreviewDiff"), show_diff, move |cx| {
                                        st_tab2.update(cx, |s, cx| { s.config_preview_diff = true; cx.notify(); });
                                    }))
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
                            .flex_1()
                            .min_h(px(0.0))
                            .p(px(10.0))
                            .rounded(px(9.0))
                            .bg(p.background)
                            .border_1()
                            .border_color(p.border)
                            .when(!show_diff, |c| {
                                c.child(
                                    div()
                                        .id("cp-yaml-scroll")
                                        .size_full()
                                        .overflow_y_scroll()
                                        .font_family("Consolas")
                                        .text_size(px(11.5))
                                        .text_color(p.foreground)
                                        .child(yaml.clone()),
                                )
                            })
                            .when(show_diff, |c| {
                                c.child(
                                    uniform_list("cp-diff-list", diff_count, move |range, _, _| {
                                        range
                                            .filter_map(|i| cached_diff.get(i))
                                            .map(|(tag, txt)| {
                                                let (bg, fg, pre) = match tag {
                                                    ChangeTag::Insert => (p_d.success.opacity(0.14), p_d.success, "+ "),
                                                    ChangeTag::Delete => (p_d.destructive.opacity(0.14), p_d.destructive, "- "),
                                                    ChangeTag::Equal => (gpui::transparent_black(), p_d.muted_foreground, "  "),
                                                };
                                                div()
                                                    .h(px(20.0))
                                                    .px(px(6.0))
                                                    .bg(bg)
                                                    .font_family("Consolas")
                                                    .text_size(px(11.5))
                                                    .text_color(fg)
                                                    .overflow_hidden()
                                                    .whitespace_nowrap()
                                                    .child(format!("{}{}", pre, txt))
                                            })
                                            .collect()
                                    })
                                    .size_full(),
                                )
                            }),
                    ),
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
    div()
        .id(id)
        .px(px(10.0))
        .py(px(4.0))
        .rounded(px(6.0))
        .when(active, |el| el.bg(p.background).shadow_sm())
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
        .border_b_1()
        .border_color(p.border)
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
    div()
        .id(id)
        .px(px(10.0))
        .py(px(5.0))
        .rounded(px(6.0))
        .bg(if active { p.background } else { p.muted.opacity(0.35) })
        .border_1()
        .border_color(if active { p.primary.opacity(0.65) } else { p.border })
        .text_xs()
        .when(active, |el| el.font_medium())
        .text_color(if active { p.foreground } else { p.muted_foreground })
        .cursor_pointer()
        .hover(move |st| st.bg(hover_bg))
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

fn field_block(p: &QzyriumPalette, label: String, input: &Entity<InputState>) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(div().text_xs().text_color(p.muted_foreground).child(label))
        .child(Input::new(input))
}


pub(super) fn multiline_field(
    p: &QzyriumPalette, label: String, hint: String, input: &Entity<TextareaState>, rows: u16,
) -> impl IntoElement {
    div().flex().flex_col().flex_shrink_0().min_w(px(0.)).gap(px(8.))
        .text_xs().text_color(p.foreground)
        .child(div().font_medium().child(label.clone()))
        .when(!hint.is_empty(), |el| el.child(div().text_color(p.muted_foreground).child(hint)))
        .child(div().font_family("Consolas").text_xs()
            .child(Textarea::new(input).aria_label(label).h(px(16. + 16.*f32::from(rows)))))
}

fn persist_capture_settings(s: &mut AppState, patch: Value, cx: &mut Context<AppState>) {
    s.save_settings_patch_then(patch, cx, |saved, s, cx| {
        if saved { s.reload_core_if_running(cx); }
    });
}

fn persist_proxy_settings(s: &mut AppState, patch: Value, cx: &mut Context<AppState>) {
    s.save_settings_patch_then(patch, cx, |saved, s, cx| {
        if saved {
            if s.sys_proxy_enabled { s.set_connection_routing("sysproxy", cx); }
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
    if update_registration {
        if let Err(err) = s.services.hooks.set_auto_start(enabled, as_admin, silent) {
            s.push_toast(err.to_string(), ToastKind::Error, cx);
            return;
        }
    }
    let patch = json!({"general": {"autoStart": enabled, "autoStartAsAdmin": as_admin, "silentStart": silent}});
    s.save_settings_patch_then(patch, cx, move |saved, s, cx| {
        if !saved && update_registration {
            if let Err(err) = s.services.hooks.set_auto_start(previous.0, previous.1, previous.2) {
                s.push_toast(err.to_string(), ToastKind::Error, cx);
            }
        }
    });
}


fn settings_select(
    id: &'static str,
    selected: String,
    items: Vec<(&'static str, String)>,
    on_change: impl Fn(&'static str, &mut App) + 'static,
) -> impl IntoElement {
    let label = items.iter().find(|(value,_)| *value == selected)
        .map(|(_, label)| label.clone()).unwrap_or_else(|| selected.clone());
    let on_change = Rc::new(on_change);
    Button::new(id).w(px(220.)).h(px(32.)).text_xs().outline().dropdown_caret(true)
        .label(label).dropdown_menu(move |mut menu, _, _| {
            menu = menu.min_w(px(220.));
            for &(value, ref label) in &items {
                let on_change = on_change.clone();
                menu = menu.item(PopupMenuItem::new(label.clone()).checked(value == selected)
                    .on_click(move |_,_,cx| on_change(value, cx)));
            }
            menu
        })
}
