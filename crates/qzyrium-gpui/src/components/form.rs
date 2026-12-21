//! Shared form and control factories used across GPUI settings and page views.

use crate::components::{
    info_tooltip_icon, lucide_icon, render_checkbox_visual, render_checkbox_visual_sized,
    render_emoji_text, render_switch_visual,
};
use crate::i18n::ActiveI18n;
use crate::state::{AppState, ToastKind};
use crate::theme::{ActiveQzyriumPalette, QzyriumPalette};
use gpui::{
    App, ClickEvent, Div, ElementId, Entity, InteractiveElement, IntoElement, ParentElement,
    Pixels, Stateful, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder as _,
    px, svg,
};
use gpui_component::{Disableable as _, Sizable as _, StyledExt as _};
use gpui_component::button::Button;
use gpui_component::input::{Input, InputState, Textarea, TextareaState};
use gpui_component::menu::{DropdownMenu as _, PopupMenuItem};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

fn help_tooltip_id(prefix: &str, title: &str, desc: &str) -> gpui::SharedString {
    use std::hash::{Hash as _, Hasher as _};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    title.hash(&mut hasher);
    desc.hash(&mut hasher);
    gpui::SharedString::from(format!("{prefix}-{:x}", hasher.finish()))
}

/// Horizontal setting row with title, optional tooltip icon, and right-aligned control.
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
                .items_center()
                .gap(px(5.0))
                .child(
                    div()
                        .text_xs()
                        .font_medium()
                        .text_color(p.foreground)
                        .child(title.clone()),
                )
                .when(!desc.is_empty(), |row| {
                    row.child(info_tooltip_icon(
                        p,
                        help_tooltip_id("setting-help", &title, &desc),
                        desc,
                    ))
                }),
        )
        .child(div().max_w_full().min_w(px(0.)).child(control))
}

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
        .flex()
        .items_center()
        .gap(px(8.0))
        .py(px(3.0))
        .pr(px(4.0))
        .rounded(px(6.0))
        .whitespace_nowrap()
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
    let hover_checked_bg = p.primary.opacity(0.18);
    let active_checked_bg = p.primary.opacity(0.26);
    let hover_unchecked_bg = p.muted;
    let active_unchecked_bg = crate::theme::mix_hsla(p.muted, 0.85, p.background);
    let hover_fg = p.foreground;
    div()
        .id(id)
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px(7.0))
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
        .gap(px(7.0))
        .whitespace_nowrap()
        .text_xs()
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
        .child(render_checkbox_visual(checked, p))
        .child(label.into())
}

/// Compact bordered checkbox chip (`14px` box, `11px` label) for dense rule-editor flags.
pub fn compact_checkbox_chip(
    p: &QzyriumPalette,
    id: impl Into<ElementId>,
    label: impl Into<String>,
    checked: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let hover_checked_bg = p.primary.opacity(0.18);
    let active_checked_bg = p.primary.opacity(0.26);
    let hover_unchecked_bg = p.muted;
    let active_unchecked_bg = crate::theme::mix_hsla(p.muted, 0.85, p.background);
    let hover_fg = p.foreground;
    div()
        .id(id)
        .px(px(8.0))
        .py(px(4.0))
        .rounded(px(6.0))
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
        .gap(px(6.0))
        .whitespace_nowrap()
        .text_size(px(11.0))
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
        .child(render_checkbox_visual_sized(checked, 14.0, p))
        .child(label.into())
}

/// Shared warning callout banner with `triangle-alert` icon and semantic warning tint.
pub fn warning_callout(p: &QzyriumPalette, text: impl Into<String>, compact: bool) -> Div {
    let icon_size = if compact { px(14.0) } else { px(15.0) };
    let icon = div()
        .flex_shrink_0()
        .when(!compact, |el| el.pt(px(1.0)))
        .child(lucide_icon("triangle-alert", icon_size, p.warning));
    let label = div()
        .flex_1()
        .min_w(px(0.0))
        .font_medium()
        .text_color(p.warning)
        .when(compact, |el| el.text_size(px(11.5)))
        .when(!compact, |el| el.text_xs())
        .child(text.into());
    let base = div()
        .bg(crate::theme::mix_hsla(
            p.warning,
            if compact { 0.13 } else { 0.14 },
            p.card,
        ))
        .border_1()
        .border_color(p.warning.opacity(if compact { 0.38 } else { 0.42 }))
        .flex()
        .child(icon)
        .child(label);
    if compact {
        base.flex_1()
            .min_w(px(200.0))
            .px(px(10.0))
            .py(px(6.0))
            .rounded(px(7.0))
            .items_center()
            .gap(px(7.0))
    } else {
        base.flex_shrink_0()
            .w_full()
            .px(px(12.0))
            .py(px(9.0))
            .rounded(px(8.0))
            .items_start()
            .gap(px(8.0))
    }
}

