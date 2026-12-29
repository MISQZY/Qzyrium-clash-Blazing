//! Accordion group header and multi-column proxy node grid row rendering for ProxiesPage.

use super::carousel::{CarouselRowTransform, CYCLE_DIVIDER_HEIGHT, EMPTY_GROUP_BOX_HEIGHT};
use super::node_card::render_proxy_node_card;
use super::ProxiesPageView;
use crate::components::{app_tooltip, lucide_icon, render_emoji_text, stable_label};
use crate::i18n::ActiveI18n;
use crate::state::AppState;
use crate::theme::QzyriumPalette;
use gpui::{
    canvas, div, img, linear_color_stop, linear_gradient, point, prelude::FluentBuilder as _, px,
    size, App, Bounds, ContentMask, Entity, Hsla, InteractiveElement, IntoElement, LineCap,
    LineJoin, ObjectFit, ParentElement, PathBuilder, PathStyle, Pixels, SharedString,
    StatefulInteractiveElement, StrokeOptions, Styled, StyledImage,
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
            let a = std::f32::consts::PI - (i as f32 / segs as f32) * std::f32::consts::FRAC_PI_2;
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

pub(super) const GROUP_HEADER_HEIGHT: f32 = 74.0;

pub(super) fn render_group_progress_canvas(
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
    CycleDivider,
    GroupHeader {
        name: String,
        group_type: String,
        now: String,
        fixed: Option<String>,
        icon: Option<String>,
        expanded: bool,
        empty: bool,
        rotation: f32,
    },
    NodeRow {
        group_name: String,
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
    pub reset_auto_lbl: SharedString,
    pub reset_auto_tooltip: SharedString,
}

pub(super) fn render_proxy_list_row(
    idx: usize,
    copy_idx: usize,
    row: &ProxyListRow,
    ctx: &ProxyListRenderCtx,
    carousel: CarouselRowTransform,
    suppress_bottom_pad: bool,
    cx: &App,
) -> gpui::AnyElement {
    if carousel.opacity <= 0.001 {
        return div()
            .w_full()
            .h(px(super::carousel::exact_row_height(
                row,
                suppress_bottom_pad,
            )))
            .into_any_element();
    }
    let st_read = ctx.state.read(cx);
    match row {
        ProxyListRow::CycleDivider => {
            let p = &ctx.palette;
            div()
                .id(("proxy-cycle-div", idx))
                .w_full()
                .h(px(CYCLE_DIVIDER_HEIGHT))
                .px(px(24.0 + carousel.inset_x))
                .opacity(carousel.opacity)
                .flex()
                .items_center()
                .child(div().flex_1().h(px(1.0)).bg(linear_gradient(
                    90.0,
                    linear_color_stop(p.primary.opacity(0.0), 0.0),
                    linear_color_stop(p.primary.opacity(0.42), 1.0),
                )))
                .child(div().flex_1().h(px(1.0)).bg(linear_gradient(
                    90.0,
                    linear_color_stop(p.primary.opacity(0.42), 0.0),
                    linear_color_stop(p.primary.opacity(0.0), 1.0),
                )))
                .into_any_element()
        }
        ProxyListRow::GroupHeader {
            name,
            group_type,
            now,
            fixed,
            icon,
            expanded,
            empty,
            rotation,
        } => {
            let is_testing = st_read.proxies_ui.testing_groups.contains(name);
            let test_progress = st_read.proxies_ui.testing_group_progress.get(name).copied();
            let gname_toggle = name.clone();
            let gname_test = name.clone();
            let gname_reset = name.clone();
            let st_toggle = ctx.state.clone();
            let st_test = ctx.state.clone();
            let st_reset = ctx.state.clone();
            let is_fixed = fixed.is_some() && qzyrium_core::is_manual_override_group(group_type);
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
                .px(px(carousel.inset_x))
                .opacity(carousel.opacity)
                .pb(px(if *expanded && !*empty {
                    6.0
                } else if suppress_bottom_pad {
                    0.0
                } else {
                    10.0
                }))
                .child(
                    div()
                        .id(SharedString::from(format!(
                            "proxy-group-hdr-{copy_idx}-{name}"
                        )))
                        .relative()
                        .overflow_hidden()
                        .w_full()
                        .h(px(GROUP_HEADER_HEIGHT))
                        .px(px(16.0))
                        .rounded(px(14.0))
                        .border_1()
                        .border_color(crate::components::card_border_color(&p_c))
                        .bg(if *expanded && !*empty {
                            crate::theme::mix_hsla(p_c.primary, 0.035, p_c.card)
                        } else {
                            p_c.card
                        })
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .when(p_c.seasonal_effect.is_some(), |el| {
                            el.child(crate::components::seasonal::card_seasonal_overlay(
                                &p_c, 14.0, true,
                            ))
                        })
                        .cursor_pointer()
                        .hover({
                            let hover_bg = crate::components::tonal_well_bg(&p_c);
                            move |st| st.bg(hover_bg)
                        })
                        .active({
                            let active_bg = crate::components::tonal_control_bg(&p_c);
                            move |st| st.bg(active_bg)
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
                                        .bg(crate::components::tonal_well_bg(&p_c))
                                        .flex_shrink_0()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(lucide_icon(
                                            "server",
                                            px(18.0),
                                            p_c.muted_foreground,
                                        ))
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
                                                .min_w(px(0.0))
                                                .flex()
                                                .items_center()
                                                .gap(px(8.0))
                                                .child(
                                                    div()
                                                        .min_w(px(0.0))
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
                                                        .flex_shrink_0()
                                                        .whitespace_nowrap()
                                                        .px(px(6.0))
                                                        .py(px(1.5))
                                                        .rounded(px(6.0))
                                                        .bg(crate::components::tonal_control_bg(
                                                            &p_c,
                                                        ))
                                                        .text_size(px(10.5))
                                                        .font_medium()
                                                        .font_family(crate::theme::mono_font(cx))
                                                        .text_color(p_c.muted_foreground)
                                                        .child(group_type.clone()),
                                                )
                                                .when(is_fixed, |row| {
                                                    row.child(
                                                        div()
                                                            .flex_shrink_0()
                                                            .size(px(20.0))
                                                            .rounded(px(6.0))
                                                            .bg(p_c.warning.opacity(0.14))
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .child(lucide_icon(
                                                                "pin",
                                                                px(11.0),
                                                                p_c.warning,
                                                            )),
                                                    )
                                                }),
                                        )
                                        .when(!now.is_empty(), |col| {
                                            col.child(
                                                div()
                                                    .min_w(px(0.0))
                                                    .text_size(px(11.0))
                                                    .font_medium()
                                                    .text_color(p_c.primary)
                                                    .overflow_hidden()
                                                    .child(render_emoji_text(
                                                        now,
                                                        &st_read.emoji_paths,
                                                        12.0,
                                                    )),
                                            )
                                        }),
                                ),
                        )
                        .child({
                            let p_h = p_c.clone();
                            let p_reset = p_c.clone();
                            let grp_busy = is_testing || testing_all;
                            let disabled = grp_busy || *empty;
                            let reset_tip = ctx.reset_auto_tooltip.to_string();
                            div()
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .when(is_fixed, |row| {
                                    row.child(
                                        div()
                                            .id(SharedString::from(format!(
                                                "reset-auto-group-{copy_idx}-{gname_reset}"
                                            )))
                                            .flex_shrink_0()
                                            .whitespace_nowrap()
                                            .px(px(10.0))
                                            .h(px(32.0))
                                            .rounded_full()
                                            .bg(p_c.warning.opacity(0.14))
                                            .flex()
                                            .items_center()
                                            .gap(px(5.0))
                                            .text_size(px(12.0))
                                            .font_medium()
                                            .text_color(p_c.warning)
                                            .cursor_pointer()
                                            .tooltip(app_tooltip(reset_tip.clone()))
                                            .hover(move |st| st.bg(p_reset.warning.opacity(0.24)))
                                            .on_click(move |_, _, cx| {
                                                cx.stop_propagation();
                                                st_reset.update(cx, |s, cx| {
                                                    s.clear_fixed_proxy(gname_reset.clone(), cx);
                                                });
                                            })
                                            .child(lucide_icon("rotate-ccw", px(13.0), p_c.warning))
                                            .child(ctx.reset_auto_lbl.clone()),
                                    )
                                })
                                .when(running, |row| {
                                    row.child(
                                        div()
                                            .id(SharedString::from(format!(
                                                "test-group-{copy_idx}-{gname_test}"
                                            )))
                                            .flex_shrink_0()
                                            .whitespace_nowrap()
                                            .px(px(11.0))
                                            .h(px(32.0))
                                            .rounded_full()
                                            .bg(if grp_busy {
                                                p_c.primary.opacity(0.14)
                                            } else {
                                                crate::components::tonal_control_bg(&p_c)
                                            })
                                            .flex()
                                            .items_center()
                                            .gap(px(6.0))
                                            .text_size(px(12.0))
                                            .font_medium()
                                            .text_color(if grp_busy {
                                                p_c.primary
                                            } else {
                                                p_c.muted_foreground
                                            })
                                            .when(grp_busy, |b| {
                                                b.opacity(0.65 + 0.35 * border_pulse)
                                            })
                                            .when(disabled && !grp_busy, |b| b.opacity(0.45))
                                            .when(!disabled, |b| {
                                                b.cursor_pointer().hover(move |st| {
                                                    st.bg(p_h.primary.opacity(0.16))
                                                        .text_color(p_h.primary)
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
                                                px(14.0),
                                                if grp_busy {
                                                    p_c.primary
                                                } else {
                                                    p_c.muted_foreground
                                                },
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
                                    div()
                                        .size(px(28.0))
                                        .rounded(px(8.0))
                                        .bg(if *expanded && !*empty {
                                            p_c.primary.opacity(0.14)
                                        } else {
                                            crate::components::tonal_control_bg(&p_c)
                                        })
                                        .flex_shrink_0()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(
                                            gpui::svg()
                                                .path("icons/chevron-down.svg")
                                                .size(px(16.0))
                                                .text_color(if *expanded && !*empty {
                                                    p_c.primary
                                                } else {
                                                    p_c.muted_foreground
                                                })
                                                .with_transformation(gpui::Transformation::rotate(
                                                    gpui::radians(*rotation * std::f32::consts::PI),
                                                )),
                                        ),
                                )
                        })
                        .when_some(test_progress, |hdr, (done, total)| {
                            let frac = if total > 0 {
                                (done as f32 / total as f32).clamp(0.05, 1.0)
                            } else {
                                0.0
                            };
                            let bottom_radius = 13.0;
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
                            .relative()
                            .w_full()
                            .mt(px(6.0))
                            .h(px(EMPTY_GROUP_BOX_HEIGHT))
                            .px(px(12.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .bg(p_c.card.opacity(0.7))
                            .text_color(p_c.muted_foreground)
                            .border_1()
                            .border_color(crate::components::card_border_color(&p_c))
                            .rounded(px(12.0))
                            .when(p_c.seasonal_effect.is_some(), |el| {
                                el.child(crate::components::seasonal::card_seasonal_overlay(
                                    &p_c, 12.0, false,
                                ))
                            })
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
                        copy_idx,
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
                .px(px(8.0 + carousel.inset_x))
                .opacity(carousel.opacity * *opacity)
                .pb(px(if *last {
                    if suppress_bottom_pad {
                        0.0
                    } else {
                        14.0
                    }
                } else {
                    6.0
                }))
                .flex()
                .children(cells)
                .into_any_element()
        }
    }
}
