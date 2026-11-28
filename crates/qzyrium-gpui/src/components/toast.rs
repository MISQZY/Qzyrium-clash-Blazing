use crate::state::{AppState, ToastKind};
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    App, Entity, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    Window, div, prelude::FluentBuilder as _, px,
};
use gpui_component::{Icon, IconName};

pub fn render_toasts(
    state_entity: Entity<AppState>,
    _window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let p = cx.palette().clone();
    let toasts = state_entity.read(cx).toasts.clone();

    div()
        .absolute()
        .bottom(px(16.0))
        .right(px(16.0))
        .flex()
        .flex_col()
        .gap(px(8.0))
        .max_w(px(360.0))
        .when(toasts.is_empty(), |el| el.hidden())
        .children(toasts.into_iter().map(|toast| {
            let accent = match toast.kind {
                ToastKind::Success => p.success,
                ToastKind::Warning => p.warning,
                ToastKind::Error => p.destructive,
                ToastKind::Info => p.primary,
            };
            let icon = match toast.kind {
                ToastKind::Success => IconName::CircleCheck,
                ToastKind::Warning => IconName::TriangleAlert,
                ToastKind::Error => IconName::CircleX,
                ToastKind::Info => IconName::Info,
            };
            let entity = state_entity.clone();
            let tid = toast.id;

            div()
                .id(("toast", tid as usize))
                .flex()
                .items_center()
                .gap(px(10.0))
                .px(px(14.0))
                .py(px(10.0))
                .rounded(px(10.0))
                .bg(p.popover)
                .border_1()
                .border_color(accent.opacity(0.45))
                .shadow_lg()
                .child(Icon::new(icon).size(px(16.0)).text_color(accent))
                .child(
                    div()
                        .flex_1()
                        .text_xs()
                        .text_color(p.popover_foreground)
                        .child(toast.message),
                )
                .child(
                    div()
                        .id(("toast-close", tid as usize))
                        .p(px(4.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .text_color(p.muted_foreground)
                        .hover(move |s| s.bg(p.muted).text_color(p.foreground))
                        .on_click(move |_, _, cx| {
                            entity.update(cx, |s, cx| s.dismiss_toast(tid, cx));
                        })
                        .child(Icon::new(IconName::Close).size(px(12.0))),
                )
        }))
}
