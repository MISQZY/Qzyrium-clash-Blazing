use super::super::{SettingsPageView, persist_capture_settings};
use crate::components::form::{
    accent_chip, setting_input_row, setting_row, settings_input, settings_select,
    settings_select_disabled, toggle_pill,
};
use crate::components::surface_card;
use crate::i18n::ActiveI18n;
use crate::theme::QzyriumPalette;
use gpui::{
    Context, IntoElement, ParentElement, SharedString, Styled, div, prelude::FluentBuilder as _,
    px,
};
use serde_json::{Value, json};

impl SettingsPageView {
    pub(super) fn render_mihomo_options_card(
        &self,
        p: &QzyriumPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = p.clone();
        let s = self.state.read(cx);
        let log_level = s.settings["kernel"]["logLevel"]
            .as_str()
            .unwrap_or("info")
            .to_string();
        let allow_lan = s.settings["kernel"]["allowLan"].as_bool().unwrap_or(false);
        let ipv6 = s.settings["kernel"]["ipv6"].as_bool().unwrap_or(false);
        let inherit_mp = s.settings["kernel"]["inheritMixedPort"]
            .as_bool()
            .unwrap_or(false);
        let inherit_ll = s.settings["kernel"]["inheritLogLevel"]
            .as_bool()
            .unwrap_or(false);
        let mirror_rp = s.settings["kernel"]["mirrorRuleProviders"]
            .as_bool()
            .unwrap_or(false);
        let geo_auto_upd = s.settings["kernel"]["geoAutoUpdate"]
            .as_bool()
            .unwrap_or(true);
        let kopts = s.settings["kernel"]["options"].clone();

        let st_lan = self.state.clone();
        let st_v6 = self.state.clone();
        let st_imp = self.state.clone();
        let st_ill = self.state.clone();
        let st_mrp = self.state.clone();
        let st_gau = self.state.clone();

        // Core Ports, Secret, Log Level, Mirrors
        surface_card(&p, 18.0, 12.0)
            .child(
                div()
                    .when(inherit_mp, |el| el.opacity(0.5))
                    .child(setting_row(
                        &p,
                        cx.t("networksettings", "mixedPortHTTPSOCKS5"),
                        String::new(),
                        div()
                            .w(px(220.0))
                            .max_w_full()
                            .child(settings_input(&self.mixed_port_input).disabled(inherit_mp)),
                    )),
            )
            .child(setting_input_row(
                &p,
                cx.t("networksettings", "controllerPort"),
                String::new(),
                &self.ctrl_port_input,
                220.0,
            ))
            .child(setting_row(
                &p,
                cx.t("networksettings", "controllerSecret"),
                String::new(),
                div()
                    .w(px(260.0))
                    .max_w_full()
                    .child(settings_input(&self.ctrl_secret_input).mask_toggle()),
            ))
            .child(setting_row(
                &p,
                cx.t("networksettings", "logLevel"),
                cx.t("networksettings", "controlsTheVerbosityOfTheCoreLogStream"),
                div().when(inherit_ll, |el| el.opacity(0.5)).child({
                    let st_l = self.state.clone();
                    settings_select_disabled(
                        "set-log-level",
                        log_level,
                        vec![
                            ("debug", cx.t("common", "debug")),
                            ("info", cx.t("common", "info")),
                            ("warning", cx.t("common", "warning")),
                            ("error", cx.t("common", "error")),
                            ("silent", cx.t("common", "silent")),
                        ],
                        inherit_ll,
                        move |val, cx| {
                            if !inherit_ll {
                                st_l.update(cx, |s, cx| {
                                    persist_capture_settings(
                                        s,
                                        json!({ "kernel": { "logLevel": val } }),
                                        cx,
                                    )
                                });
                            }
                        },
                    )
                }),
            ))
            .child(setting_row(
                &p,
                cx.t("networksettings", "allowLANAccess"),
                cx.t("networksettings", "letOtherDevicesConnectToTheLocalProxy"),
                toggle_pill(&p, "k-lan", allow_lan, move |cx| {
                    st_lan.update(cx, |s, cx| {
                        persist_capture_settings(
                            s,
                            json!({ "kernel": { "allowLan": !allow_lan } }),
                            cx,
                        )
                    });
                }),
            ))
            .child(setting_row(
                &p,
                "IPv6".into(),
                cx.t("profileconfig", "dnsIpv6"),
                toggle_pill(&p, "k-v6", ipv6, move |cx| {
                    st_v6.update(cx, |s, cx| {
                        persist_capture_settings(s, json!({ "kernel": { "ipv6": !ipv6 } }), cx)
                    });
                }),
            ))
            .child(setting_row(
                &p,
                cx.t("networksettings", "inheritProfile") + " (mixed-port)",
                "".into(),
                toggle_pill(&p, "k-imp", inherit_mp, move |cx| {
                    st_imp.update(cx, |s, cx| {
                        persist_capture_settings(
                            s,
                            json!({ "kernel": { "inheritMixedPort": !inherit_mp } }),
                            cx,
                        )
                    });
                }),
            ))
            .child(setting_row(
                &p,
                cx.t("networksettings", "inheritProfile") + " (log-level)",
                "".into(),
                toggle_pill(&p, "k-ill", inherit_ll, move |cx| {
                    st_ill.update(cx, |s, cx| {
                        persist_capture_settings(
                            s,
                            json!({ "kernel": { "inheritLogLevel": !inherit_ll } }),
                            cx,
                        )
                    });
                }),
            ))
            .child(setting_row(
                &p,
                cx.t("networksettings", "mirrorRuleProviders"),
                cx.t("networksettings", "mirrorRuleProvidersDescription"),
                toggle_pill(&p, "k-mrp", mirror_rp, move |cx| {
                    st_mrp.update(cx, |s, cx| {
                        persist_capture_settings(
                            s,
                            json!({ "kernel": { "mirrorRuleProviders": !mirror_rp } }),
                            cx,
                        )
                    });
                }),
            ))
            .child(setting_row(
                &p,
                cx.t("networksettings", "geoAutoUpdate"),
                cx.t("networksettings", "geoAutoUpdateDescription"),
                toggle_pill(&p, "k-gau", geo_auto_upd, move |cx| {
                    st_gau.update(cx, |s, cx| {
                        persist_capture_settings(
                            s,
                            json!({ "kernel": { "geoAutoUpdate": !geo_auto_upd } }),
                            cx,
                        )
                    });
                }),
            ))
            .child(setting_input_row(
                &p,
                cx.t("networksettings", "coreDownloadMirror"),
                cx.t("networksettings", "coreDownloadMirrorDescription"),
                &self.mirror_input,
                260.0,
            ))
            // Mirror preset chips
            .child({
                let cur_mirror = self.mirror_input.read(cx).value().trim().to_string();
                div()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .gap(px(6.0))
                    .children(
                        [
                            ("direct", cx.t("networksettings", "coreMirrorDirect"), ""),
                            ("ghfast", "ghfast.top".to_string(), "https://ghfast.top"),
                            ("ghproxy", "ghproxy.net".to_string(), "https://ghproxy.net"),
                        ]
                        .into_iter()
                        .map(|(id, label, url)| {
                            let url_s = url.to_string();
                            accent_chip(
                                &p,
                                SharedString::from(format!("mirror-pre-{}", id)),
                                label,
                                cur_mirror == url,
                                cx.listener(move |this, _, window, cx| {
                                    this.mirror_input
                                        .update(cx, |i, cx| i.set_value(url_s.clone(), window, cx));
                                    cx.notify();
                                }),
                            )
                            .px(px(8.0))
                            .py(px(3.0))
                            .rounded(px(5.0))
                            .text_size(px(11.0))
                        }),
                    )
            })
            .child(setting_input_row(
                &p,
                cx.t("networksettings", "subscriptionTimeout"),
                cx.t("networksettings", "subscriptionTimeoutDescription"),
                &self.sub_timeout_input,
                220.0,
            ))
            // Collapsible Advanced Core (kernel.options)
            .child(self.render_mihomo_advanced_options(&p, kopts, cx))
    }

