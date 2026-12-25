use super::inputs::GeneralU64Field;
use super::{inline_save_btn, SettingsPageView};
use crate::components::form::{setting_input_row, setting_toggle_row, settings_input};
use crate::components::lucide_icon;
use crate::i18n::ActiveI18n;
use crate::state::ToastKind;
use crate::theme::{ActiveQzyriumPalette, QzyriumPalette};
use gpui::{
    div, prelude::FluentBuilder as _, px, App, Context, Div, Entity, InteractiveElement,
    IntoElement, ParentElement, StatefulInteractiveElement, Styled,
};
use gpui_component::input::InputState;
use gpui_component::StyledExt;
use qzyrium_core::service_check::{default_service_check_targets, validate_service_check_targets};
use qzyrium_core::ServiceCheckTarget;
use serde_json::json;

const LOG_LIMIT_SPECS: [(&str, u64, u64); 3] = [
    ("logMaxSizeMb", 1, 500),
    ("logArchives", 1, 100),
    ("logRetentionDays", 1, 365),
];

#[derive(Clone, Copy)]
struct LogLimitGroup {
    toggle_id: &'static str,
    enabled_key: &'static str,
    desc_key: &'static str,
    json_keys: [&'static str; 3],
    enabled: bool,
    inputs: fn(&SettingsPageView) -> [&Entity<InputState>; 3],
}

impl LogLimitGroup {
    fn render_fields(&self, page: &SettingsPageView, p: &QzyriumPalette, cx: &App) -> Div {
        let mut col = div()
            .pl(px(12.0))
            .border_l_2()
            .border_color(p.border.opacity(0.6))
            .flex()
            .flex_col();
        for (input, (label_key, _, _)) in (self.inputs)(page).into_iter().zip(LOG_LIMIT_SPECS) {
            col = col.child(setting_input_row(
                p,
                cx.t("networksettings", label_key),
                String::new(),
                input,
                220.0,
            ));
        }
        col
    }

    fn collect_fields<'a>(&self, page: &'a SettingsPageView, out: &mut Vec<GeneralU64Field<'a>>) {
        if !self.enabled {
            return;
        }
        for ((input, json_key), (label_key, min, max)) in (self.inputs)(page)
            .into_iter()
            .zip(self.json_keys)
            .zip(LOG_LIMIT_SPECS)
        {
            out.push((input, json_key, label_key, min, max));
        }
    }
}

