use super::{SettingsPageView, persist_capture_settings, subpage_header};
use crate::components::form::{
    field_block, multiline_field, setting_row, settings_select, toggle_pill,
};
use crate::components::{lucide_icon, page_spacing, render_switch_visual};
use crate::i18n::ActiveI18n;
use crate::state::{NavTab, ToastKind};
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    Window, div, prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use gpui_component::scroll::ScrollableElement as _;
use serde_json::json;

impl SettingsPageView {
    pub(super) fn render_tun_subpage(&mut self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let appearance = window.appearance();
        let s = self.state.read(cx);
        let sp_en = s.sys_proxy_enabled;
        let tun_en = s.tun_enabled;
        let is_elevated = s.is_elevated;
        let tun_disabled = sp_en || s.busy;
        let stack = s.settings["kernel"]["tun"]["stack"].as_str().unwrap_or("gvisor").to_string();
        let auto_route = s.settings["kernel"]["tun"]["autoRoute"].as_bool().unwrap_or(true);
        let strict_route = s.settings["kernel"]["tun"]["strictRoute"].as_bool().unwrap_or(true);
        let tun_ipv6 = s.settings["kernel"]["tun"]["ipv6"].as_bool().unwrap_or(false);
        let topts = s.settings["kernel"]["tun"]["options"].clone();
        let tun_auto_detect = topts["auto-detect-interface"].as_bool().unwrap_or(true);
        let tun_eim = topts["endpoint-independent-nat"].as_bool().unwrap_or(false);
        let tun_no_icmp = topts["disable-icmp-forwarding"].as_bool().unwrap_or(false);
        let adv_tun_open = self.expanded_groups.contains("adv_tun");

        let st_back = self.state.clone();
        let st_tog = self.state.clone();
        let st_admin = self.state.clone();
        let st_ar = self.state.clone();
        let st_sr = self.state.clone();
        let st_v6 = self.state.clone();
        let st_ad = self.state.clone();
        let st_eim = self.state.clone();
        let st_icmp = self.state.clone();
        let topts_ad = topts.clone();
        let topts_eim = topts.clone();
        let topts_icmp = topts.clone();

        let (pad, _gap) = page_spacing(window);
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("tun-sub-scroll")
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
                                .text_color(p.warning_foreground)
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
                    .child(setting_row(
                        &p,
                        cx.t("networksettings", "enableTUN"),
                        if sp_en {
                            cx.t("networksettings", "tunDisabledDueToSysProxy")
                        } else {
                            cx.t("networksettings", "capturesTrafficFromApplicationsThatDoNotUseTheSystemProxy")
                        },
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
                    .child(field_block(&p, "MTU".into(), &self.tun_mtu_input))
                    .child(multiline_field(&p, cx.t("networksettings", "dNSHijackDestinations"),
                        cx.t("networksettings", "oneEntryPerLineForExampleAny53"), &self.tun_hijack_input, 3))
                    // Collapsible Advanced TUN (kernel.tun.options)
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
                                    .id("toggle-adv-tun")
                                    .px(px(12.0))
                                    .py(px(10.0))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if !this.expanded_groups.remove("adv_tun") {
                                            this.expanded_groups.insert("adv_tun");
                                        }
                                        cx.notify();
                                    }))
                                    .child(div().text_xs().font_semibold().text_color(p.foreground).child(cx.t("networksettings", "advancedTun")))
                                    .child(lucide_icon(if adv_tun_open { "chevron-down" } else { "chevron-right" }, px(14.0), p.muted_foreground)),
                            )
                            .when(adv_tun_open, |box_el| {
                                box_el.child(
                                    div()
                                        .px(px(12.0))
                                        .pb(px(12.0))
                                        .flex()
                                        .flex_col()
                                        .gap(px(10.0))
                                        .child(setting_row(&p, cx.t("networksettings", "tunAutoDetectInterface"), String::new(), toggle_pill(&p, "tun-opt-ad", tun_auto_detect, move |cx| {
                                            let mut opts = topts_ad.as_object().cloned().unwrap_or_default();
                                            opts.insert("auto-detect-interface".into(), json!(!tun_auto_detect));
                                            st_ad.update(cx, |s, cx| persist_capture_settings(s, json!({ "kernel": { "tun": { "options": opts } } }), cx));
                                        })))
                                        .child(setting_row(&p, cx.t("networksettings", "tunEndpointIndependentNat"), String::new(), toggle_pill(&p, "tun-opt-eim", tun_eim, move |cx| {
                                            let mut opts = topts_eim.as_object().cloned().unwrap_or_default();
                                            opts.insert("endpoint-independent-nat".into(), json!(!tun_eim));
                                            st_eim.update(cx, |s, cx| persist_capture_settings(s, json!({ "kernel": { "tun": { "options": opts } } }), cx));
                                        })))
                                        .child(setting_row(&p, cx.t("networksettings", "tunDisableIcmpForwarding"), String::new(), toggle_pill(&p, "tun-opt-icmp", tun_no_icmp, move |cx| {
                                            let mut opts = topts_icmp.as_object().cloned().unwrap_or_default();
                                            opts.insert("disable-icmp-forwarding".into(), json!(!tun_no_icmp));
                                            st_icmp.update(cx, |s, cx| persist_capture_settings(s, json!({ "kernel": { "tun": { "options": opts } } }), cx));
                                        })))
                                        .child(
                                            div().flex().gap(px(10.0))
                                                .child(div().flex_1().child(field_block(&p, cx.t("networksettings", "tunDevice"), &self.tun_device_input)))
                                                .child(div().w(px(160.0)).child(field_block(&p, cx.t("networksettings", "tunUdpTimeout"), &self.tun_udp_timeout_input))),
                                        )
                                        .child(multiline_field(&p, cx.t("networksettings", "tunRouteAddress"), cx.t("networksettings", "onePerLine"), &self.tun_route_addr_input, 3))
                                        .child(multiline_field(&p, cx.t("networksettings", "tunRouteExcludeAddress"), cx.t("networksettings", "onePerLine"), &self.tun_route_excl_input, 3)),
                                )
                            }),
                    ),
                ),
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
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .id("tun-reset-btn")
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
                                let def_tun = qzyrium_core::settings::default_app_config_json()["kernel"]["tun"].clone();
                                this.state.update(cx, |s, cx| {
                                    s.save_settings_patch_then(json!({ "kernel": { "tun": def_tun } }), cx, move |saved, s, cx| {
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
                            .id("tun-save-btn")
                            .px(px(16.0))
                            .py(px(7.0))
                            .rounded(px(8.0))
                            .bg(p.primary)
                            .text_xs()
                            .font_medium()
                            .text_color(p.primary_foreground)
                            .cursor_pointer()
                            .hover(move |st| st.bg(p.primary.opacity(0.9)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                let mtu = this.tun_mtu_input.read(cx).value().trim().parse::<u64>().unwrap_or(9000).clamp(1280, 65535);
                                let hijack: Vec<String> = this.tun_hijack_input.read(cx).value().split([',', '\n']).map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
                                let mut opts = this.state.read(cx).settings["kernel"]["tun"]["options"]
                                    .as_object()
                                    .cloned()
                                    .unwrap_or_default();
                                let dev = this.tun_device_input.read(cx).value().trim().to_string();
                                if dev.is_empty() { opts.remove("device"); } else { opts.insert("device".into(), json!(dev)); }
                                let udp_to = this.tun_udp_timeout_input.read(cx).value().trim().to_string();
                                if let Ok(v) = udp_to.parse::<u64>() { opts.insert("udp-timeout".into(), json!(v)); } else if udp_to.is_empty() { opts.remove("udp-timeout"); }
                                let ra: Vec<String> = this.tun_route_addr_input.read(cx).value().split([',', '\n']).map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
                                if ra.is_empty() { opts.remove("route-address"); } else { opts.insert("route-address".into(), json!(ra)); }
                                let rx: Vec<String> = this.tun_route_excl_input.read(cx).value().split([',', '\n']).map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
                                if rx.is_empty() { opts.remove("route-exclude-address"); } else { opts.insert("route-exclude-address".into(), json!(rx)); }
                                this.state.update(cx, |s, cx| {
                                    s.save_and_reload(json!({ "kernel": { "tun": { "mtu": mtu, "dnsHijack": hijack, "options": opts } } }), cx);
                                });
                            }))
                            .child(cx.t("networksettings", "saveChanges")),
                    ),
            )
    }
}
