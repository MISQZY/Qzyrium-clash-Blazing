use super::traffic::{render_subscription_usage, render_traffic_grid};
use super::DashboardLayout;
use crate::components::globe::GlobeView;
use crate::components::power_button::{neumorphic_power_button_with_hover, PowerButtonVisual};
use crate::components::{
    divider_color, lucide_icon, tonal_control_bg, tonal_control_hover_bg, tour_target_probe,
};
use crate::format::format_duration;
use crate::i18n::ActiveI18n;
use crate::state::{AppState, CoreState, NavTab};
use crate::theme::{mix_hsla, QzyriumPalette};
use gpui::{
    div, prelude::FluentBuilder as _, px, AnyElement, App, Div, Entity, InteractiveElement,
    IntoElement, ParentElement, Stateful, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::StyledExt;
use qzyrium_core::compute_subscription_health;

fn quick_capture_btn(
    p: &QzyriumPalette,
    id: &'static str,
    label: String,
    bordered: bool,
    on_click: impl Fn(&mut App) + 'static,
) -> Stateful<Div> {
    let warn = p.warning;
    div()
        .id(id)
        .px(px(9.0))
        .py(px(5.0))
        .rounded(px(8.0))
        .when(bordered, |el| {
            el.bg(warn.opacity(0.16))
                .font_medium()
                .hover(move |st| st.bg(warn.opacity(0.24)))
        })
        .when(!bordered, |el| {
            el.hover(move |st| st.bg(warn.opacity(0.12)))
        })
        .text_color(warn)
        .text_size(px(11.0))
        .whitespace_nowrap()
        .cursor_pointer()
        .on_click(move |_, _, cx| on_click(cx))
        .child(label)
}

pub(super) fn render_control_panel(
    p: &QzyriumPalette,
    state_entity: &Entity<AppState>,
    globe_entity: &Entity<GlobeView>,
    layout: &DashboardLayout,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let p = p.clone();
    let s = state_entity.read(cx);
    let running = s.core_status == CoreState::Running;
    let connecting = s.core_status == CoreState::Starting;
    let is_error = s.core_status == CoreState::Error;
    let switching = s.busy || connecting;
    let is_unprotected = running && !switching && !s.tun_enabled && !s.sys_proxy_enabled;
    let active_profile = s.active_profile().cloned();
    let support_url = active_profile
        .as_ref()
        .and_then(|prof| prof.support_url.clone());
    let animate = window.is_window_active() && !crate::components::reduced_motion();
    let tour_open = s.tour_open;
    let locale = cx.locale().to_string();

    let status_label = if switching {
        cx.t("dashboard", "pleaseWait")
    } else if is_error {
        cx.t("dashboard", "connectionError")
    } else if running && is_unprotected {
        cx.t("dashboard", "coreRunningState")
    } else if running {
        cx.t("dashboard", "connectedState")
    } else {
        cx.t("dashboard", "disconnectedState")
    };

    let duration_str = match (running, s.session_started_at) {
        (true, Some(start)) => format_duration(start.elapsed().as_millis() as u64),
        _ => "00:00:00".to_string(),
    };

    let runtime_vpn_delta = s.traffic_accounting.runtime_vpn_delta();
    let sub_health = active_profile.as_ref().and_then(|prof| {
        let info = prof.extra.as_ref()?;
        let health = compute_subscription_health(info, runtime_vpn_delta);
        if health.total > 0 || health.days_remaining.is_some() {
            Some(health)
        } else {
            None
        }
    });

    let (power_state, status_color) = if switching {
        (
            PowerButtonVisual::Switching {
                was_running: running,
            },
            p.primary,
        )
    } else if is_error {
        (PowerButtonVisual::Error, p.destructive)
    } else if running {
        (PowerButtonVisual::Running, p.primary)
    } else {
        (PowerButtonVisual::Stopped, p.muted_foreground)
    };

    let toggle_entity = state_entity.clone();
    let globe_hover = globe_entity.clone();
    let sysproxy_entity = state_entity.clone();
    let tun_entity = state_entity.clone();
    let settings_entity = state_entity.clone();
    let support_entity = state_entity.clone();

    let has_seasonal = p.seasonal_effect.is_some();
    let panel_body = div()
        .w_full()
        .flex()
        .flex_col()
        // Power section
        .child(
            div()
                .flex_shrink_0()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(layout.responsive(
                    14.0,
                    if layout.dense_panel { 8.0 } else { 10.0 },
                    6.0,
                )))
                .pt(px(layout.responsive(
                    22.0,
                    if layout.dense_panel { 12.0 } else { 14.0 },
                    8.0,
                )))
                .pb(px(layout.responsive(
                    16.0,
                    if layout.dense_panel { 10.0 } else { 12.0 },
                    6.0,
                )))
                .px(px(layout.responsive(
                    if layout.narrow { 16.0 } else { 20.0 },
                    14.0,
                    12.0,
                )))
                .child(
                    div()
                        .min_h(px(20.0))
                        .text_sm()
                        .font_medium()
                        .text_color(status_color)
                        .child(status_label),
                )
                .child(neumorphic_power_button_with_hover(
                    "overview-power-btn",
                    layout.power_size,
                    power_state,
                    animate,
                    &p,
                    Some(tour_target_probe("connect", tour_open).into_any_element()),
                    move |_, cx| {
                        toggle_entity.update(cx, |state, cx| state.request_toggle_kernel(cx));
                    },
                    move |hovered, cx| {
                        globe_hover.update(cx, |globe, cx| globe.set_power_hovered(hovered, cx));
                    },
                ))
                // 24px normal-weight monospace duration; invisible when stopped (matches Electron)
                .child(
                    div()
                        .text_size(px(layout.duration_size))
                        .line_height(px(layout.duration_size * 1.2))
                        .font_family(crate::theme::mono_font(cx))
                        .font_normal()
                        .text_color(p.foreground)
                        .opacity(if running { 1.0 } else { 0.0 })
                        .child(duration_str),
                ),
        )
        // Unprotected traffic notice (matching Electron DashboardPage.tsx + quick TUN toggle)
        .when(is_unprotected, |el| {
            let banner_pad = if layout.tiny || layout.compact {
                8.0
            } else {
                10.0
            };
            let banner_mb = if layout.tiny || layout.compact {
                6.0
            } else {
                10.0
            };
            el.child(
                div()
                    .flex_shrink_0()
                    .mx(px(12.0))
                    .mb(px(banner_mb))
                    .p(px(banner_pad))
                    .rounded(px(10.0))
                    .bg(mix_hsla(p.warning, 0.14, p.card))
                    .flex()
                    .flex_col()
                    .gap(px(if layout.tiny || layout.compact {
                        4.0
                    } else {
                        6.0
                    }))
                    .text_size(px(11.0))
                    .line_height(px(15.0))
                    .text_color(p.warning)
                    .child(cx.t("dashboard", "localProxyIsAvailableEnableACaptureModeBelow"))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(5.0))
                            .child(quick_capture_btn(
                                &p,
                                "enable-sysproxy-quick",
                                cx.t("dashboard", "systemProxy"),
                                true,
                                move |cx| {
                                    sysproxy_entity.update(cx, |s, cx| {
                                        s.set_connection_routing("sysproxy", cx);
                                    });
                                },
                            ))
                            .child(quick_capture_btn(
                                &p,
                                "enable-tun-quick",
                                "TUN".to_string(),
                                true,
                                move |cx| {
                                    tun_entity.update(cx, |s, cx| {
                                        s.set_connection_routing("tun", cx);
                                    });
                                },
                            ))
                            .child(quick_capture_btn(
                                &p,
                                "open-settings-quick",
                                cx.t("dashboard", "connectionSettings"),
                                false,
                                move |cx| {
                                    settings_entity.update(cx, |s, cx| {
                                        s.set_tab(NavTab::Settings, cx);
                                    });
                                },
                            )),
                    ),
            )
        })
        .child(render_traffic_grid(&p, state_entity, layout, window, cx))
        .when_some(sub_health, |el, health| {
            el.child(render_subscription_usage(&p, &health, &locale, layout, cx))
        })
        // Provider Support link matching Electron (`h-9 rounded-xl bg-secondary/80 border-border/80` + external-link)
        .when_some(support_url, |el, url| {
            el.child(
                div()
                    .flex_shrink_0()
                    .px(px(layout.responsive(
                        if layout.narrow { 14.0 } else { 16.0 },
                        12.0,
                        10.0,
                    )))
                    .py(px(layout.responsive(9.0, 7.0, 5.0)))
                    .border_t_1()
                    .border_color(divider_color(&p))
                    .child(
                        div()
                            .id("dashboard-support-btn")
                            .w_full()
                            .h(px(layout.responsive(36.0, 32.0, 28.0)))
                            .px(px(12.0))
                            .rounded(px(12.0))
                            .bg(tonal_control_bg(&p))
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_xs()
                            .font_medium()
                            .text_color(p.foreground)
                            .cursor_pointer()
                            .hover({
                                let hover_bg = tonal_control_hover_bg(&p);
                                move |st| st.bg(hover_bg)
                            })
                            .on_click(move |_, _, cx| {
                                if let Err(e) = support_entity
                                    .read(cx)
                                    .services
                                    .hooks
                                    .open_external_url(url.clone())
                                {
                                    support_entity.update(cx, |s, cx| {
                                        s.push_toast(
                                            e.to_string(),
                                            crate::state::ToastKind::Error,
                                            cx,
                                        );
                                    });
                                }
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(lucide_icon(
                                        "tabler/headset",
                                        px(16.0),
                                        p.muted_foreground,
                                    ))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w(px(0.0))
                                            .truncate()
                                            .child(cx.t("dashboard", "support")),
                                    ),
                            )
                            .child(lucide_icon("external-link", px(14.0), p.muted_foreground)),
                    ),
            )
        });
    let panel_el = div()
        .relative()
        .w(px(layout.panel_width))
        .max_w_full()
        .flex_shrink_1()
        .min_h(px(0.0))
        .rounded(px(16.0))
        .bg(if layout.lite_mode {
            p.card
        } else {
            p.card.opacity(0.95)
        })
        .when(has_seasonal, |el| {
            el.border_1()
                .border_color(crate::components::card_border_color(&p))
        })
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(if !layout.stacked && !layout.lite_mode {
            panel_body
                .flex_1()
                .min_h(px(0.0))
                .overflow_y_scrollbar()
                .id("overview-control-panel")
                .into_any_element()
        } else {
            panel_body.into_any_element()
        })
        .into_any_element();

    if has_seasonal {
        // Reserve 8px headroom above the power card so unclipped seasonal caps sit cleanly on its
        // top border without being cut off by `overflow_y_scrollbar` or `right_column`.
        div()
            .relative()
            .w(px(layout.panel_width))
            .max_w_full()
            .flex_shrink_1()
            .min_h(px(0.0))
            .pt(px(8.0))
            .flex()
            .flex_col()
            .child(panel_el)
            .child(div().absolute().top(px(8.0)).left_0().right_0().child(
                crate::components::seasonal::card_seasonal_overlay(&p, 16.0, false),
            ))
            .into_any_element()
    } else {
        panel_el
    }
}