/// Highlighted warning callout banner with `triangle-alert` icon and semantic warning tint.
pub fn warning_banner(p: &QzyriumPalette, text: impl Into<String>) -> Div {
    warning_callout(p, text, false)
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
            .opacity(0.45)
            .cursor_default()
            .child(render_switch_visual(false, p))
    } else {
        div()
            .id(id)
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

/// Horizontal setting row pairing a left title/description with a right-aligned single-line input.
pub fn setting_input_row(
    p: &QzyriumPalette,
    title: String,
    desc: String,
    input: &Entity<InputState>,
    width_px: f32,
) -> impl IntoElement {
    setting_row(
        p,
        title,
        desc,
        div().w(px(width_px)).max_w_full().child(settings_input(input)),
    )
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
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(5.0))
                .child(div().font_medium().child(label.clone()))
                .when(!hint.is_empty(), |row| {
                    row.child(info_tooltip_icon(
                        p,
                        help_tooltip_id("field-help", &label, &hint),
                        hint,
                    ))
                }),
        )
        .child(
            div()
                .font_family(crate::theme::default_mono_font_family())
                .text_xs()
                .child(
                Textarea::new(input)
                    .text_xs()
                    .line_height(px(18.))
                    .aria_label(label)
                    .h(px(16. + 18. * f32::from(rows))),
            ),
        )
}

fn render_select_menu_row(
    group_name: gpui::SharedString,
    label: String,
    icon: Option<&'static str>,
    checked: bool,
    cx: &App,
) -> impl IntoElement {
    let p = cx.palette().clone();
    let fg = if checked { p.primary } else { p.foreground };
    let icon_fg = if checked {
        p.primary
    } else {
        p.muted_foreground
    };
    let hover_fg = if checked {
        p.foreground
    } else {
        p.accent_foreground
    };
    let g_ic = group_name.clone();
    let g_txt = group_name.clone();
    div()
        .group(group_name)
        .flex_1()
        .min_w(px(0.))
        .w_full()
        .h_full()
        .flex()
        .items_center()
        .gap(px(7.0))
        .text_xs()
        .when(checked, |el| el.font_semibold())
        .when_some(icon, |el, ic| {
            el.child(
                svg()
                    .path(format!("icons/{}.svg", ic))
                    .size(px(13.0))
                    .flex_shrink_0()
                    .text_color(icon_fg)
                    .group_hover(g_ic, move |st| st.text_color(hover_fg)),
            )
        })
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .truncate()
                .text_color(fg)
                .group_hover(g_txt, move |st| st.text_color(hover_fg))
                .child(label),
        )
}

#[allow(clippy::too_many_arguments)]
fn attach_select_menu<T: Clone + 'static>(
    btn: Button,
    row_prefix: &'static str,
    items: Vec<(T, String, Option<&'static str>, bool)>,
    menu_min_w: Pixels,
    menu_max_h: Pixels,
    scrollable: bool,
    on_select: impl Fn(T, &mut App) + 'static,
) -> impl IntoElement {
    let on_select = Rc::new(on_select);
    btn.dropdown_menu(move |mut menu, _, _| {
        menu = menu.min_w(menu_min_w).max_h(menu_max_h);
        if scrollable {
            menu = menu.scrollable(true);
        }
        for (idx, (value, label, icon, checked)) in items.iter().enumerate() {
            let checked = *checked;
            let value = value.clone();
            let item_label = label.clone();
            let item_icon = *icon;
            let on_select = on_select.clone();
            let row_group = gpui::SharedString::from(format!("{row_prefix}-item-{idx}"));
            menu = menu.item(
                PopupMenuItem::element(move |_, cx| {
                    render_select_menu_row(
                        row_group.clone(),
                        item_label.clone(),
                        item_icon,
                        checked,
                        cx,
                    )
                })
                .checked(checked)
                .on_click(move |_, _, cx| on_select(value.clone(), cx)),
            );
        }
        menu
    })
}

