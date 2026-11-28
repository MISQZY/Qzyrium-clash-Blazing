//! Native GPUI user interface for Qzyrium VPN.
//!
//! Ported 1-to-1 from the QzyriumVPN React/Tailwind/Radix design system.

use gpui::{App, Context, IntoElement, Render, Window, div, prelude::*};

pub struct QzyriumRootView;

impl QzyriumRootView {
    pub fn new(_window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self
    }
}

impl Render for QzyriumRootView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child("Qzyrium VPN GPUI")
    }
}

pub fn init_gpui(cx: &mut App) {
    gpui_component::init(cx);
}
