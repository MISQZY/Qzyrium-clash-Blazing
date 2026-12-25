//! Native GPUI user interface for Qzyrium VPN.
//!
//! Full visual and functional port of Qzyrium-clash v0.6.3 onto GPUI + Rust.

pub mod assets;
pub mod components;
pub mod error_i18n;
pub mod format;
pub mod i18n;
pub mod pages;
pub mod state;
pub mod theme;

use components::sidebar::tab_icon_name;
use components::{lucide_icon, render_ambient_glows_dual};
use gpui::{
    actions, div, img, prelude::*, px, AnimationExt as _, App, Context, DismissEvent, Entity,
    FocusHandle, Focusable, Global, IntoElement, KeyBinding, ObjectFit, Render, WeakEntity, Window,
    WindowId,
};
use gpui_component::StyledExt;
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub use assets::{register_fonts, QzyriumAssets};
pub use i18n::{ActiveI18n, I18n};
pub use state::{
    AppState, CoreServices, CoreState, DesktopHooks, NavTab, NoopDesktopHooks, SidebarPosition,
    ToastKind, ToastMessage, TunnelMode,
};
pub use theme::{ActiveQzyriumPalette, CustomThemePack, QzyriumPalette, ThemeModeKind};

actions!(
    qzyrium,
    [
        ToggleSidebar,
        CloseModal,
        FocusSearch,
        SwitchTab1,
        SwitchTab2,
        SwitchTab3,
        SwitchTab4,
        SwitchTab5,
        SwitchTab6,
        SwitchTab7
    ]
);

enum ActivePage {
    Dashboard(Entity<components::globe::GlobeView>),
    Proxies(Entity<pages::proxies::ProxiesPageView>),
    Profiles(Entity<pages::profiles::ProfilesPageView>),
    Connections(Entity<pages::connections::ConnectionsPageView>),
    Logs(Entity<pages::logs::LogsPageView>),
    Rules(Entity<pages::rules::RulesPageView>),
    ProfileConfig(Entity<pages::profile_config::ProfileConfigPageView>),
    Settings(Entity<pages::settings::SettingsPageView>),
}

#[derive(Default)]
struct ActiveRootViews(HashMap<WindowId, WeakEntity<QzyriumRootView>>);
impl Global for ActiveRootViews {}

#[derive(Default)]
struct SelectMenuDismissTracker {
    open_count: usize,
    last_dismissed: Option<Instant>,
}
impl Global for SelectMenuDismissTracker {}

/// Tracks an open `gpui_component::menu::PopupMenu` created by our Select controls so clicking
/// a modal backdrop while a dropdown is open dismisses only the dropdown instead of the modal.
pub(crate) fn register_open_select_menu(cx: &mut Context<gpui_component::menu::PopupMenu>) {
    if !cx.has_global::<SelectMenuDismissTracker>() {
        cx.set_global(SelectMenuDismissTracker::default());
    }
    cx.global_mut::<SelectMenuDismissTracker>().open_count += 1;

    let released = Rc::new(Cell::new(false));
    let released_sub = released.clone();
    cx.subscribe_self(move |_, _: &DismissEvent, cx| {
        if !released_sub.replace(true) && cx.has_global::<SelectMenuDismissTracker>() {
            let tracker = cx.global_mut::<SelectMenuDismissTracker>();
            tracker.open_count = tracker.open_count.saturating_sub(1);
            tracker.last_dismissed = Some(Instant::now());
        }
    })
    .detach();

    cx.on_release(move |_, cx| {
        if !released.replace(true) && cx.has_global::<SelectMenuDismissTracker>() {
            let tracker = cx.global_mut::<SelectMenuDismissTracker>();
            tracker.open_count = tracker.open_count.saturating_sub(1);
            tracker.last_dismissed = Some(Instant::now());
        }
    })
    .detach();
}