/// Dropdown select factory with optional leading icons per item, neutral trigger text,
/// accent-highlighted selected item in the menu, and contrasting hover color.
pub fn icon_select<T: AsRef<str> + Clone + 'static>(
    p: &QzyriumPalette,
    id: &'static str,
    selected: String,
    items: Vec<(T, String, Option<&'static str>)>,
    on_change: impl Fn(T, &mut App) + 'static,
) -> impl IntoElement {
    let (trigger_label, trigger_icon) = items
        .iter()
        .find(|(value, _, _)| value.as_ref() == selected)
        .map(|(_, label, icon)| (label.clone(), *icon))
        .unwrap_or_else(|| (selected.clone(), None));
    let fg_rest = p.foreground;
    let icon_rest = p.muted_foreground;
    let menu_items = items
        .into_iter()
        .map(|(value, label, icon)| {
            let checked = value.as_ref() == selected;
            (value, label, icon, checked)
        })
        .collect();
    let btn = Button::new(id)
        .xsmall()
        .w(px(220.))
        .h(px(32.))
        .px(px(10.))
        .outline()
        .dropdown_caret(true)
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .h_full()
                .flex()
                .items_center()
                .gap(px(7.0))
                .text_xs()
                .when_some(trigger_icon, |el, ic| {
                    el.child(
                        svg()
                            .path(format!("icons/{}.svg", ic))
                            .size(px(13.0))
                            .flex_shrink_0()
                            .text_color(icon_rest),
                    )
                })
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .truncate()
                        .text_color(fg_rest)
                        .child(trigger_label),
                ),
        );
    attach_select_menu(btn, id, menu_items, px(240.), px(340.), true, on_change)
}

/// Dropdown select factory for plain string labels.
pub fn settings_select<T: AsRef<str> + Clone + 'static>(
    id: &'static str,
    selected: String,
    items: Vec<(T, String)>,
    on_change: impl Fn(T, &mut App) + 'static,
) -> impl IntoElement {
    settings_select_disabled(id, selected, items, false, on_change)
}

/// Dropdown select factory for plain string labels with optional disabled state.
pub fn settings_select_disabled<T: AsRef<str> + Clone + 'static>(
    id: &'static str,
    selected: String,
    items: Vec<(T, String)>,
    disabled: bool,
    on_change: impl Fn(T, &mut App) + 'static,
) -> impl IntoElement {
    let lookup: Rc<Vec<(String, T)>> = Rc::new(
        items
            .iter()
            .map(|(value, _)| (value.as_ref().to_owned(), value.clone()))
            .collect(),
    );
    let pairs: Vec<(String, String)> = items
        .into_iter()
        .map(|(value, label)| (value.as_ref().to_owned(), label))
        .collect();
    let fallback = selected.clone();
    plain_select_inner(
        id,
        id,
        selected,
        Some(fallback),
        pairs,
        SelectConfig {
            width: Some(px(220.0)),
            height: px(32.0),
            menu_min_w: px(220.0),
            menu_max_h: px(340.0),
            scrollable: true,
            disabled,
            ..Default::default()
        },
        move |key, cx| {
            if let Some((_, val)) = lookup.iter().find(|(k, _)| k == &key) {
                on_change(val.clone(), cx);
            }
        },
    )
}

/// Sizing and scroll configuration for `plain_select`.
#[derive(Clone, Debug)]
pub struct SelectConfig {
    pub width: Option<Pixels>,
    pub min_width: Option<Pixels>,
    pub height: Pixels,
    pub menu_min_w: Pixels,
    pub menu_max_h: Pixels,
    pub scrollable: bool,
    pub disabled: bool,
    pub font_family: Option<gpui::SharedString>,
}

