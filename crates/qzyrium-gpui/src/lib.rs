//! Native GPUI user interface for Qzyrium VPN.
//!
//! Ported 1-to-1 from the QzyriumVPN React/Tailwind/Radix design system.

pub mod assets;
pub mod i18n;
pub mod state;
pub mod theme;

use gpui::{App, Context, Entity, IntoElement, Render, Window, div, prelude::*};
use std::sync::Arc;

pub use assets::{QzyriumAssets, register_fonts};
pub use i18n::{ActiveI18n, I18n};
pub use state::{
    AppState, CoreServices, CoreState, DesktopHooks, NavTab, NoopDesktopHooks, SidebarPosition,
    ToastKind, ToastMessage, TunnelMode,
};
pub use theme::{ActiveQzyriumPalette, CustomThemePack, QzyriumPalette, ThemeModeKind};

pub struct QzyriumRootView {
    pub state: Entity<AppState>,
}

impl QzyriumRootView {
    pub fn new(services: Arc<CoreServices>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let state = cx.new(|cx| AppState::new(services, cx));
        state.update(cx, |s, cx| s.load_initial(window, cx));
        Self { state }
    }
}

impl Render for QzyriumRootView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        div()
            .size_full()
            .bg(p.background)
            .text_color(p.foreground)
            .flex()
            .items_center()
            .justify_center()
            .child(cx.t("dashboard", "overview"))
    }
}

pub fn init_gpui(cx: &mut App, locale: &str, theme_pref: &str, custom_themes: &[CustomThemePack]) {
    gpui_component::init(cx);
    register_fonts(cx);
    I18n::init(cx, locale);
    let palette = QzyriumPalette::resolve(theme_pref, cx.window_appearance(), custom_themes);
    palette.apply(cx);
}