impl SettingsPageView {
    pub(super) fn render_connection_group(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let (only_vpn, auto_close_conn, reconnect_sleep, auto_restart) = {
            let s = self.state.read(cx);
            let g = &s.settings["general"];
            (
                s.only_vpn_traffic,
                g["autoCloseConnection"].as_bool().unwrap_or(false),
                g["reconnectAfterSleep"].as_bool().unwrap_or(false),
                g["autoRestartCore"].as_bool().unwrap_or(false),
            )
        };

        self.render_group_card(
            "connection",
            cx.t("networksettings", "connectionGroup"),
            cx,
            |this, cx| {
                let st_ovpn = this.state.clone();
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(setting_toggle_row(
                        &p,
                        "set-ovpn",
                        cx.t("networksettings", "onlyVpnTraffic"),
                        cx.t("networksettings", "onlyVpnTrafficDescription"),
                        only_vpn,
                        move |cx| {
                            st_ovpn.update(cx, |s, cx| {
                                s.only_vpn_traffic = !only_vpn;
                                s.save_settings_patch(
                                    json!({ "general": { "onlyVpnTraffic": !only_vpn } }),
                                    cx,
                                );
                                cx.notify();
                            });
                        },
                    ))
                    .child(this.general_toggle_row(
                        &p,
                        "set-acc",
                        "autoCloseConnection",
                        cx.t("networksettings", "autoCloseConnection"),
                        cx.t("networksettings", "autoCloseConnectionDescription"),
                        auto_close_conn,
                    ))
                    .child(this.general_toggle_row(
                        &p,
                        "set-ras",
                        "reconnectAfterSleep",
                        cx.t("networksettings", "reconnectAfterSleep"),
                        cx.t("networksettings", "reconnectAfterSleepDescription"),
                        reconnect_sleep,
                    ))
                    .child(this.general_toggle_row(
                        &p,
                        "set-arc",
                        "autoRestartCore",
                        cx.t("networksettings", "autoRestartCore"),
                        cx.t("networksettings", "autoRestartCoreDescription"),
                        auto_restart,
                    ))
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
                        div()
                            .flex()
                            .justify_end()
                            .pt(px(2.0))
                            .child(inline_save_btn(
                                &p,
                                "save-conn-nums",
                                cx.t("common", "save"),
                                cx.listener(|this, _, window, cx| {
                                    this.save_general_u64_fields(
                                        &[
                                            (
                                                &this.resume_delay_input,
                                                "resumeDelaySeconds",
                                                "resumeDelaySeconds",
                                                0,
                                                30,
                                            ),
                                            (
                                                &this.restart_delay_input,
                                                "coreRestartDelaySeconds",
                                                "coreRestartDelaySeconds",
                                                1,
                                                60,
                                            ),
                                            (
                                                &this.restart_max_input,
                                                "coreRestartMaxAttempts",
                                                "coreRestartMaxAttempts",
                                                1,
                                                10,
                                            ),
                                        ],
                                        window,
                                        cx,
                                    );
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
            cx,
            |this, cx| {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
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
                        div()
                            .flex()
                            .justify_end()
                            .pt(px(6.0))
                            .child(inline_save_btn(
                                &p,
                                "save-latency-ua",
                                cx.t("common", "save"),
                                cx.listener(|this, _, window, cx| {
                                    let ua = this.ua_input.read(cx).value().trim().to_string();
                                    let url =
                                        this.delay_url_input.read(cx).value().trim().to_string();
                                    let to_raw = this
                                        .delay_timeout_input
                                        .read(cx)
                                        .value()
                                        .trim()
                                        .to_string();
                                    let Ok(to_parsed) = to_raw.parse::<u64>() else {
                                        this.state.update(cx, |s, cx| {
                                            s.push_toast(
                                                cx.t("networksettings", "delayTestTimeoutInvalid"),
                                                ToastKind::Error,
                                                cx,
                                            );
                                        });
                                        return;
                                    };
                                    let conc_raw =
                                        this.delay_conc_input.read(cx).value().trim().to_string();
                                    let Ok(conc_parsed) = conc_raw.parse::<u64>() else {
                                        this.state.update(cx, |s, cx| {
                                            s.push_toast(
                                                cx.t(
                                                    "networksettings",
                                                    "delayTestConcurrencyInvalid",
                                                ),
                                                ToastKind::Error,
                                                cx,
                                            );
                                        });
                                        return;
                                    };
                                    let to = to_parsed.clamp(500, 30000);
                                    let conc = conc_parsed.clamp(1, 32);
                                    this.delay_timeout_input.update(cx, |i, cx| {
                                        i.set_value(to.to_string(), window, cx)
                                    });
                                    this.delay_conc_input.update(cx, |i, cx| {
                                        i.set_value(conc.to_string(), window, cx)
                                    });
                                    this.state.update(cx, |s, cx| {
                                        s.save_settings_with_toast(
                                            json!({
                                                "general": {
                                                    "userAgent": ua,
                                                    "delayTestUrl": url,
                                                    "delayTestTimeout": to,
                                                    "delayTestConcurrency": conc
                                                }
                                            }),
                                            cx,
                                        );
                                    });
                                }),
                            )),
                    )
            },
        )
    }

    pub(super) fn render_service_checks_group(
        &mut self,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let svc_targets: Vec<ServiceCheckTarget> =
            self.state.read(cx).cached_service_check_targets.clone();

        self.render_group_card(
            "service_checks",
            cx.t("networksettings", "serviceChecksGroup"),
            cx,
            |this, cx| {
                let st_reset = this.state.clone();
                let mono = crate::theme::mono_font(cx);
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .children(svc_targets.iter().enumerate().map(|(idx, t)| {
                        let target_id = t.id.clone();
                        let st_rm = this.state.clone();
                        let rm_hover = p.destructive.opacity(0.14);
                        div()
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded(px(10.0))
                            .bg(crate::components::tonal_well_bg(&p))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .overflow_hidden()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .max_w(px(160.0))
                                            .truncate()
                                            .text_xs()
                                            .font_medium()
                                            .text_color(p.foreground)
                                            .child(crate::components::flag_text(&t.name)),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w(px(0.0))
                                            .truncate()
                                            .text_size(px(10.5))
                                            .font_family(mono.clone())
                                            .text_color(p.muted_foreground)
                                            .child(t.url.clone()),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .max_w(px(100.0))
                                            .truncate()
                                            .px(px(6.0))
                                            .py(px(2.0))
                                            .rounded(px(4.0))
                                            .bg(p.muted)
                                            .text_size(px(10.0))
                                            .font_family(mono.clone())
                                            .text_color(p.primary)
                                            .child(t.expected.clone()),
                                    )
                                    .child(
                                        div()
                                            .id(("rm-svc", idx))
                                            .p(px(4.0))
                                            .rounded(px(4.0))
                                            .cursor_pointer()
                                            .hover(move |st| st.bg(rm_hover))
                                            .on_click(move |_, _, cx| {
                                                let remove_id = target_id.clone();
                                                st_rm.update(cx, |s, cx| {
                                                    let prev_list = s.cached_service_check_targets.clone();
                                                    let next_list: Vec<ServiceCheckTarget> = prev_list
                                                        .iter()
                                                        .filter(|item| item.id != remove_id)
                                                        .cloned()
                                                        .collect();
                                                    if next_list.len() == prev_list.len() {
                                                        return;
                                                    }
                                                    s.cached_service_check_targets = next_list.clone();
                                                    cx.notify();
                                                    s.save_settings_patch_then(
                                                        json!({ "general": { "serviceCheckTargets": next_list } }),
                                                        cx,
                                                        move |saved, s, cx| {
                                                            if !saved {
                                                                s.refresh_service_check_targets();
                                                                cx.notify();
                                                            }
                                                        },
                                                    );
                                                });
                                            })
                                            .child(lucide_icon("trash", px(13.0), p.destructive)),
                                    ),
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
                                    let win_handle = window.window_handle();
                                    let page_weak = cx.weak_entity();
                                    this.state.update(cx, |s, cx| {
                                        let mut list = s.cached_service_check_targets.clone();
                                        let id = generate_service_target_id(&name, &list);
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
                                            s.push_toast(e.to_string(), ToastKind::Error, cx);
                                            return;
                                        }
                                        s.cached_service_check_targets = list.clone();
                                        cx.notify();
                                        s.save_settings_patch_then(
                                            json!({ "general": { "serviceCheckTargets": list } }),
                                            cx,
                                            move |saved, s, cx| {
                                                if !saved {
                                                    s.refresh_service_check_targets();
                                                    cx.notify();
                                                    return;
                                                }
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
                                    .flex_shrink_0()
                                    .whitespace_nowrap()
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

    pub(super) fn render_updates_group(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let (auto_check_upd, auto_dl_upd) = {
            let g = &self.state.read(cx).settings["general"];
            (
                g["autoCheckUpdates"].as_bool().unwrap_or(true),
                g["autoDownloadUpdates"].as_bool().unwrap_or(true),
            )
        };

        self.render_group_card(
            "updates",
            cx.t("networksettings", "updatesGroup"),
            cx,
            |this, cx| {
                div()
                    .flex()
                    .flex_col()
                    .child(this.general_toggle_row(
                        &p,
                        "set-acu",
                        "autoCheckUpdates",
                        cx.t("networksettings", "autoCheckUpdates"),
                        cx.t("networksettings", "autoCheckUpdatesDescription"),
                        auto_check_upd,
                    ))
                    .child(this.general_toggle_row(
                        &p,
                        "set-adu",
                        "autoDownloadUpdates",
                        cx.t("networksettings", "autoDownloadUpdates"),
                        cx.t("networksettings", "autoDownloadUpdatesDescription"),
                        auto_dl_upd,
                    ))
            },
        )
    }

    pub(super) fn render_log_storage_group(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let (app_log_enabled, conn_log_enabled) = {
            let g = &self.state.read(cx).settings["general"];
            (
                g["appLogEnabled"].as_bool().unwrap_or(true),
                g["connectionLogEnabled"].as_bool().unwrap_or(true),
            )
        };
        let groups = [
            LogLimitGroup {
                toggle_id: "set-ale",
                enabled_key: "appLogEnabled",
                desc_key: "appLogEnabledDescription",
                json_keys: ["appLogMaxSizeMb", "appLogArchives", "appLogRetentionDays"],
                enabled: app_log_enabled,
                inputs: |v| {
                    [
                        &v.app_log_mb_input,
                        &v.app_log_arch_input,
                        &v.app_log_days_input,
                    ]
                },
            },
            LogLimitGroup {
                toggle_id: "set-cle",
                enabled_key: "connectionLogEnabled",
                desc_key: "connectionLogEnabledDescription",
                json_keys: [
                    "connectionLogMaxSizeMb",
                    "connectionLogArchives",
                    "connectionLogRetentionDays",
                ],
                enabled: conn_log_enabled,
                inputs: |v| {
                    [
                        &v.conn_log_mb_input,
                        &v.conn_log_arch_input,
                        &v.conn_log_days_input,
                    ]
                },
            },
        ];
        let any_enabled = groups.iter().any(|g| g.enabled);

        self.render_group_card(
            "logStorage",
            cx.t("networksettings", "logStorageGroup"),
            cx,
            |this, cx| {
                let mut col = div().flex().flex_col().gap(px(8.0));
                for group in &groups {
                    col = col
                        .child(this.general_toggle_row(
                            &p,
                            group.toggle_id,
                            group.enabled_key,
                            cx.t("networksettings", group.enabled_key),
                            cx.t("networksettings", group.desc_key),
                            group.enabled,
                        ))
                        .when(group.enabled, |col| {
                            col.child(group.render_fields(this, &p, cx))
                        });
                }
                col.when(any_enabled, |col| {
                    let groups_save = groups;
                    col.child(div().flex().justify_end().child(inline_save_btn(
                        &p,
                        "save-log-limits",
                        cx.t("common", "save"),
                        cx.listener(move |this, _, window, cx| {
                            let mut fields = Vec::with_capacity(6);
                            for group in &groups_save {
                                group.collect_fields(this, &mut fields);
                            }
                            this.save_general_u64_fields(&fields, window, cx);
                        }),
                    )))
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
