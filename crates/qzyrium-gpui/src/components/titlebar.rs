use crate::theme::ActiveQzyriumPalette;
use gpui::{App, IntoElement, ParentElement, Styled, Window, div, img, px};
use gpui_component::{StyledExt, TitleBar as GpuiTitleBar};

/// Custom titlebar matching `QzyriumVPN/src/renderer/src/components/TitleBar.tsx`.
/// Uses full-color `brand/druse.png` via `img()` so emerald crystal facets render accurately.
pub fn render_titlebar(_window: &mut Window, cx: &mut App) -> impl IntoElement {
    let p = cx.palette().clone();

    GpuiTitleBar::new()
        .h(px(37.0))
        .pl(px(0.0))
        .bg(p.sidebar)
        .border_b_1()
        .border_color(p.foreground.opacity(0.06))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .pl(px(14.0))
                .child(img("brand/druse.png").size(px(20.0)).flex_shrink_0())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .text_xs()
                        .font_semibold()
                        .text_color(p.foreground)
                        .child("Qzyrium")
                        .child(
                            div()
                                .font_normal()
                                .text_color(p.muted_foreground)
                                .child("- clash"),
                        ),
                ),
        )
}
