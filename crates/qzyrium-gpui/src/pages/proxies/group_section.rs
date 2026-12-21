//! Accordion group header and multi-column proxy node grid row rendering for ProxiesPage.

use super::ProxiesPageView;
use super::node_card::render_proxy_node_card;
use crate::components::{lucide_icon, render_emoji_text, stable_label};
use crate::i18n::ActiveI18n;
use crate::state::AppState;
use crate::theme::QzyriumPalette;
use gpui::{
    App, Bounds, ContentMask, Entity, Hsla, InteractiveElement, IntoElement, LineCap, LineJoin,
    ObjectFit, ParentElement, PathBuilder, PathStyle, Pixels, SharedString,
    StatefulInteractiveElement, StrokeOptions, Styled, StyledImage, canvas, div, img, point,
    prelude::FluentBuilder as _, px, size,
};
use gpui_component::StyledExt;
use std::collections::HashMap;

fn build_group_progress_path(
    bounds: Bounds<Pixels>,
    bottom_radius: f32,
    stroke_w: f32,
) -> Option<gpui::Path> {
    let x0 = f32::from(bounds.origin.x);
    let y0 = f32::from(bounds.origin.y);
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let half = stroke_w * 0.5;
    let y_mid = y0 + h - half;
    let r = bottom_radius.min(w * 0.5).min(h).max(0.0);
    let mut pb = PathBuilder::default().with_style(PathStyle::Stroke(StrokeOptions {
        line_width: stroke_w,
        line_cap: LineCap::Butt,
        line_join: LineJoin::Round,
        ..Default::default()
    }));
    if r <= half + 0.1 {
        pb.move_to(point(px(x0), px(y_mid)));
        pb.line_to(point(px(x0 + w), px(y_mid)));
    } else {
        let rc = r - half;
        let segs = 12usize;
        let lx = x0 + r;
        let cy = y0 + h - r;
        pb.move_to(point(px(x0 + half), px(cy)));
        for i in 1..=segs {
            let a =
                std::f32::consts::PI - (i as f32 / segs as f32) * std::f32::consts::FRAC_PI_2;
            pb.line_to(point(px(lx + rc * a.cos()), px(cy + rc * a.sin())));
        }
        let rx = x0 + w - r;
        pb.line_to(point(px(rx), px(y_mid)));
        for i in 1..=segs {
            let a = std::f32::consts::FRAC_PI_2
                - (i as f32 / segs as f32) * std::f32::consts::FRAC_PI_2;
            pb.line_to(point(px(rx + rc * a.cos()), px(cy + rc * a.sin())));
        }
    }
    pb.build().ok()
}

fn render_group_progress_canvas(
    frac: f32,
    bottom_radius: f32,
    track_color: Hsla,
    fill_color: Hsla,
) -> gpui::AnyElement {
    let frac = frac.clamp(0.0, 1.0);
    canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, _, window, _| {
            // Paint the 2px rounded bottom bar directly so hover/active header backgrounds show cleanly.
            if let Some(track) = build_group_progress_path(bounds, bottom_radius, 2.0) {
                window.paint_path(track, track_color);
            }
            if frac > 0.001 {
                window.with_content_mask(
                    Some(ContentMask {
                        bounds: Bounds::new(
                            bounds.origin,
                            size(bounds.size.width * frac, bounds.size.height),
                        ),
                    }),
                    |window| {
                        if let Some(fill) = build_group_progress_path(bounds, bottom_radius, 2.0) {
                            window.paint_path(fill, fill_color);
                        }
                    },
                );
            }
        },
    )
    .size_full()
    .into_any_element()
}

#[derive(Clone)]
pub(super) enum ProxyListRow {
    GroupHeader {
        name: String,
        group_type: String,
        now: String,
        icon: Option<String>,
        expanded: bool,
        empty: bool,
        rotation: f32,
    },
    NodeRow {
        group_name: String,
        first: bool,
        last: bool,
        opacity: f32,
        active_node: String,
        nodes: Vec<String>,
    },
}

pub(super) struct ProxyListRenderCtx {
    pub state: Entity<AppState>,
    pub view: Entity<ProxiesPageView>,
    pub hovered_node: Option<String>,
    pub palette: QzyriumPalette,
    pub columns: usize,
    pub running: bool,
    pub testing_all: bool,
    pub protocols_hidden: bool,
    pub spin_phase: f32,
    pub border_pulse: f32,
    pub result_opacity: HashMap<String, f32>,
    pub timeout_lbl: SharedString,
    pub testing_lbl: SharedString,
    pub test_group_lbl: SharedString,
    pub active_node_lbl: SharedString,
}

