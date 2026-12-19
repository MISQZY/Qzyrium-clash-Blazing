use super::{SettingsPageView, inline_save_btn};
use crate::components::form::{
    parse_clamped_u64, setting_input_row, setting_row, settings_input, toggle_pill,
};
use crate::components::lucide_icon;
use crate::i18n::ActiveI18n;
use crate::state::ToastKind;
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    div, prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use qzyrium_core::ServiceCheckTarget;
use qzyrium_core::service_check::{default_service_check_targets, validate_service_check_targets};
use serde_json::{Value, json};

impl SettingsPageView {
    pub(super) fn render_connection_group(
        &mut self,
        settings: &Value,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let only_vpn = self.state.read(cx).only_vpn_traffic;
        let auto_close_conn = settings["general"]["autoCloseConnection"]
            .as_bool()
            .unwrap_or(false);
        let reconnect_sleep = settings["general"]["reconnectAfterSleep"]
            .as_bool()
            .unwrap_or(false);
        let auto_restart = settings["general"]["autoRestartCore"]
            .as_bool()
            .unwrap_or(false);

        self.render_group_card(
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
                    .child(setting_input_row(
                        &p,
                        cx.t("networksettings", "resumeDelaySeconds"),
                        String::new(),
                        &this.resume_delay_input,
                        220.0,
                    ))
                    .child(setting_input_row(
                        &p,
                        cx.t("networksettings", "coreRestartDelaySeconds"),
                        String::new(),
                        &this.restart_delay_input,
                        220.0,
                    ))
                    .child(setting_input_row(
                        &p,
                        cx.t("networksettings", "coreRestartMaxAttempts"),
                        String::new(),
                        &this.restart_max_input,
                        220.0,
                    ))
                    .child(
                        div().flex().justify_end().pt(px(2.0)).child(inline_save_btn(
                            &p,
                            "save-conn-nums",
                            cx.t("common", "save"),
                            cx.listener(|this, _, _, cx| {
                                let rd = parse_clamped_u64(&this.resume_delay_input, 5, 0, 30, cx);
                                let cd = parse_clamped_u64(&this.restart_delay_input, 3, 1, 60, cx);
                                let ma = parse_clamped_u64(&this.restart_max_input, 3, 1, 20, cx);
                                this.state.update(cx, |s, cx| {
                                    s.save_settings_with_toast(json!({
                                        "general": {
                                            "resumeDelaySeconds": rd,
                                            "coreRestartDelaySeconds": cd,
                                            "coreRestartMaxAttempts": ma
                                        }
                                    }), cx);
                                });
                            }),
                        )),
                    )
            },
        )
    }

    pub(super) fn render_latency_group(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        self.render_group_card(
            "latency",
            cx.t("networksettings", "latencyGroup"),
            cx.t("networksettings", "latencyDescription"),
            cx,
            |this, cx| {
                div().flex().flex_col().gap(px(2.0))
                    .child(setting_input_row(
                        &p,
                        cx.t("networksettings", "userAgentLabel"),
                        String::new(),
                        &this.ua_input,
                        280.0,
                    ))
                    .child(setting_input_row(
                        &p,
                        cx.t("networksettings", "delayTestUrlLabel"),
                        String::new(),
                        &this.delay_url_input,
                        280.0,
                    ))
                    .child(setting_input_row(
                        &p,
                        cx.t("networksettings", "delayTestTimeoutLabel"),
                        String::new(),
                        &this.delay_timeout_input,
                        220.0,
                    ))
                    .child(setting_input_row(
                        &p,
                        cx.t("networksettings", "delayTestConcurrencyLabel"),
                        String::new(),
                        &this.delay_conc_input,
                        220.0,
                    ))
                    .child(
                        div().flex().justify_end().pt(px(6.0)).child(inline_save_btn(
                            &p,
                            "save-latency-ua",
                            cx.t("common", "save"),
                            cx.listener(|this, _, window, cx| {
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
                                    s.save_settings_with_toast(json!({
                                        "general": {
                                            "userAgent": ua,
                                            "delayTestUrl": url,
                                            "delayTestTimeout": to,
                                            "delayTestConcurrency": conc
                                        }
                                    }), cx);
                                });
                            }),
                        )),
                    )
            },
        )
    }

    pub(super) fn render_service_checks_group(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let svc_targets: Vec<ServiceCheckTarget> =
            self.state.read(cx).cached_service_check_targets.clone();

        self.render_group_card(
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
                            .child(inline_save_btn(
                                &p,
                                "add-svc-target",
                                cx.t("networksettings", "addService"),
                                cx.listener(move |this, _, window, cx| {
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
                                }),
                            ))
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
        )
    }

    pub(super) fn render_updates_group(
        &mut self,
        settings: &Value,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let auto_check_upd = settings["general"]["autoCheckUpdates"]
            .as_bool()
            .unwrap_or(true);

        self.render_group_card(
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
        )
    }

    pub(super) fn render_log_storage_group(
        &mut self,
        settings: &Value,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let app_log_en = settings["general"]["appLogEnabled"].as_bool().unwrap_or(true);
        let conn_log_en = settings["general"]["connectionLogEnabled"]
            .as_bool()
            .unwrap_or(true);

        self.render_group_card(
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
                            div()
                                .pl(px(12.0))
                                .border_l_2()
                                .border_color(p.border.opacity(0.6))
                                .flex()
                                .flex_col()
                                .child(setting_input_row(&p, cx.t("networksettings", "logMaxSizeMb"), String::new(), &this.app_log_mb_input, 220.0))
                                .child(setting_input_row(&p, cx.t("networksettings", "logArchives"), String::new(), &this.app_log_arch_input, 220.0))
                                .child(setting_input_row(&p, cx.t("networksettings", "logRetentionDays"), String::new(), &this.app_log_days_input, 220.0)),
                        )
                    })
                    .child(setting_row(&p, cx.t("networksettings", "connectionLogEnabled"), cx.t("networksettings", "connectionLogEnabledDescription"), toggle_pill(&p, "set-cle", conn_log_en, move |cx| {
                        st3.update(cx, |s, cx| s.save_settings_patch(json!({ "general": { "connectionLogEnabled": !conn_log_en } }), cx));
                    })))
                    .when(conn_log_en, |col| {
                        col.child(
                            div()
                                .pl(px(12.0))
                                .border_l_2()
                                .border_color(p.border.opacity(0.6))
                                .flex()
                                .flex_col()
                                .child(setting_input_row(&p, cx.t("networksettings", "logMaxSizeMb"), String::new(), &this.conn_log_mb_input, 220.0))
                                .child(setting_input_row(&p, cx.t("networksettings", "logArchives"), String::new(), &this.conn_log_arch_input, 220.0))
                                .child(setting_input_row(&p, cx.t("networksettings", "logRetentionDays"), String::new(), &this.conn_log_days_input, 220.0)),
                        )
                    })
                    .child(
                        div().flex().justify_end().child(inline_save_btn(
                            &p,
                            "save-log-limits",
                            cx.t("common", "save"),
                            cx.listener(|this, _, _, cx| {
                                let amb = parse_clamped_u64(&this.app_log_mb_input, 10, 1, 500, cx);
                                let aar = parse_clamped_u64(&this.app_log_arch_input, 20, 1, 100, cx);
                                let ady = parse_clamped_u64(&this.app_log_days_input, 30, 1, 365, cx);
                                let cmb = parse_clamped_u64(&this.conn_log_mb_input, 10, 1, 500, cx);
                                let car = parse_clamped_u64(&this.conn_log_arch_input, 20, 1, 100, cx);
                                let cdy = parse_clamped_u64(&this.conn_log_days_input, 30, 1, 365, cx);
                                this.state.update(cx, |s, cx| {
                                    s.save_settings_with_toast(json!({
                                        "general": {
                                            "appLogMaxSizeMb": amb,
                                            "appLogArchives": aar,
                                            "appLogRetentionDays": ady,
                                            "connectionLogMaxSizeMb": cmb,
                                            "connectionLogArchives": car,
                                            "connectionLogRetentionDays": cdy
                                        }
                                    }), cx);
                                });
                            }),
                        )),
                    )
            },
        )
    }
}
