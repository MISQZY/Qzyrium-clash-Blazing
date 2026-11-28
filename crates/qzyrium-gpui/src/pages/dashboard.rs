//! DashboardPage ported 1-to-1 from `QzyriumVPN/src/renderer/src/pages/DashboardPage.tsx`.

use crate::components::globe::GlobeView;
use crate::components::lucide_icon;
use crate::format::{format_bytes, format_duration, format_speed};
use crate::i18n::ActiveI18n;
use crate::state::{AppState, CoreState, NavTab};
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    App, Entity, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    Window, div, prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn render_dashboard(
    state_entity: Entity<AppState>,
    globe_entity: Entity<GlobeView>,
    _window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let p = cx.palette().clone();
    let s = state_entity.read(cx);
    let running = s.core_status == CoreState::Running;
    let connecting = s.core_status == CoreState::Starting;
    let switching = s.busy || connecting;
    let lite_mode = s.lite_dashboard;
    let is_unprotected =
        running && !switching && !s.tun_enabled && !s.sys_proxy_enabled;

    let status_label = if connecting || s.busy {
        cx.t("dashboard", "pleaseWait")
    } else if s.core_status == CoreState::Error {
        cx.t("dashboard", "connectionError")
    } else if running {
        cx.t("dashboard", "connectedState")
    } else {
        cx.t("dashboard", "disconnectedState")
    };

    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let duration_str = match (running, s.session_started_at) {
        (true, Some(start)) if now_ms >= start => format_duration(now_ms - start),
        _ => "00:00:00".to_string(),
    };

    let announce = s
        .active_profile()
        .and_then(|prof| prof.url.as_ref().map(|_| prof.name.clone()));

    let traffic_up = format_speed(s.traffic.up);
    let traffic_down = format_speed(s.traffic.down);
    let total_up = format_bytes(s.session_upload);
    let total_down = format_bytes(s.session_download);
    let memory_str = format_bytes(s.memory_inuse);

    let quota_info = s.active_profile().and_then(|prof| {
        let info = prof.extra.as_ref()?;
        let total = info.total?;
        if total == 0 {
            return None;
        }
        let used = info.upload.unwrap_or(0) + info.download.unwrap_or(0);
        let pct = ((used as f64 / total as f64) * 100.0).clamp(0.0, 100.0);
        Some((used, total, pct))
    });

    let toggle_entity = state_entity.clone();
    let sysproxy_entity = state_entity.clone();
    let settings_entity = state_entity.clone();

    let power_bg = if running { p.primary } else { p.muted };
    let power_fg = if running {
        p.primary_foreground
    } else {
        p.muted_foreground
    };
    let power_border = if running { p.primary } else { p.border };

    let control_panel = div()
        .w(px(if lite_mode { 360.0 } else { 288.0 }))
        .flex_shrink_0()
        .rounded(px(16.0))
        .border_1()
        .border_color(p.border)
        .bg(p.card)
        .flex()
        .flex_col()
        // Power section
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(12.0))
                .pt(px(18.0))
                .pb(px(14.0))
                .px(px(20.0))
                .child(
                    div()
                        .min_h(px(20.0))
                        .text_sm()
                        .font_medium()
                        .text_color(if running { p.primary } else { p.muted_foreground })
                        .child(status_label),
                )
                .child(
                    div()
                        .id("overview-power-btn")
                        .relative()
                        .size(px(128.0))
                        .rounded_full()
                        .border_1()
                        .border_color(power_border)
                        .bg(power_bg)
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor(if switching {
                            gpui::CursorStyle::OperationNotAllowed
                        } else {
                            gpui::CursorStyle::PointingHand
                        })
                        .when(running, |el| {
                            el.shadow_lg().child(
                                div()
                                    .absolute()
                                    .inset(px(-7.0))
                                    .rounded_full()
                                    .border_2()
                                    .border_color(p.primary.opacity(0.45)),
                            )
                        })
                        .when(!switching, |el| {
                            let hover_bg = if running {
                                p.primary.opacity(0.85)
                            } else {
                                p.primary.opacity(0.12)
                            };
                            el.hover(move |st| st.bg(hover_bg).border_color(p.primary))
                        })
                        .on_click(move |_, _, cx| {
                            toggle_entity.update(cx, |state, cx| state.toggle_kernel(cx));
                        })
                        .child(lucide_icon(
                            if switching { "loader-circle" } else { "power" },
                            px(48.0),
                            power_fg,
                        )),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(p.muted_foreground)
                        .when(!running, |el| el.opacity(0.0))
                        .child(duration_str),
                ),
        )
        // Unprotected traffic notice
        .when(is_unprotected, |el| {
            el.child(
                div()
                    .mx(px(14.0))
                    .mb(px(12.0))
                    .p(px(12.0))
                    .rounded(px(12.0))
                    .bg(p.warning.opacity(0.10))
                    .border_1()
                    .border_color(p.warning.opacity(0.25))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .text_xs()
                    .text_color(p.warning)
                    .child(cx.t("dashboard", "localProxyIsAvailableEnableACaptureModeBelow"))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("dash-enable-sysproxy")
                                    .px(px(10.0))
                                    .py(px(5.0))
                                    .rounded(px(6.0))
                                    .border_1()
                                    .border_color(p.warning.opacity(0.35))
                                    .cursor_pointer()
                                    .hover(move |st| st.bg(p.warning.opacity(0.15)))
                                    .on_click(move |_, _, cx| {
                                        sysproxy_entity
                                            .update(cx, |state, cx| state.toggle_sys_proxy(cx));
                                    })
                                    .child(cx.t("dashboard", "systemProxy")),
                            )
                            .child(
                                div()
                                    .id("dash-open-settings")
                                    .px(px(10.0))
                                    .py(px(5.0))
                                    .rounded(px(6.0))
                                    .cursor_pointer()
                                    .hover(move |st| st.bg(p.warning.opacity(0.10)))
                                    .on_click(move |_, _, cx| {
                                        settings_entity.update(cx, |state, cx| {
                                            state.set_tab(NavTab::Settings, cx);
                                        });
                                    })
                                    .child(cx.t("dashboard", "connectionSettings")),
                            ),
                    ),
            )
        })
        // Traffic metrics grid
        .child(
            div()
                .border_t_1()
                .border_color(p.border)
                .px(px(16.0))
                .py(px(14.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex_1()
                                .p(px(10.0))
                                .rounded(px(10.0))
                                .bg(p.muted.opacity(0.6))
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(p.muted_foreground)
                                        .child(cx.t("dashboard", "upload")),
                                )
                                .child(
                                    div()
                                        .text_sm()
                                        .font_semibold()
                                        .text_color(p.foreground)
                                        .child(traffic_up),
                                )
                                .child(
                                    div()
                                        .text_size(px(10.0))
                                        .text_color(p.muted_foreground)
                                        .child(total_up),
                                ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .p(px(10.0))
                                .rounded(px(10.0))
                                .bg(p.muted.opacity(0.6))
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(p.muted_foreground)
                                        .child(cx.t("dashboard", "download")),
                                )
                                .child(
                                    div()
                                        .text_sm()
                                        .font_semibold()
                                        .text_color(p.foreground)
                                        .child(traffic_down),
                                )
                                .child(
                                    div()
                                        .text_size(px(10.0))
                                        .text_color(p.muted_foreground)
                                        .child(total_down),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(8.0))
                        .bg(p.muted.opacity(0.45))
                        .text_size(px(11.0))
                        .text_color(p.muted_foreground)
                        .child("RAM")
                        .child(
                            div()
                                .font_medium()
                                .text_color(p.foreground)
                                .child(memory_str),
                        ),
                ),
        )
        // Subscription quota bar
        .when_some(quota_info, |el, (used, total, pct)| {
            el.child(
                div()
                    .border_t_1()
                    .border_color(p.border)
                    .px(px(16.0))
                    .py(px(12.0))
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_size(px(11.0))
                            .text_color(p.muted_foreground)
                            .child(format!("{} / {}", format_bytes(used), format_bytes(total)))
                            .child(format!("{:.0}%", pct)),
                    )
                    .child(
                        div()
                            .h(px(6.0))
                            .w_full()
                            .rounded_full()
                            .bg(p.muted)
                            .overflow_hidden()
                            .child(
                                div()
                                    .h_full()
                                    .w(gpui::relative((pct as f32) / 100.0))
                                    .rounded_full()
                                    .bg(p.primary),
                            ),
                    ),
            )
        });

    div()
        .size_full()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .px(px(24.0))
        .py(px(16.0))
        .overflow_hidden()
        // Page heading
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .text_xl()
                        .font_semibold()
                        .text_color(p.foreground)
                        .child(cx.t("dashboard", "overview")),
                )
                .when_some(announce, |el, text| {
                    el.child(
                        div()
                            .px(px(12.0))
                            .py(px(4.0))
                            .rounded_full()
                            .border_1()
                            .border_color(p.border)
                            .bg(p.card)
                            .text_xs()
                            .text_color(p.muted_foreground)
                            .child(text),
                    )
                }),
        )
        // Overview layout: Globe + Control Panel (or centered panel in Lite Mode)
        .child(if lite_mode {
            div()
                .flex_1()
                .min_h(px(0.0))
                .flex()
                .items_center()
                .justify_center()
                .child(control_panel)
        } else {
            div()
                .flex_1()
                .min_h(px(0.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(20.0))
                .child(div().flex_1().h_full().min_w(px(0.0)).child(globe_entity))
                .child(control_panel)
        })
}