/// Closes the active modal from a backdrop/`modal_guard` click even when focus was lost inside
/// a `gpui_component::Root` wrapper, unless a `Select` dropdown is open or was just dismissed.
pub(crate) fn request_close_modal_from_backdrop(window: &mut Window, cx: &mut App) {
    if let Some(tracker) = cx.try_global::<SelectMenuDismissTracker>() {
        if tracker.open_count > 0 {
            return;
        }
        if tracker
            .last_dismissed
            .is_some_and(|t| t.elapsed() < Duration::from_millis(60))
        {
            return;
        }
    }
    let wid = window.window_handle().window_id();
    let root = cx
        .try_global::<ActiveRootViews>()
        .and_then(|g| g.0.get(&wid).cloned())
        .and_then(|w| w.upgrade());
    if let Some(root) = root {
        root.update(cx, |this, cx| this.handle_close_modal(window, cx));
    } else {
        window.dispatch_action(Box::new(CloseModal), cx);
    }
}

pub struct QzyriumRootView {
    pub state: Entity<AppState>,
    active_page: ActivePage,
    seasonal_overlay: Entity<components::seasonal::SeasonalOverlayView>,
    focus_handle: FocusHandle,
    smooth_scroll: components::smooth_scroll::SmoothScroll,
    last_scroll_context: (NavTab, bool),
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
        Self::from_state(state, window, cx)
    }

    /// Build the page tree with a preloaded state; only the active tab is kept in memory.
    pub fn from_state(
        state: Entity<AppState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.state.update(cx, |s, cx| s.check_clipboard(cx));
            }
        })
        .detach();
        cx.observe_window_appearance(window, |this, window, cx| {
            this.state
                .update(cx, |s, cx| s.on_system_appearance_changed(window, cx));
        })
        .detach();
        let initial_tab = state.read(cx).active_tab;
        let active_page = Self::build_page(initial_tab, &state, window, cx);
        let seasonal_overlay = {
            let st = state.clone();
            cx.new(|cx| components::seasonal::SeasonalOverlayView::new(st, window, cx))
        };
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        let wid = window.window_handle().window_id();
        let weak_self = cx.entity().downgrade();
        if !cx.has_global::<ActiveRootViews>() {
            cx.set_global(ActiveRootViews::default());
        }
        cx.global_mut::<ActiveRootViews>()
            .0
            .retain(|_, w| w.upgrade().is_some());
        cx.global_mut::<ActiveRootViews>().0.insert(wid, weak_self);
        let any_modal = {
            let s = state.read(cx);
            s.has_page_modal_open()
                || s.tour_open
                || s.whats_new_open
                || s.sysproxy_tun_warning_open
        };
        Self {
            state,
            active_page,
            seasonal_overlay,
            focus_handle,
            smooth_scroll: components::smooth_scroll::SmoothScroll::new(),
            last_scroll_context: (initial_tab, any_modal),
        }
    }

    fn build_page(
        tab: NavTab,
        state: &Entity<AppState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> ActivePage {
        let st = state.clone();
        match tab {
            NavTab::Dashboard => ActivePage::Dashboard(
                cx.new(|cx| components::globe::GlobeView::new(st, window, cx)),
            ),
            NavTab::Proxies => ActivePage::Proxies(
                cx.new(|cx| pages::proxies::ProxiesPageView::new(st, window, cx)),
            ),
            NavTab::Profiles => ActivePage::Profiles(
                cx.new(|cx| pages::profiles::ProfilesPageView::new(st, window, cx)),
            ),
            NavTab::Connections => ActivePage::Connections(
                cx.new(|cx| pages::connections::ConnectionsPageView::new(st, window, cx)),
            ),
            NavTab::Logs => {
                ActivePage::Logs(cx.new(|cx| pages::logs::LogsPageView::new(st, window, cx)))
            }
            NavTab::Rules => {
                ActivePage::Rules(cx.new(|cx| pages::rules::RulesPageView::new(st, window, cx)))
            }
            NavTab::Dns | NavTab::Sniffer | NavTab::Resources => ActivePage::ProfileConfig(
                cx.new(|cx| pages::profile_config::ProfileConfigPageView::new(st, window, cx)),
            ),
            NavTab::Settings | NavTab::SysProxy | NavTab::Tun | NavTab::Mihomo => {
                ActivePage::Settings(
                    cx.new(|cx| pages::settings::SettingsPageView::new(st, window, cx)),
                )
            }
        }
    }

    fn handle_close_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let s = self.state.read(cx);
        if !s.tour_open && !s.whats_new_open && !s.sysproxy_tun_warning_open {
            if let ActivePage::Profiles(ref v) = self.active_page {
                if v.update(cx, |v, cx| v.handle_escape_close(window, cx)) {
                    return;
                }
            }
        }
        self.state.update(cx, |s, cx| s.close_active_modal(cx));
    }

    fn matches_tab(page: &ActivePage, tab: NavTab) -> bool {
        matches!(
            (page, tab),
            (ActivePage::Dashboard(_), NavTab::Dashboard)
                | (ActivePage::Proxies(_), NavTab::Proxies)
                | (ActivePage::Profiles(_), NavTab::Profiles)
                | (ActivePage::Connections(_), NavTab::Connections)
                | (ActivePage::Logs(_), NavTab::Logs)
                | (ActivePage::Rules(_), NavTab::Rules)
                | (
                    ActivePage::ProfileConfig(_),
                    NavTab::Dns | NavTab::Sniffer | NavTab::Resources
                )
                | (
                    ActivePage::Settings(_),
                    NavTab::Settings | NavTab::SysProxy | NavTab::Tun | NavTab::Mihomo
                )
        )
    }
    fn switch_tab_if_clear(&self, tab: NavTab, cx: &mut Context<Self>) {
        self.state.update(cx, |s, cx| {
            if !s.tour_open
                && !s.has_page_modal_open()
                && !s.whats_new_open
                && !s.sysproxy_tun_warning_open
            {
                s.set_tab(tab, cx);
            }
        });
    }
}

