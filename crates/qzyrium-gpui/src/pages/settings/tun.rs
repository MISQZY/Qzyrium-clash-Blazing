use super::{
    SettingsPageView, admin_elevation_banner, parse_u64_field, persist_capture_settings,
    subpage_footer_bar, subpage_header_with_reset, subpage_shell,
};
use crate::components::form::{
    join_json_string_list, multiline_field, parse_string_list, setting_input_row, setting_row,
    settings_select, toggle_pill, warning_banner,
};
use crate::components::{page_spacing, render_switch_visual, surface_card};
use crate::i18n::ActiveI18n;
use crate::state::{NavTab, ToastKind};
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    App, Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement,
    Styled, Window, div, prelude::FluentBuilder as _,
};
use serde_json::json;

impl SettingsPageView {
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

    pub(super) fn render_tun_subpage(&mut self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let appearance = window.appearance();
        let s = self.state.read(cx);
        let sp_en = s.sys_proxy_enabled;
        let tun_en = s.tun_enabled;
        let can_use_tun = s.can_use_tun;
        let tun_disabled = sp_en || s.busy;
        let stack = s.settings["kernel"]["tun"]["stack"].as_str().unwrap_or("gvisor").to_string();
        let auto_route = s.settings["kernel"]["tun"]["autoRoute"].as_bool().unwrap_or(true);
        let strict_route = s.settings["kernel"]["tun"]["strictRoute"].as_bool().unwrap_or(true);
        let tun_ipv6 = s.settings["kernel"]["tun"]["ipv6"].as_bool().unwrap_or(false);
        let topts = s.settings["kernel"]["tun"]["options"].clone();
        let tun_auto_detect = topts["auto-detect-interface"].as_bool().unwrap_or(true);
        let tun_eim = topts["endpoint-independent-nat"].as_bool().unwrap_or(false);
        let tun_no_icmp = topts["disable-icmp-forwarding"].as_bool().unwrap_or(false);
        let tun_dirty = self.is_tun_dirty(cx);

        let st_back = self.state.clone();
        let st_tog = self.state.clone();
        let st_admin = self.state.clone();
        let st_ar = self.state.clone();
        let st_sr = self.state.clone();
        let st_v6 = self.state.clone();
        let st_ad = self.state.clone();
        let st_eim = self.state.clone();
        let st_icmp = self.state.clone();

        let (pad, _gap) = page_spacing(window);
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
                    let udp_to = this.tun_udp_timeout_input.read(cx).value().trim().to_string();
                    let udp_opt = if udp_to.is_empty() {
                        None
                    } else if let Ok(v) = udp_to.parse::<u64>() {
                        Some(v)
                    } else {
                        let field = cx.t("networksettings", "tunUdpTimeout");
                        let msg = cx.t_args(
                            "networksettings",
                            "invalidNumericOption",
                            &[("field", &field)],
                        );
                        this.state
                            .update(cx, |s, cx| s.push_toast(msg, ToastKind::Error, cx));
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
                        let prev_tun = s.settings["kernel"]["tun"].clone();
                        s.settings["kernel"]["tun"]["mtu"] = json!(mtu);
                        s.settings["kernel"]["tun"]["dnsHijack"] = json!(hijack);
                        s.settings["kernel"]["tun"]["options"] =
                            serde_json::Value::Object(opts.clone());
                        cx.notify();
                        s.save_settings_patch_then(
                            json!({ "kernel": { "tun": { "mtu": mtu, "dnsHijack": hijack, "options": opts } } }),
                            cx,
                            move |saved, s, cx| {
                                if saved {
                                    s.reload_after_save(true, cx);
                                } else {
                                    s.settings["kernel"]["tun"] = prev_tun;
                                    s.settings_snapshot_gen =
                                        s.settings_snapshot_gen.wrapping_add(1);
                                }
                            },
                        );
                    });
                }),
            )
        });
        subpage_shell(
            "tun-sub-scroll",
            window,
            |body| {
                body
            .child(subpage_header_with_reset(
                &p,
                cx.t("networksettings", "tUNInterface"),
                "tun-reset-btn",
                cx.t("networksettings", "resetSection"),
                cx.listener(move |this, _, _, cx| {
                    let def_tun = qzyrium_core::settings::default_app_config_json()["kernel"]["tun"].clone();
                    this.reset_settings_section(json!({ "kernel": { "tun": def_tun } }), appearance, cx, |s, cx| {
                        s.reload_core_if_running(cx);
                    });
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
                        card.child(warning_banner(&p, cx.t("networksettings", "tunDisabledDueToSysProxy")))
                    })
                    .child(setting_row(
                        &p,
                        cx.t("networksettings", "enableTUN"),
                        cx.t("networksettings", "capturesTrafficFromApplicationsThatDoNotUseTheSystemProxy"),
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
                    .child(setting_input_row(&p, "MTU".into(), String::new(), &self.tun_mtu_input, 220.0))
                    .child(multiline_field(&p, cx.t("networksettings", "dNSHijackDestinations"),
                        cx.t("networksettings", "oneEntryPerLineForExampleAny53"), &self.tun_hijack_input, 3))
                    // Collapsible Advanced TUN (kernel.tun.options)
                    .child(self.render_advanced_box(
                        "adv_tun",
                        cx.t("networksettings", "advancedTun"),
                        cx,
                        |box_body| {
                            box_body
                                .child(setting_row(&p, cx.t("networksettings", "tunAutoDetectInterface"), String::new(), toggle_pill(&p, "tun-opt-ad", tun_auto_detect, move |cx| {
                                    st_ad.update(cx, |s, cx| {
                                        let prev_opts = s.settings["kernel"]["tun"]["options"].clone();
                                        let mut opts = prev_opts
                                            .as_object()
                                            .cloned()
                                            .unwrap_or_default();
                                        let next = !opts
                                            .get("auto-detect-interface")
                                            .and_then(|v| v.as_bool())
                                            .unwrap_or(true);
                                        opts.insert("auto-detect-interface".into(), json!(next));
                                        s.settings["kernel"]["tun"]["options"] =
                                            serde_json::Value::Object(opts.clone());
                                        cx.notify();
                                        s.save_settings_patch_then(
                                            json!({ "kernel": { "tun": { "options": opts } } }),
                                            cx,
                                            move |saved, s, cx| {
                                                if saved {
                                                    s.reload_core_if_running(cx);
                                                } else {
                                                    s.settings["kernel"]["tun"]["options"] = prev_opts;
                                                    s.settings_snapshot_gen =
                                                        s.settings_snapshot_gen.wrapping_add(1);
                                                }
                                            },
                                        );
                                    });
                                })))
                                .child(setting_row(&p, cx.t("networksettings", "tunEndpointIndependentNat"), String::new(), toggle_pill(&p, "tun-opt-eim", tun_eim, move |cx| {
                                    st_eim.update(cx, |s, cx| {
                                        let prev_opts = s.settings["kernel"]["tun"]["options"].clone();
                                        let mut opts = prev_opts
                                            .as_object()
                                            .cloned()
                                            .unwrap_or_default();
                                        let next = !opts
                                            .get("endpoint-independent-nat")
                                            .and_then(|v| v.as_bool())
                                            .unwrap_or(false);
                                        opts.insert("endpoint-independent-nat".into(), json!(next));
                                        s.settings["kernel"]["tun"]["options"] =
                                            serde_json::Value::Object(opts.clone());
                                        cx.notify();
                                        s.save_settings_patch_then(
                                            json!({ "kernel": { "tun": { "options": opts } } }),
                                            cx,
                                            move |saved, s, cx| {
                                                if saved {
                                                    s.reload_core_if_running(cx);
                                                } else {
                                                    s.settings["kernel"]["tun"]["options"] = prev_opts;
                                                    s.settings_snapshot_gen =
                                                        s.settings_snapshot_gen.wrapping_add(1);
                                                }
                                            },
                                        );
                                    });
                                })))
                                .child(setting_row(&p, cx.t("networksettings", "tunDisableIcmpForwarding"), String::new(), toggle_pill(&p, "tun-opt-icmp", tun_no_icmp, move |cx| {
                                    st_icmp.update(cx, |s, cx| {
                                        let prev_opts = s.settings["kernel"]["tun"]["options"].clone();
                                        let mut opts = prev_opts
                                            .as_object()
                                            .cloned()
                                            .unwrap_or_default();
                                        let next = !opts
                                            .get("disable-icmp-forwarding")
                                            .and_then(|v| v.as_bool())
                                            .unwrap_or(false);
                                        opts.insert("disable-icmp-forwarding".into(), json!(next));
                                        s.settings["kernel"]["tun"]["options"] =
                                            serde_json::Value::Object(opts.clone());
                                        cx.notify();
                                        s.save_settings_patch_then(
                                            json!({ "kernel": { "tun": { "options": opts } } }),
                                            cx,
                                            move |saved, s, cx| {
                                                if saved {
                                                    s.reload_core_if_running(cx);
                                                } else {
                                                    s.settings["kernel"]["tun"]["options"] = prev_opts;
                                                    s.settings_snapshot_gen =
                                                        s.settings_snapshot_gen.wrapping_add(1);
                                                }
                                            },
                                        );
                                    });
                                })))
                                .child(setting_input_row(&p, cx.t("networksettings", "tunDevice"), String::new(), &self.tun_device_input, 220.0))
                                .child(setting_input_row(&p, cx.t("networksettings", "tunUdpTimeout"), String::new(), &self.tun_udp_timeout_input, 220.0))
                                .child(multiline_field(&p, cx.t("networksettings", "tunRouteAddress"), cx.t("networksettings", "onePerLine"), &self.tun_route_addr_input, 3))
                                .child(multiline_field(&p, cx.t("networksettings", "tunRouteExcludeAddress"), cx.t("networksettings", "onePerLine"), &self.tun_route_excl_input, 3))
                        },
                    )),
            )
            },
            footer,
        )
    }
}
