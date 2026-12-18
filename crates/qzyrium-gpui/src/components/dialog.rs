//! Reusable modal dialog shell & chrome factories.

use crate::components::lucide_icon;
use crate::theme::QzyriumPalette;
use gpui::{
    App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, Pixels,
    StatefulInteractiveElement, Styled, div, px,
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

/// Standard modal close (`X`) icon button.
pub fn dialog_close_btn(
    p: &QzyriumPalette,
    id: impl Into<ElementId>,
    on_click: impl Fn(&mut App) + 'static,
) -> impl IntoElement {
    let hover_bg = p.muted;
    div()
        .id(id)
        .flex_shrink_0()
        .p(px(6.0))
        .rounded(px(6.0))
        .cursor_pointer()
        .hover(move |st| st.bg(hover_bg))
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

/// Visual tone for dialog footer action buttons.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DialogBtnTone {
    Secondary,
    Primary,
    Destructive,
}

/// Consistent modal footer action button factory.
pub fn dialog_action_btn(
    p: &QzyriumPalette,
    id: impl Into<ElementId>,
    label: impl Into<String>,
    tone: DialogBtnTone,
    on_click: impl Fn(&mut App) + 'static,
) -> impl IntoElement {
    let (bg, fg, pad_x, medium) = match tone {
        DialogBtnTone::Secondary => (p.muted, p.foreground, 14.0, false),
        DialogBtnTone::Primary => (p.primary, p.primary_foreground, 16.0, true),
        DialogBtnTone::Destructive => (p.destructive, p.destructive_foreground, 14.0, true),
    };
    let mut el = div()
        .id(id)
        .px(px(pad_x))
        .py(px(7.0))
        .rounded(px(8.0))
        .bg(bg)
        .text_xs()
        .text_color(fg)
        .cursor_pointer()
        .on_click(move |_, _, cx| on_click(cx))
        .child(label.into());
    if medium {
        el = el.font_medium();
    }
    el
}
