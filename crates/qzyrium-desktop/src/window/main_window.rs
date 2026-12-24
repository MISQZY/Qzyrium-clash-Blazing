use super::UiWindowCmd;
#[cfg(windows)]
use crate::win_sys;
use gpui::{px, size, AppContext, Bounds, WindowBounds, WindowOptions};
use gpui_component::{Root, TitleBar};
use qzyrium_gpui::{ensure_fonts_registered, QzyriumRootView};
use std::sync::Arc;
#[cfg(windows)]
use std::time::Duration;

fn show_main_window(window: &gpui::Window, visible: bool) {
    #[cfg(windows)]
    win_sys::show_window(window, visible);
    if visible {
        window.activate_window();
    }
    #[cfg(not(windows))]
    if !visible {
        window.minimize_window();
    }
}

pub(crate) fn quit_all_windows(
    current_window: Option<&mut gpui::Window>,
    shutting_down: &std::sync::atomic::AtomicBool,
    cx: &mut gpui::App,
) {
    shutting_down.store(true, std::sync::atomic::Ordering::SeqCst);
    if let Some(win) = current_window {
        win.remove_window();
    }
    for handle in cx.windows() {
        let _ = handle.update(cx, |_, win, _| {
            win.remove_window();
        });
    }
    cx.quit();
}

fn build_root_view(
    state: gpui::Entity<qzyrium_gpui::AppState>,
    window: &mut gpui::Window,
    cx: &mut gpui::App,
) -> gpui::Entity<QzyriumRootView> {
    cx.new(|cx| {
        cx.observe_window_activation(window, |this: &mut QzyriumRootView, window, cx| {
            #[cfg(windows)]
            let minimized = win_sys::is_window_minimized(window);
            #[cfg(not(windows))]
            let minimized = {
                let _ = window;
                false
            };
            this.state.update(cx, |s, cx| {
                s.set_window_minimized(minimized, cx);
            });
        })
        .detach();
        cx.observe_window_bounds(window, |this: &mut QzyriumRootView, window, cx| {
            #[cfg(windows)]
            let minimized = win_sys::is_window_minimized(window);
            #[cfg(not(windows))]
            let minimized = {
                let _ = window;
                false
            };
            this.state
                .update(cx, |s, cx| s.set_window_minimized(minimized, cx));
        })
        .detach();
        QzyriumRootView::from_state(state, window, cx)
    })
}

pub(crate) fn open_main_window(
    state: &gpui::Entity<qzyrium_gpui::AppState>,
    has_tray: bool,
    shutting_down: &Arc<std::sync::atomic::AtomicBool>,
    ui_cmd_tx: &tokio::sync::mpsc::UnboundedSender<UiWindowCmd>,
    cx: &mut gpui::App,
) -> Option<gpui::AnyWindowHandle> {
    ensure_fonts_registered(cx);
    state.update(cx, |s, cx| s.set_view_suspended(false, cx));

    let bounds = Bounds::centered(None, size(px(1040.0), px(720.0)), cx);
    let options = WindowOptions {
        app_id: Some(qzyrium_desktop::APP_ID.into()),
        show: true,
        focus: true,
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(840.0), px(620.0))),
        ..TitleBar::window_options()
    };

    let state_clone = state.clone();
    let cmd_close = ui_cmd_tx.clone();
    let shutdown_flag = shutting_down.clone();
    let handle = cx
        .open_window(options, move |window, cx| {
            window.set_window_title(qzyrium_desktop::PRODUCT_NAME);
            let root_view = build_root_view(state_clone.clone(), window, cx);

            // Respect user's `closeAction` setting ("tray" | "quit" | "core-only")
            {
                let st_close = state_clone.clone();
                let cmd_tx = cmd_close.clone();
                let shutting_down = shutdown_flag.clone();
                window.on_window_should_close(cx, move |window, cx| {
                    if shutting_down.load(std::sync::atomic::Ordering::SeqCst) {
                        cx.quit();
                        return true;
                    }
                    let (close_action, low_memory) = {
                        let s = st_close.read(cx);
                        (
                            s.settings["general"]["closeAction"]
                                .as_str()
                                .unwrap_or("tray")
                                .to_string(),
                            s.settings["general"]["lowMemoryMode"]
                                .as_bool()
                                .unwrap_or(false),
                        )
                    };
                    if close_action == "quit" || !has_tray {
                        shutting_down.store(true, std::sync::atomic::Ordering::SeqCst);
                        cx.quit();
                        true
                    } else if close_action == "core-only" || low_memory || !cfg!(windows) {
                        let _ = cmd_tx.send(UiWindowCmd::EnterHeadless);
                        false
                    } else {
                        show_main_window(window, false);
                        // Drop the active page view tree & background GPU textures while hidden in tray;
                        // `restore_window` transparently rebuilds `QzyriumRootView` when reopened.
                        window.replace_root(cx, |_, _| gpui::EmptyView);
                        st_close.update(cx, |s, cx| s.set_view_suspended(true, cx));
                        #[cfg(windows)]
                        {
                            let st_trim = st_close.clone();
                            cx.spawn(async move |cx| {
                                cx.background_executor()
                                    .timer(Duration::from_millis(180))
                                    .await;
                                if st_trim.read_with(cx, |s, _| s.view_suspended) {
                                    win_sys::trim_working_set();
                                }
                            })
                            .detach();
                        }
                        false
                    }
                });
            }

            cx.new(|cx| Root::new(root_view, window, cx))
        })
        .ok()
        .map(Into::into);
    if handle.is_some() {
        cx.activate(true);
    }
    handle
}

pub(super) fn restore_window(
    state: &gpui::Entity<qzyrium_gpui::AppState>,
    window: &mut gpui::Window,
    cx: &mut gpui::App,
) {
    state.update(cx, |s, cx| {
        s.set_view_suspended(false, cx);
        s.set_window_minimized(false, cx);
    });
    if window.root::<gpui::EmptyView>().flatten().is_some() {
        window.replace_root(cx, |window, cx| {
            let root = build_root_view(state.clone(), window, cx);
            Root::new(root, window, cx)
        });
    }
    cx.activate(true);
    show_main_window(window, true);
}