impl Default for SelectConfig {
    fn default() -> Self {
        Self {
            width: None,
            min_width: None,
            height: px(32.0),
            menu_min_w: px(160.0),
            menu_max_h: px(280.0),
            scrollable: true,
            disabled: false,
            font_family: None,
        }
    }
}

/// Configurable dropdown select factory for arbitrary `PartialEq` values with plain text labels.
pub fn plain_select<T: PartialEq + Clone + 'static>(
    id: impl Into<ElementId>,
    selected: T,
    items: Vec<(T, String)>,
    cfg: SelectConfig,
    on_select: impl Fn(T, &mut App) + 'static,
) -> impl IntoElement {
    plain_select_inner(id, "plain-sel", selected, None, items, cfg, on_select)
}

fn plain_select_inner<T: PartialEq + Clone + 'static>(
    id: impl Into<ElementId>,
    row_prefix: &'static str,
    selected: T,
    fallback_label: Option<String>,
    items: Vec<(T, String)>,
    cfg: SelectConfig,
    on_select: impl Fn(T, &mut App) + 'static,
) -> impl IntoElement {
    let label = items
        .iter()
        .find(|(value, _)| value == &selected)
        .map(|(_, label)| label.clone())
        .or(fallback_label)
        .unwrap_or_default();
    let menu_items = items
        .into_iter()
        .map(|(value, label)| {
            let checked = value == selected;
            (value, label, None, checked)
        })
        .collect();
    let btn = Button::new(id)
        .xsmall()
        .h(cfg.height)
        .px(px(10.))
        .outline()
        .dropdown_caret(true)
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .truncate()
                .text_xs()
                .font_normal()
                .when_some(cfg.font_family, |d, f| d.font_family(f))
                .child(label),
        );
    let btn = match cfg.width {
        Some(w) => btn.w(w).flex_shrink_0(),
        None if cfg.min_width.is_some() => btn.flex_shrink_0(),
        None => btn.w_full(),
    };
    let btn = match cfg.min_width {
        Some(mw) => btn.min_w(mw),
        None => btn,
    };
    if cfg.disabled {
        return btn.disabled(true).into_any_element();
    }
    attach_select_menu(
        btn,
        row_prefix,
        menu_items,
        cfg.menu_min_w,
        cfg.menu_max_h,
        cfg.scrollable,
        on_select,
    )
    .into_any_element()
}

/// Dropdown select factory for `(value, label)` pairs that renders Twemoji SVG flags/emojis.
pub fn emoji_select_pairs<T: PartialEq + Clone + 'static>(
    id: impl Into<ElementId>,
    selected: T,
    items: Vec<(T, String)>,
    emoji_paths: Arc<HashMap<String, PathBuf>>,
    cfg: SelectConfig,
    on_select: impl Fn(T, &mut App) + 'static,
) -> impl IntoElement {
    let trigger_label = items
        .iter()
        .find(|(value, _)| value == &selected)
        .map(|(_, label)| label.clone())
        .unwrap_or_default();
    emoji_select_inner(id, trigger_label, selected, items, emoji_paths, cfg, on_select)
}

fn emoji_select_inner<T: PartialEq + Clone + 'static>(
    id: impl Into<ElementId>,
    trigger_label: String,
    selected: T,
    items: Vec<(T, String)>,
    emoji_paths: Arc<HashMap<String, PathBuf>>,
    cfg: SelectConfig,
    on_select: impl Fn(T, &mut App) + 'static,
) -> impl IntoElement {
    let on_select = Rc::new(on_select);
    let trigger = render_emoji_text(&trigger_label, &emoji_paths, 13.0);
    let btn = Button::new(id)
        .xsmall()
        .h(cfg.height)
        .px(px(10.))
        .outline()
        .dropdown_caret(true);
    let btn = match cfg.width {
        Some(w) => btn.w(w).flex_shrink_0(),
        None if cfg.min_width.is_some() => btn.flex_shrink_0(),
        None => btn.w_full(),
    };
    let btn = match cfg.min_width {
        Some(mw) => btn.min_w(mw),
        None => btn,
    };
    let btn = btn.child(
        div()
            .flex_1()
            .min_w(px(0.))
            .overflow_hidden()
            .text_xs()
            .font_normal()
            .when_some(cfg.font_family, |d, f| d.font_family(f))
            .child(trigger),
    );
    if cfg.disabled {
        return btn.disabled(true).into_any_element();
    }
    btn.dropdown_menu(move |mut menu, _, _| {
        menu = menu.min_w(cfg.menu_min_w).max_h(cfg.menu_max_h);
        if cfg.scrollable {
            menu = menu.scrollable(true);
        }
        for (value, label) in &items {
            let checked = value == &selected;
            let value = value.clone();
            let item_label = label.clone();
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
                .on_click(move |_, _, cx| on_select(value.clone(), cx)),
            );
        }
        menu
    })
    .into_any_element()
}