    fn render_mihomo_advanced_options(
        &self,
        p: &QzyriumPalette,
        kopts: Value,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = p.clone();
        let k_unified_delay = kopts["unified-delay"].as_bool().unwrap_or(false);
        let k_tcp_conc = kopts["tcp-concurrent"].as_bool().unwrap_or(false);
        let k_find_proc = kopts["find-process-mode"]
            .as_str()
            .unwrap_or("strict")
            .to_string();
        let st_ud = self.state.clone();
        let st_tc = self.state.clone();
        let st_fp = self.state.clone();

        self.render_advanced_box(
            "adv_core",
            cx.t("networksettings", "advancedCore"),
            cx,
            |box_body| {
                box_body
                    .child(setting_row(
                        &p,
                        cx.t("networksettings", "coreUnifiedDelay"),
                        String::new(),
                        toggle_pill(&p, "kopt-ud", k_unified_delay, move |cx| {
                            st_ud.update(cx, |s, cx| {
                                let prev_opts = s.settings["kernel"]["options"].clone();
                                let mut opts = prev_opts
                                    .as_object()
                                    .cloned()
                                    .unwrap_or_default();
                                let next = !opts
                                    .get("unified-delay")
                                    .and_then(|v| v.as_bool())
                                    .unwrap_or(false);
                                opts.insert("unified-delay".into(), json!(next));
                                s.settings["kernel"]["options"] = Value::Object(opts.clone());
                                cx.notify();
                                s.save_settings_patch_then(
                                    json!({ "kernel": { "options": opts } }),
                                    cx,
                                    move |saved, s, cx| {
                                        if saved {
                                            s.reload_core_if_running(cx);
                                        } else {
                                            s.settings["kernel"]["options"] = prev_opts;
                                            s.settings_snapshot_gen =
                                                s.settings_snapshot_gen.wrapping_add(1);
                                        }
                                    },
                                );
                            });
                        }),
                    ))
                    .child(setting_row(
                        &p,
                        cx.t("networksettings", "coreTcpConcurrent"),
                        String::new(),
                        toggle_pill(&p, "kopt-tc", k_tcp_conc, move |cx| {
                            st_tc.update(cx, |s, cx| {
                                let prev_opts = s.settings["kernel"]["options"].clone();
                                let mut opts = prev_opts
                                    .as_object()
                                    .cloned()
                                    .unwrap_or_default();
                                let next = !opts
                                    .get("tcp-concurrent")
                                    .and_then(|v| v.as_bool())
                                    .unwrap_or(false);
                                opts.insert("tcp-concurrent".into(), json!(next));
                                s.settings["kernel"]["options"] = Value::Object(opts.clone());
                                cx.notify();
                                s.save_settings_patch_then(
                                    json!({ "kernel": { "options": opts } }),
                                    cx,
                                    move |saved, s, cx| {
                                        if saved {
                                            s.reload_core_if_running(cx);
                                        } else {
                                            s.settings["kernel"]["options"] = prev_opts;
                                            s.settings_snapshot_gen =
                                                s.settings_snapshot_gen.wrapping_add(1);
                                        }
                                    },
                                );
                            });
                        }),
                    ))
                    .child(setting_row(
                        &p,
                        cx.t("networksettings", "coreFindProcessMode"),
                        String::new(),
                        settings_select(
                            "kopt-fp",
                            k_find_proc,
                            vec![
                                ("strict", cx.t("networksettings", "optionStrict")),
                                ("always", cx.t("networksettings", "optionAlways")),
                                ("off", cx.t("networksettings", "optionOff")),
                            ],
                            move |val, cx| {
                                st_fp.update(cx, |s, cx| {
                                    let prev_opts = s.settings["kernel"]["options"].clone();
                                    let mut opts = prev_opts
                                        .as_object()
                                        .cloned()
                                        .unwrap_or_default();
                                    opts.insert("find-process-mode".into(), json!(val));
                                    s.settings["kernel"]["options"] = Value::Object(opts.clone());
                                    cx.notify();
                                    s.save_settings_patch_then(
                                        json!({ "kernel": { "options": opts } }),
                                        cx,
                                        move |saved, s, cx| {
                                            if saved {
                                                s.reload_core_if_running(cx);
                                            } else {
                                                s.settings["kernel"]["options"] = prev_opts;
                                                s.settings_snapshot_gen =
                                                    s.settings_snapshot_gen.wrapping_add(1);
                                            }
                                        },
                                    );
                                });
                            },
                        ),
                    ))
                    .child(setting_input_row(
                        &p,
                        cx.t("networksettings", "coreInterfaceName"),
                        String::new(),
                        &self.core_iface_input,
                        220.0,
                    ))
                    .child(setting_input_row(
                        &p,
                        cx.t("networksettings", "coreClientFingerprint"),
                        String::new(),
                        &self.core_fp_input,
                        220.0,
                    ))
                    .child(setting_input_row(
                        &p,
                        cx.t("networksettings", "coreBindAddress"),
                        String::new(),
                        &self.core_bind_addr_input,
                        220.0,
                    ))
                    .child(setting_input_row(
                        &p,
                        cx.t("networksettings", "coreHttpPort"),
                        String::new(),
                        &self.core_http_port_input,
                        220.0,
                    ))
                    .child(setting_input_row(
                        &p,
                        cx.t("networksettings", "coreSocksPort"),
                        String::new(),
                        &self.core_socks_port_input,
                        220.0,
                    ))
                    .child(setting_input_row(
                        &p,
                        cx.t("networksettings", "coreKeepAliveIdle"),
                        String::new(),
                        &self.core_ka_idle_input,
                        220.0,
                    ))
                    .child(setting_input_row(
                        &p,
                        cx.t("networksettings", "coreKeepAliveInterval"),
                        String::new(),
                        &self.core_ka_interval_input,
                        220.0,
                    ))
            },
        )
    }
}
