use super::TrayPopupView;
use gpui::prelude::*;
use gpui::{div, px, Context, SharedString};
use qzyrium_gpui::components::form::{emoji_select, emoji_select_pairs, SelectConfig};
use qzyrium_gpui::components::power_button::{neumorphic_power_button, PowerButtonVisual};
use qzyrium_gpui::components::{app_tooltip, lucide_icon, reduced_motion};
use qzyrium_gpui::i18n::ActiveI18n;
use qzyrium_gpui::theme::{mono_font, QzyriumPalette};
use qzyrium_gpui::TunnelMode;

pub(super) struct HeaderViewProps {
    pub(super) profile_title_el: gpui::AnyElement,
    pub(super) profile_switcher: Option<(String, Vec<(String, String)>)>,
    pub(super) busy: bool,
    pub(super) status_dot_el: gpui::AnyElement,
    pub(super) status_text: String,
    pub(super) power_visual: PowerButtonVisual,
}

impl TrayPopupView {
    pub(super) fn render_header(
        &self,
        p: &QzyriumPalette,
        props: HeaderViewProps,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let st_power = self.state.clone();
        let title_slot = match props.profile_switcher {
            Some((active_id, pairs)) => {
                let st_prof = self.state.clone();
                let emoji_paths = self.state.read(cx).emoji_paths.clone();
                let active_is_empty = active_id.is_empty();
                let active_for_cb = active_id.clone();
                let select_el = emoji_select_pairs(
                    "tp-profile-select",
                    active_id,
                    pairs,
                    emoji_paths,
                    SelectConfig {
                        height: px(28.0),
                        menu_min_w: px(210.0),
                        menu_max_h: px(160.0),
                        disabled: props.busy,
                        ..Default::default()
                    },
                    move |id, cx| {
                        if active_for_cb != id {
                            st_prof.update(cx, |s, cx| s.activate_profile(id, cx));
                        }
                    },
                );
                if active_is_empty {
                    div()
                        .relative()
                        .w_full()
                        .child(select_el)
                        .child(
                            div()
                                .absolute()
                                .inset_0()
                                .pl(px(10.0))
                                .pr(px(24.0))
                                .flex()
                                .items_center()
                                .text_xs()
                                .text_color(p.muted_foreground)
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .child(cx.t("dashboard", "noProfileSelected")),
                        )
                        .into_any_element()
                } else {
                    select_el.into_any_element()
                }
            }
            None => div()
                .flex()
                .items_center()
                .min_w(px(0.0))
                .text_sm()
                .line_height(px(18.0))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .overflow_hidden()
                .whitespace_nowrap()
                .child(props.profile_title_el)
                .into_any_element(),
        };

        let status_el = div()
            .id("tp-vpn-status")
            .w(px(134.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(props.status_dot_el)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_size(px(11.0))
                    .line_height(px(14.0))
                    .text_color(p.muted_foreground)
                    .child(props.status_text),
            );

        div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .flex_shrink_0()
            .pb(px(8.0))
            .border_b_1()
            .border_color(p.border.opacity(0.6))
            .child(div().flex_1().min_w(px(0.0)).child(title_slot))
            .child(status_el)
            .child(
                div().flex_shrink_0().child(neumorphic_power_button(
                    "tray-popup-power",
                    34.0,
                    props.power_visual,
                    !reduced_motion(),
                    p,
                    None,
                    move |_, cx| {
                        st_power.update(cx, |s, cx| s.toggle_kernel(cx));
                    },
                )),
            )
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_controls(
        &self,
        p: &QzyriumPalette,
        busy: bool,
        routing_val: &'static str,
        mode: TunnelMode,
        group_label_el: gpui::AnyElement,
        primary_group: Option<(String, String, Vec<String>)>,
        selected_delay: Option<u32>,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let st_off = self.state.clone();
        let st_proxy = self.state.clone();
        let st_tun = self.state.clone();
        let st_rule = self.state.clone();
        let st_global = self.state.clone();
        let st_direct = self.state.clone();

        div()
            .flex()
            .flex_col()
            .gap(px(7.0))
            .flex_shrink_0()
            .child(tray_switch(
                p,
                cx.t("common", "trayRoutingType"),
                busy,
                [
                    (
                        "tp-r-off",
                        cx.t("common", "trayRoutingOff"),
                        routing_val == "off",
                    ),
                    (
                        "tp-r-proxy",
                        cx.t("common", "trayRoutingProxy"),
                        routing_val == "sysproxy",
                    ),
                    ("tp-r-tun", "TUN".to_string(), routing_val == "tun"),
                ],
                move |idx, cx| match idx {
                    0 => st_off.update(cx, |s, cx| s.set_connection_routing("off", cx)),
                    1 => st_proxy.update(cx, |s, cx| s.set_connection_routing("sysproxy", cx)),
                    _ => st_tun.update(cx, |s, cx| s.set_connection_routing("tun", cx)),
                },
            ))
            .child(tray_switch(
                p,
                cx.t("common", "routingMode"),
                busy,
                [
                    (
                        "tp-m-rule",
                        cx.t("common", "rulesMode"),
                        mode == TunnelMode::Rule,
                    ),
                    (
                        "tp-m-global",
                        cx.t("common", "globalMode"),
                        mode == TunnelMode::Global,
                    ),
                    (
                        "tp-m-direct",
                        cx.t("dashboard", "direct"),
                        mode == TunnelMode::Direct,
                    ),
                ],
                move |idx, cx| match idx {
                    0 => st_rule.update(cx, |s, cx| s.update_mode(TunnelMode::Rule, cx)),
                    1 => st_global.update(cx, |s, cx| s.update_mode(TunnelMode::Global, cx)),
                    _ => st_direct.update(cx, |s, cx| s.update_mode(TunnelMode::Direct, cx)),
                },
            ))
            .child(self.render_proxy_dropdown(
                p,
                busy,
                group_label_el,
                primary_group,
                selected_delay,
                cx,
            ))
    }

    fn render_proxy_dropdown(
        &self,
        p: &QzyriumPalette,
        busy: bool,
        group_label_el: gpui::AnyElement,
        primary_group: Option<(String, String, Vec<String>)>,
        selected_delay: Option<u32>,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let st_sel = self.state.clone();
        let emoji_paths = self.state.read(cx).emoji_paths.clone();
        let disabled = busy || primary_group.is_none();
        let (group_name, trigger_label, items) = match primary_group {
            Some((gname, now, all)) => {
                let lbl = if now.is_empty() {
                    cx.t("dashboard", "proxyGroup")
                } else {
                    now
                };
                (Some(gname), lbl, all)
            }
            None => (None, cx.t("dashboard", "noProxies"), Vec::new()),
        };
        let mono = mono_font(cx);

        div()
            .flex()
            .flex_col()
            .gap(px(3.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .text_size(px(11.0))
                            .line_height(px(14.0))
                            .text_color(p.muted_foreground)
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .child(group_label_el),
                    )
                    .when_some(selected_delay, |row, ms| {
                        let delay_color = if ms < 200 {
                            p.success
                        } else if ms < 500 {
                            p.warning
                        } else {
                            p.destructive
                        };
                        row.child(
                            div()
                                .flex_shrink_0()
                                .text_size(px(11.0))
                                .line_height(px(14.0))
                                .font_family(mono)
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(delay_color)
                                .child(cx.t_args("dashboard", "latency", &[("value", &ms.to_string())])),
                        )
                    }),
            )
            .child(emoji_select(
                "tp-proxy-select",
                trigger_label,
                items,
                emoji_paths,
                SelectConfig {
                    height: px(28.0),
                    menu_min_w: px(318.0),
                    menu_max_h: px(160.0),
                    disabled,
                    ..Default::default()
                },
                move |_, node, cx| {
                    if let Some(g) = group_name.clone() {
                        st_sel.update(cx, |s, cx| s.select_proxy(g, node, cx));
                    }
                },
            ))
    }

    pub(super) fn render_footer(
        &self,
        p: &QzyriumPalette,
        busy: bool,
        running: bool,
        down_rate: String,
        up_rate: String,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let st_restart = self.state.clone();
        let open_cb = self.on_open_main.clone();
        let close_cb = self.on_close_popup.clone();
        let p_open_h = p.clone();
        let p_rst_h = p.clone();
        let p_quit_h = p.clone();
        let mono = mono_font(cx);
        let rate_color = if running {
            p.foreground
        } else {
            p.muted_foreground
        };
        let down_icon_color = if running {
            p.success
        } else {
            p.muted_foreground
        };
        let up_icon_color = if running { p.info } else { p.muted_foreground };

        div()
            .mt_auto()
            .pt(px(7.0))
            .border_t_1()
            .border_color(p.border.opacity(0.6))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .overflow_hidden()
                            .flex()
                            .items_center()
                            .gap(px(3.0))
                            .child(lucide_icon("arrow-down", px(12.0), down_icon_color))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .line_height(px(14.0))
                                    .font_family(mono.clone())
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(rate_color)
                                    .whitespace_nowrap()
                                    .child(down_rate),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .overflow_hidden()
                            .flex()
                            .items_center()
                            .gap(px(3.0))
                            .child(lucide_icon("arrow-up", px(12.0), up_icon_color))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .line_height(px(14.0))
                                    .font_family(mono)
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(rate_color)
                                    .whitespace_nowrap()
                                    .child(up_rate),
                            ),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(
                        div()
                            .id("tp-open-app")
                            .size(px(26.0))
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .tooltip(app_tooltip(cx.t("common", "trayOpenApp")))
                            .hover(move |st| st.bg(p_open_h.muted))
                            .on_click(move |_, window, cx| {
                                close_cb(window, cx);
                                open_cb(cx);
                            })
                            .child(lucide_icon("app-window", px(14.0), p.foreground)),
                    )
                    .child(
                        div()
                            .id("tp-restart-core")
                            .size(px(26.0))
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .tooltip(app_tooltip(cx.t("app", "trayRestart")))
                            .when(!busy, |el| {
                                el.cursor_pointer()
                                    .hover(move |st| st.bg(p_rst_h.muted))
                                    .on_click(move |_, _, cx| {
                                        st_restart.update(cx, |s, cx| s.restart_kernel(cx));
                                    })
                            })
                            .when(busy, |el| el.opacity(0.45))
                            .child(lucide_icon("rotate-cw", px(14.0), p.foreground)),
                    )
                    .child({
                        let sd_quit = self.shutting_down.clone();
                        div()
                            .id("tp-quit-app")
                            .size(px(26.0))
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .tooltip(app_tooltip(cx.t("app", "trayQuit")))
                            .hover(move |st| st.bg(p_quit_h.destructive.opacity(0.14)))
                            .on_click(move |_, window, cx| {
                                crate::window::quit_all_windows(Some(window), &sd_quit, cx);
                            })
                            .child(lucide_icon("log-out", px(14.0), p.destructive))
                    }),
            )
    }
}

