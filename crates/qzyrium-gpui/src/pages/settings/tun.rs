use super::{
    admin_elevation_banner, apply_optimistic_settings_patch, persist_capture_settings,
    subpage_footer_bar, subpage_header_with_reset, subpage_shell, SettingsPageView,
};
use crate::components::form::{
    multiline_field, parse_optional_u64_field, parse_string_list, parse_u64_field,
    setting_input_row, setting_row, setting_toggle_row, settings_select, warning_banner,
};
use crate::components::{
    content_viewport_size, page_spacing_for, render_switch_visual, surface_card,
};
use crate::i18n::ActiveI18n;
use crate::state::{AppState, NavTab};
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    div, prelude::FluentBuilder as _, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window,
};
use serde_json::json;

fn toggle_tun_option(
    s: &mut AppState,
    key: &'static str,
    default: bool,
    cx: &mut Context<AppState>,
) {
    let mut opts = s.settings["kernel"]["tun"]["options"]
        .as_object()
        .cloned()
        .unwrap_or_default();
    let next = !opts.get(key).and_then(|v| v.as_bool()).unwrap_or(default);
    opts.insert(key.into(), json!(next));
    let next_opts = serde_json::Value::Object(opts.clone());
    apply_optimistic_settings_patch(
        s,
        json!({ "kernel": { "tun": { "options": opts } } }),
        cx,
        move |settings| {
            settings["kernel"]["tun"]["options"] = next_opts;
        },
        |s, cx| s.reload_core_if_running(cx),
    );
}

