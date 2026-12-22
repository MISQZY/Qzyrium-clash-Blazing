//! Dashboard layout and breakpoints follow Electron DashboardPage.tsx and overview.css.

mod control_panel;
mod globe_footer;
mod traffic;
mod traffic_chart;

pub use traffic_chart::TrafficChartTooltipView;

use crate::components::globe::GlobeView;
use crate::i18n::ActiveI18n;
use crate::state::{AppState, CoreState};
use crate::theme::ActiveQzyriumPalette;
use control_panel::render_control_panel;
use globe_footer::render_globe_panel;
use gpui::{
    App, Entity, InteractiveElement, IntoElement, ParentElement, Pixels, StatefulInteractiveElement,
    Styled, Window, div, prelude::FluentBuilder as _, px,
};
use traffic::render_announce_box;

struct DashboardLayout {
    lite_mode: bool,
    stacked: bool,
    narrow: bool,
    compact: bool,
    tiny: bool,
    dense_panel: bool,
    page_padding: f32,
    page_width: f32,
    panel_width: f32,
    section_padding: f32,
    duration_size: f32,
    power_size: f32,
    viewport_width: Pixels,
    viewport_height: Pixels,
}

impl DashboardLayout {
    fn from_state(s: &AppState, window: &Window) -> Self {
        let running = s.core_status == CoreState::Running;
        let connecting = s.core_status == CoreState::Starting;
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
            page_width.min(if viewport.width >= px(1600.0) {
                420.0
            } else {
                360.0
            })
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
        let is_unprotected = running && !switching && !s.tun_enabled && !s.sys_proxy_enabled;
        let has_announce = s
            .active_profile()
            .and_then(|prof| prof.announce.as_ref())
            .is_some();
        // `announce` only lives inside the control column in Lite mode; in Globe mode it sits in the page header.
        let dense_panel = is_unprotected || (lite_mode && has_announce);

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
        let power_size = if tiny || (dense_panel && compact) {
            84.0
        } else if dense_panel || compact {
            112.0
        } else {
            136.0
        };

        Self {
            lite_mode,
            stacked,
            narrow,
            compact,
            tiny,
            dense_panel,
            page_padding,
            page_width,
            panel_width,
            section_padding,
            duration_size,
            power_size,
            viewport_width: viewport.width,
            viewport_height: viewport.height,
        }
    }

    fn responsive(&self, normal: f32, short: f32, smallest: f32) -> f32 {
        if self.tiny || (self.compact && self.dense_panel) {
            smallest
        } else if self.compact || self.dense_panel {
            short
        } else {
            normal
        }
    }
}

pub fn render_dashboard(
    state_entity: Entity<AppState>,
    globe_entity: Entity<GlobeView>,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let p = cx.palette().clone();
    let s = state_entity.read(cx);
    let layout = DashboardLayout::from_state(s, window);
    let announce = s.active_profile().and_then(|prof| prof.announce.clone());
    let globe_note = s.globe_locations.status_note.clone();

    let map_note_text: Option<String> = match globe_note.as_deref() {
        Some("locating") => Some(cx.t("dashboard", "locatingRoutes")),
        Some("originUnavailable") => Some(cx.t("dashboard", "originUnavailable")),
        Some("geoipUnavailable") => Some(cx.t("dashboard", "geoipUnavailable")),
        Some("direct") => Some(cx.t("dashboard", "directConnection")),
        _ => None,
    };

    let control_panel =
        render_control_panel(&p, &state_entity, &globe_entity, &layout, window, cx);

    // Right column: floating control card + 51px DashboardMapNotes directly underneath (`overview.css`)
    let right_column = div()
        .relative()
        .when(!layout.stacked, |el| {
            el.max_h_full().min_h(px(0.0)).overflow_hidden()
        })
        .when(layout.stacked, |el| el.w_full().flex_shrink_0())
        .flex()
        .flex_col()
        .items_center()
        .when(layout.lite_mode, |col| {
            col.when_some(announce.clone(), |c, msg| {
                c.child(render_announce_box(
                    &p,
                    "lite-announce",
                    msg,
                    layout.panel_width,
                    (f32::from(layout.viewport_height) * 0.25).min(160.0),
                    Some(if layout.tiny { 8.0 } else { 12.0 }),
                ))
            })
        })
        .child(control_panel)
        .when(!layout.lite_mode, |col| {
            col.child(
                div()
                    .flex_shrink_0()
                    .id("overview-map-notes")
                    .w(px(layout.panel_width))
                    .when(layout.stacked, |el| el.w_full())
                    .h(px(51.0))
                    .when(!layout.stacked, |el| el.overflow_y_scroll())
                    .when(layout.stacked, |el| el.overflow_hidden())
                    .pt(px(layout.responsive(6.0, 4.0, 2.0)))
                    .px(px(if layout.compact { 4.0 } else { 8.0 }))
                    .text_center()
                    .text_size(px(11.0))
                    .line_height(px(15.0))
                    .text_color(p.muted_foreground)
                    .when_some(map_note_text, |n, txt| n.child(txt)),
            )
        });

    let desktop_globe = (!layout.lite_mode && !layout.stacked).then(|| globe_entity.clone());

    // Full-bleed `.overview-page` so the zoomed globe runs seamlessly edge-to-edge
    // behind the heading, right control card, and route pill without inner box clipping.
    div()
        .relative()
        .size_full()
        .overflow_hidden()
        .when_some(desktop_globe, |el, globe| {
            el.child(div().absolute().inset_0().overflow_hidden().child(globe))
        })
        .child(
            div()
                .relative()
                .size_full()
                .px(px(layout.page_padding))
                .py(px(layout.responsive(16.0, 12.0, 8.0)))
                .flex()
                .flex_col()
                .gap(px(layout.responsive(12.0, 8.0, 6.0)))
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
                        .when(!layout.lite_mode, |hdr| {
                            hdr.when_some(announce, |h, msg| {
                                h.child(render_announce_box(
                                    &p,
                                    "overview-announce",
                                    msg,
                                    (layout.page_width - 160.0).clamp(160.0, 560.0),
                                    (f32::from(layout.viewport_height) * 0.5).min(320.0),
                                    None,
                                ))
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
                        .when(layout.stacked, |el| {
                            el.overflow_y_scroll().flex().flex_col().gap(px(16.0))
                        })
                        .when(!layout.lite_mode, |el| {
                            el.child(render_globe_panel(
                                &p,
                                &state_entity,
                                globe_entity,
                                &layout,
                                cx,
                            ))
                        })
                        // Floating Control Column: centered in Lite mode, anchored RIGHT in Globe mode
                        .child(if layout.stacked {
                            right_column.into_any_element()
                        } else if layout.lite_mode {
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
                ),
        )
}