fn tray_switch(
    p: &QzyriumPalette,
    label: String,
    disabled: bool,
    options: [(&'static str, String, bool); 3],
    on_select: impl Fn(usize, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let cb = std::rc::Rc::new(on_select);
    div()
        .flex()
        .flex_col()
        .gap(px(3.0))
        .when(disabled, |el| el.opacity(0.6))
        .child(
            div()
                .text_size(px(11.0))
                .line_height(px(14.0))
                .text_color(p.muted_foreground)
                .child(label),
        )
        .child(
            div()
                .w_full()
                .p(px(2.0))
                .rounded(px(8.0))
                .bg(p.muted)
                .flex()
                .gap(px(3.0))
                .children(
                    options
                        .into_iter()
                        .enumerate()
                        .map(|(idx, (id, text, active))| {
                            let cb_c = cb.clone();
                            let p_h = p.clone();
                            div()
                                .id(SharedString::from(id))
                                .flex_1()
                                .min_w(px(0.0))
                                .h(px(24.0))
                                .px(px(4.0))
                                .rounded(px(6.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(11.0))
                                .font_weight(if active {
                                    gpui::FontWeight::MEDIUM
                                } else {
                                    gpui::FontWeight::NORMAL
                                })
                                .bg(if active {
                                    p.background
                                } else {
                                    gpui::transparent_black()
                                })
                                .text_color(if active {
                                    p.foreground
                                } else {
                                    p.muted_foreground
                                })
                                .when(active, |el| {
                                    el.border_1()
                                        .border_color(p.border.opacity(0.55))
                                        .shadow_sm()
                                })
                                .when(!disabled, |el| {
                                    el.cursor_pointer()
                                        .when(!active, |el| {
                                            el.hover(move |st| st.text_color(p_h.foreground))
                                        })
                                        .on_click(move |_, _, cx| {
                                            if !active {
                                                cb_c(idx, cx);
                                            }
                                        })
                                })
                                .child(div().overflow_hidden().whitespace_nowrap().child(text))
                        }),
                ),
        )
}
