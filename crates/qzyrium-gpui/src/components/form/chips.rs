use crate::components::{lucide_icon, render_checkbox_visual_sized};
use crate::theme::QzyriumPalette;
use gpui::{
    App, ClickEvent, Div, ElementId, InteractiveElement, ParentElement, Stateful,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt as _;
use std::rc::Rc;

fn checkbox_chip_inner(
    p: &QzyriumPalette,
    id: impl Into<ElementId>,
    label: impl Into<String>,
    checked: bool,
    compact: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let hover_checked_bg = p.primary.opacity(0.18);
    let active_checked_bg = p.primary.opacity(0.26);
    let hover_unchecked_bg = p.muted;
    let active_unchecked_bg = crate::theme::mix_hsla(p.muted, 0.85, p.background);
    let hover_fg = p.foreground;
    div()
        .id(id)
        .px(px(if compact { 8.0 } else { 10.0 }))
        .py(px(if compact { 4.0 } else { 6.0 }))
        .rounded(px(if compact { 6.0 } else { 7.0 }))
        .bg(if checked {
            p.primary.opacity(0.12)
        } else {
            p.background.opacity(0.65)
        })
        .border_1()
        .border_color(if checked {
            p.primary.opacity(0.55)
        } else {
            p.border
        })
        .flex()
        .items_center()
        .gap(px(if compact { 6.0 } else { 7.0 }))
        .whitespace_nowrap()
        .when(compact, |el| el.text_size(px(11.0)))
        .when(!compact, |el| el.text_xs())
        .font_medium()
        .text_color(if checked {
            p.foreground
        } else {
            p.muted_foreground
        })
        .cursor_pointer()
        .when(checked, |el| {
            el.hover(move |st| st.bg(hover_checked_bg))
                .active(move |st| st.bg(active_checked_bg))
        })
        .when(!checked, |el| {
            el.hover(move |st| st.bg(hover_unchecked_bg).text_color(hover_fg))
                .active(move |st| st.bg(active_unchecked_bg).text_color(hover_fg))
        })
        .on_click(on_click)
        .child(render_checkbox_visual_sized(
            checked,
            if compact { 14.0 } else { 16.0 },
            p,
        ))
        .child(label.into())
}

/// Bordered checkbox chip for independent boolean options and multi-select toggles.
pub fn checkbox_chip(
    p: &QzyriumPalette,
    id: impl Into<ElementId>,
    label: impl Into<String>,
    checked: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    checkbox_chip_inner(p, id, label, checked, false, on_click)
}

/// Compact bordered checkbox chip (`14px` box, `11px` label) for dense rule-editor flags.
pub fn compact_checkbox_chip(
    p: &QzyriumPalette,
    id: impl Into<ElementId>,
    label: impl Into<String>,
    checked: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    checkbox_chip_inner(p, id, label, checked, true, on_click)
}

/// Compact segmented-mode card button with optional Lucide icon.
pub fn mode_card(
    p: &QzyriumPalette,
    id: &'static str,
    icon: Option<&'static str>,
    label: String,
    active: bool,
    accent_when_active: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let fg = if active {
        if accent_when_active {
            p.primary
        } else {
            p.foreground
        }
    } else {
        p.muted_foreground
    };
    let ic = if active {
        p.primary
    } else {
        p.muted_foreground
    };
    let p_h = p.clone();
    let p_a = p.clone();
    div()
        .id(id)
        .px(px(10.0))
        .py(px(4.0))
        .rounded(px(6.0))
        .when(active, |el| el.bg(p.background).shadow_sm())
        .when(!active, |el| {
            el.hover(move |st| {
                st.bg(crate::theme::mix_hsla(p_h.background, 0.55, p_h.muted))
                    .text_color(p_h.foreground)
            })
            .active(move |st| {
                st.bg(crate::theme::mix_hsla(p_a.background, 0.78, p_a.muted))
                    .text_color(p_a.foreground)
            })
        })
        .flex()
        .items_center()
        .gap(px(6.0))
        .cursor_pointer()
        .on_click(on_click)
        .when_some(icon, |el, ic_name| {
            el.child(lucide_icon(ic_name, px(12.0), ic))
        })
        .child(
            div()
                .text_size(px(11.0))
                .font_medium()
                .text_color(fg)
                .child(label),
        )
}

/// Standard icon + label item for deferred overflow popovers.
pub fn popover_menu_item(
    p: &QzyriumPalette,
    id: impl Into<ElementId>,
    icon: &str,
    label: impl Into<String>,
    destructive: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let fg = if destructive {
        p.destructive
    } else {
        p.popover_foreground
    };
    let icon_color = if destructive {
        p.destructive
    } else {
        p.muted_foreground
    };
    let hover_bg = if destructive {
        crate::theme::mix_hsla(p.destructive, 0.22, p.card)
    } else {
        p.muted
    };
    let active_bg = if destructive {
        crate::theme::mix_hsla(p.destructive, 0.32, p.card)
    } else {
        crate::theme::mix_hsla(p.muted, 0.85, p.background)
    };
    div()
        .id(id)
        .px(px(10.0))
        .py(px(7.0))
        .rounded(px(6.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .text_xs()
        .whitespace_nowrap()
        .text_color(fg)
        .cursor_pointer()
        .hover(move |st| st.bg(hover_bg))
        .active(move |st| st.bg(active_bg))
        .on_click(on_click)
        .child(lucide_icon(icon, px(13.0), icon_color))
        .child(label.into())
}

/// Selectable accent-bordered choice chip used across dialogs and configuration forms.
pub fn accent_chip(
    p: &QzyriumPalette,
    id: impl Into<ElementId>,
    label: impl Into<String>,
    active: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let hover_bg = p.muted;
    let active_bg = crate::theme::mix_hsla(p.muted, 0.85, p.background);
    let hover_fg = p.foreground;
    div()
        .id(id)
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px(7.0))
        .bg(if active {
            p.primary.opacity(0.16)
        } else {
            p.background
        })
        .border_1()
        .border_color(if active { p.primary } else { p.border })
        .flex()
        .items_center()
        .whitespace_nowrap()
        .text_xs()
        .font_medium()
        .text_color(if active {
            p.primary
        } else {
            p.muted_foreground
        })
        .cursor_pointer()
        .when(!active, |el| {
            el.hover(move |st| st.bg(hover_bg).text_color(hover_fg))
                .active(move |st| st.bg(active_bg).text_color(hover_fg))
        })
        .on_click(on_click)
        .child(label.into())
}

/// Labeled horizontal row of mutually-exclusive solid pill buttons.
pub fn pill_choice_row(
    p: &QzyriumPalette,
    id_prefix: &'static str,
    label: String,
    selected: &str,
    options: Vec<(&'static str, String)>,
    on_select: impl Fn(&'static str, &mut Window, &mut App) + 'static,
) -> Div {
    let on_select = Rc::new(on_select);
    div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(
            div()
                .text_xs()
                .text_color(p.muted_foreground)
                .child(format!("{label}:")),
        )
        .children(options.into_iter().map(|(val, opt_label)| {
            let active = selected == val;
            let on_select = on_select.clone();
            div()
                .id(gpui::SharedString::from(format!("{id_prefix}-{val}")))
                .px(px(10.0))
                .py(px(5.0))
                .rounded(px(6.0))
                .bg(if active { p.primary } else { p.muted })
                .text_xs()
                .text_color(if active {
                    p.primary_foreground
                } else {
                    p.foreground
                })
                .cursor_pointer()
                .on_click(move |_, window, cx| on_select(val, window, cx))
                .child(opt_label)
        }))
}