/// Dropdown select factory that renders Twemoji SVG flags/emojis in both trigger and items.
pub fn emoji_select(
    id: impl Into<ElementId>,
    selected: String,
    items: Vec<String>,
    emoji_paths: Arc<HashMap<String, PathBuf>>,
    cfg: SelectConfig,
    on_select: impl Fn(usize, String, &mut App) + 'static,
) -> impl IntoElement {
    let selected_idx = items.iter().position(|item| item == &selected);
    let pairs: Vec<(Option<usize>, String)> = items
        .into_iter()
        .enumerate()
        .map(|(idx, item)| (Some(idx), item))
        .collect();
    let items_for_cb: Rc<Vec<String>> =
        Rc::new(pairs.iter().map(|(_, label)| label.clone()).collect());
    emoji_select_inner(
        id,
        selected,
        selected_idx,
        pairs,
        emoji_paths,
        cfg,
        move |opt_idx, cx| {
            if let Some(idx) = opt_idx {
                if let Some(label) = items_for_cb.get(idx) {
                    on_select(idx, label.clone(), cx);
                }
            }
        },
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

/// Compact chevron disclosure toggle (`chevron-right` / `chevron-down` + muted label).
pub fn disclosure_toggle(
    p: &QzyriumPalette,
    id: impl Into<ElementId>,
    label: impl Into<String>,
    open: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(5.0))
        .text_xs()
        .text_color(p.muted_foreground)
        .cursor_pointer()
        .on_click(on_click)
        .child(lucide_icon(
            if open { "chevron-down" } else { "chevron-right" },
            px(13.0),
            p.muted_foreground,
        ))
        .child(label.into())
}

fn push_invalid_numeric_toast(field_label: &str, state: &Entity<AppState>, cx: &mut App) {
    let msg = cx.t_args(
        "networksettings",
        "invalidNumericOption",
        &[("field", field_label)],
    );
    state.update(cx, |s, cx| s.push_toast(msg, ToastKind::Error, cx));
}

/// Parse a required `u64` from an `InputState`, clamping to `[min, max]`.
/// On invalid input, pushes a localized error toast and returns `None`.
pub fn parse_u64_field(
    input: &Entity<InputState>,
    min: u64,
    max: u64,
    field_label: &str,
    state: &Entity<AppState>,
    cx: &mut App,
) -> Option<u64> {
    let raw = input.read(cx).value().trim().to_string();
    let Ok(parsed) = raw.parse::<u64>() else {
        push_invalid_numeric_toast(field_label, state, cx);
        return None;
    };
    Some(parsed.clamp(min, max))
}

/// Parse an optional `u64` from an `InputState`: empty returns `Some(None)`,
/// valid returns `Some(Some(value))`, and invalid pushes a localized error toast and returns `None`.
pub fn parse_optional_u64_field(
    input: &Entity<InputState>,
    field_label: &str,
    state: &Entity<AppState>,
    cx: &mut App,
) -> Option<Option<u64>> {
    let raw = input.read(cx).value().trim().to_string();
    if raw.is_empty() {
        return Some(None);
    }
    let Ok(parsed) = raw.parse::<u64>() else {
        push_invalid_numeric_toast(field_label, state, cx);
        return None;
    };
    Some(Some(parsed))
}

/// Split a comma/semicolon/newline-delimited textarea value into trimmed non-empty strings.
pub fn parse_string_list(raw: &str) -> Vec<String> {
    raw.split([',', ';', '\n'])
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

/// Join a JSON array of strings into a newline-delimited string for multiline form editors.
pub fn join_json_string_list(val: &serde_json::Value) -> String {
    val.as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}
