use super::TrayPopupView;
use gpui::prelude::*;
use gpui::{div, px, Context, SharedString};
use gpui_component::button::Button;
use gpui_component::menu::{DropdownMenu, PopupMenuItem};
use gpui_component::{Disableable, Sizable};
use qzyrium_gpui::components::power_button::{neumorphic_power_button, PowerButtonVisual};
use qzyrium_gpui::components::{lucide_icon, reduced_motion};
use qzyrium_gpui::i18n::ActiveI18n;
use qzyrium_gpui::theme::QzyriumPalette;
use qzyrium_gpui::TunnelMode;

impl TrayPopupView {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_header(
        &self,
        p: &QzyriumPalette,
        profile_title_el: gpui::AnyElement,
        dot_color: gpui::Hsla,
        status_text: String,
        power_visual: PowerButtonVisual,
        down_rate: String,
        up_rate: String,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let st_power = self.state.clone();
        div()
            .flex()
            .flex_col()
            .gap(px(5.0))
            .flex_shrink_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_sm()
                                    .line_height(px(18.0))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .child(profile_title_el),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(5.0))
                                    .text_size(px(11.0))
                                    .line_height(px(15.0))
                                    .text_color(p.muted_foreground)
                                    .child(div().size(px(7.0)).rounded_full().bg(dot_color))
                                    .child(status_text),
                            ),
                    )
                    .child(neumorphic_power_button(
                        "tray-popup-power",
                        34.0,
                        power_visual,
                        !reduced_motion(),
                        p,
                        None,
                        move |_, cx| {
                            st_power.update(cx, |s, cx| s.toggle_kernel(cx));
                        },
                    )),
            )
            // Divided Download / Upload speed bar (matching Electron `<dl className="grid-cols-2 divide-x">`)
            .child(
                div()
                    .w_full()
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(p.border.opacity(0.75))
                    .bg(p.muted.opacity(0.4))
                    .flex()
                    .items_center()
                    .text_size(px(11.0))
                    .line_height(px(16.0))
                    .child(traffic_stat_cell(
                        p,
                        "arrow-down",
                        cx.t("dashboard", "download"),
                        down_rate,
                        true,
                    ))
                    .child(traffic_stat_cell(
                        p,
                        "arrow-up",
                        cx.t("dashboard", "upload"),
                        up_rate,
                        false,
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
            .gap(px(5.0))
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
            .child(self.render_proxy_dropdown(p, busy, group_label_el, primary_group, cx))
    }

    fn render_proxy_dropdown(
        &self,
        p: &QzyriumPalette,
        busy: bool,
        group_label_el: gpui::AnyElement,
        primary_group: Option<(String, String, Vec<String>)>,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let st_sel = self.state.clone();
        let trigger_label = primary_group
            .as_ref()
            .map(|(_, now, _)| {
                if now.is_empty() {
                    cx.t("dashboard", "proxyGroup")
                } else {
                    now.clone()
                }
            })
            .unwrap_or_else(|| cx.t("dashboard", "noProxies"));

        div()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .child(
                div()
                    .text_size(px(11.0))
                    .line_height(px(14.0))
                    .text_color(p.muted_foreground)
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(group_label_el),
            )
            .child(
                Button::new("tp-proxy-select")
                    .xsmall()
                    .w_full()
                    .h(px(28.0))
                    .px(px(8.0))
                    .outline()
                    .dropdown_caret(true)
                    .disabled(busy || primary_group.is_none())
                    .label(trigger_label)
                    .dropdown_menu(move |mut menu, _, _| {
                        menu = menu.min_w(px(284.0)).max_h(px(180.0));
                        if let Some((ref gname, ref now, ref all)) = primary_group {
                            for node in all {
                                let g = gname.clone();
                                let n = node.clone();
                                let st = st_sel.clone();
                                menu = menu.item(
                                    PopupMenuItem::new(n.clone())
                                        .checked(node == now)
                                        .on_click(move |_, _, cx| {
                                            st.update(cx, |s, cx| {
                                                s.select_proxy(g.clone(), n.clone(), cx);
                                            });
                                        }),
                                );
                            }
                        }
                        menu
                    }),
            )
    }

    pub(super) fn render_footer(
        &self,
        p: &QzyriumPalette,
        busy: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let st_restart = self.state.clone();
        let open_cb = self.on_open_main.clone();
        let close_cb = self.on_close_popup.clone();
        let p_open_h = p.clone();
        let p_rst_h = p.clone();
        let p_quit_h = p.clone();

        div()
            .mt_auto()
            .pt(px(4.0))
            .border_t_1()
            .border_color(p.border.opacity(0.6))
            .flex()
            .items_center()
            .gap(px(4.0))
            .child(
                div()
                    .id("tp-open-app")
                    .mr_auto()
                    .h(px(26.0))
                    .px(px(8.0))
                    .rounded(px(6.0))
                    .flex()
                    .items_center()
                    .text_xs()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(p.foreground)
                    .cursor_pointer()
                    .hover(move |st| st.bg(p_open_h.muted))
                    .on_click(move |_, window, cx| {
                        close_cb(window, cx);
                        open_cb(cx);
                    })
                    .child(cx.t("common", "trayOpenApp")),
            )
            .child(
                div()
                    .id("tp-restart-core")
                    .size(px(26.0))
                    .rounded(px(6.0))
                    .flex()
                    .items_center()
                    .justify_center()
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
                    .hover(move |st| st.bg(p_quit_h.destructive.opacity(0.14)))
                    .on_click(move |_, window, cx| {
                        crate::window::quit_all_windows(Some(window), &sd_quit, cx);
                    })
                    .child(lucide_icon("log-out", px(14.0), p.destructive))
            })
    }
}

fn traffic_stat_cell(
    p: &QzyriumPalette,
    icon_name: &'static str,
    label: String,
    rate: String,
    right_border: bool,
) -> impl IntoElement {
    div()
        .flex_1()
        .min_w(px(0.0))
        .px(px(6.0))
        .py(px(3.0))
        .when(right_border, |el| {
            el.border_r_1().border_color(p.border.opacity(0.7))
        })
        .flex()
        .items_center()
        .justify_between()
        .gap(px(4.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(3.0))
                .min_w(px(0.0))
                .text_color(p.muted_foreground)
                .child(lucide_icon(icon_name, px(11.0), p.muted_foreground))
                .child(div().overflow_hidden().whitespace_nowrap().child(label)),
        )
        .child(
            div()
                .flex_shrink_0()
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(p.foreground)
                .child(rate),
        )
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
        .gap(px(2.0))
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
                                .h(px(22.0))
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
                                .when(active, |el| el.shadow_sm())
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