impl Render for QzyriumRootView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.focus_handle.contains_focused(window, cx) && window.focused(cx).is_none() {
            let fh = self.focus_handle.clone();
            window.defer(cx, move |window, cx| {
                if window.focused(cx).is_none() {
                    window.focus(&fh, cx);
                }
            });
        }
        let p = cx.palette().clone();
        let s = self.state.read(cx);
        let position = s.sidebar_position;
        let active_tab = s.active_tab;
        if !Self::matches_tab(&self.active_page, active_tab) {
            self.active_page = Self::build_page(active_tab, &self.state, window, cx);
        }
        let s = self.state.read(cx);
        let page_modal_open = s.has_page_modal_open();
        let any_modal =
            page_modal_open || s.tour_open || s.whats_new_open || s.sysproxy_tun_warning_open;
        if self.last_scroll_context != (active_tab, any_modal) {
            self.last_scroll_context = (active_tab, any_modal);
            self.smooth_scroll.cancel();
        }
        let closing =
            s.closing_dialog.is_some() && !s.whats_new_open && !s.sysproxy_tun_warning_open;
        let active_profile = s.active_profile().cloned();
        let active_logo_path = active_profile
            .as_ref()
            .and_then(|pr| pr.logo.as_deref())
            .and_then(|u| s.profiles_ui.logo_paths.get(u).cloned());
        let is_updating_active = active_profile
            .as_ref()
            .map(|pr| s.profiles_ui.updating_ids.contains(&pr.id))
            .unwrap_or(false);

        let sidebar_el = components::sidebar::render_sidebar(self.state.clone(), window, cx);
        let titlebar_el = components::titlebar::render_titlebar(window, cx);
        let toasts_el = components::toast::render_toasts(self.state.clone(), window, cx);
        let tour_el = components::tour::render_tour_overlay(self.state.clone(), window, cx);
        let whats_new_el =
            components::tour::render_whats_new_dialog(self.state.clone(), window, cx);
        let sysproxy_tun_el = components::sysproxy_tun_dialog::render_sysproxy_tun_warning_dialog(
            self.state.clone(),
            window,
            cx,
        );
        let clipboard_el =
            components::tour::render_smart_clipboard_banner(self.state.clone(), window, cx);

        let group_label = if active_tab.is_network_subtab() && active_tab != NavTab::Mihomo {
            cx.t("common", "network")
        } else if matches!(active_tab, NavTab::Settings | NavTab::Mihomo) {
            cx.t("common", "application")
        } else {
            cx.t("common", "workspace")
        };
        let page_title = cx.t("common", active_tab.id());
        let profile_label = if is_updating_active {
            cx.t("app", "applyingChanges")
        } else {
            active_profile
                .as_ref()
                .map(|pr| pr.name.clone())
                .unwrap_or_else(|| cx.t("app", "noActiveProfile"))
        };
        let refresh_id = active_profile
            .as_ref()
            .filter(|pr| {
                pr.url.as_deref().is_some_and(|url| !url.is_empty())
                    && !is_updating_active
                    && !self.state.read(cx).busy
            })
            .map(|pr| pr.id.clone());
        let st_header_refresh = self.state.clone();

        // 44px Workspace Header Bar matching Electron `.workspace-header` 1-to-1
        let content_w = components::content_viewport_size(self.state.read(cx), window).width;
        let workspace_header = div()
            .relative()
            .h(px(44.0))
            .flex_shrink_0()
            .px(components::page_spacing_for(content_w).0)
            .gap(px(12.))
            .bg(p.background)
            .border_b_1()
            .border_color(p.foreground.opacity(0.06))
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .min_w(px(0.))
                    .overflow_hidden()
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .child({
                        let is_subpage = active_tab.is_network_subtab();
                        let st_crumb = self.state.clone();
                        let mut crumb = div()
                            .id("ws-breadcrumb-group")
                            .text_color(p.muted_foreground)
                            .truncate()
                            .child(group_label);
                        if is_subpage {
                            crumb = crumb
                                .cursor_pointer()
                                .hover(move |st| st.text_color(p.foreground))
                                .on_click(move |_, _, cx| {
                                    st_crumb.update(cx, |s, cx| s.set_tab(NavTab::Settings, cx));
                                });
                        }
                        crumb
                    })
                    .child(lucide_icon(
                        "chevron-right",
                        px(12.0),
                        p.muted_foreground.opacity(0.6),
                    ))
                    .child(lucide_icon(
                        tab_icon_name(active_tab),
                        px(14.0),
                        p.foreground,
                    ))
                    .child(
                        div()
                            .font_medium()
                            .text_color(p.foreground)
                            .truncate()
                            .child(page_title),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .min_w(px(0.))
                    .max_w(gpui::relative(0.45))
                    .text_size(px(11.))
                    .text_color(p.muted_foreground)
                    .child(if is_updating_active {
                        components::rotating_icon(
                            "ws-loader",
                            "loader-circle",
                            px(14.),
                            p.muted_foreground,
                            window.is_window_active(),
                        )
                        .into_any_element()
                    } else if let Some(lp) = active_logo_path {
                        img(lp)
                            .size(px(14.))
                            .flex_shrink_0()
                            .rounded(px(2.))
                            .object_fit(ObjectFit::Contain)
                            .into_any_element()
                    } else {
                        lucide_icon("tabler/files", px(14.), p.muted_foreground).into_any_element()
                    })
                    .child(div().flex_1().min_w(px(0.0)).overflow_hidden().child(
                        components::render_emoji_text(
                            &profile_label,
                            &self.state.read(cx).emoji_paths,
                            13.,
                        ),
                    ))
                    .child({
                        let is_just_updated_active = refresh_id.as_deref().is_some_and(|id| {
                            self.state
                                .read(cx)
                                .profiles_ui
                                .recently_updated_ids
                                .contains_key(id)
                        });
                        div()
                            .id("ws-header-refresh-sub")
                            .size(px(28.))
                            .flex_shrink_0()
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .tooltip(components::app_tooltip(
                                cx.t("profiles", "updateSubscription"),
                            ))
                            .when(refresh_id.is_none(), |el| el.opacity(0.4))
                            .when_some(refresh_id, |el, id| {
                                let hover_bg = components::ghost_hover_bg(&p);
                                el.cursor_pointer()
                                    .hover(move |st| st.bg(hover_bg))
                                    .on_click(move |_, _, cx| {
                                        st_header_refresh
                                            .update(cx, |s, cx| s.update_profile(id.clone(), cx))
                                    })
                            })
                            .child(if is_just_updated_active && !is_updating_active {
                                lucide_icon("check", px(14.), p.success).into_any_element()
                            } else {
                                components::spinning_icon(
                                    "ws-refresh",
                                    "refresh-cw",
                                    is_updating_active,
                                    px(14.),
                                    p.muted_foreground,
                                    window.is_window_active(),
                                )
                            })
                    }),
            )
            .when(page_modal_open, |hdr| {
                hdr.child(components::dialog::modal_guard(
                    "header-modal-guard",
                    closing,
                ))
            });

        let sidebar_wrapped = div()
            .relative()
            .flex_shrink_0()
            .min_h(px(0.0))
            .child(sidebar_el)
            .when(page_modal_open, |sb| {
                sb.child(components::dialog::modal_guard(
                    "sidebar-modal-guard",
                    closing,
                ))
            });

        let skip_glows = {
            let s = self.state.read(cx);
            s.lite_dashboard
                || s.settings["general"]["lowMemoryMode"]
                    .as_bool()
                    .unwrap_or(false)
        };
        let page_bg = self.state.read(cx).active_background_image.clone();
        let has_page_bg = page_bg.is_some();
        let workspace_header = if has_page_bg {
            workspace_header.bg(p.background.opacity(0.90))
        } else {
            workspace_header
        };
        let bg_scrim_opacity = if p.mode == theme::ThemeModeKind::Dark {
            0.56
        } else {
            0.62
        };
        let main_content = div()
            .relative()
            .flex_1()
            .min_w(px(0.0))
            .min_h(px(0.0))
            .flex()
            .flex_col()
            .bg(p.background)
            .overflow_hidden()
            .when(!skip_glows, |el| {
                let bl_glow = match p.seasonal_effect {
                    Some(qzyrium_core::SeasonalEffect::Snow) => {
                        theme::mix_hsla(p.warning, 0.52, p.success).opacity(0.085)
                    }
                    Some(qzyrium_core::SeasonalEffect::Hearts) => {
                        theme::mix_hsla(p.warning, 0.45, p.destructive).opacity(0.085)
                    }
                    Some(qzyrium_core::SeasonalEffect::Sakura) => {
                        theme::mix_hsla(p.success, 0.55, p.info).opacity(0.085)
                    }
                    Some(qzyrium_core::SeasonalEffect::Fireflies) => {
                        theme::mix_hsla(p.warning, 0.62, p.success).opacity(0.085)
                    }
                    Some(qzyrium_core::SeasonalEffect::Leaves) => {
                        theme::mix_hsla(p.destructive, 0.55, p.warning).opacity(0.09)
                    }
                    Some(qzyrium_core::SeasonalEffect::Spooky) => {
                        theme::mix_hsla(p.info, 0.68, p.primary).opacity(0.095)
                    }
                    None => p.glow_secondary,
                };
                el.child(render_ambient_glows_dual(p.glow_secondary, bl_glow))
            })
            // Pre-decoded in-memory RenderImage layered ABOVE the normal theme background:
            // swaps GPU textures in a single frame with zero async disk decode flicker on launch or blur change.
            .when_some(page_bg, |el, bg_img| {
                let bg_layer = div()
                    .absolute()
                    .inset_0()
                    .overflow_hidden()
                    .child(img(bg_img).size_full().object_fit(ObjectFit::Cover))
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .bg(p.background.opacity(bg_scrim_opacity)),
                    );
                if components::reduced_motion() {
                    el.child(bg_layer)
                } else {
                    el.child(
                        bg_layer.with_animation(
                            "root-page-bg-fade",
                            gpui::Animation::new(std::time::Duration::from_millis(180))
                                .with_easing(|t| 1.0 - (1.0 - t).powi(3)),
                            |layer, delta| layer.opacity(delta),
                        ),
                    )
                }
            })
            .child(workspace_header)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h(px(0.0))
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .child(self.seasonal_overlay.clone()),
                    )
                    .child({
                        let page_el = div().relative().size_full().child(match &self.active_page {
                            ActivePage::Dashboard(globe) => pages::dashboard::render_dashboard(
                                self.state.clone(),
                                globe.clone(),
                                window,
                                cx,
                            )
                            .into_any_element(),
                            ActivePage::Proxies(view) => view.clone().into_any_element(),
                            ActivePage::Profiles(view) => view.clone().into_any_element(),
                            ActivePage::Connections(view) => view.clone().into_any_element(),
                            ActivePage::Logs(view) => view.clone().into_any_element(),
                            ActivePage::Rules(view) => view.clone().into_any_element(),
                            ActivePage::ProfileConfig(view) => view.clone().into_any_element(),
                            ActivePage::Settings(view) => view.clone().into_any_element(),
                        });
                        if components::reduced_motion() {
                            page_el.into_any_element()
                        } else {
                            page_el
                                .with_animation(
                                    gpui::SharedString::from(format!(
                                        "page-enter-{}",
                                        active_tab.id()
                                    )),
                                    gpui::Animation::new(std::time::Duration::from_millis(110))
                                        .with_easing(components::ease_ui),
                                    |el, t| el.top(px(4.0 * (1.0 - t))).opacity(0.84 + 0.16 * t),
                                )
                                .into_any_element()
                        }
                    })
                    .child(components::seasonal::render_seasonal_mascot_greeting(
                        self.state.clone(),
                        cx,
                    )),
            )
            .child(clipboard_el);

        let workspace = match position {
            SidebarPosition::Left => div()
                .flex_1()
                .min_h(px(0.0))
                .flex()
                .flex_row()
                .child(sidebar_wrapped)
                .child(main_content),
            SidebarPosition::Right => div()
                .flex_1()
                .min_h(px(0.0))
                .flex()
                .flex_row()
                .child(main_content)
                .child(sidebar_wrapped),
            SidebarPosition::Top => div()
                .flex_1()
                .min_h(px(0.0))
                .flex()
                .flex_col()
                .child(sidebar_wrapped)
                .child(main_content),
            SidebarPosition::Bottom => div()
                .flex_1()
                .min_h(px(0.0))
                .flex()
                .flex_col()
                .child(main_content)
                .child(sidebar_wrapped),
        };

        div()
            .id("qzyrium-root")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| {
                this.state.update(cx, |s, cx| {
                    if !s.tour_open
                        && !s.has_page_modal_open()
                        && !s.whats_new_open
                        && !s.sysproxy_tun_warning_open
                        && !s.sidebar_position.is_horizontal()
                    {
                        s.toggle_sidebar(cx);
                    }
                });
            }))
            .on_action(cx.listener(|this, _: &CloseModal, window, cx| {
                this.handle_close_modal(window, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusSearch, window, cx| {
                let s = this.state.read(cx);
                if s.tour_open
                    || s.has_page_modal_open()
                    || s.whats_new_open
                    || s.sysproxy_tun_warning_open
                {
                    return;
                }
                match &this.active_page {
                    ActivePage::Proxies(v) => v.update(cx, |v, cx| v.focus_search(window, cx)),
                    ActivePage::Connections(v) => v.update(cx, |v, cx| v.focus_search(window, cx)),
                    ActivePage::Rules(v) => v.update(cx, |v, cx| v.focus_search(window, cx)),
                    ActivePage::Logs(v) => v.update(cx, |v, cx| v.focus_search(window, cx)),
                    _ => {}
                }
            }))
            .on_action(cx.listener(|this, _: &SwitchTab1, _, cx| {
                this.switch_tab_if_clear(NavTab::Dashboard, cx);
            }))
            .on_action(cx.listener(|this, _: &SwitchTab2, _, cx| {
                this.switch_tab_if_clear(NavTab::Proxies, cx);
            }))
            .on_action(cx.listener(|this, _: &SwitchTab3, _, cx| {
                this.switch_tab_if_clear(NavTab::Profiles, cx);
            }))
            .on_action(cx.listener(|this, _: &SwitchTab4, _, cx| {
                this.switch_tab_if_clear(NavTab::Connections, cx);
            }))
            .on_action(cx.listener(|this, _: &SwitchTab5, _, cx| {
                this.switch_tab_if_clear(NavTab::Rules, cx);
            }))
            .on_action(cx.listener(|this, _: &SwitchTab6, _, cx| {
                this.switch_tab_if_clear(NavTab::Logs, cx);
            }))
            .on_action(cx.listener(|this, _: &SwitchTab7, _, cx| {
                this.switch_tab_if_clear(NavTab::Settings, cx);
            }))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(p.background)
            .text_color(p.foreground)
            .child(self.smooth_scroll.interceptor())
            .child(titlebar_el)
            .child(workspace)
            .child(tour_el)
            .child(whats_new_el)
            .child(sysproxy_tun_el)
            .child(toasts_el)
    }
}

