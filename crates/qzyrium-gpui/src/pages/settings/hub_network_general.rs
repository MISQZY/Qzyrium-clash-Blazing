use super::{SettingsPageView, inline_save_btn, parse_u64_field};
use crate::components::form::{setting_input_row, setting_row, settings_input, toggle_pill};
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
                            cx.notify();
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
                            cx.listener(|this, _, window, cx| {
                                let rd_lbl = cx.t("networksettings", "resumeDelaySeconds");
                                let Some(rd) = parse_u64_field(
                                    &this.resume_delay_input,
                                    0,
                                    30,
                                    &rd_lbl,
                                    &this.state,
                                    cx,
                                ) else {
                                    return;
                                };
                                let cd_lbl = cx.t("networksettings", "coreRestartDelaySeconds");
                                let Some(cd) = parse_u64_field(
                                    &this.restart_delay_input,
                                    1,
                                    60,
                                    &cd_lbl,
                                    &this.state,
                                    cx,
                                ) else {
                                    return;
                                };
                                let ma_lbl = cx.t("networksettings", "coreRestartMaxAttempts");
                                let Some(ma) = parse_u64_field(
                                    &this.restart_max_input,
                                    1,
                                    20,
                                    &ma_lbl,
                                    &this.state,
                                    cx,
                                ) else {
                                    return;
                                };
                                this.resume_delay_input
                                    .update(cx, |i, cx| i.set_value(rd.to_string(), window, cx));
                                this.restart_delay_input
                                    .update(cx, |i, cx| i.set_value(cd.to_string(), window, cx));
                                this.restart_max_input
                                    .update(cx, |i, cx| i.set_value(ma.to_string(), window, cx));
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
                                    let id = generate_service_target_id(&name, &targets_clone);
                                    let mut list = targets_clone.clone();
                                    list.push(ServiceCheckTarget {
                                        id,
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
                                    let win_handle = window.window_handle();
                                    let page_weak = cx.weak_entity();
                                    this.state.update(cx, |s, cx| {
                                        s.save_settings_patch_then(
                                            json!({ "general": { "serviceCheckTargets": list } }),
                                            cx,
                                            move |saved, s, cx| {
                                                if saved {
                                                    s.push_toast(
                                                        cx.t("networksettings", "serviceTargetAdded"),
                                                        ToastKind::Success,
                                                        cx,
                                                    );
                                                    let _ = win_handle.update(cx, |_, window, cx| {
                                                        let _ = page_weak.update(cx, |page, cx| {
                                                            page.svc_name_input.update(cx, |i, cx| {
                                                                i.set_value("", window, cx)
                                                            });
                                                            page.svc_url_input.update(cx, |i, cx| {
                                                                i.set_value("", window, cx)
                                                            });
                                                            page.svc_codes_input.update(cx, |i, cx| {
                                                                i.set_value("", window, cx)
                                                            });
                                                        });
                                                    });
                                                }
                                            },
                                        );
                                    });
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
        let auto_dl_upd = settings["general"]["autoDownloadUpdates"]
            .as_bool()
            .unwrap_or(true);

        self.render_group_card(
            "updates",
            cx.t("networksettings", "updatesGroup"),
            cx.t("networksettings", "updatesDescription"),
            cx,
            |this, cx| {
                let st4 = this.state.clone();
                let st5 = this.state.clone();
                div().flex().flex_col()
                    .child(setting_row(&p, cx.t("networksettings", "autoCheckUpdates"), cx.t("networksettings", "autoCheckUpdatesDescription"), toggle_pill(&p, "set-acu", auto_check_upd, move |cx| {
                        st4.update(cx, |s, cx| s.save_settings_patch(json!({ "general": { "autoCheckUpdates": !auto_check_upd } }), cx));
                    })))
                    .child(setting_row(&p, cx.t("networksettings", "autoDownloadUpdates"), cx.t("networksettings", "autoDownloadUpdatesDescription"), toggle_pill(&p, "set-adu", auto_dl_upd, move |cx| {
                        st5.update(cx, |s, cx| s.save_settings_patch(json!({ "general": { "autoDownloadUpdates": !auto_dl_upd } }), cx));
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
                    .when(app_log_en || conn_log_en, |col| {
                        col.child(
                            div().flex().justify_end().child(inline_save_btn(
                                &p,
                                "save-log-limits",
                                cx.t("common", "save"),
                                cx.listener(move |this, _, window, cx| {
                                    let mb_lbl = cx.t("networksettings", "logMaxSizeMb");
                                    let arch_lbl = cx.t("networksettings", "logArchives");
                                    let days_lbl = cx.t("networksettings", "logRetentionDays");
                                    let mut gen_patch = serde_json::Map::new();
                                    let app_vals = if app_log_en {
                                        let Some(amb) = parse_u64_field(
                                            &this.app_log_mb_input,
                                            1,
                                            500,
                                            &mb_lbl,
                                            &this.state,
                                            cx,
                                        ) else {
                                            return;
                                        };
                                        let Some(aar) = parse_u64_field(
                                            &this.app_log_arch_input,
                                            1,
                                            100,
                                            &arch_lbl,
                                            &this.state,
                                            cx,
                                        ) else {
                                            return;
                                        };
                                        let Some(ady) = parse_u64_field(
                                            &this.app_log_days_input,
                                            1,
                                            365,
                                            &days_lbl,
                                            &this.state,
                                            cx,
                                        ) else {
                                            return;
                                        };
                                        Some((amb, aar, ady))
                                    } else {
                                        None
                                    };
                                    let conn_vals = if conn_log_en {
                                        let Some(cmb) = parse_u64_field(
                                            &this.conn_log_mb_input,
                                            1,
                                            500,
                                            &mb_lbl,
                                            &this.state,
                                            cx,
                                        ) else {
                                            return;
                                        };
                                        let Some(car) = parse_u64_field(
                                            &this.conn_log_arch_input,
                                            1,
                                            100,
                                            &arch_lbl,
                                            &this.state,
                                            cx,
                                        ) else {
                                            return;
                                        };
                                        let Some(cdy) = parse_u64_field(
                                            &this.conn_log_days_input,
                                            1,
                                            365,
                                            &days_lbl,
                                            &this.state,
                                            cx,
                                        ) else {
                                            return;
                                        };
                                        Some((cmb, car, cdy))
                                    } else {
                                        None
                                    };
                                    if let Some((amb, aar, ady)) = app_vals {
                                        this.app_log_mb_input.update(cx, |i, cx| {
                                            i.set_value(amb.to_string(), window, cx)
                                        });
                                        this.app_log_arch_input.update(cx, |i, cx| {
                                            i.set_value(aar.to_string(), window, cx)
                                        });
                                        this.app_log_days_input.update(cx, |i, cx| {
                                            i.set_value(ady.to_string(), window, cx)
                                        });
                                        gen_patch.insert("appLogMaxSizeMb".into(), json!(amb));
                                        gen_patch.insert("appLogArchives".into(), json!(aar));
                                        gen_patch.insert("appLogRetentionDays".into(), json!(ady));
                                    }
                                    if let Some((cmb, car, cdy)) = conn_vals {
                                        this.conn_log_mb_input.update(cx, |i, cx| {
                                            i.set_value(cmb.to_string(), window, cx)
                                        });
                                        this.conn_log_arch_input.update(cx, |i, cx| {
                                            i.set_value(car.to_string(), window, cx)
                                        });
                                        this.conn_log_days_input.update(cx, |i, cx| {
                                            i.set_value(cdy.to_string(), window, cx)
                                        });
                                        gen_patch
                                            .insert("connectionLogMaxSizeMb".into(), json!(cmb));
                                        gen_patch
                                            .insert("connectionLogArchives".into(), json!(car));
                                        gen_patch.insert(
                                            "connectionLogRetentionDays".into(),
                                            json!(cdy),
                                        );
                                    }
                                    if !gen_patch.is_empty() {
                                        this.state.update(cx, |s, cx| {
                                            s.save_settings_with_toast(
                                                json!({ "general": Value::Object(gen_patch) }),
                                                cx,
                                            );
                                        });
                                    }
                                }),
                            )),
                        )
                    })
            },
        )
    }
}

fn generate_service_target_id(name: &str, existing: &[ServiceCheckTarget]) -> String {
    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !slug.is_empty() && !prev_dash {
            slug.push('-');
            prev_dash = true;
        }
    }
    let slug = slug.trim_matches('-').to_string();
    let base: String = if slug.is_empty() {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};
        let mut h = DefaultHasher::new();
        name.hash(&mut h);
        format!("svc-{:08x}", (h.finish() & 0xffff_ffff) as u32)
    } else {
        slug.chars().take(48).collect()
    };
    if !existing.iter().any(|t| t.id == base) {
        return base;
    }
    for n in 2..=1000 {
        let candidate = format!("{base}-{n}");
        if !existing.iter().any(|t| t.id == candidate) {
            return candidate;
        }
    }
    format!("svc-{}", uuid::Uuid::new_v4().simple())
}
