use crate::components::{info_tooltip_icon, lucide_icon};
use crate::theme::QzyriumPalette;
use gpui::{
    Div, Entity, IntoElement, ParentElement, Styled, div, prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt as _;
use gpui_component::input::{Input, InputState, Textarea, TextareaState};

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