pub fn ensure_fonts_registered(cx: &mut App) {
    static REGISTERED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if !REGISTERED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        register_fonts(cx);
    }
}

pub fn init_gpui_headless(
    cx: &mut App,
    locale: &str,
    theme_pref: &str,
    custom_themes: &[CustomThemePack],
) {
    init_gpui_headless_with_seasonal(cx, locale, theme_pref, custom_themes, false);
}

pub fn init_gpui_headless_with_seasonal(
    cx: &mut App,
    locale: &str,
    theme_pref: &str,
    custom_themes: &[CustomThemePack],
    seasonal_enabled: bool,
) {
    gpui_component::init(cx);
    I18n::init(cx, locale);
    let palette = QzyriumPalette::resolve_with_seasonal(
        theme_pref,
        cx.window_appearance(),
        custom_themes,
        seasonal_enabled,
    );
    palette.apply(cx);
    cx.bind_keys([
        KeyBinding::new("ctrl-b", ToggleSidebar, Some("!Input")),
        KeyBinding::new("cmd-b", ToggleSidebar, Some("!Input")),
        KeyBinding::new("ctrl-f", FocusSearch, Some("!ShortcutRecorder")),
        KeyBinding::new("cmd-f", FocusSearch, Some("!ShortcutRecorder")),
        KeyBinding::new("ctrl-1", SwitchTab1, Some("!Input")),
        KeyBinding::new("ctrl-2", SwitchTab2, Some("!Input")),
        KeyBinding::new("ctrl-3", SwitchTab3, Some("!Input")),
        KeyBinding::new("ctrl-4", SwitchTab4, Some("!Input")),
        KeyBinding::new("ctrl-5", SwitchTab5, Some("!Input")),
        KeyBinding::new("ctrl-6", SwitchTab6, Some("!Input")),
        KeyBinding::new("ctrl-7", SwitchTab7, Some("!Input")),
        KeyBinding::new("cmd-1", SwitchTab1, Some("!Input")),
        KeyBinding::new("cmd-2", SwitchTab2, Some("!Input")),
        KeyBinding::new("cmd-3", SwitchTab3, Some("!Input")),
        KeyBinding::new("cmd-4", SwitchTab4, Some("!Input")),
        KeyBinding::new("cmd-5", SwitchTab5, Some("!Input")),
        KeyBinding::new("cmd-6", SwitchTab6, Some("!Input")),
        KeyBinding::new("cmd-7", SwitchTab7, Some("!Input")),
        KeyBinding::new("escape", CloseModal, Some("!ShortcutRecorder")),
    ]);
}

pub fn init_gpui(cx: &mut App, locale: &str, theme_pref: &str, custom_themes: &[CustomThemePack]) {
    init_gpui_headless(cx, locale, theme_pref, custom_themes);
    ensure_fonts_registered(cx);
}

pub fn init_gpui_with_seasonal(
    cx: &mut App,
    locale: &str,
    theme_pref: &str,
    custom_themes: &[CustomThemePack],
    seasonal_enabled: bool,
) {
    init_gpui_headless_with_seasonal(cx, locale, theme_pref, custom_themes, seasonal_enabled);
    ensure_fonts_registered(cx);
}
