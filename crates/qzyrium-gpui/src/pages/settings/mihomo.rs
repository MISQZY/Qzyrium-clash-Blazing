use super::{SettingsPageView, persist_capture_settings, subpage_header, update_icon};
use crate::components::form::{
    field_block, setting_row, settings_input, settings_select, toggle_pill,
};
use crate::components::{lucide_icon, page_spacing};
use crate::i18n::ActiveI18n;
use crate::state::{NavTab, ToastKind};
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    App, Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use gpui_component::scroll::ScrollableElement as _;
use serde_json::{Value, json};

impl SettingsPageView {
    pub(super) fn render_mihomo_subpage(&mut self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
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
}
