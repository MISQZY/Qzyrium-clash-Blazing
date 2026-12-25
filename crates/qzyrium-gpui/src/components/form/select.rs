use crate::components::{
    render_emoji_text, tonal_control_active_bg, tonal_control_bg, tonal_control_hover_bg,
};
use crate::theme::{ActiveQzyriumPalette, QzyriumPalette};
use gpui::{
    div, prelude::FluentBuilder as _, px, svg, AnyElement, App, ElementId, Hsla,
    InteractiveElement, IntoElement, ParentElement, Pixels, RenderOnce, Styled, Window,
};
use gpui_component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_component::{Disableable as _, Sizable as _, StyledExt as _};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

fn render_select_menu_row(
    group_name: gpui::SharedString,
    label: String,
    icon: Option<&'static str>,
    checked: bool,
    cx: &App,
) -> impl IntoElement {
    let p = cx.palette();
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
    menu_max_w: Option<Pixels>,
    menu_max_h: Pixels,
    scrollable: bool,
    on_select: impl Fn(T, &mut App) + 'static,
) -> impl IntoElement {
    let on_select = Rc::new(on_select);
    btn.dropdown_menu(move |mut menu, window, cx| {
        crate::register_open_select_menu(cx);
        let vp_h = f32::from(window.viewport_size().height);
        let max_h = f32::from(menu_max_h).min((vp_h * 0.6).max(64.0));
        let clamped_h = px((vp_h * 0.45).clamp(64.0_f32.min(max_h), max_h.max(64.0)));
        menu = menu.min_w(menu_min_w).max_h(clamped_h);
        if let Some(mw) = menu_max_w {
            menu = menu.max_w(mw);
        }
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

#[derive(Clone, Copy)]
struct TonalSelectColors {
    rest: Hsla,
    hover: Hsla,
    active: Hsla,
    fg: Hsla,
}

#[derive(IntoElement)]
struct TonalSelectHost<F: FnOnce(TonalSelectColors, &mut App) -> AnyElement + 'static> {
    build: F,
}

impl<F: FnOnce(TonalSelectColors, &mut App) -> AnyElement + 'static> RenderOnce
    for TonalSelectHost<F>
{
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = {
            let p = cx.palette();
            TonalSelectColors {
                rest: tonal_control_bg(p),
                hover: tonal_control_hover_bg(p),
                active: tonal_control_active_bg(p),
                fg: p.foreground,
            }
        };
        (self.build)(colors, cx)
    }
}

fn tonal_select_button(
    id: impl Into<ElementId>,
    colors: TonalSelectColors,
    disabled: bool,
    cx: &App,
) -> Button {
    let variant = ButtonCustomVariant::new(cx)
        .color(colors.rest)
        .foreground(colors.fg)
        .hover(colors.hover)
        .active(colors.active);
    Button::new(id)
        .xsmall()
        .custom(variant)
        // `ButtonVariant::Custom` paints resting color at 20% opacity; apply full tonal fill explicitly.
        .bg(colors.rest)
        .text_color(colors.fg)
        .rounded(px(10.0))
        .border_0()
        .when(disabled, |b| b.opacity(0.55))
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
    TonalSelectHost {
        build: move |colors, cx| {
            let btn = tonal_select_button(id, colors, false, cx)
                .w(px(220.))
                .max_w_full()
                .flex_shrink_0()
                .h(px(32.))
                .px(px(10.))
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
            attach_select_menu(
                btn,
                id,
                menu_items,
                px(240.),
                Some(px(340.)),
                px(340.),
                true,
                on_change,
            )
            .into_any_element()
        },
    }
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
    pub menu_max_w: Option<Pixels>,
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
            menu_max_w: Some(px(340.0)),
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
    let id = id.into();
    TonalSelectHost {
        build: move |colors, cx| {
            let btn = tonal_select_button(id, colors, cfg.disabled, cx)
                .h(cfg.height)
                .px(px(10.))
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
                Some(w) => btn.w(w).max_w_full().flex_shrink_0(),
                None if cfg.min_width.is_some() => btn.max_w_full().flex_shrink_0(),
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
                cfg.menu_max_w,
                cfg.menu_max_h,
                cfg.scrollable,
                on_select,
            )
            .into_any_element()
        },
    }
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
    emoji_select_inner(
        id,
        trigger_label,
        selected,
        items,
        emoji_paths,
        cfg,
        on_select,
    )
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
    let id = id.into();
    let on_select = Rc::new(on_select);
    let trigger = render_emoji_text(&trigger_label, &emoji_paths, 13.0);
    TonalSelectHost {
        build: move |colors, cx| {
            let btn = tonal_select_button(id, colors, cfg.disabled, cx)
                .h(cfg.height)
                .px(px(10.))
                .dropdown_caret(true);
            let btn = match cfg.width {
                Some(w) => btn.w(w).max_w_full().flex_shrink_0(),
                None if cfg.min_width.is_some() => btn.max_w_full().flex_shrink_0(),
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
            btn.dropdown_menu(move |mut menu, window, cx| {
                crate::register_open_select_menu(cx);
                let vp_h = f32::from(window.viewport_size().height);
                let max_h = f32::from(cfg.menu_max_h).min((vp_h * 0.6).max(64.0));
                let clamped_h = px((vp_h * 0.45).clamp(64.0_f32.min(max_h), max_h.max(64.0)));
                menu = menu.min_w(cfg.menu_min_w).max_h(clamped_h);
                if let Some(mw) = cfg.menu_max_w {
                    menu = menu.max_w(mw);
                }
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
                                .flex_1()
                                .w_full()
                                .flex()
                                .items_center()
                                .min_w(px(0.))
                                .overflow_hidden()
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
        },
    }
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
