//! Shared toolbar button, search bar, checkbox pill, and segmented tab chrome factories.

use crate::components::{lucide_icon, render_checkbox_visual};
use crate::theme::{QzyriumPalette, mix_hsla};
use gpui::{
    AnyElement, App, ClickEvent, Div, ElementId, Entity, InteractiveElement, IntoElement,
    ParentElement, Stateful, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt as _;
use gpui_component::input::{Input, InputState};

/// Standard 32px outline toolbar action button accepting any element content (e.g. `stable_label`).
pub fn toolbar_btn_el(
    p: &QzyriumPalette,
    id: impl Into<ElementId>,
    icon: Option<&str>,
    content: impl IntoElement,
) -> Stateful<Div> {
    let hover_bg = p.muted;
    let active_bg = mix_hsla(p.muted, 0.85, p.background);
    let hover_fg = p.foreground;
    let icon_color = p.muted_foreground;
    div()
        .id(id)
        .h(px(32.0))
        .px(px(11.0))
        .rounded(px(8.0))
        .bg(p.card.opacity(0.90))
        .border_1()
        .border_color(p.border)
        .flex()
        .items_center()
        .gap(px(6.0))
        .flex_shrink_0()
        .whitespace_nowrap()
        .text_xs()
        .text_color(p.muted_foreground)
        .cursor_pointer()
        .hover(move |st| st.bg(hover_bg).text_color(hover_fg))
        .active(move |st| st.bg(active_bg).text_color(hover_fg))
        .when_some(icon, |el, ic| el.child(lucide_icon(ic, px(14.0), icon_color)))
        .child(content)
}

/// Standard 32px outline toolbar action button with optional leading Lucide icon.
pub fn toolbar_btn(
    p: &QzyriumPalette,
    id: impl Into<ElementId>,
    icon: Option<&str>,
    label: impl Into<String>,
) -> Stateful<Div> {
    toolbar_btn_el(p, id, icon, label.into())
}

/// Compact outline button chrome (`28px`–`30px`) used inside settings cards and action rows.
pub fn outline_btn(
    p: &QzyriumPalette,
    id: impl Into<ElementId>,
    height_px: f32,
) -> Stateful<Div> {
    let hover_bg = p.muted;
    let active_bg = mix_hsla(p.muted, 0.85, p.background);
    let hover_fg = p.foreground;
    div()
        .id(id)
        .h(px(height_px))
        .px(px(10.0))
        .rounded(px(7.0))
        .bg(p.card.opacity(0.88))
        .border_1()
        .border_color(p.border)
        .flex()
        .items_center()
        .gap(px(6.0))
        .flex_shrink_0()
        .whitespace_nowrap()
        .text_xs()
        .text_color(p.foreground)
        .cursor_pointer()
        .hover(move |st| st.bg(hover_bg).text_color(hover_fg))
        .active(move |st| st.bg(active_bg).text_color(hover_fg))
}

/// Square outline icon-only button (`28px` for card actions, `32px` for page toolbars).
pub fn icon_btn(
    p: &QzyriumPalette,
    id: impl Into<ElementId>,
    icon: &str,
    size_px: f32,
) -> Stateful<Div> {
    let hover_bg = p.muted;
    let active_bg = mix_hsla(p.muted, 0.85, p.background);
    let radius = if size_px <= 28.0 { 7.0 } else { 8.0 };
    div()
        .id(id)
        .size(px(size_px))
        .rounded(px(radius))
        .bg(p.card.opacity(0.90))
        .border_1()
        .border_color(p.border)
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .cursor_pointer()
        .hover(move |st| st.bg(hover_bg))
        .active(move |st| st.bg(active_bg))
        .child(lucide_icon(icon, px(14.0), p.muted_foreground))
}

/// Disabled square outline icon-only button without pointer cursor or hover/active feedback.
pub fn icon_btn_disabled(
    p: &QzyriumPalette,
    id: impl Into<ElementId>,
    icon: &str,
    size_px: f32,
) -> Stateful<Div> {
    let radius = if size_px <= 28.0 { 7.0 } else { 8.0 };
    div()
        .id(id)
        .size(px(size_px))
        .rounded(px(radius))
        .bg(p.card.opacity(0.90))
        .border_1()
        .border_color(p.border)
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .opacity(0.45)
        .child(lucide_icon(icon, px(14.0), p.muted_foreground))
}

/// 32px bordered toolbar pill pairing an animated checkbox with a text label.
pub fn toolbar_checkbox_pill(
    p: &QzyriumPalette,
    id: impl Into<ElementId>,
    checked: bool,
    label: impl Into<String>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let hover_bg = if checked {
        mix_hsla(p.primary, 0.14, p.card)
    } else {
        p.muted
    };
    let active_bg = if checked {
        mix_hsla(p.primary, 0.22, p.card)
    } else {
        mix_hsla(p.muted, 0.85, p.background)
    };
    let hover_fg = p.foreground;
    div()
        .id(id)
        .h(px(32.0))
        .px(px(10.0))
        .rounded(px(8.0))
        .bg(if checked {
            mix_hsla(p.primary, 0.08, p.card)
        } else {
            p.card.opacity(0.90)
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
        .flex_shrink_0()
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(move |st| st.bg(hover_bg).text_color(hover_fg))
        .active(move |st| st.bg(active_bg).text_color(hover_fg))
        .on_click(on_click)
        .child(render_checkbox_visual(checked, p))
        .child(
            div()
                .text_size(px(11.0))
                .font_medium()
                .text_color(if checked {
                    p.foreground
                } else {
                    p.muted_foreground
                })
                .child(label.into()),
        )
}

/// Responsive toolbar row with an adaptive search box (+ optional counter/clear slot) on the left
/// and right-aligned filter/action controls.
pub fn search_toolbar(
    p: &QzyriumPalette,
    search: &Entity<InputState>,
    clear_btn: Option<AnyElement>,
    right: impl IntoElement,
) -> Div {
    div()
        .relative()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .flex_1()
                .min_w(px(180.0))
                .max_w(px(320.0))
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(
                            Input::new(search)
                                .cleanable(true)
                                .prefix(
                                    div()
                                        .flex()
                                        .items_center()
                                        .pr(px(2.0))
                                        .child(lucide_icon(
                                            "search",
                                            px(14.0),
                                            p.muted_foreground.opacity(0.8),
                                        )),
                                )
                                .bg(p.card.opacity(0.92))
                                .rounded(px(8.0)),
                        ),
                )
                .children(clear_btn),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_end()
                .gap(px(8.0))
                .child(right),
        )
}

/// Muted bordered segmented-tab strip container.
pub fn segmented_tabs(
    p: &QzyriumPalette,
    items: impl IntoIterator<Item = AnyElement>,
) -> Div {
    div()
        .flex()
        .flex_shrink_0()
        .p(px(2.0))
        .rounded(px(8.0))
        .bg(p.card.opacity(0.92))
        .border_1()
        .border_color(p.border)
        .children(items)
}

/// Full-width segmented-tab strip container for modals.
pub fn segmented_tabs_full(
    p: &QzyriumPalette,
    items: impl IntoIterator<Item = AnyElement>,
) -> Div {
    segmented_tabs(p, items).w_full()
}
