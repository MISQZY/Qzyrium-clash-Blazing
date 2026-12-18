//! Dashboard layout and breakpoints follow Electron DashboardPage.tsx and overview.css.

use crate::components::globe::GlobeView;
use crate::components::{app_tooltip, lucide_icon, render_emoji_text, tour_target_probe};
use crate::format::{format_bytes_locale, format_duration, format_speed_locale};
use crate::i18n::ActiveI18n;
use crate::state::{AppState, CoreState, NavTab};
use crate::theme::{ActiveQzyriumPalette, ThemeModeKind, globe_route_color, mix_hsla};
use gpui::{
    App, Entity, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement,
    Styled, Window, div, prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use gpui_component::scroll::ScrollableElement as _;
use qzyrium_core::{QuotaHealth, compute_subscription_health};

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
    style.font_family = "Science Gothic".into();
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

pub fn render_dashboard(
    state_entity: Entity<AppState>,
    globe_entity: Entity<GlobeView>,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let p = cx.palette().clone();
    let is_dark = p.mode == ThemeModeKind::Dark;
    let s = state_entity.read(cx);
    let running = s.core_status == CoreState::Running;
    let connecting = s.core_status == CoreState::Starting;
    let is_error = s.core_status == CoreState::Error;
    let switching = s.busy || connecting;
    let lite_mode = s.lite_dashboard;
    let viewport = window.viewport_size();
    let stacked = !lite_mode && viewport.width <= px(760.0);
    let narrow = viewport.width <= px(1000.0);
    let compact = viewport.height <= px(680.0);
    let tiny = viewport.height <= px(580.0);
    let rail = if s.sidebar_position.is_horizontal() {
        0.0
    } else if s.sidebar_open {
        256.0
    } else {
        64.0
    };
    let page_padding = if tiny {
        12.0
    } else if compact {
        16.0
    } else if viewport.width >= px(1800.0) {
        32.0
    } else if viewport.width >= px(1440.0) {
        28.0
    } else {
        24.0
    };
    let page_width = (f32::from(viewport.width) - rail - 2.0 * page_padding).max(1.0);
    let panel_width = if stacked {
        page_width
    } else if lite_mode {
        page_width.min(if viewport.width >= px(1600.0) { 420.0 } else { 360.0 })
    } else if narrow {
        248.0
    } else if viewport.width >= px(1800.0) {
        356.0
    } else if viewport.width >= px(1440.0) {
        328.0
    } else if viewport.width >= px(1200.0) {
        300.0
    } else {
        288.0
    };
    let only_vpn = s.only_vpn_traffic;
    let is_unprotected = running && !switching && !s.tun_enabled && !s.sys_proxy_enabled;
    let active_profile = s.active_profile().cloned();
    let announce = active_profile
        .as_ref()
        .and_then(|prof| prof.announce.clone());
    let support_url = active_profile
        .as_ref()
        .and_then(|prof| prof.support_url.clone());
    let dense_panel = is_unprotected || announce.is_some();

    let responsive = |normal, short, smallest| {
        if tiny || (compact && dense_panel) {
            smallest
        } else if compact || dense_panel {
            short
        } else {
            normal
        }
    };
    let section_padding = responsive(if narrow { 14.0 } else { 16.0 }, 12.0, 10.0);
    let duration_size = responsive(24.0, if dense_panel { 18.0 } else { 20.0 }, 16.0);
    let icon_size = responsive(48.0, if dense_panel { 32.0 } else { 36.0 }, 26.0);
    let power_size = if tiny || (dense_panel && compact) {
        64.0
    } else if dense_panel {
        88.0
    } else if compact {
        96.0
    } else {
        128.0
    };
    let animate = window.is_window_active() && !crate::components::reduced_motion();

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

    let locale = cx.locale().to_string();
    let traffic_down_rate = format_speed_locale(if running { s.traffic.down } else { 0 }, &locale);
    let traffic_up_rate = format_speed_locale(if running { s.traffic.up } else { 0 }, &locale);

    let metric = |vpn: u64, total: u64, sampled: u64, key: &str| {
        let vpn = if running { vpn } else { 0 };
        let total = if running { total.max(vpn).max(sampled) } else { 0 };
        let title = format!("{} · {}", cx.t("dashboard", key), cx.t("dashboard", "trafficBreakdown"));
        let lines = [
            (cx.t("dashboard", "trafficVpn"), format_bytes_locale(vpn, &locale)),
            (cx.t("dashboard", "trafficTotal"), format_bytes_locale(total, &locale)),
        ];
        let tip = move |window: &mut Window, cx: &mut App| {
            let title = title.clone();
            let lines = lines.clone();
            gpui_component::tooltip::Tooltip::element(move |_, cx| {
                let p = cx.palette();
                div().flex().flex_col().min_w(px(160.)).max_w(px(280.)).gap(px(4.)).py(px(4.))
                    .text_size(px(11.)).whitespace_normal()
                    .child(div().font_semibold().pb(px(4.)).border_b_1().border_color(p.border).child(title.clone()))
                    .children(lines.iter().map(|(label, value)| {
                        div().flex().justify_between().gap(px(12.))
                            .child(div().text_color(p.muted_foreground).child(label.clone()))
                            .child(div().font_family("Consolas").child(value.clone()))
                    }))
            }).build(window, cx)
        };
        (if only_vpn { vpn } else { total }, tip)
    };
    let (disp_down, down_tip) = metric(s.traffic_accounting.vpn_down, s.connections_ui.download_total, s.session_download, "download");
    let (disp_up, up_tip) = metric(s.traffic_accounting.vpn_up, s.connections_ui.upload_total, s.session_upload, "upload");
    let total_down = format_bytes_locale(disp_down, &locale);
    let total_up = format_bytes_locale(disp_up, &locale);
    let traffic_gap = responsive(if narrow { 8.0 } else { 12.0 }, 8.0, 6.0);
    let column_width = (panel_width - 2.0 - 2.0 * section_padding - traffic_gap) * 0.5;
    let down_font_sz = traffic_value_font_size(&total_down, column_width, window);
    let up_font_sz = traffic_value_font_size(&total_up, column_width, window);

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

    let globe_routes = s.globe_locations.routes.clone();
    let pending = s.globe_locations.pending_nodes.clone();
    let route_count = globe_routes.len() + pending.len();
    let globe_note = s.globe_locations.status_note.clone();
    let pinned_route = s.globe_pinned_route.clone();
    let hovered_route = s.globe_hovered_route.clone();
    let emoji_paths = s.emoji_paths.clone();
    let tour_open = s.tour_open;
    let traffic_tooltip = if only_vpn {
        cx.t("dashboard", "trafficExplanationVpn")
    } else {
        cx.t("dashboard", "trafficExplanationAll")
    };

    let toggle_entity = state_entity.clone();
    let sysproxy_entity = state_entity.clone();
    let tun_entity = state_entity.clone();
    let settings_entity = state_entity.clone();
    let support_entity = state_entity.clone();

    // Exact Electron 4-state Power Button styling from `components.css`
    let (power_bg, power_fg, power_border, status_color) = if switching {
        (
            mix_hsla(p.primary, 0.12, p.card),
            p.primary,
            mix_hsla(p.primary, 0.60, p.border),
            p.primary,
        )
    } else if is_error {
        (
            mix_hsla(p.destructive, 0.10, p.card),
            p.destructive,
            mix_hsla(p.destructive, 0.60, p.border),
            p.destructive,
        )
    } else if running {
        (p.primary, p.primary_foreground, p.primary, p.primary)
    } else {
        (p.muted, p.muted_foreground, p.border, p.muted_foreground)
    };

    let map_note_text: Option<String> = match globe_note.as_deref() {
        Some("locating") => Some(cx.t("dashboard", "locatingRoutes")),
        Some("originUnavailable") => Some(cx.t("dashboard", "originUnavailable")),
        Some("geoipUnavailable") => Some(cx.t("dashboard", "geoipUnavailable")),
        Some("direct") => Some(cx.t("dashboard", "directConnection")),
        _ => None,
    };

    let control_panel = div()
        .id("overview-control-panel")
        .w(px(panel_width))
        .when(stacked, |el| el.w_full())
        .flex_shrink_1()
        .min_h(px(0.0))
        .when(!stacked && !lite_mode, |el| el.overflow_y_scroll())
        .rounded(px(16.0))
        .border_1()
        .border_color(p.border)
        .bg(p.card)
        .flex()
        .flex_col()
        // Power section
        .child(
            div()
                .flex_shrink_0()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(responsive(12.0, if dense_panel { 6.0 } else { 8.0 }, 4.0)))
                .pt(px(responsive(18.0, if dense_panel { 10.0 } else { 12.0 }, 6.0)))
                .pb(px(responsive(14.0, if dense_panel { 8.0 } else { 10.0 }, 4.0)))
                .px(px(responsive(if narrow { 16.0 } else { 20.0 }, 14.0, 12.0)))
                .child(
                    div()
                        .min_h(px(20.0))
                        .text_sm()
                        .font_medium()
                        .text_color(status_color)
                        .child(status_label),
                )
                .child(
                    div()
                        .id("overview-power-btn")
                        .relative()
                        .size(px(power_size))
                        .flex_shrink_0()
                        .rounded_full()
                        .border_1()
                        .border_color(power_border)
                        .bg(power_bg)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(tour_target_probe("connect", tour_open))
                        .cursor(if switching {
                            gpui::CursorStyle::OperationNotAllowed
                        } else {
                            gpui::CursorStyle::PointingHand
                        })
                        .when(running && !switching, |el| {
                            el.group("power-btn").child(
                                div()
                                    .absolute()
                                    .inset(px(-7.0))
                                    .rounded_full()
                                    .border_2()
                                    .border_color(p.primary.opacity(0.45))
                                    .group_hover("power-btn", move |s| {
                                        s.inset(px(-9.0)).border_color(p.primary.opacity(0.9))
                                    }),
                            )
                        })
                        .when(switching, |el| {
                            el.child(
                                div()
                                    .absolute()
                                    .inset(px(-5.0))
                                    .rounded_full()
                                    .border(px(4.0))
                                    .border_color(p.primary.opacity(0.08)),
                            )
                        })
                        .when(!switching, |el| {
                            let hover_bg = if running {
                                mix_hsla(p.primary, 0.82, p.primary_foreground)
                            } else {
                                mix_hsla(p.primary, 0.10, p.muted)
                            };
                            el.hover(move |st| st.bg(hover_bg).border_color(p.primary).top(px(-1.0)))
                                .active(|st| st.top(px(1.0)))
                        })
                        .on_click(move |_, _, cx| {
                            toggle_entity.update(cx, |state, cx| state.toggle_kernel(cx));
                        })
                        .child(if switching && animate {
                            crate::components::directed_rotating_icon(
                                "power-spin",
                                "loader-circle",
                                gpui::px(icon_size),
                                power_fg,
                                running,
                            )
                            .into_any_element()
                        } else {
                            lucide_icon(
                                if switching { "loader-circle" } else { "power" },
                                px(icon_size),
                                power_fg,
                            )
                            .into_any_element()
                        }),
                )
                // 24px normal-weight monospace duration; invisible when stopped (matches Electron)
                .child(
                    div()
                        .text_size(px(duration_size))
                        .line_height(px(duration_size * 1.2))
                        .font_family("Consolas")
                        .font_normal()
                        .text_color(p.foreground)
                        .opacity(if running { 1.0 } else { 0.0 })
                        .child(duration_str),
                ),
        )
        // Unprotected traffic notice (matching Electron DashboardPage.tsx + quick TUN toggle)
        .when(is_unprotected, |el| {
            let banner_pad = if tiny || compact { 8.0 } else { 10.0 };
            let banner_mb = if tiny || compact { 6.0 } else { 10.0 };
            el.child(
                div()
                    .flex_shrink_0()
                    .mx(px(12.0))
                    .mb(px(banner_mb))
                    .p(px(banner_pad))
                    .rounded(px(10.0))
                    .bg(mix_hsla(p.warning, 0.16, p.card))
                    .border_1()
                    .border_color(p.warning.opacity(0.28))
                    .flex()
                    .flex_col()
                    .gap(px(if tiny || compact { 4.0 } else { 6.0 }))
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
                            .child(
                                div()
                                    .id("enable-sysproxy-quick")
                                    .px(px(8.0))
                                    .py(px(4.0))
                                    .rounded(px(6.0))
                                    .border_1()
                                    .border_color(p.warning.opacity(0.35))
                                    .text_color(p.warning)
                                    .text_size(px(11.0))
                                    .font_medium()
                                    .whitespace_nowrap()
                                    .cursor_pointer()
                                    .hover(move |st| st.bg(p.warning.opacity(0.18)))
                                    .on_click(move |_, _, cx| {
                                        sysproxy_entity.update(cx, |s, cx| {
                                            s.set_connection_routing("sysproxy", cx);
                                        });
                                    })
                                    .child(cx.t("dashboard", "systemProxy")),
                            )
                            .child(
                                div()
                                    .id("enable-tun-quick")
                                    .px(px(8.0))
                                    .py(px(4.0))
                                    .rounded(px(6.0))
                                    .border_1()
                                    .border_color(p.warning.opacity(0.35))
                                    .text_color(p.warning)
                                    .text_size(px(11.0))
                                    .font_medium()
                                    .whitespace_nowrap()
                                    .cursor_pointer()
                                    .hover(move |st| st.bg(p.warning.opacity(0.18)))
                                    .on_click(move |_, _, cx| {
                                        tun_entity.update(cx, |s, cx| {
                                            s.set_connection_routing("tun", cx);
                                        });
                                    })
                                    .child("TUN"),
                            )
                            .child(
                                div()
                                    .id("open-settings-quick")
                                    .px(px(8.0))
                                    .py(px(4.0))
                                    .rounded(px(6.0))
                                    .text_color(p.warning)
                                    .text_size(px(11.0))
                                    .whitespace_nowrap()
                                    .cursor_pointer()
                                    .hover(move |st| st.bg(p.warning.opacity(0.12)))
                                    .on_click(move |_, _, cx| {
                                        settings_entity.update(cx, |s, cx| {
                                            s.set_tab(NavTab::Settings, cx);
                                        });
                                    })
                                    .child(cx.t("dashboard", "connectionSettings")),
                            ),
                    ),
            )
        })
        // Session Traffic Metrics: Centered header + 2 centered columns, muted arrows, sans auto-fit totals
        .child(
            div()
                .flex_shrink_0()
                .px(px(section_padding))
                .py(px(responsive(13.0, 9.0, 6.0)))
                .border_t_1()
                .border_color(p.border)
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_xs()
                                .font_medium()
                                .text_color(p.muted_foreground)
                                .child(cx.t("dashboard", "sessionTraffic")),
                        )
                        .child(
                            div()
                                .id("dashboard-traffic-help")
                                .p(px(2.0))
                                .rounded_full()
                                .cursor_pointer()
                                .tooltip(app_tooltip(traffic_tooltip))
                                .child(lucide_icon(
                                    "circle-question-mark",
                                    px(12.0),
                                    p.muted_foreground.opacity(0.60),
                                )),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_start()
                        .gap(px(traffic_gap))
                        // Download column (FIRST, centered)
                        .child(
                            div()
                                .id("traffic-down").tooltip(down_tip)
                                .flex_1()
                                .min_w(px(0.0))
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .gap(px(6.0))
                                        .child(lucide_icon(
                                            "arrow-down",
                                            px(16.0),
                                            p.muted_foreground,
                                        ))
                                        .child(
                                            div()
                                                .text_xs()
                                                .line_height(px(16.0))
                                                .text_color(p.muted_foreground)
                                                .child(cx.t("dashboard", "download")),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_size(px(down_font_sz))
                                        .mt(px(2.0))
                                        .line_height(px(26.4))
                                        .font_medium()
                                        .text_color(p.foreground)
                                        .whitespace_nowrap()
                                        .child(total_down),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(p.muted_foreground)
                                        .whitespace_nowrap()
                                        .child(traffic_down_rate),
                                ),
                        )
                        // Upload column (SECOND, centered)
                        .child(
                            div()
                                .id("traffic-up").tooltip(up_tip)
                                .flex_1()
                                .min_w(px(0.0))
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .gap(px(6.0))
                                        .child(lucide_icon(
                                            "arrow-up",
                                            px(16.0),
                                            p.muted_foreground,
                                        ))
                                        .child(
                                            div()
                                                .text_xs()
                                                .line_height(px(16.0))
                                                .text_color(p.muted_foreground)
                                                .child(cx.t("dashboard", "upload")),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_size(px(up_font_sz))
                                        .mt(px(2.0))
                                        .line_height(px(26.4))
                                        .font_medium()
                                        .text_color(p.foreground)
                                        .whitespace_nowrap()
                                        .child(total_up),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(p.muted_foreground)
                                        .whitespace_nowrap()
                                        .child(traffic_up_rate),
                                ),
                        ),
                ),
        )
        // Subscription Usage Bar matching Electron's exact top row + 6px bar
        .when_some(sub_health, |el, health| {
            let bar_color = match health.quota_state {
                Some(QuotaHealth::Exhausted) => p.destructive,
                Some(QuotaHealth::Near) => p.warning,
                _ => p.primary,
            };
            el.child(
                div()
                    .px(px(section_padding))
                    .py(px(responsive(8.0, 6.0, 4.0)))
                    .border_t_1()
                    .border_color(p.border)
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
                                    .font_family("Consolas")
                                    .when(health.total > 0, |r| {
                                        r.child(div().text_color(p.muted_foreground).child(
                                            format!(
                                                "{} / {}",
                                                format_bytes_locale(health.used, &locale),
                                                format_bytes_locale(health.total, &locale)
                                            ),
                                        ))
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
                        col.child(
                            div()
                                .w_full()
                                .h(px(6.0))
                                .rounded_full()
                                .bg(p.muted)
                                .overflow_hidden()
                                .child(
                                    div()
                                        .h_full()
                                        .w(gpui::relative(
                                            (health.percent as f32 / 100.0).clamp(0.0, 1.0),
                                        ))
                                        .rounded_full()
                                        .bg(bar_color),
                                ),
                        )
                    }),
            )
        })
        // Provider Support link matching Electron (`h-9 rounded-xl bg-secondary/80 border-border/80` + external-link)
        .when_some(support_url, |el, url| {
            el.child(
                div()
                    .px(px(responsive(if narrow { 14.0 } else { 16.0 }, 12.0, 10.0)))
                    .py(px(responsive(9.0, 7.0, 5.0)))
                    .border_t_1()
                    .border_color(p.border)
                    .child(
                        div()
                            .id("dashboard-support-btn")
                            .w_full()
                            .h(px(responsive(36.0, 32.0, 28.0)))
                            .px(px(12.0))
                            .rounded(px(12.0))
                            .bg(p.secondary.opacity(0.80))
                            .border_1()
                            .border_color(p.border.opacity(0.80))
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_xs()
                            .font_medium()
                            .text_color(p.foreground)
                            .cursor_pointer()
                            .hover(move |st| st.bg(p.secondary))
                            .on_click(move |_, _, cx| {
                                let _ = support_entity
                                    .read(cx)
                                    .services
                                    .hooks
                                    .open_external_url(url.clone());
                            })
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(lucide_icon(
                                        "tabler/headset",
                                        px(16.0),
                                        p.muted_foreground,
                                    ))
                                    .child(cx.t("dashboard", "support")),
                            )
                            .child(lucide_icon("external-link", px(14.0), p.muted_foreground)),
                    ),
            )
        });

    // Right column: floating control card + 51px DashboardMapNotes directly underneath (`overview.css`)
    let right_column = div()
        .relative()
        .when(!stacked, |el| {
            el.max_h_full().min_h(px(0.0)).overflow_hidden()
        })
        .when(stacked, |el| el.w_full().flex_shrink_0())
        .flex()
        .flex_col()
        .items_center()
        .when(lite_mode, |col| {
            col.when_some(announce.clone(), |c, msg| {
                c.child(
                    div()
                        .id("lite-announce")
                        .max_w(px(panel_width))
                        .max_h(px((f32::from(viewport.height) * 0.25).min(160.0)))
                        .line_height(px(15.525))
                        .flex_shrink_0()
                        .mb(px(if tiny { 8.0 } else { 12.0 }))
                        .px(px(10.0))
                        .py(px(5.0))
                        .rounded(px(8.0))
                        .bg(p.card)
                        .border_1()
                        .border_color(p.border)
                        .text_size(px(11.5))
                        .text_color(p.foreground)
                        .text_center()
                        .child(msg)
                        .overflow_y_scrollbar(),
                )
            })
        })
        .child(control_panel)
        .when(!lite_mode, |col| {
            col.child(
                div()
                    .flex_shrink_0()
                    .id("overview-map-notes")
                    .w(px(panel_width))
                    .when(stacked, |el| el.w_full())
                    .h(px(51.0))
                    .when(!stacked, |el| el.overflow_y_scroll())
                    .when(stacked, |el| el.overflow_hidden())
                    .pt(px(responsive(6.0, 4.0, 2.0)))
                    .px(px(if compact { 4.0 } else { 8.0 }))
                    .text_center()
                    .text_size(px(11.0))
                    .line_height(px(15.0))
                    .text_color(p.muted_foreground)
                    .when_some(map_note_text, |n, txt| n.child(txt)),
            )
        });

    let route_border_default = mix_hsla(p.foreground, 0.20, p.border);

    // Exact Electron `.overview-page` (`padding: 16px 24px; gap: 12px`) + `.page-heading` + `.overview-layout`
    div()
        .size_full()
        .px(px(page_padding))
        .py(px(responsive(16.0, 12.0, 8.0)))
        .flex()
        .flex_col()
        .gap(px(responsive(12.0, 8.0, 6.0)))
        .overflow_hidden()
        // 1. Flex Header Row (`<header class="page-heading">`)
        .child(
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(14.0))
                .child(crate::components::page_heading(
                    cx.t("dashboard", "overview"),
                    &p,
                ))
                .when(!lite_mode, |hdr| {
                    hdr.when_some(announce, |h, msg| {
                        h.child(
                            div()
                                .id("overview-announce")
                                .max_w(px((page_width - 160.0).clamp(160.0, 560.0)))
                                .max_h(px((f32::from(viewport.height) * 0.5).min(320.0)))
                                .line_height(px(15.525))
                                .px(px(10.0))
                                .py(px(5.0))
                                .rounded(px(8.0))
                                .bg(p.card)
                                .border_1()
                                .border_color(p.border)
                                .text_size(px(11.5))
                                .text_color(p.foreground)
                                .child(msg)
                                .overflow_y_scrollbar(),
                        )
                    })
                }),
        )
        // 2. Main Overview Layout (`.overview-layout`)
        .child(
            div()
                .relative()
                .flex_1()
                .min_h(px(0.0))
                .w_full()
                .id("overview-layout")
                .when(stacked, |layout| {
                    layout.overflow_y_scroll().flex().flex_col().gap(px(16.0))
                })
                .when(!lite_mode, |layout| {
                    layout.child(
                        div()
                            .when(stacked, |globe| {
                                globe.relative().h(px(460.0)).w_full().flex_shrink_0()
                            })
                            .when(!stacked, |globe| globe.absolute().inset_0())
                            // Full-bleed 3D Globe spanning `.overview-layout` (hidden in Lite mode)
                            .child(div().absolute().inset_0().child(globe_entity))
                            // Bottom-center `.globe-footer` route list in left globe region
                            .when(running && route_count > 0, |el| {
                                el.child(
                                    div()
                                        .absolute()
                                        .bottom(px(4.0))
                                        .left(px(12.0))
                                        .right(px(crate::components::globe::reserved_width(
                                            viewport.width,
                                        ) + 12.0))
                                        .flex()
                                        .justify_center()
                                        .child(
                                            div()
                                                .id("overview-routes")
                                                .w(px(if viewport.width >= px(1600.0) { 420.0 } else { 340.0 }))
                                                .max_w_full()
                                                .max_h(px(114.0))
                                                .when(route_count > 3, |el| el.pr(px(8.0)))
                                                .flex()
                                                .flex_col()
                                                .gap(px(6.0))
                                                .overflow_y_scrollbar()
                                                .children(globe_routes.into_iter().map(|route| {
                                                    let rcol = globe_route_color(
                                                        route.color_index,
                                                        is_dark,
                                                    );
                                                    let is_pinned = pinned_route.as_deref()
                                                        == Some(route.id.as_str());
                                                    let is_hovered = hovered_route.as_deref()
                                                        == Some(route.id.as_str());
                                                    let rid_click = route.id.clone();
                                                    let st_click = state_entity.clone();
                                                    let st_hover = state_entity.clone();
                                                    let rid_hover = route.id.clone();
                                                    let delay_str = route.delay.filter(|&d| d > 0)
                                                        .map(|d| cx.t_args("dashboard", "latency", &[("value", &d.to_string())]));
                                                    let path = crate::components::globe::route_path(&route, cx.locale());
                                                    let title = format!("{path}\n{}", route.name);
                                                    let p_h = p.clone();
                                                    let active_bg =
                                                        mix_hsla(p.primary, 0.06, p.card);
                                                    let active_border =
                                                        mix_hsla(p.primary, 0.55, p.border);

                                                    div()
                                                        .id(gpui::SharedString::from(format!(
                                                            "globe-route-{}",
                                                            route.id
                                                        )))
                                                        .tooltip(app_tooltip(title))
                                                        .flex_shrink_0()
                                                        .w_full()
                                                        .min_h(px(32.0))
                                                        .px(px(8.0))
                                                        .py(px(6.0))
                                                        .rounded(px(4.0))
                                                        .bg(if is_pinned || is_hovered {
                                                            active_bg
                                                        } else {
                                                            p.card
                                                        })
                                                        .border_1()
                                                        .border_color(if is_pinned || is_hovered {
                                                            active_border
                                                        } else {
                                                            route_border_default
                                                        })
                                                        .flex()
                                                        .items_center()
                                                        .justify_between()
                                                        .gap(px(8.0))
                                                        .cursor_pointer()
                                                        .hover(move |st| {
                                                            st.border_color(mix_hsla(
                                                                p_h.primary,
                                                                0.55,
                                                                p_h.border,
                                                            ))
                                                            .bg(mix_hsla(
                                                                p_h.primary,
                                                                0.06,
                                                                p_h.card,
                                                            ))
                                                        })
                                                        .on_hover(move |hovered, _, cx| {
                                                            st_hover.update(cx, |s, cx| {
                                                                if *hovered {
                                                                    s.globe_hovered_route =
                                                                        Some(rid_hover.clone());
                                                                } else if s
                                                                    .globe_hovered_route
                                                                    .as_ref()
                                                                    == Some(&rid_hover)
                                                                {
                                                                    s.globe_hovered_route = None;
                                                                }
                                                                cx.notify();
                                                            });
                                                        })
                                                        .on_click(move |_, _, cx| {
                                                            st_click.update(cx, |s, cx| {
                                                                if s.globe_pinned_route.as_deref()
                                                                    == Some(&rid_click)
                                                                {
                                                                    s.globe_pinned_route = None;
                                                                } else {
                                                                    s.globe_pinned_route =
                                                                        Some(rid_click.clone());
                                                                }
                                                                cx.notify();
                                                            });
                                                        })
                                                        .child(
                                                            div()
                                                                .flex_1()
                                                                .min_w(px(0.0))
                                                                .flex()
                                                                .items_center()
                                                                .gap(px(8.0))
                                                                .child(
                                                                    div()
                                                                        .size(px(5.0))
                                                                        .rounded_full()
                                                                        .flex_shrink_0()
                                                                        .bg(rcol),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .flex_1()
                                                                        .min_w(px(0.0))
                                                                        .text_size(px(11.0))
                                                                        .text_color(p.foreground)
                                                                        .overflow_hidden()
                                                                        .child(render_emoji_text(
                                                                            &route.name,
                                                                            &emoji_paths,
                                                                            12.0,
                                                                        )),
                                                                ),
                                                        )
                                                        .when_some(delay_str, |card, delay_str| {
                                                            card.child(
                                                                div()
                                                                    .flex_shrink_0()
                                                                    .text_size(px(11.0))
                                                                    .pl(px(8.0))
                                                                    .text_color(p.muted_foreground)
                                                                    .child(delay_str),
                                                            )
                                                        })
                                                }))
                                                .children(pending.into_iter().enumerate().map(|(i, name)| {
                                                    div()
                                                        .id(("globe-pending", i))
                                                        .tooltip(app_tooltip(name.clone()))
                                                        .flex_shrink_0()
                                                        .w_full()
                                                        .px(px(8.0))
                                                        .py(px(6.0))
                                                        .text_size(px(11.0))
                                                        .text_color(p.muted_foreground)
                                                        .overflow_hidden()
                                                        .child(render_emoji_text(&name, &emoji_paths, 12.0))
                                                })),
                                        ),
                                )
                            }),
                    )
                })
                // Floating Control Column: centered in Lite mode, anchored RIGHT in Globe mode
                .child(if stacked {
                    right_column.into_any_element()
                } else if lite_mode {
                    div()
                        .id("overview-lite-scroll")
                        .size_full()
                        .overflow_y_scroll()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(right_column)
                        .into_any_element()
                } else {
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .right_0()
                        .max_h_full()
                        .overflow_hidden()
                        .flex()
                        .items_center()
                        .child(right_column)
                        .into_any_element()
                }),
        )
}
