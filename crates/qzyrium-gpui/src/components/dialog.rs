//! Reusable modal dialog shell & chrome factories.

use crate::components::lucide_icon;
use crate::state::AppState;
use crate::theme::QzyriumPalette;
use gpui::{
    AnyElement, App, ClickEvent, Div, ElementId, Entity, InteractiveElement, IntoElement,
    ParentElement, Pixels, Stateful, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt as _;

/// Standard rounded card container for modal dialogs.
pub fn dialog_card(p: &QzyriumPalette, width: Pixels, radius: f32, pad: Pixels, gap: Pixels) -> Div {
    div()
        .w(width)
        .max_w_full()
        .overflow_hidden()
        .p(pad)
        .rounded(px(radius))
        .bg(p.card)
        .border_1()
        .border_color(p.border)
        .shadow_lg()
        .flex()
        .flex_col()
        .gap(gap)
}

/// Large responsive viewport-sized modal card for YAML / diff viewers and editors.
pub fn large_dialog_card(p: &QzyriumPalette, window: &Window) -> Div {
    let vw = window.viewport_size().width;
    let vh = window.viewport_size().height;
    dialog_card(
        p,
        (vw * 0.96).min(px(1152.0)),
        12.0,
        px(if vw < px(640.0) { 16.0 } else { 20.0 }),
        px(12.0),
    )
    .h(vh * 0.92)
    .max_h_full()
}

/// Standard modal close (`X`) icon button.
pub fn dialog_close_btn(
    p: &QzyriumPalette,
    id: impl Into<ElementId>,
    on_click: impl Fn(&mut App) + 'static,
) -> Stateful<Div> {
    let hover_bg = p.muted;
    let active_bg = crate::theme::mix_hsla(p.muted, 0.85, p.background);
    div()
        .id(id)
        .flex_shrink_0()
        .p(px(6.0))
        .rounded(px(6.0))
        .cursor_pointer()
        .hover(move |st| st.bg(hover_bg))
        .active(move |st| st.bg(active_bg))
        .on_click(move |_, _, cx| on_click(cx))
        .child(lucide_icon("x", px(16.0), p.muted_foreground))
}

/// Modal header row with left title element and right action bar.
pub fn dialog_header(title: impl IntoElement, actions: impl IntoElement) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(div().flex_1().min_w(px(0.0)).child(title))
        .child(
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(actions),
        )
}

/// Standard modal title + optional muted subtitle column.
pub fn dialog_title_block(
    p: &QzyriumPalette,
    title: impl Into<String>,
    subtitle: Option<String>,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .min_w(px(0.0))
        .child(
            div()
                .text_sm()
                .font_semibold()
                .text_color(p.foreground)
                .truncate()
                .child(title.into()),
        )
        .when_some(subtitle.filter(|s| !s.is_empty()), |col, sub| {
            col.child(
                div()
                    .text_xs()
                    .text_color(p.muted_foreground)
                    .truncate()
                    .child(sub),
            )
        })
}

/// Standard modal footer row with optional left slot and right-aligned action buttons.
pub fn dialog_footer(
    left: Option<AnyElement>,
    right: impl IntoIterator<Item = AnyElement>,
) -> Div {
    let has_left = left.is_some();
    div()
        .w_full()
        .flex_shrink_0()
        .flex()
        .flex_wrap()
        .items_center()
        .when(has_left, |el| el.justify_between())
        .when(!has_left, |el| el.justify_end())
        .gap(px(8.0))
        .when_some(left, |el, left_el| {
            el.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.0))
                    .child(left_el),
            )
        })
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_end()
                .gap(px(8.0))
                .children(right),
        )
}

/// Visual tone for dialog footer action buttons.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DialogBtnTone {
    Secondary,
    Primary,
    Destructive,
    SoftDestructive,
}

