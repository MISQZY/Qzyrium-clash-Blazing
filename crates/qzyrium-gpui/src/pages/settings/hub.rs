use super::{SettingsPageView, persist_capture_settings};
use crate::components::form::mode_card;
use crate::components::{
    app_tooltip, lucide_icon, page_heading, page_spacing, render_switch_visual, tour_target_probe,
};
use crate::i18n::ActiveI18n;
use crate::state::{NavTab, ToastKind};
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, point, prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use gpui_component::scroll::ScrollableElement as _;
use serde_json::{Value, json};

type NetworkRow = (
    &'static str,
    String,
    String,
    NavTab,
    &'static str,
    Option<(&'static str, bool)>,
);

impl SettingsPageView {
    pub(super) fn render_settings_hub(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let appearance = window.appearance();
        let (
            settings,
            tun_en,
            sp_en,
            is_elevated,
            mixed_port,
            tour_open,
            tour_step,
        ) = {
            let s = self.state.read(cx);
            (
                s.settings.clone(),
                s.tun_enabled,
                s.sys_proxy_enabled,
                s.is_elevated,
                s.effective_core.mixed_port,
                s.tour_open,
                s.tour_step,
            )
        };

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

        let sp_host = settings["sysProxy"]["host"]
            .as_str()
            .unwrap_or("127.0.0.1")
            .to_string();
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
            .relative()
            .size_full()
            .child(
                div()
                    .id("settings-hub-scroll")
                    .track_scroll(&self.hub_scroll)
                    .size_full()
                    .overflow_y_scroll()
                    .p(page_spacing(window).0)
                    .child(
                        div()
                            .w_full()
                            .when_some(crate::components::page_content_max_width(window), |el, mw| {
                                el.max_w(mw).mx_auto()
                            })
                            .flex()
                            .flex_col()
                            .gap(px(10.0))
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
                                    .child({
                                        let confirming = self.reset_confirm;
                                        if confirming {
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(6.0))
                                                .child(
                                                    div()
                                                        .id("settings-reset-cancel")
                                                        .h(px(30.0))
                                                        .px(px(10.0))
                                                        .rounded(px(8.0))
                                                        .bg(p.card.opacity(0.88))
                                                        .border_1()
                                                        .border_color(p.border)
                                                        .flex()
                                                        .items_center()
                                                        .text_xs()
                                                        .text_color(p.muted_foreground)
                                                        .cursor_pointer()
                                                        .hover(move |st| st.bg(p.muted).text_color(p.foreground))
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.reset_confirm = false;
                                                            cx.notify();
                                                        }))
                                                        .child(cx.t("networksettings", "cancel")),
                                                )
                                                .child(
                                                    div()
                                                        .id("settings-reset-confirm")
                                                        .h(px(30.0))
                                                        .px(px(10.0))
                                                        .rounded(px(8.0))
                                                        .bg(crate::theme::mix_hsla(p.destructive, 0.18, p.card))
                                                        .border_1()
                                                        .border_color(p.destructive.opacity(0.45))
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(6.0))
                                                        .text_xs()
                                                        .font_medium()
                                                        .text_color(p.destructive)
                                                        .cursor_pointer()
                                                        .hover(move |st| {
                                                            st.bg(crate::theme::mix_hsla(
                                                                p.destructive,
                                                                0.30,
                                                                p.card,
                                                            ))
                                                        })
                                                        .on_click(cx.listener(move |this, _, _, cx| {
                                                            this.reset_confirm = false;
                                                            let st = this.state.clone();
                                                            let page_entity = cx.entity().downgrade();
                                                            st.update(cx, |s, cx| {
                                                                let defaults = qzyrium_core::settings::default_app_config_json();
                                                                let gen_def = defaults["general"].clone();
                                                                s.save_settings_patch_then(json!({ "general": gen_def }), cx, move |saved, s, cx| {
                                                                    if saved {
                                                                        let snapshot = s.settings.clone();
                                                                        s.apply_settings_snapshot(&snapshot, appearance, cx);
                                                                        let _ = page_entity.update(cx, |page, cx| {
                                                                            page.loaded_tab = None;
                                                                            cx.notify();
                                                                        });
                                                                        s.push_toast(cx.t("networksettings", "changesSaved"), ToastKind::Success, cx);
                                                                    }
                                                                });
                                                            });
                                                        }))
                                                        .child(lucide_icon("triangle-alert", px(13.0), p.destructive))
                                                        .child(cx.t("networksettings", "resetSection")),
                                                )
                                                .into_any_element()
                                        } else {
                                            div()
                                                .id("settings-reset-section")
                                                .h(px(30.0))
                                                .px(px(10.0))
                                                .rounded(px(8.0))
                                                .bg(p.card.opacity(0.88))
                                                .border_1()
                                                .border_color(p.border)
                                                .flex()
                                                .items_center()
                                                .gap(px(6.0))
                                                .text_xs()
                                                .text_color(p.muted_foreground)
                                                .cursor_pointer()
                                                .hover(move |st| st.bg(p.muted).text_color(p.foreground))
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.reset_confirm = true;
                                                    cx.notify();
                                                }))
                                                .child(lucide_icon("rotate-ccw", px(13.0), p.muted_foreground))
                                                .child(cx.t("networksettings", "resetSection"))
                                                .into_any_element()
                                        }
                                    }),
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
                                            .justify_between()
                                            .flex_wrap()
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
                                                    .bg(p.muted.opacity(0.75))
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
                                                .bg(crate::theme::mix_hsla(p.warning, 0.15, p.card))
                                                .border_1()
                                                .border_color(p.warning.opacity(0.38))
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
                                                        .text_color(p.warning_foreground)
                                                        .cursor_pointer()
                                                        .hover(move |st| st.bg(p.warning.opacity(0.86)))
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
                                        let p_row_h = p.clone();
                                        div()
                                            .id(SharedString::from(format!("net-link-{}", key)))
                                            .w_full()
                                            .px(px(16.0))
                                            .py(px(11.0))
                                            .when(idx > 0, |row| row.border_t_1().border_color(p.border))
                                            .hover(move |st| {
                                                st.bg(crate::theme::mix_hsla(p_row_h.muted, 0.35, p_row_h.card))
                                            })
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
                                                                        persist_capture_settings(
                                                                            s,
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
                                                            .bg(p.card.opacity(0.88))
                                                            .border_1()
                                                            .border_color(p.border)
                                                            .flex()
                                                            .items_center()
                                                            .gap(px(4.0))
                                                            .text_xs()
                                                            .text_color(p.foreground)
                                                            .cursor_pointer()
                                                            .hover(move |st| st.bg(p_h.muted))
                                                            .on_click(move |_, _, cx| {
                                                                st_nav.update(cx, |s, cx| s.set_tab(target_tab, cx));
                                                            })
                                                            .child(cfg_lbl)
                                                            .child(lucide_icon("chevron-right", px(13.0), p.muted_foreground)),
                                                    ),
                                            )
                                    })),
                            )
                            // 3. Collapsible General Preference Groups
                            .child(self.render_interface_group(&settings, appearance, cx))
                            .child(self.render_startup_group(&settings, cx))
                            .child(self.render_performance_group(&settings, cx))
                            .child(self.render_subscriptions_group(&settings, cx))
                            .child(self.render_connection_group(&settings, cx))
                            .child(self.render_latency_group(cx))
                            .child(self.render_service_checks_group(cx))
                            .child(self.render_updates_group(&settings, cx))
                            .child(self.render_log_storage_group(&settings, cx))
                            .child(self.render_shortcuts_group(cx))
                            // 4. SettingsOverview: Tour Mascot, App & Core Version Grid, Maintenance Card
                            .child(self.render_tour_mascot_card(tour_open, cx))
                            .child(self.render_version_cards(&settings, cx))
                            .child(self.render_maintenance_card(appearance, cx)),
                    ),
            )
            .vertical_scrollbar(&self.hub_scroll)
    }
}
