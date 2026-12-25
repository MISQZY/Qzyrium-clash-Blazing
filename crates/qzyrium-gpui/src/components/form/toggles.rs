use super::rows::setting_row;
use crate::components::{
    ghost_hover_bg, lucide_icon, render_checkbox_visual, render_switch_visual,
};
use crate::theme::QzyriumPalette;
use gpui::{
    div, px, App, ClickEvent, Div, ElementId, InteractiveElement, IntoElement, ParentElement,
    Stateful, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::StyledExt as _;

/// Compact labeled checkbox matching dialog and comparison-bar options (`Checkbox + label`).
pub fn checkbox_toggle(
    p: &QzyriumPalette,
    id: impl Into<ElementId>,
    checked: bool,
    label: impl Into<String>,
    on_click: impl Fn(&mut App) + 'static,
) -> Stateful<Div> {
    let fg_hover = p.foreground;
    div()
        .id(id)
        .flex_shrink_0()
        .min_w(px(0.0))
        .max_w_full()
        .flex()
        .items_center()
        .gap(px(8.0))
        .py(px(3.0))
        .pr(px(4.0))
        .rounded(px(6.0))
        .cursor_pointer()
        .text_xs()
        .text_color(if checked {
            p.foreground
        } else {
            p.muted_foreground
        })
        .font_medium()
        .hover(move |st| st.text_color(fg_hover))
        .on_click(move |_, _, cx| on_click(cx))
        .child(render_checkbox_visual(checked, p))
        .child(div().min_w(px(0.0)).truncate().child(label.into()))
}

/// Animated shadcn-style switch wrapper with click handler.
pub fn toggle_pill(
    p: &QzyriumPalette,
    id: &'static str,
    on: bool,
    on_click: impl Fn(&mut App) + 'static,
) -> impl IntoElement {
    toggle_pill_disabled(p, id, on, false, on_click)
}

/// Animated shadcn-style switch wrapper that renders dimmed and non-interactive when `disabled`.
pub fn toggle_pill_disabled(
    p: &QzyriumPalette,
    id: &'static str,
    on: bool,
    disabled: bool,
    on_click: impl Fn(&mut App) + 'static,
) -> impl IntoElement {
    if disabled {
        div()
            .id(id)
            .flex_shrink_0()
            .opacity(0.45)
            .cursor_default()
            .child(render_switch_visual(on, p))
    } else {
        div()
            .id(id)
            .flex_shrink_0()
            .cursor_pointer()
            .on_click(move |_, _, cx| on_click(cx))
            .child(render_switch_visual(on, p))
    }
}

/// Horizontal setting row pairing a left title/description with a right-aligned switch pill.
pub fn setting_toggle_row(
    p: &QzyriumPalette,
    id: &'static str,
    title: String,
    desc: String,
    on: bool,
    on_click: impl Fn(&mut App) + 'static,
) -> impl IntoElement {
    setting_row(p, title, desc, toggle_pill(p, id, on, on_click))
}

/// Compact chevron disclosure toggle (`chevron-right` / `chevron-down` + muted label).
pub fn disclosure_toggle(
    p: &QzyriumPalette,
    id: impl Into<ElementId>,
    label: impl Into<String>,
    open: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let hover_bg = ghost_hover_bg(p);
    div()
        .id(id)
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(px(5.0))
        .px(px(6.0))
        .py(px(3.0))
        .rounded(px(8.0))
        .text_xs()
        .text_color(p.muted_foreground)
        .cursor_pointer()
        .hover(move |st| st.bg(hover_bg))
        .on_click(on_click)
        .child(lucide_icon(
            if open {
                "chevron-down"
            } else {
                "chevron-right"
            },
            px(13.0),
            p.muted_foreground,
        ))
        .child(label.into())
}