/// Consistent modal footer action button factory accepting arbitrary element content (e.g. `stable_label`).
pub fn dialog_action_btn_el(
    p: &QzyriumPalette,
    id: impl Into<ElementId>,
    content: impl IntoElement,
    tone: DialogBtnTone,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let (bg, fg, pad_x, medium, border, hover_bg, active_bg) = match tone {
        DialogBtnTone::Secondary => (
            p.muted,
            p.foreground,
            14.0,
            false,
            None,
            Some(crate::theme::mix_hsla(p.foreground, 0.08, p.muted)),
            Some(crate::theme::mix_hsla(p.foreground, 0.14, p.muted)),
        ),
        DialogBtnTone::Primary => (
            p.primary,
            p.primary_foreground,
            16.0,
            true,
            None,
            Some(p.primary.opacity(0.9)),
            Some(p.primary.opacity(0.80)),
        ),
        DialogBtnTone::Destructive => (
            p.destructive,
            p.destructive_foreground,
            14.0,
            true,
            None,
            Some(p.destructive.opacity(0.9)),
            Some(p.destructive.opacity(0.80)),
        ),
        DialogBtnTone::SoftDestructive => (
            crate::theme::mix_hsla(p.destructive, 0.16, p.card),
            p.destructive,
            14.0,
            true,
            Some(p.destructive.opacity(0.4)),
            Some(crate::theme::mix_hsla(p.destructive, 0.28, p.card)),
            Some(crate::theme::mix_hsla(p.destructive, 0.36, p.card)),
        ),
    };
    div()
        .id(id)
        .flex_shrink_0()
        .whitespace_nowrap()
        .px(px(pad_x))
        .py(px(7.0))
        .rounded(px(8.0))
        .bg(bg)
        .when_some(border, |el, bc| el.border_1().border_color(bc))
        .text_xs()
        .when(medium, |el| el.font_medium())
        .text_color(fg)
        .cursor_pointer()
        .when_some(hover_bg, |el, hbg| el.hover(move |st| st.bg(hbg)))
        .when_some(active_bg, |el, abg| el.active(move |st| st.bg(abg)))
        .on_click(on_click)
        .child(content)
}

/// Consistent modal footer action button factory.
pub fn dialog_action_btn(
    p: &QzyriumPalette,
    id: impl Into<ElementId>,
    label: impl Into<String>,
    tone: DialogBtnTone,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    dialog_action_btn_el(p, id, label.into(), tone, on_click)
}

/// Standard modal Cancel/Close button wired directly to `AppState::close_active_modal`.
pub fn dialog_cancel_btn(
    p: &QzyriumPalette,
    id: impl Into<ElementId>,
    label: impl Into<String>,
    state: Entity<AppState>,
) -> Stateful<Div> {
    dialog_action_btn(p, id, label, DialogBtnTone::Secondary, move |_, _, cx| {
        state.update(cx, |s, cx| s.close_active_modal(cx));
    })
}

/// Reusable inline warning pill + Keep Editing / Discard confirmation button trio for editor footers.
#[allow(clippy::too_many_arguments)]
pub fn discard_confirm_footer_controls(
    p: &QzyriumPalette,
    keep_id: impl Into<ElementId>,
    discard_id: impl Into<ElementId>,
    warning_label: impl Into<String>,
    keep_label: impl Into<String>,
    discard_label: impl Into<String>,
    on_keep: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_discard: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> [AnyElement; 3] {
    [
        div()
            .px(px(10.0))
            .py(px(5.0))
            .rounded(px(7.0))
            .bg(crate::theme::mix_hsla(p.warning, 0.14, p.card))
            .border_1()
            .border_color(p.warning.opacity(0.40))
            .flex()
            .items_center()
            .gap(px(6.0))
            .text_xs()
            .font_medium()
            .text_color(p.warning)
            .child(lucide_icon("triangle-alert", px(13.0), p.warning))
            .child(warning_label.into())
            .into_any_element(),
        dialog_action_btn(p, keep_id, keep_label, DialogBtnTone::Secondary, on_keep)
            .into_any_element(),
        dialog_action_btn(
            p,
            discard_id,
            discard_label,
            DialogBtnTone::Destructive,
            on_discard,
        )
        .into_any_element(),
    ]
}

/// Occluding dim overlay placed over header/sidebar shells while a page modal is active.
pub fn modal_guard(id: &'static str, closing: bool) -> Stateful<Div> {
    div()
        .id(id)
        .absolute()
        .inset_0()
        .occlude()
        .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .child(crate::components::modal_dim(closing))
}
