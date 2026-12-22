use crate::components::{ease_out, ease_ui, reduced_motion};
use gpui::{
    Animation, AnimationExt, InteractiveElement, IntoElement, ParentElement, Stateful, Styled, div,
    prelude::FluentBuilder as _, px,
};
use std::time::Duration;

pub(crate) const DIALOG_DURATION: Duration = Duration::from_millis(180);

pub(super) fn dialog_opacity(t: f32, closing: bool) -> (f32, f32) {
    let progress = if closing {
        1.0 - ease_out(t)
    } else {
        ease_ui(t)
    };
    // Keep the panel nearly opaque while opening so GPUI's per-child opacity
    // does not bleed bright background content through the modal frame.
    let panel = if closing {
        progress
    } else {
        0.90 + 0.10 * progress
    };
    (panel, progress)
}

pub fn modal_backdrop(
    id: &'static str,
    closing_id: Option<&str>,
    panel: impl IntoElement + Styled + InteractiveElement + 'static,
) -> Stateful<gpui::Div> {
    modal_backdrop_at(id, closing_id, 0.0, panel)
}

/// Root-level modal backdrop that starts below the 37px TitleBar so window controls stay accessible.
pub fn root_modal_backdrop(
    id: &'static str,
    closing_id: Option<&str>,
    panel: impl IntoElement + Styled + InteractiveElement + 'static,
) -> Stateful<gpui::Div> {
    modal_backdrop_at(id, closing_id, 37.0, panel)
}

fn modal_backdrop_at(
    id: &'static str,
    closing_id: Option<&str>,
    top_inset: f32,
    panel: impl IntoElement + Styled + InteractiveElement + 'static,
) -> Stateful<gpui::Div> {
    let closing = closing_id == Some(id);
    let dim_base = div()
        .id(gpui::SharedString::from(format!("modal-dim-{id}")))
        .absolute()
        .inset_0()
        .bg(gpui::black().opacity(0.7))
        .when(!closing, |el| {
            el.on_mouse_down(gpui::MouseButton::Left, |_, window, cx| {
                cx.stop_propagation();
                window.dispatch_action(Box::new(crate::CloseModal), cx);
            })
        });
    let dim_el = if reduced_motion() {
        dim_base.into_any_element()
    } else {
        dim_base
            .with_animation(
                if closing { "dim-out" } else { "dim-in" },
                Animation::new(DIALOG_DURATION),
                move |el, t| el.opacity(dialog_opacity(t, closing).1),
            )
            .into_any_element()
    };
    let panel = panel.occlude();
    div()
        .id(id)
        .absolute()
        .top(px(top_inset))
        .left_0()
        .right_0()
        .bottom_0()
        .overflow_hidden()
        .occlude()
        .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .p(px(16.0))
        .flex()
        .items_center()
        .justify_center()
        .child(dim_el)
        .child(if reduced_motion() {
            panel.into_any_element()
        } else {
            panel
                .with_animation(
                    if closing { "panel-out" } else { "panel-in" },
                    Animation::new(DIALOG_DURATION),
                    move |el, t| {
                        let (panel_alpha, progress) = dialog_opacity(t, closing);
                        el.relative()
                            .top(px(8.0 * (1.0 - progress)))
                            .opacity(panel_alpha)
                    },
                )
                .into_any_element()
        })
        .when(closing, |el| el.child(div().absolute().inset_0().occlude()))
}

pub fn modal_dim(closing: bool) -> impl IntoElement {
    let dim = div().absolute().inset_0().bg(gpui::black().opacity(0.7));
    if reduced_motion() {
        return dim.into_any_element();
    }
    dim.with_animation(
        if closing { "dim-out" } else { "dim-in" },
        Animation::new(DIALOG_DURATION),
        move |el, t| el.opacity(dialog_opacity(t, closing).1),
    )
    .into_any_element()
}

