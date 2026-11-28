//! Native GPUI user interface for Qzyrium VPN.
//!
//! Ported 1-to-1 from the QzyriumVPN React/Tailwind/Radix design system.

pub mod assets;
pub mod components;
pub mod format;
pub mod i18n;
pub mod pages;
pub mod state;
pub mod theme;

use gpui::{
    App, Context, Entity, FocusHandle, Focusable, IntoElement, KeyBinding, Render, Window, actions,
    div, prelude::*, px,
};
use gpui_component::StyledExt;
use std::sync::Arc;

pub use assets::{QzyriumAssets, register_fonts};
pub use i18n::{ActiveI18n, I18n};
pub use state::{
    AppState, CoreServices, CoreState, DesktopHooks, NavTab, NoopDesktopHooks, SidebarPosition,
    ToastKind, ToastMessage, TunnelMode,
};
pub use theme::{ActiveQzyriumPalette, CustomThemePack, QzyriumPalette, ThemeModeKind};

actions!(qzyrium, [ToggleSidebar]);

pub struct QzyriumRootView {
    pub state: Entity<AppState>,
    pub globe: Entity<components::globe::GlobeView>,
    pub proxies_view: Entity<pages::proxies::ProxiesPageView>,
    pub profiles_view: Entity<pages::profiles::ProfilesPageView>,
    pub connections_view: Entity<pages::connections::ConnectionsPageView>,
    pub logs_view: Entity<pages::logs::LogsPageView>,
    pub rules_view: Entity<pages::rules::RulesPageView>,
    pub settings_view: Entity<pages::settings::SettingsPageView>,
    focus_handle: FocusHandle,
}

impl Focusable for QzyriumRootView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl QzyriumRootView {
    pub fn new(services: Arc<CoreServices>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let state = cx.new(|cx| AppState::new(services, cx));
        state.update(cx, |s, cx| {
            s.load_initial(window, cx);
            s.check_clipboard(cx);
        });
        let globe = cx.new(components::globe::GlobeView::new);
        let proxies_view = {
            let st = state.clone();
            cx.new(|cx| pages::proxies::ProxiesPageView::new(st, window, cx))
        };
        let profiles_view = {
            let st = state.clone();
            cx.new(|cx| pages::profiles::ProfilesPageView::new(st, window, cx))
        };
        let connections_view = {
            let st = state.clone();
            cx.new(|cx| pages::connections::ConnectionsPageView::new(st, window, cx))
        };
        let logs_view = {
            let st = state.clone();
            cx.new(|cx| pages::logs::LogsPageView::new(st, window, cx))
        };
        let rules_view = {
            let st = state.clone();
            cx.new(|cx| pages::rules::RulesPageView::new(st, window, cx))
        };
        let settings_view = {
            let st = state.clone();
            cx.new(|cx| pages::settings::SettingsPageView::new(st, window, cx))
        };
        let focus_handle = cx.focus_handle();
        Self {
            state,
            globe,
            proxies_view,
            profiles_view,
            connections_view,
            logs_view,
            rules_view,
            settings_view,
            focus_handle,
        }
    }
}

