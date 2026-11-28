pub mod globe;
pub mod sidebar;
pub mod titlebar;
pub mod toast;
pub mod tour;

use gpui::{Hsla, IntoElement, Pixels, Styled, svg};

/// Render any Lucide SVG icon from `gpui-kit-assets` (`icons/<name>.svg`).
pub fn lucide_icon(name: &str, size: Pixels, color: Hsla) -> impl IntoElement {
    svg()
        .path(format!("icons/{}.svg", name))
        .size(size)
        .flex_shrink_0()
        .text_color(color)
}
