use super::{SettingsPageView, SHORTCUT_ACTIONS};
use crate::components::diff_viewer::{DiffCache, YamlLinesCache};
use crate::components::form::{join_json_string_list, parse_string_list, parse_u64_field};
use crate::i18n::ActiveI18n;
use crate::state::{normalized_core_channel, AppState};
use gpui::{App, AppContext, Context, Entity, ScrollHandle, Subscription, Window};
use gpui_component::input::{InputEvent, InputState, TextareaState};
use gpui_component::slider::{SliderEvent, SliderState};
use qzyrium_core::background::MAX_BACKGROUND_BLUR;
use qzyrium_core::settings::{
    DEFAULT_CONTROLLER_PORT, DEFAULT_DELAY_TEST_URL, DEFAULT_MIXED_PORT,
    DEFAULT_SUBSCRIPTION_USER_AGENT,
};
use qzyrium_core::updater::PRIZRAK_CORE_REPO;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

/// Field descriptor for `SettingsPageView::save_general_u64_fields`:
/// `(input, json_key_under_general, networksettings_label_key, min, max)`.
pub(super) type GeneralU64Field<'a> =
    (&'a Entity<InputState>, &'static str, &'static str, u64, u64);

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
        let bg_blur_sub = cx.subscribe(
            &bg_blur_slider,
            move |_this, _slider, ev: &SliderEvent, cx| match ev {
                SliderEvent::Change(val) => {
                    let blur = val.end().round().clamp(0.0, MAX_BACKGROUND_BLUR as f32) as u32;
                    st_blur.update(cx, |s, cx| {
                        if s.has_any_background_source() && s.background_enabled {
                            s.set_background_blur(blur, false, cx);
                        }
                    });
                }
                SliderEvent::Release(val) => {
                    let blur = val.end().round().clamp(0.0, MAX_BACKGROUND_BLUR as f32) as u32;
                    st_blur.update(cx, |s, cx| {
                        if s.has_any_background_source() && s.background_enabled {
                            s.set_background_blur(blur, true, cx);
                        }
                    });
                }
            },
        );

        let sp_host_input = cx.new(|cx| InputState::new(window, cx).placeholder("127.0.0.1"));
        let sp_bypass_input = cx.new(|cx| {
            TextareaState::new(window, cx).placeholder("localhost\n127.*\n192.168.*\n<local>")
        });
        let sp_pac_input = cx.new(|cx| TextareaState::new(window, cx).placeholder(pac_ph));
        let tun_mtu_input = cx.new(|cx| InputState::new(window, cx).placeholder("9000"));
        let tun_hijack_input =
            cx.new(|cx| TextareaState::new(window, cx).placeholder("any:53\ntcp://any:53"));
        let mixed_port_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(DEFAULT_MIXED_PORT.to_string()));
        let ctrl_port_input = cx
            .new(|cx| InputState::new(window, cx).placeholder(DEFAULT_CONTROLLER_PORT.to_string()));
        let ctrl_secret_input = cx.new(|cx| InputState::new(window, cx).masked(true));
        let mirror_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("https://gh-proxy.com"));
        let core_custom_repo_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(PRIZRAK_CORE_REPO));
        let core_custom_prefix_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("prizrak-core"));
        let core_custom_tag_input = cx.new(|cx| InputState::new(window, cx).placeholder("latest"));
        let sub_timeout_input = cx.new(|cx| InputState::new(window, cx).placeholder("60"));
        let tun_device_input = cx.new(|cx| InputState::new(window, cx).placeholder("Qzyrium"));
        let tun_udp_timeout_input = cx.new(|cx| InputState::new(window, cx).placeholder("300"));
        let tun_route_addr_input =
            cx.new(|cx| TextareaState::new(window, cx).placeholder("0.0.0.0/1\n128.0.0.0/1"));
        let tun_route_excl_input =
            cx.new(|cx| TextareaState::new(window, cx).placeholder("192.168.0.0/16\n10.0.0.0/8"));
        let core_iface_input = cx.new(|cx| InputState::new(window, cx).placeholder("Ethernet"));
        let core_fp_input = cx.new(|cx| InputState::new(window, cx).placeholder("chrome"));
        let core_ka_idle_input = cx.new(|cx| InputState::new(window, cx).placeholder("600"));
        let core_ka_interval_input = cx.new(|cx| InputState::new(window, cx).placeholder("15"));
        let core_http_port_input = cx.new(|cx| InputState::new(window, cx).placeholder("0"));
        let core_socks_port_input = cx.new(|cx| InputState::new(window, cx).placeholder("0"));
        let core_bind_addr_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("127.0.0.1"));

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

        let last_placeholder_locale = (cx.locale().to_string(), state.read(cx).localization_gen);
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
            ua_input: cx
                .new(|cx| InputState::new(window, cx).placeholder(DEFAULT_SUBSCRIPTION_USER_AGENT)),
            delay_url_input: cx
                .new(|cx| InputState::new(window, cx).placeholder(DEFAULT_DELAY_TEST_URL)),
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
            svc_url_input: cx
                .new(|cx| InputState::new(window, cx).placeholder("https://example.com/")),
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
            subpage_reset_confirm: None,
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

    pub fn is_sysproxy_dirty(&self, cx: &App) -> bool {
        let s = self.state.read(cx);
        let sp_mode = s.settings["sysProxy"]["mode"].as_str().unwrap_or("manual");
        let host = s.settings["sysProxy"]["host"]
            .as_str()
            .unwrap_or("127.0.0.1");
        let saved_bypass = join_json_string_list(&s.settings["sysProxy"]["bypass"]);
        let saved_pac = s.settings["sysProxy"]["pacScript"].as_str().unwrap_or("");
        self.sp_host_input.read(cx).value().trim() != host
            || parse_string_list(&self.sp_bypass_input.read(cx).value())
                != parse_string_list(&saved_bypass)
            || (sp_mode == "pac" && self.sp_pac_input.read(cx).value().as_str() != saved_pac)
    }

    pub fn is_tun_dirty(&self, cx: &App) -> bool {
        let s = self.state.read(cx);
        let saved_tun = &s.settings["kernel"]["tun"];
        let topts = &saved_tun["options"];
        let saved_hijack = if saved_tun["dnsHijack"].is_array() {
            join_json_string_list(&saved_tun["dnsHijack"])
        } else {
            "any:53\ntcp://any:53".into()
        };
        self.tun_mtu_input.read(cx).value().trim()
            != saved_tun["mtu"].as_u64().unwrap_or(9000).to_string()
            || parse_string_list(&self.tun_hijack_input.read(cx).value())
                != parse_string_list(&saved_hijack)
            || self.tun_device_input.read(cx).value().trim()
                != topts["device"].as_str().unwrap_or("")
            || self.tun_udp_timeout_input.read(cx).value().trim()
                != topts["udp-timeout"]
                    .as_u64()
                    .map(|v| v.to_string())
                    .unwrap_or_default()
            || parse_string_list(&self.tun_route_addr_input.read(cx).value())
                != parse_string_list(&join_json_string_list(&topts["route-address"]))
            || parse_string_list(&self.tun_route_excl_input.read(cx).value())
                != parse_string_list(&join_json_string_list(&topts["route-exclude-address"]))
    }

    pub fn is_mihomo_dirty(&self, cx: &App) -> bool {
        let s = self.state.read(cx);
        let channel = normalized_core_channel(&s.settings);
        let saved_k = &s.settings["kernel"];
        let kopts = &saved_k["options"];
        let opt_str = |k: &str| kopts[k].as_str().unwrap_or("");
        let opt_u64_s = |k: &str| kopts[k].as_u64().map(|v| v.to_string()).unwrap_or_default();

        self.mixed_port_input.read(cx).value().trim()
            != saved_k["mixedPort"]
                .as_u64()
                .unwrap_or(u64::from(DEFAULT_MIXED_PORT))
                .to_string()
            || self.ctrl_port_input.read(cx).value().trim()
                != saved_k["controllerPort"]
                    .as_u64()
                    .unwrap_or(u64::from(DEFAULT_CONTROLLER_PORT))
                    .to_string()
            || self.ctrl_secret_input.read(cx).value().as_str()
                != saved_k["controllerSecret"].as_str().unwrap_or("")
            || self.mirror_input.read(cx).value().trim()
                != saved_k["coreDownloadMirror"].as_str().unwrap_or("")
            || self.sub_timeout_input.read(cx).value().trim()
                != saved_k["subscriptionTimeoutSeconds"]
                    .as_u64()
                    .unwrap_or(60)
                    .to_string()
            || (channel == "custom"
                && (self.core_custom_repo_input.read(cx).value().trim()
                    != saved_k["coreCustomRepo"].as_str().unwrap_or("")
                    || self.core_custom_prefix_input.read(cx).value().trim()
                        != saved_k["coreCustomAssetPrefix"].as_str().unwrap_or("")
                    || self.core_custom_tag_input.read(cx).value().trim()
                        != saved_k["coreCustomTag"].as_str().unwrap_or("")))
            || self.core_iface_input.read(cx).value().trim() != opt_str("interface-name")
            || self.core_fp_input.read(cx).value().trim() != opt_str("global-client-fingerprint")
            || self.core_bind_addr_input.read(cx).value().trim() != opt_str("bind-address")
            || self.core_http_port_input.read(cx).value().trim() != opt_u64_s("port")
            || self.core_socks_port_input.read(cx).value().trim() != opt_u64_s("socks-port")
            || self.core_ka_idle_input.read(cx).value().trim() != opt_u64_s("keep-alive-idle")
            || self.core_ka_interval_input.read(cx).value().trim()
                != opt_u64_s("keep-alive-interval")
    }

    pub(super) fn sync_inputs_from_settings(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let cur_blur = self.state.read(cx).background_blur.min(MAX_BACKGROUND_BLUR) as f32;
        if (self.bg_blur_slider.read(cx).value().end() - cur_blur).abs() > 0.01 {
            self.bg_blur_slider
                .update(cx, |sl, cx| sl.set_value(cur_blur, window, cx));
        }
        let s = self.state.read(cx).settings.clone();
        set_input_str(
            &self.sp_host_input,
            &s["sysProxy"]["host"],
            "127.0.0.1",
            window,
            cx,
        );
        let bypass_str = join_json_string_list(&s["sysProxy"]["bypass"]);
        self.sp_bypass_input
            .update(cx, |i, cx| i.set_value(bypass_str, window, cx));
        self.sp_pac_input.update(cx, |i, cx| {
            i.set_value(
                s["sysProxy"]["pacScript"].as_str().unwrap_or(""),
                window,
                cx,
            );
        });

        set_input_u64(
            &self.tun_mtu_input,
            &s["kernel"]["tun"]["mtu"],
            9000,
            window,
            cx,
        );
        let hijack_str = if s["kernel"]["tun"]["dnsHijack"].is_array() {
            join_json_string_list(&s["kernel"]["tun"]["dnsHijack"])
        } else {
            "any:53\ntcp://any:53".into()
        };
        self.tun_hijack_input
            .update(cx, |i, cx| i.set_value(hijack_str, window, cx));

        let k = &s["kernel"];
        set_input_u64(
            &self.mixed_port_input,
            &k["mixedPort"],
            u64::from(DEFAULT_MIXED_PORT),
            window,
            cx,
        );
        set_input_u64(
            &self.ctrl_port_input,
            &k["controllerPort"],
            u64::from(DEFAULT_CONTROLLER_PORT),
            window,
            cx,
        );
        set_input_str(
            &self.ctrl_secret_input,
            &k["controllerSecret"],
            "",
            window,
            cx,
        );
        set_input_str(&self.mirror_input, &k["coreDownloadMirror"], "", window, cx);
        set_input_str(
            &self.core_custom_repo_input,
            &k["coreCustomRepo"],
            "",
            window,
            cx,
        );
        set_input_str(
            &self.core_custom_prefix_input,
            &k["coreCustomAssetPrefix"],
            "",
            window,
            cx,
        );
        set_input_str(
            &self.core_custom_tag_input,
            &k["coreCustomTag"],
            "",
            window,
            cx,
        );
        set_input_u64(
            &self.sub_timeout_input,
            &k["subscriptionTimeoutSeconds"],
            60,
            window,
            cx,
        );

        let g = &s["general"];
        set_input_str(
            &self.ua_input,
            &g["userAgent"],
            DEFAULT_SUBSCRIPTION_USER_AGENT,
            window,
            cx,
        );
        set_input_str(
            &self.delay_url_input,
            &g["delayTestUrl"],
            DEFAULT_DELAY_TEST_URL,
            window,
            cx,
        );
        set_input_u64(
            &self.delay_timeout_input,
            &g["delayTestTimeout"],
            5000,
            window,
            cx,
        );
        set_input_u64(
            &self.delay_conc_input,
            &g["delayTestConcurrency"],
            6,
            window,
            cx,
        );
        set_input_u64(
            &self.conn_interval_input,
            &g["connectionInterval"],
            2000,
            window,
            cx,
        );
        set_input_u64(&self.max_logs_input, &g["maxLogs"], 300, window, cx);
        set_input_u64(
            &self.auto_release_mins_input,
            &g["autoReleaseWindowMinutes"],
            5,
            window,
            cx,
        );
        set_input_u64(
            &self.prof_upd_interval_input,
            &g["profileUpdateInterval"],
            60,
            window,
            cx,
        );
        set_input_u64(
            &self.prof_stale_hours_input,
            &g["profileStartupMaxAgeHours"],
            24,
            window,
            cx,
        );
        set_input_u64(
            &self.resume_delay_input,
            &g["resumeDelaySeconds"],
            5,
            window,
            cx,
        );
        set_input_u64(
            &self.restart_delay_input,
            &g["coreRestartDelaySeconds"],
            5,
            window,
            cx,
        );
        set_input_u64(
            &self.restart_max_input,
            &g["coreRestartMaxAttempts"],
            3,
            window,
            cx,
        );
        set_input_u64(
            &self.app_log_mb_input,
            &g["appLogMaxSizeMb"],
            10,
            window,
            cx,
        );
        set_input_u64(
            &self.app_log_arch_input,
            &g["appLogArchives"],
            20,
            window,
            cx,
        );
        set_input_u64(
            &self.app_log_days_input,
            &g["appLogRetentionDays"],
            30,
            window,
            cx,
        );
        set_input_u64(
            &self.conn_log_mb_input,
            &g["connectionLogMaxSizeMb"],
            10,
            window,
            cx,
        );
        set_input_u64(
            &self.conn_log_arch_input,
            &g["connectionLogArchives"],
            20,
            window,
            cx,
        );
        set_input_u64(
            &self.conn_log_days_input,
            &g["connectionLogRetentionDays"],
            30,
            window,
            cx,
        );

        let topts = &k["tun"]["options"];
        set_input_str(&self.tun_device_input, &topts["device"], "", window, cx);
        set_input_opt_u64(
            &self.tun_udp_timeout_input,
            &topts["udp-timeout"],
            window,
            cx,
        );
        self.tun_route_addr_input.update(cx, |i, cx| {
            i.set_value(join_json_string_list(&topts["route-address"]), window, cx);
        });
        self.tun_route_excl_input.update(cx, |i, cx| {
            i.set_value(
                join_json_string_list(&topts["route-exclude-address"]),
                window,
                cx,
            );
        });

        let kopts = &k["options"];
        set_input_str(
            &self.core_iface_input,
            &kopts["interface-name"],
            "",
            window,
            cx,
        );
        set_input_str(
            &self.core_fp_input,
            &kopts["global-client-fingerprint"],
            "",
            window,
            cx,
        );
        set_input_opt_u64(
            &self.core_ka_idle_input,
            &kopts["keep-alive-idle"],
            window,
            cx,
        );
        set_input_opt_u64(
            &self.core_ka_interval_input,
            &kopts["keep-alive-interval"],
            window,
            cx,
        );
        set_input_opt_u64(&self.core_http_port_input, &kopts["port"], window, cx);
        set_input_opt_u64(
            &self.core_socks_port_input,
            &kopts["socks-port"],
            window,
            cx,
        );
        set_input_str(
            &self.core_bind_addr_input,
            &kopts["bind-address"],
            "",
            window,
            cx,
        );

        for (key, inp) in &self.shortcut_inputs {
            set_input_str(inp, &g["shortcuts"][*key], "", window, cx);
        }
        self.backup_password_input
            .update(cx, |i, cx| i.set_value("", window, cx));
    }

    pub(super) fn sync_localized_placeholders(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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

    pub(super) fn save_general_u64_fields(
        &self,
        fields: &[GeneralU64Field<'_>],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut parsed = Vec::with_capacity(fields.len());
        for &(input, json_key, label_key, min, max) in fields {
            let label = cx.t("networksettings", label_key);
            let Some(val) = parse_u64_field(input, min, max, &label, &self.state, cx) else {
                return;
            };
            parsed.push((input, json_key, val));
        }
        let mut gen_patch = serde_json::Map::with_capacity(parsed.len());
        for (input, json_key, val) in parsed {
            input.update(cx, |i, cx| i.set_value(val.to_string(), window, cx));
            gen_patch.insert(json_key.into(), json!(val));
        }
        if !gen_patch.is_empty() {
            self.state.update(cx, |s, cx| {
                s.save_settings_with_toast(json!({ "general": Value::Object(gen_patch) }), cx);
            });
        }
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

fn set_input_opt_u64(input: &Entity<InputState>, val: &Value, window: &mut Window, cx: &mut App) {
    let text = val.as_u64().map(|v| v.to_string()).unwrap_or_default();
    input.update(cx, |i, cx| i.set_value(text, window, cx));
}
