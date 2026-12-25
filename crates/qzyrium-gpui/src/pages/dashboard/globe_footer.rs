use super::DashboardLayout;
use crate::components::globe::GlobeView;
use crate::components::{app_tooltip, render_emoji_text};
use crate::i18n::ActiveI18n;
use crate::state::{AppState, CoreState};
use crate::theme::{mix_hsla, QzyriumPalette};
use gpui::{
    div, prelude::FluentBuilder as _, px, App, Div, Entity, InteractiveElement, ParentElement,
    StatefulInteractiveElement, Styled,
};
use gpui_component::scroll::ScrollableElement as _;

fn render_globe_routes_footer(
    p: &QzyriumPalette,
    state_entity: &Entity<AppState>,
    layout: &DashboardLayout,
    cx: &App,
) -> Div {
    let route_border_default = crate::components::card_border_color(p);
    let s = state_entity.read(cx);
    let globe_routes = s.globe_locations.routes.clone();
    let pending = s.globe_locations.pending_nodes.clone();
    let route_count = globe_routes.len() + pending.len();
    let pinned_route = s.globe_pinned_route.clone();
    let hovered_route = s.globe_hovered_route.clone();
    let emoji_paths = s.emoji_paths.clone();

    let base_width = if layout.content_width >= px(1320.0) {
        420.0
    } else {
        340.0
    };
    const SCROLL_GUTTER: f32 = 20.0;

    // Bottom-center `.globe-footer` route list in left globe region
    div()
        .absolute()
        .bottom(px(4.0))
        .left(px(12.0))
        .right(px(if layout.stacked {
            12.0
        } else {
            layout.reserved_width + 12.0
        }))
        .flex()
        .justify_center()
        .child(
            div()
                .id("overview-routes")
                .w(px(if route_count > 3 {
                    base_width + SCROLL_GUTTER
                } else {
                    base_width
                }))
                .max_w_full()
                .max_h(px(114.0))
                .when(route_count > 3, |el| el.pr(px(SCROLL_GUTTER)))
                .flex()
                .flex_col()
                .gap(px(6.0))
                .overflow_y_scrollbar()
                .children(globe_routes.into_iter().map(|route| {
                    let rcol = p.globe_route_color(route.color_index);
                    let is_pinned = pinned_route.as_deref() == Some(route.id.as_str());
                    let is_hovered = hovered_route.as_deref() == Some(route.id.as_str());
                    let rid_click = route.id.clone();
                    let st_click = state_entity.clone();
                    let st_hover = state_entity.clone();
                    let rid_hover = route.id.clone();
                    let delay_str = route
                        .delay
                        .filter(|&d| d > 0)
                        .map(|d| cx.t_args("dashboard", "latency", &[("value", &d.to_string())]));
                    let path = crate::components::globe::route_path(&route, cx.locale());
                    let title = format!("{path}\n{}", route.name);
                    let p_h = p.clone();
                    let p_a = p.clone();
                    let active_bg = mix_hsla(p.primary, 0.12, p.card);
                    let active_border = p.primary.opacity(0.45);

                    div()
                        .id(gpui::SharedString::from(format!(
                            "globe-route-{}",
                            route.id
                        )))
                        .tooltip(app_tooltip(title))
                        .flex_shrink_0()
                        .w_full()
                        .min_h(px(32.0))
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(10.0))
                        .bg(if is_pinned || is_hovered {
                            active_bg
                        } else {
                            p.card.opacity(0.92)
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
                            st.border_color(p_h.primary.opacity(0.45)).bg(mix_hsla(
                                p_h.primary,
                                0.10,
                                p_h.card,
                            ))
                        })
                        .active(move |st| {
                            st.border_color(p_a.primary.opacity(0.55)).bg(mix_hsla(
                                p_a.primary,
                                0.16,
                                p_a.card,
                            ))
                        })
                        .on_hover(move |hovered, _, cx| {
                            st_hover.update(cx, |s, cx| {
                                if *hovered {
                                    s.globe_hovered_route = Some(rid_hover.clone());
                                } else if s.globe_hovered_route.as_ref() == Some(&rid_hover) {
                                    s.globe_hovered_route = None;
                                }
                                cx.notify();
                            });
                        })
                        .on_click(move |_, _, cx| {
                            st_click.update(cx, |s, cx| {
                                if s.globe_pinned_route.as_deref() == Some(&rid_click) {
                                    s.globe_pinned_route = None;
                                } else {
                                    s.globe_pinned_route = Some(rid_click.clone());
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
                                .child(div().size(px(5.0)).rounded_full().flex_shrink_0().bg(rcol))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .text_size(px(11.0))
                                        .text_color(p.foreground)
                                        .overflow_hidden()
                                        .child(render_emoji_text(&route.name, &emoji_paths, 12.0)),
                                ),
                        )
                        .when_some(delay_str, |card, delay_str| {
                            card.child(
                                div()
                                    .flex_shrink_0()
                                    .text_size(px(11.0))
                                    .font_family(crate::theme::mono_font(cx))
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
        )
}

pub(super) fn render_globe_panel(
    p: &QzyriumPalette,
    state_entity: &Entity<AppState>,
    globe_entity: Entity<GlobeView>,
    layout: &DashboardLayout,
    cx: &App,
) -> Div {
    let s = state_entity.read(cx);
    let running = s.core_status == CoreState::Running;
    let route_count = s.globe_locations.routes.len() + s.globe_locations.pending_nodes.len();

    div()
        .when(layout.stacked, |globe| {
            let globe_h = (f32::from(layout.content_height) * 0.38).clamp(240.0, 340.0);
            globe
                .relative()
                .h(px(globe_h))
                .w_full()
                .flex_shrink_0()
                .child(div().absolute().inset_0().child(globe_entity))
        })
        .when(!layout.stacked, |globe| globe.absolute().inset_0())
        .when(running && route_count > 0, |el| {
            el.child(render_globe_routes_footer(p, state_entity, layout, cx))
        })
}
