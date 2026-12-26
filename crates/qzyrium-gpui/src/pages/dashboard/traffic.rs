use super::DashboardLayout;
use crate::components::{
    app_tooltip, info_tooltip_icon, lucide_icon, quota_health_color, quota_progress_bar,
};
use crate::format::{format_bytes_locale, format_speed_locale};
use crate::i18n::ActiveI18n;
use crate::state::{AppState, CoreState};
use crate::theme::{ActiveQzyriumPalette, QzyriumPalette};
use gpui::{
    div, prelude::FluentBuilder as _, px, AnyView, App, Div, Entity, InteractiveElement,
    IntoElement, ParentElement, Stateful, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::StyledExt;
use qzyrium_core::SubscriptionHealth;

#[allow(clippy::too_many_arguments)]
fn render_traffic_col(
    p: &QzyriumPalette,
    id: &'static str,
    icon: &str,
    label: String,
    total: String,
    font_sz: f32,
    rate: String,
    tip: impl Fn(&mut Window, &mut App) -> AnyView + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .tooltip(tip)
        .flex_1()
        .min_w(px(0.0))
        .overflow_hidden()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(4.0))
        .child(
            div()
                .max_w_full()
                .min_w(px(0.0))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(6.0))
                .child(lucide_icon(icon, px(16.0), p.muted_foreground))
                .child(
                    div()
                        .min_w(px(0.0))
                        .truncate()
                        .text_xs()
                        .line_height(px(16.0))
                        .text_color(p.muted_foreground)
                        .child(label),
                ),
        )
        .child(
            div()
                .max_w_full()
                .truncate()
                .text_size(px(font_sz))
                .mt(px(2.0))
                .line_height(px((font_sz * 1.25).max(16.0)))
                .font_medium()
                .text_color(p.foreground)
                .child(total),
        )
        .child(
            div()
                .max_w_full()
                .truncate()
                .text_xs()
                .text_color(p.muted_foreground)
                .child(rate),
        )
}

pub(super) fn render_announce_box(
    p: &QzyriumPalette,
    id: &'static str,
    msg: String,
    max_w: f32,
    max_h: f32,
    centered_mb: Option<f32>,
) -> impl IntoElement {
    div()
        .relative()
        .min_w(px(0.0))
        .max_w(px(max_w))
        .max_h(px(max_h))
        .when_some(centered_mb, |el, mb| el.flex_shrink_0().mb(px(mb)))
        .rounded(px(12.0))
        .bg(p.card)
        .border_1()
        .border_color(crate::components::card_border_color(p))
        .flex()
        .flex_col()
        .when(p.seasonal_effect.is_some(), |el| {
            el.child(crate::components::seasonal::card_seasonal_overlay(
                p, 12.0, true,
            ))
        })
        .child(
            div()
                .w_full()
                .flex_1()
                .min_w(px(0.0))
                .min_h(px(0.0))
                .line_height(px(15.525))
                .when(centered_mb.is_some(), |el| el.text_center())
                .pl(px(10.0))
                .pr(px(crate::components::SCROLLBAR_GUTTER))
                .py(px(6.0))
                .text_size(px(11.5))
                .text_color(p.foreground)
                .child(msg)
                .overflow_y_scrollbar()
                .id(id),
        )
}

// Match AutoFitTrafficText's thresholds, then fit the actual glyph advances.
fn traffic_value_font_size(text: &str, width: f32, window: &Window) -> f32 {
    let size = match text.encode_utf16().count() {
        0..=5 => 19.0,
        6..=7 => 17.0,
        8 => 15.0,
        9..=10 => 13.5,
        11..=12 => 12.0,
        _ => 11.0,
    };
    let mut style = window.text_style();
    style.font_family = crate::theme::DISPLAY_FONT_FAMILY.into();
    style.font_weight = gpui::FontWeight::MEDIUM;
    let run = style.to_run(text.len());
    let line = window
        .text_system()
        .shape_line(text.to_owned().into(), px(size), &[run], None);
    let measured = f32::from(line.width);
    if measured > width {
        size * ((width - 1.0) / measured).max(0.65)
    } else {
        size
    }
}