impl Render for QzyriumRootView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let s = self.state.read(cx);
        let position = s.sidebar_position;
        let active_tab = s.active_tab;
        let error = s.error.clone();
        let warning = s.warning.clone();

        let running = s.core_status == CoreState::Running;
        let globe_routes: Vec<components::globe::GlobeRoute> = if running {
            let mut seen = std::collections::HashSet::new();
            s.connections_ui
                .items
                .iter()
                .filter_map(|conn| {
                    let chain = conn.chains.first()?;
                    let (lon, lat, code) = components::globe::GlobeView::infer_coords(chain)?;
                    if !seen.insert(code) {
                        return None;
                    }
                    Some(components::globe::GlobeRoute {
                        id: conn.id.clone(),
                        from: (37.62, 55.75),
                        to: (lon, lat),
                        color: p.primary,
                        country: Some(code.to_string()),
                        connecting: false,
                    })
                })
                .collect()
        } else {
            Vec::new()
        };
        self.globe.update(cx, |g, cx| {
            g.set_state(running, globe_routes, cx);
        });

        let sidebar_el = components::sidebar::render_sidebar(self.state.clone(), window, cx);
        let titlebar_el = components::titlebar::render_titlebar(window, cx);
        let toasts_el = components::toast::render_toasts(self.state.clone(), window, cx);
        let tour_el = components::tour::render_tour_overlay(self.state.clone(), window, cx);
        let whats_new_el = components::tour::render_whats_new_dialog(self.state.clone(), window, cx);
        let clipboard_el = components::tour::render_smart_clipboard_banner(self.state.clone(), window, cx);

        let page_title = cx.t("common", active_tab.id());
        let main_content = div()
            .flex_1()
            .min_w(px(0.0))
            .min_h(px(0.0))
            .flex()
            .flex_col()
            .bg(p.background)
            .child(clipboard_el)
            .when_some(error, |el, err| {
                let st = self.state.clone();
                el.child(
                    div()
                        .mx(px(16.0))
                        .mt(px(12.0))
                        .px(px(14.0))
                        .py(px(10.0))
                        .rounded(px(8.0))
                        .bg(p.destructive.opacity(0.12))
                        .border_1()
                        .border_color(p.destructive.opacity(0.35))
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_xs()
                        .text_color(p.destructive)
                        .child(err)
                        .child(
                            div()
                                .id("dismiss-error")
                                .cursor_pointer()
                                .px(px(6.0))
                                .on_click(move |_, _, cx| {
                                    st.update(cx, |s, cx| {
                                        s.error = None;
                                        cx.notify();
                                    });
                                })
                                .child("×"),
                        ),
                )
            })
            .when_some(warning, |el, warn_msg| {
                el.child(
                    div()
                        .mx(px(16.0))
                        .mt(px(12.0))
                        .px(px(14.0))
                        .py(px(10.0))
                        .rounded(px(8.0))
                        .bg(p.warning.opacity(0.12))
                        .border_1()
                        .border_color(p.warning.opacity(0.35))
                        .text_xs()
                        .text_color(p.warning)
                        .child(warn_msg),
                )
            })
            .child(div().flex_1().min_h(px(0.0)).min_w(px(0.0)).child(
                match active_tab {
                    NavTab::Dashboard => pages::dashboard::render_dashboard(
                        self.state.clone(),
                        self.globe.clone(),
                        window,
                        cx,
                    )
                    .into_any_element(),
                    NavTab::Proxies => self
                        .proxies_view
                        .update(cx, |v, cx| v.render_page(window, cx).into_any_element()),
                    NavTab::Profiles => self
                        .profiles_view
                        .update(cx, |v, cx| v.render_page(window, cx).into_any_element()),
                    NavTab::Connections => self
                        .connections_view
                        .update(cx, |v, cx| v.render_page(window, cx).into_any_element()),
                    NavTab::Logs => self
                        .logs_view
                        .update(cx, |v, cx| v.render_page(window, cx).into_any_element()),
                    NavTab::Rules => self
                        .rules_view
                        .update(cx, |v, cx| v.render_page(window, cx).into_any_element()),
                    NavTab::Settings
                    | NavTab::SysProxy
                    | NavTab::Tun
                    | NavTab::Dns
                    | NavTab::Sniffer
                    | NavTab::Resources
                    | NavTab::Mihomo => self
                        .settings_view
                        .update(cx, |v, cx| v.render_page(window, cx).into_any_element()),
                    #[allow(unreachable_patterns)]
                    _ => div()
                        .flex_1()
                        .p(px(24.0))
                        .child(
                            div()
                                .text_xl()
                                .font_semibold()
                                .text_color(p.foreground)
                                .child(page_title),
                        )
                        .into_any_element(),
                },
            ));

        let workspace = match position {
            SidebarPosition::Left => div()
                .flex_1()
                .min_h(px(0.0))
                .flex()
                .flex_row()
                .child(sidebar_el)
                .child(main_content),
            SidebarPosition::Right => div()
                .flex_1()
                .min_h(px(0.0))
                .flex()
                .flex_row()
                .child(main_content)
                .child(sidebar_el),
            SidebarPosition::Top => div()
                .flex_1()
                .min_h(px(0.0))
                .flex()
                .flex_col()
                .child(sidebar_el)
                .child(main_content),
            SidebarPosition::Bottom => div()
                .flex_1()
                .min_h(px(0.0))
                .flex()
                .flex_col()
                .child(main_content)
                .child(sidebar_el),
        };

        div()
            .id("qzyrium-root")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| {
                this.state.update(cx, |s, cx| s.toggle_sidebar(cx));
            }))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(p.background)
            .text_color(p.foreground)
            .font_family("Science Gothic")
            .child(titlebar_el)
            .child(workspace)
            .child(toasts_el)
            .child(tour_el)
            .child(whats_new_el)
    }
}

pub fn init_gpui(cx: &mut App, locale: &str, theme_pref: &str, custom_themes: &[CustomThemePack]) {
    gpui_component::init(cx);
    register_fonts(cx);
    I18n::init(cx, locale);
    let palette = QzyriumPalette::resolve(theme_pref, cx.window_appearance(), custom_themes);
    palette.apply(cx);
    cx.bind_keys([
        KeyBinding::new("ctrl-b", ToggleSidebar, None),
        KeyBinding::new("cmd-b", ToggleSidebar, None),
    ]);
}