impl SettingsPageView {
    pub(super) fn render_tun_subpage(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let appearance = window.appearance();
        let s = self.state.read(cx);
        let sp_en = s.sys_proxy_enabled;
        let tun_en = s.tun_enabled;
        let can_use_tun = s.can_use_tun;
        let tun_disabled = sp_en || s.busy;
        let stack = s.settings["kernel"]["tun"]["stack"]
            .as_str()
            .unwrap_or("gvisor")
            .to_string();
        let auto_route = s.settings["kernel"]["tun"]["autoRoute"]
            .as_bool()
            .unwrap_or(true);
        let strict_route = s.settings["kernel"]["tun"]["strictRoute"]
            .as_bool()
            .unwrap_or(true);
        let tun_ipv6 = s.settings["kernel"]["tun"]["ipv6"]
            .as_bool()
            .unwrap_or(false);
        let topts = s.settings["kernel"]["tun"]["options"].clone();
        let tun_auto_detect = topts["auto-detect-interface"].as_bool().unwrap_or(true);
        let tun_eim = topts["endpoint-independent-nat"].as_bool().unwrap_or(false);
        let tun_no_icmp = topts["disable-icmp-forwarding"].as_bool().unwrap_or(false);
        let tun_dirty = self.is_tun_dirty(cx);

        let st_back = self.state.clone();
        let st_tog = self.state.clone();
        let st_admin = self.state.clone();

        let (pad, _gap) = page_spacing_for(content_viewport_size(s, window).width);
        let footer = tun_dirty.then(|| {
            subpage_footer_bar(
                &p,
                pad,
                Some(cx.t("networksettings", "unsavedChangesNotice")),
                "tun-discard-btn",
                cx.t("networksettings", "discard"),
                cx.listener(|this, _, window, cx| {
                    this.sync_inputs_from_settings(window, cx);
                    cx.notify();
                }),
                "tun-save-btn",
                cx.t("networksettings", "saveChanges"),
                cx.listener(|this, _, window, cx| {
                    let Some(mtu) = parse_u64_field(
                        &this.tun_mtu_input,
                        1280,
                        65535,
                        "MTU",
                        &this.state,
                        cx,
                    ) else {
                        return;
                    };
                    let udp_lbl = cx.t("networksettings", "tunUdpTimeout");
                    let Some(udp_opt) = parse_optional_u64_field(
                        &this.tun_udp_timeout_input,
                        &udp_lbl,
                        &this.state,
                        cx,
                    ) else {
                        return;
                    };
                    let hijack = parse_string_list(&this.tun_hijack_input.read(cx).value());
                    let mut opts = this.state.read(cx).settings["kernel"]["tun"]["options"]
                        .as_object()
                        .cloned()
                        .unwrap_or_default();
                    let dev = this.tun_device_input.read(cx).value().trim().to_string();
                    if dev.is_empty() {
                        opts.remove("device");
                    } else {
                        opts.insert("device".into(), json!(dev));
                    }
                    match udp_opt {
                        Some(v) => {
                            opts.insert("udp-timeout".into(), json!(v));
                        }
                        None => {
                            opts.remove("udp-timeout");
                        }
                    }
                    let ra = parse_string_list(&this.tun_route_addr_input.read(cx).value());
                    if ra.is_empty() {
                        opts.remove("route-address");
                    } else {
                        opts.insert("route-address".into(), json!(ra));
                    }
                    let rx = parse_string_list(&this.tun_route_excl_input.read(cx).value());
                    if rx.is_empty() {
                        opts.remove("route-exclude-address");
                    } else {
                        opts.insert("route-exclude-address".into(), json!(rx));
                    }
                    this.tun_mtu_input
                        .update(cx, |i, cx| i.set_value(mtu.to_string(), window, cx));
                    this.tun_device_input
                        .update(cx, |i, cx| i.set_value(dev, window, cx));
                    this.tun_udp_timeout_input.update(cx, |i, cx| {
                        i.set_value(
                            udp_opt.map(|v| v.to_string()).unwrap_or_default(),
                            window,
                            cx,
                        )
                    });
                    this.state.update(cx, |s, cx| {
                        let patch = json!({
                            "kernel": { "tun": { "mtu": mtu, "dnsHijack": hijack, "options": opts } }
                        });
                        apply_optimistic_settings_patch(
                            s,
                            patch,
                            cx,
                            move |settings| {
                                settings["kernel"]["tun"]["mtu"] = json!(mtu);
                                settings["kernel"]["tun"]["dnsHijack"] = json!(hijack);
                                settings["kernel"]["tun"]["options"] =
                                    serde_json::Value::Object(opts);
                            },
                            |s, cx| s.reload_after_save(true, cx),
                        );
                    });
                }),
            )
        });
        subpage_shell(
            "tun-sub-scroll",
            pad,
            |body| {
                body.child(subpage_header_with_reset(
                    &p,
                    cx.t("networksettings", "tUNInterface"),
                    "tun-reset-btn",
                    cx.t("networksettings", "resetSection"),
                    self.subpage_reset_confirm == Some("tun"),
                    cx.t("networksettings", "cancel"),
                    cx.listener(|this, _, _, cx| {
                        this.subpage_reset_confirm = Some("tun");
                        cx.notify();
                    }),
                    cx.listener(|this, _, _, cx| {
                        this.subpage_reset_confirm = None;
                        cx.notify();
                    }),
                    cx.listener(move |this, _, _, cx| {
                        this.subpage_reset_confirm = None;
                        let def_tun = qzyrium_core::settings::default_app_config_json()["kernel"]
                            ["tun"]
                            .clone();
                        this.reset_settings_section(
                            json!({ "kernel": { "tun": def_tun } }),
                            appearance,
                            cx,
                            |s, cx| {
                                s.reload_core_if_running(cx);
                            },
                        );
                    }),
                    cx.t("networksettings", "backToSettings"),
                    move |cx| {
                        st_back.update(cx, |s, cx| s.set_tab(NavTab::Settings, cx));
                    },
                ))
                .when(!can_use_tun, |col| {
                    col.child(admin_elevation_banner(&p, st_admin, "tun-admin-btn", cx))
                })
                .child(
                    surface_card(&p, 18.0, 14.0)
                        .when(sp_en, |card| {
                            card.child(warning_banner(
                                &p,
                                cx.t("networksettings", "tunDisabledDueToSysProxy"),
                            ))
                        })
                        .child(setting_row(
                            &p,
                            cx.t("networksettings", "enableTUN"),
                            cx.t(
                                "networksettings",
                                "capturesTrafficFromApplicationsThatDoNotUseTheSystemProxy",
                            ),
                            div()
                                .id("tun-en-tog")
                                .when(tun_disabled, |el| el.opacity(0.5))
                                .when(!tun_disabled, |el| {
                                    el.cursor_pointer().on_click(move |_, _, cx| {
                                        st_tog.update(cx, |s, cx| {
                                            s.set_connection_routing(
                                                if tun_en { "off" } else { "tun" },
                                                cx,
                                            );
                                        });
                                    })
                                })
                                .child(render_switch_visual(tun_en, &p)),
                        ))
                        .child(setting_row(
                            &p,
                            cx.t("networksettings", "networkStack"),
                            cx.t(
                                "networksettings",
                                "chooseHowTheVirtualInterfaceHandlesPackets",
                            ),
                            settings_select(
                                "tun-stack",
                                stack,
                                vec![
                                    ("system", cx.t("networksettings", "system")),
                                    ("gvisor", "gVisor".into()),
                                    ("mixed", cx.t("networksettings", "mixed")),
                                ],
                                {
                                    let state = self.state.clone();
                                    move |stack, cx| {
                                        state.update(cx, |s, cx| {
                                            persist_capture_settings(
                                                s,
                                                json!({"kernel":{"tun":{"stack":stack}}}),
                                                cx,
                                            )
                                        })
                                    }
                                },
                            ),
                        ))
                        .child(self.kernel_toggle_row(
                            &p,
                            "tun-ar",
                            "tun.autoRoute",
                            cx.t("networksettings", "automaticRouting"),
                            cx.t("networksettings", "createRoutesForTheVirtualInterface"),
                            auto_route,
                        ))
                        .child(self.kernel_toggle_row(
                            &p,
                            "tun-sr",
                            "tun.strictRoute",
                            cx.t("networksettings", "strictRouting"),
                            cx.t(
                                "networksettings",
                                "restrictTrafficThatCouldBypassTheVirtualInterface",
                            ),
                            strict_route,
                        ))
                        .child(self.kernel_toggle_row(
                            &p,
                            "tun-v6",
                            "tun.ipv6",
                            cx.t("networksettings", "tunIpv6Routing"),
                            cx.t("networksettings", "tunIpv6RoutingDescription"),
                            tun_ipv6,
                        ))
                        .child(setting_input_row(
                            &p,
                            "MTU".into(),
                            String::new(),
                            &self.tun_mtu_input,
                            220.0,
                        ))
                        .child(multiline_field(
                            &p,
                            cx.t("networksettings", "dNSHijackDestinations"),
                            cx.t("networksettings", "oneEntryPerLineForExampleAny53"),
                            &self.tun_hijack_input,
                            3,
                        ))
                        // Collapsible Advanced TUN (kernel.tun.options)
                        .child(self.render_advanced_box(
                            "adv_tun",
                            cx.t("networksettings", "advancedTun"),
                            cx,
                            |box_body| {
                                let tun_opt_toggle =
                                    |id: &'static str,
                                     title: String,
                                     key: &'static str,
                                     def: bool,
                                     on: bool| {
                                        let st = self.state.clone();
                                        setting_toggle_row(
                                            &p,
                                            id,
                                            title,
                                            String::new(),
                                            on,
                                            move |cx| {
                                                st.update(cx, |s, cx| {
                                                    toggle_tun_option(s, key, def, cx)
                                                });
                                            },
                                        )
                                    };
                                box_body
                                    .child(tun_opt_toggle(
                                        "tun-opt-ad",
                                        cx.t("networksettings", "tunAutoDetectInterface"),
                                        "auto-detect-interface",
                                        true,
                                        tun_auto_detect,
                                    ))
                                    .child(tun_opt_toggle(
                                        "tun-opt-eim",
                                        cx.t("networksettings", "tunEndpointIndependentNat"),
                                        "endpoint-independent-nat",
                                        false,
                                        tun_eim,
                                    ))
                                    .child(tun_opt_toggle(
                                        "tun-opt-icmp",
                                        cx.t("networksettings", "tunDisableIcmpForwarding"),
                                        "disable-icmp-forwarding",
                                        false,
                                        tun_no_icmp,
                                    ))
                                    .child(setting_input_row(
                                        &p,
                                        cx.t("networksettings", "tunDevice"),
                                        String::new(),
                                        &self.tun_device_input,
                                        220.0,
                                    ))
                                    .child(setting_input_row(
                                        &p,
                                        cx.t("networksettings", "tunUdpTimeout"),
                                        String::new(),
                                        &self.tun_udp_timeout_input,
                                        220.0,
                                    ))
                                    .child(multiline_field(
                                        &p,
                                        cx.t("networksettings", "tunRouteAddress"),
                                        cx.t("networksettings", "onePerLine"),
                                        &self.tun_route_addr_input,
                                        3,
                                    ))
                                    .child(multiline_field(
                                        &p,
                                        cx.t("networksettings", "tunRouteExcludeAddress"),
                                        cx.t("networksettings", "onePerLine"),
                                        &self.tun_route_excl_input,
                                        3,
                                    ))
                            },
                        )),
                )
            },
            footer,
        )
    }
}
