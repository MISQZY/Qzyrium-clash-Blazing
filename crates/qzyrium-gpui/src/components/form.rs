//! Shared form and control factories used across GPUI settings and page views.

use crate::components::{lucide_icon, render_emoji_text, render_switch_visual};
use crate::theme::QzyriumPalette;
use gpui::{
    App, ClickEvent, ElementId, Entity, InteractiveElement, IntoElement, ParentElement, Pixels,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder as _, px,
};
use gpui_component::{Sizable as _, StyledExt as _};
use gpui_component::button::Button;
use gpui_component::input::{Input, InputState, Textarea, TextareaState};
use gpui_component::menu::{DropdownMenu as _, PopupMenuItem};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

/// Horizontal setting row with title, optional description, and right-aligned control.
pub fn setting_row<E: IntoElement>(
    p: &QzyriumPalette,
    title: String,
    desc: String,
    control: E,
) -> impl IntoElement {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .py(px(8.0))
        .child(
            div()
                .flex_1()
                .min_w(px(200.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(div().text_xs().font_medium().text_color(p.foreground).child(title))
                .when(!desc.is_empty(), |c| {
                    c.child(div().text_xs().text_color(p.muted_foreground).child(desc))
                }),
        )
        .child(div().max_w_full().min_w(px(0.)).child(control))
}

/// Interactive pill toggle/tab button.
pub fn pill_btn(
    p: &QzyriumPalette,
    id: impl Into<ElementId>,
    label: impl Into<String>,
    active: bool,
    on_click: impl Fn(&mut App) + 'static,
) -> impl IntoElement {
    let hover_bg = p.muted;
    let hover_fg = p.foreground;
    div()
        .id(id)
        .px(px(10.0))
        .py(px(5.0))
        .rounded(px(6.0))
        .bg(if active {
            p.background
        } else {
            crate::theme::mix_hsla(p.muted, 0.68, p.card)
        })
        .border_1()
        .border_color(if active {
            p.primary.opacity(0.65)
        } else {
            p.border
        })
        .text_xs()
        .when(active, |el| el.font_medium())
        .text_color(if active {
            p.foreground
        } else {
            p.muted_foreground
        })
        .cursor_pointer()
        .hover(move |st| st.bg(hover_bg).text_color(hover_fg))
        .on_click(move |_, _, cx| on_click(cx))
        .child(label.into())
}

/// Animated shadcn-style switch wrapper with click handler.
pub fn toggle_pill(
    p: &QzyriumPalette,
    id: &'static str,
    on: bool,
    on_click: impl Fn(&mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .cursor_pointer()
        .on_click(move |_, _, cx| on_click(cx))
        .child(render_switch_visual(on, p))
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
) -> impl IntoElement {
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
                .when(active, |el| el.font_semibold())
                .text_color(fg)
                .child(label),
        )
}

/// Single-line input styled consistently with settings & modal forms.
pub fn settings_input(input: &Entity<InputState>) -> Input {
    // Input::h only sizes multi-line editors. Set the single-line frame through Styled.
    Input::new(input)
        .text_xs()
        .py(px(4.))
        .min_h(px(32.))
        .flex_shrink_0()
}

/// Labeled single-line form input block.
pub fn field_block(p: &QzyriumPalette, label: String, input: &Entity<InputState>) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(div().text_xs().text_color(p.muted_foreground).child(label))
        .child(settings_input(input))
}

/// Labeled monospace multiline textarea block.
pub fn multiline_field(
    p: &QzyriumPalette,
    label: String,
    hint: String,
    input: &Entity<TextareaState>,
    rows: u16,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .min_w(px(0.))
        .gap(px(8.))
        .text_xs()
        .text_color(p.foreground)
        .child(div().font_medium().child(label.clone()))
        .when(!hint.is_empty(), |el| {
            el.child(div().text_color(p.muted_foreground).child(hint))
        })
        .child(
            div().font_family("Consolas").text_xs().child(
                Textarea::new(input)
                    .text_xs()
                    .line_height(px(18.))
                    .aria_label(label)
                    .h(px(16. + 18. * f32::from(rows))),
            ),
        )
}

/// Dropdown select factory for plain string labels.
pub fn settings_select<T: AsRef<str> + Clone + 'static>(
    id: &'static str,
    selected: String,
    items: Vec<(T, String)>,
    on_change: impl Fn(T, &mut App) + 'static,
) -> impl IntoElement {
    let label = items
        .iter()
        .find(|(value, _)| value.as_ref() == selected)
        .map(|(_, label)| label.clone())
        .unwrap_or_else(|| selected.clone());
    let on_change = Rc::new(on_change);
    Button::new(id)
        .xsmall()
        .w(px(220.))
        .h(px(32.))
        .px(px(10.))
        .outline()
        .dropdown_caret(true)
        .label(label)
        .dropdown_menu(move |mut menu, _, _| {
            menu = menu.min_w(px(220.)).max_h(px(340.)).scrollable(true);
            for (value, label) in &items {
                let value = value.clone();
                let on_change = on_change.clone();
                menu = menu.item(
                    PopupMenuItem::new(label.clone())
                        .checked(value.as_ref() == selected)
                        .on_click(move |_, _, cx| on_change(value.clone(), cx)),
                );
            }
            menu
        })
}

/// Dropdown select factory that renders Twemoji SVG flags/emojis in both trigger and items.
pub fn emoji_select(
    id: impl Into<ElementId>,
    selected: String,
    items: Vec<String>,
    emoji_paths: Rc<HashMap<String, PathBuf>>,
    width: Option<Pixels>,
    height: Pixels,
    menu_min_w: Pixels,
    on_select: impl Fn(usize, String, &mut App) + 'static,
) -> impl IntoElement {
    let on_select = Rc::new(on_select);
    let trigger = render_emoji_text(&selected, &emoji_paths, 13.0);
    let btn = Button::new(id)
        .h(height)
        .px(px(10.))
        .text_xs()
        .outline()
        .dropdown_caret(true);
    let btn = match width {
        Some(w) => btn.w(w).flex_shrink_0(),
        None => btn.w_full(),
    };
    btn.child(div().flex_1().min_w(px(0.)).overflow_hidden().child(trigger))
        .dropdown_menu(move |mut menu, _, _| {
            menu = menu.min_w(menu_min_w).max_h(px(260.)).scrollable(true);
            for (idx, item) in items.iter().enumerate() {
                let checked = item == &selected;
                let item_owned = item.clone();
                let item_label = item.clone();
                let emoji_item = emoji_paths.clone();
                let on_select = on_select.clone();
                menu = menu.item(
                    PopupMenuItem::element(move |_, _| {
                        div()
                            .flex()
                            .items_center()
                            .min_w(px(0.))
                            .text_xs()
                            .child(render_emoji_text(&item_label, &emoji_item, 13.0))
                    })
                    .checked(checked)
                    .on_click(move |_, _, cx| on_select(idx, item_owned.clone(), cx)),
                );
            }
            menu
        })
}