pub(super) fn render_traffic_grid(
    p: &QzyriumPalette,
    state_entity: &Entity<AppState>,
    layout: &DashboardLayout,
    window: &Window,
    cx: &App,
) -> Div {
    let s = state_entity.read(cx);
    let running = s.core_status == CoreState::Running;
    let only_vpn = s.only_vpn_traffic;
    let show_chart = s.traffic_chart_allowed();
    let locale = cx.locale().to_string();
    let traffic_down_rate = format_speed_locale(if running { s.traffic.down } else { 0 }, &locale);
    let traffic_up_rate = format_speed_locale(if running { s.traffic.up } else { 0 }, &locale);

    let metric = |vpn: u64, total: u64, sampled: u64, key: &str| {
        let vpn = if running { vpn } else { 0 };
        let total = if running {
            total.max(vpn).max(sampled)
        } else {
            0
        };
        let title = format!(
            "{} · {}",
            cx.t("dashboard", key),
            cx.t("dashboard", "trafficBreakdown")
        );
        let lines = [
            (
                cx.t("dashboard", "trafficVpn"),
                format_bytes_locale(vpn, &locale),
            ),
            (
                cx.t("dashboard", "trafficTotal"),
                format_bytes_locale(total, &locale),
            ),
        ];
        let tip = move |window: &mut Window, cx: &mut App| {
            let title = title.clone();
            let lines = lines.clone();
            gpui_component::tooltip::Tooltip::element(move |_, cx| {
                let p = cx.palette();
                let mono = crate::theme::mono_font(cx);
                div()
                    .flex()
                    .flex_col()
                    .min_w(px(160.))
                    .max_w(px(280.))
                    .gap(px(4.))
                    .py(px(4.))
                    .text_size(px(11.))
                    .whitespace_normal()
                    .child(
                        div()
                            .font_semibold()
                            .pb(px(4.))
                            .border_b_1()
                            .border_color(p.border)
                            .child(title.clone()),
                    )
                    .children(lines.iter().map(|(label, value)| {
                        div()
                            .flex()
                            .justify_between()
                            .gap(px(12.))
                            .child(div().text_color(p.muted_foreground).child(label.clone()))
                            .child(div().font_family(mono.clone()).child(value.clone()))
                    }))
            })
            .build(window, cx)
        };
        (if only_vpn { vpn } else { total }, tip)
    };

    let (disp_down, down_tip) = metric(
        s.traffic_accounting.vpn_down,
        s.connections_ui.download_total,
        s.session_download,
        "download",
    );
    let (disp_up, up_tip) = metric(
        s.traffic_accounting.vpn_up,
        s.connections_ui.upload_total,
        s.session_upload,
        "upload",
    );
    let total_down = format_bytes_locale(disp_down, &locale);
    let total_up = format_bytes_locale(disp_up, &locale);
    let traffic_gap = layout.responsive(if layout.narrow { 8.0 } else { 12.0 }, 8.0, 6.0);
    let column_width =
        (layout.panel_width - 2.0 - 2.0 * layout.section_padding - traffic_gap) * 0.5;
    let down_font_sz = traffic_value_font_size(&total_down, column_width, window);
    let up_font_sz = traffic_value_font_size(&total_up, column_width, window);
    let traffic_tooltip = if only_vpn {
        cx.t("dashboard", "trafficExplanationVpn")
    } else {
        cx.t("dashboard", "trafficExplanationAll")
    };
    let header_trigger = if show_chart {
        let fg_hover = p.foreground;
        div()
            .id("dashboard-traffic-help")
            .px(px(6.0))
            .py(px(1.5))
            .rounded(px(6.0))
            .flex()
            .items_center()
            .gap(px(5.0))
            .when(running, |el| {
                el.cursor_pointer()
                    .hover(move |st| st.bg(fg_hover.opacity(0.07)))
                    .tooltip(super::traffic_chart::traffic_chart_tooltip(
                        state_entity.clone(),
                    ))
            })
            .child(
                div()
                    .text_xs()
                    .font_medium()
                    .text_color(p.muted_foreground)
                    .child(cx.t("dashboard", "sessionTraffic")),
            )
            .when(running, |el| {
                el.child(lucide_icon("activity", px(13.0), p.primary))
            })
            .into_any_element()
    } else {
        div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(
                div()
                    .text_xs()
                    .font_medium()
                    .text_color(p.muted_foreground)
                    .child(cx.t("dashboard", "sessionTraffic")),
            )
            .child(info_tooltip_icon(
                p,
                "dashboard-traffic-help",
                traffic_tooltip,
            ))
            .into_any_element()
    };

    // Session Traffic Metrics: Centered header + 2 centered columns, muted arrows, sans auto-fit totals
    div()
        .flex_shrink_0()
        .px(px(layout.section_padding))
        .py(px(layout.responsive(13.0, 9.0, 6.0)))
        .border_t_1()
        .border_color(p.foreground.opacity(0.06))
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .child(header_trigger),
        )
        .child(
            div()
                .flex()
                .items_start()
                .gap(px(traffic_gap))
                // Download column (FIRST, centered)
                .child(render_traffic_col(
                    p,
                    "traffic-down",
                    "arrow-down",
                    cx.t("dashboard", "download"),
                    total_down,
                    down_font_sz,
                    traffic_down_rate,
                    down_tip,
                ))
                // Upload column (SECOND, centered)
                .child(render_traffic_col(
                    p,
                    "traffic-up",
                    "arrow-up",
                    cx.t("dashboard", "upload"),
                    total_up,
                    up_font_sz,
                    traffic_up_rate,
                    up_tip,
                )),
        )
}

pub(super) fn render_subscription_usage(
    p: &QzyriumPalette,
    health: &SubscriptionHealth,
    locale: &str,
    layout: &DashboardLayout,
    cx: &App,
) -> Div {
    let bar_color = quota_health_color(p, health.quota_state);
    // Subscription Usage Bar matching Electron's exact top row + 6px bar
    div()
        .flex_shrink_0()
        .px(px(layout.section_padding))
        .py(px(layout.responsive(8.0, 6.0, 4.0)))
        .border_t_1()
        .border_color(p.foreground.opacity(0.06))
        .flex()
        .flex_col()
        .gap(px(7.0))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_x(px(8.0))
                .gap_y(px(2.0))
                .text_size(px(10.0))
                .child(
                    div()
                        .text_color(p.muted_foreground)
                        .id("profile-traffic-hint")
                        .tooltip(app_tooltip(cx.t("profiles", "trafficSnapshotHint")))
                        .child(cx.t("profiles", "trafficUsed")),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .font_family(crate::theme::mono_font(cx))
                        .when(health.total > 0, |r| {
                            r.child(div().text_color(p.muted_foreground).child(format!(
                                "{} / {}",
                                format_bytes_locale(health.used, locale),
                                format_bytes_locale(health.total, locale)
                            )))
                        })
                        .when(health.total == 0, |r| {
                            r.child(
                                div()
                                    .font_medium()
                                    .text_color(bar_color)
                                    .child(cx.t("profiles", "unlimitedTraffic")),
                            )
                        }),
                ),
        )
        .when(health.total > 0, |col| {
            col.child(quota_progress_bar(p, health.percent, bar_color))
        })
}