pub(super) fn render_proxy_list_row(
    idx: usize,
    row: &ProxyListRow,
    ctx: &ProxyListRenderCtx,
    cx: &App,
) -> gpui::AnyElement {
    let st_read = ctx.state.read(cx);
    match row {
        ProxyListRow::GroupHeader {
            name,
            group_type,
            now,
            icon,
            expanded,
            empty,
            rotation,
        } => {
            let is_testing = st_read.proxies_ui.testing_groups.contains(name);
            let test_progress = st_read.proxies_ui.testing_group_progress.get(name).copied();
            let gname_toggle = name.clone();
            let gname_test = name.clone();
            let st_toggle = ctx.state.clone();
            let st_test = ctx.state.clone();
            let p_c = ctx.palette.clone();
            let group_icon_path = icon
                .as_deref()
                .and_then(|u| st_read.profiles_ui.logo_paths.get(u).cloned());
            let running = ctx.running;
            let testing_all = ctx.testing_all;
            let border_pulse = ctx.border_pulse;

            div()
                .id(("proxy-grp-row", idx))
                .w_full()
                .when(!*expanded || *empty, |row| row.pb(px(10.0)))
                .child(
                    div()
                        .id(SharedString::from(format!("proxy-group-hdr-{}", name)))
                        .relative()
                        .overflow_hidden()
                        .w_full()
                        .h(px(74.0))
                        .px(px(16.0))
                        .rounded(px(12.0))
                        .when(*expanded, |h| h.rounded_bl(px(0.)).rounded_br(px(0.)))
                        .border_1()
                        .border_color(p_c.border.opacity(0.7))
                        .bg(p_c.card)
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .cursor_pointer()
                        .hover(move |st| {
                            st.bg(crate::theme::mix_hsla(p_c.muted, 0.55, p_c.card))
                                .border_color(p_c.border)
                        })
                        .active(move |st| {
                            st.bg(crate::theme::mix_hsla(p_c.muted, 0.78, p_c.card))
                        })
                        .on_click(move |_, _, cx| {
                            st_toggle.update(cx, |s, cx| {
                                if s.proxies_ui.expanded_groups.contains(&gname_toggle) {
                                    s.proxies_ui.expanded_groups.remove(&gname_toggle);
                                } else {
                                    s.proxies_ui.expanded_groups.insert(gname_toggle.clone());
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
                                .gap(px(12.0))
                                .child(if let Some(ip) = group_icon_path {
                                    div()
                                        .size(px(40.0))
                                        .rounded(px(10.0))
                                        .overflow_hidden()
                                        .flex_shrink_0()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(
                                            img(ip)
                                                .size(px(40.0))
                                                .rounded(px(10.0))
                                                .object_fit(ObjectFit::Contain),
                                        )
                                        .into_any_element()
                                } else {
                                    div()
                                        .size(px(40.0))
                                        .rounded(px(10.0))
                                        .bg(p_c.muted)
                                        .flex_shrink_0()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(lucide_icon("server", px(18.0), p_c.muted_foreground))
                                        .into_any_element()
                                })
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.0))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(8.0))
                                                .child(
                                                    div()
                                                        .text_sm()
                                                        .font_semibold()
                                                        .text_color(p_c.foreground)
                                                        .overflow_hidden()
                                                        .child(render_emoji_text(
                                                            name,
                                                            &st_read.emoji_paths,
                                                            14.0,
                                                        )),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(11.0))
                                                        .font_family(crate::theme::mono_font(cx))
                                                        .text_color(p_c.muted_foreground)
                                                        .child(group_type.clone()),
                                                ),
                                        )
                                        .when(!now.is_empty(), |col| {
                                            col.child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(4.0))
                                                    .min_w(px(0.0))
                                                    .child(
                                                        div()
                                                            .text_size(px(11.0))
                                                            .text_color(p_c.muted_foreground)
                                                            .flex_shrink_0()
                                                            .child(format!(
                                                                "{}:",
                                                                ctx.active_node_lbl
                                                            )),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_size(px(11.0))
                                                            .font_medium()
                                                            .text_color(p_c.foreground)
                                                            .overflow_hidden()
                                                            .child(render_emoji_text(
                                                                now,
                                                                &st_read.emoji_paths,
                                                                12.0,
                                                            )),
                                                    ),
                                            )
                                        }),
                                ),
                        )
                        .child({
                            let p_h = p_c.clone();
                            let grp_busy = is_testing || testing_all;
                            let disabled = grp_busy || *empty;
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .when(running, |row| {
                                    row.child(
                                        div()
                                            .id(SharedString::from(format!(
                                                "test-group-{}",
                                                gname_test
                                            )))
                                            .px(px(10.0))
                                            .h(px(32.0))
                                            .rounded(px(6.0))
                                            .border_1()
                                            .border_color(if grp_busy {
                                                p_c.primary.opacity(border_pulse)
                                            } else {
                                                gpui::transparent_black()
                                            })
                                            .flex()
                                            .items_center()
                                            .gap(px(6.0))
                                            .text_size(px(12.0))
                                            .text_color(p_c.muted_foreground)
                                            .when(grp_busy, |b| b.opacity(0.8))
                                            .when(!disabled, |b| {
                                                b.cursor_pointer().hover(move |st| {
                                                    st.bg(p_h.muted).text_color(p_h.foreground)
                                                })
                                            })
                                            .on_click(move |_, _, cx| {
                                                cx.stop_propagation();
                                                if !disabled {
                                                    st_test.update(cx, |s, cx| {
                                                        s.test_group_delay(gname_test.clone(), cx);
                                                    });
                                                }
                                            })
                                            .child(lucide_icon(
                                                "zap",
                                                px(15.0),
                                                p_c.muted_foreground,
                                            ))
                                            .child({
                                                let active_lbl = if grp_busy {
                                                    &ctx.testing_lbl
                                                } else {
                                                    &ctx.test_group_lbl
                                                };
                                                stable_label(
                                                    active_lbl.to_string(),
                                                    [
                                                        ctx.test_group_lbl.to_string(),
                                                        ctx.testing_lbl.to_string(),
                                                    ],
                                                )
                                            }),
                                    )
                                })
                                .child(
                                    gpui::svg()
                                        .path("icons/chevron-down.svg")
                                        .size(px(16.0))
                                        .text_color(p_c.muted_foreground)
                                        .with_transformation(gpui::Transformation::rotate(
                                            gpui::radians(*rotation * std::f32::consts::PI),
                                        )),
                                )
                        })
                        .when_some(test_progress, |hdr, (done, total)| {
                            let frac = if total > 0 {
                                (done as f32 / total as f32).clamp(0.05, 1.0)
                            } else {
                                0.0
                            };
                            let bottom_radius = if *expanded { 0.0 } else { 11.0 };
                            hdr.child(
                                div()
                                    .absolute()
                                    .left(px(0.0))
                                    .right(px(0.0))
                                    .bottom(px(0.0))
                                    .h(px(14.0))
                                    .child(render_group_progress_canvas(
                                        frac,
                                        bottom_radius,
                                        p_c.primary.opacity(0.16),
                                        p_c.primary,
                                    )),
                            )
                        }),
                )
                .when(*expanded && *empty, |row| {
                    row.child(
                        div()
                            .w_full()
                            .py(px(24.))
                            .text_center()
                            .text_xs()
                            .bg(p_c.card)
                            .text_color(p_c.muted_foreground)
                            .border_l_1()
                            .border_r_1()
                            .border_b_1()
                            .border_color(p_c.border.opacity(0.7))
                            .rounded_bl(px(12.))
                            .rounded_br(px(12.))
                            .child(cx.t(
                                "proxies",
                                if running {
                                    "noProxyNodesMatchYourSearch"
                                } else {
                                    "noCachedNodes"
                                },
                            )),
                    )
                })
                .into_any_element()
        }
        ProxyListRow::NodeRow {
            first,
            last,
            opacity,
            group_name,
            active_node,
            nodes,
        } => {
            let columns = ctx.columns;
            let col_w = gpui::relative(1.0 / columns as f32);
            let mut cells = Vec::with_capacity(columns);
            for col_idx in 0..columns {
                let cell = if let Some(nname) = nodes.get(col_idx) {
                    render_proxy_node_card(
                        &ctx.palette,
                        ctx.state.clone(),
                        &ctx.view,
                        ctx.hovered_node.as_deref(),
                        st_read,
                        group_name,
                        active_node,
                        nname,
                        ctx.running,
                        ctx.protocols_hidden,
                        &ctx.timeout_lbl,
                        cx,
                        &ctx.result_opacity,
                        ctx.spin_phase,
                        ctx.border_pulse,
                    )
                    .into_any_element()
                } else {
                    div().w_full().into_any_element()
                };
                cells.push(
                    div()
                        .w(col_w)
                        .min_w(px(0.0))
                        .when(col_idx > 0, |c| c.pl(px(4.0)))
                        .when(col_idx + 1 < columns, |c| c.pr(px(4.0)))
                        .child(cell),
                );
            }

            div()
                .id(("proxy-pair-row", idx))
                .w_full()
                .when(*last, |row| row.pb(px(10.0)))
                .child(
                    div()
                        .w_full()
                        .bg(ctx.palette.card)
                        .border_l_1()
                        .border_r_1()
                        .border_color(ctx.palette.border.opacity(0.7))
                        .when(*last, |row| {
                            row.border_b_1().rounded_bl(px(12.)).rounded_br(px(12.))
                        })
                        .child(
                            div()
                                .relative()
                                .w_full()
                                .opacity(*opacity)
                                .top(px(4.0 * (1.0 - *opacity)))
                                .bg(ctx.palette.background.opacity(0.3))
                                .when(*last, |row| {
                                    row.rounded_bl(px(11.)).rounded_br(px(11.))
                                })
                                .px(px(14.))
                                .pt(px(if *first { 10. } else { 0. }))
                                .pb(px(if *last { 12. } else { 6. }))
                                .flex()
                                .children(cells),
                        ),
                )
                .into_any_element()
        }
    }
}
