use crate::ipc::apply_deep_link_async;
use crate::tray_popup;
#[cfg(windows)]
use crate::win_sys;
use gpui::{
    px, size, AppContext, Bounds, GraphicalEnvironment, Point, WindowBounds, WindowKind,
    WindowOptions, WindowingRequest,
};
use gpui_component::{Root, TitleBar};
use qzyrium_gpui::{ensure_fonts_registered, QzyriumRootView};
use std::sync::Arc;
use std::time::Duration;
use tracing::{error, warn};

pub(crate) enum UiWindowCmd {
    OpenMain(Option<String>),
    EnterHeadless,
    HoverEnter {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    },
    HidePopup,
}

pub(crate) fn show_main_window(window: &gpui::Window, visible: bool) {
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

fn schedule_memory_trim_guarded(
    cx: &mut gpui::AsyncApp,
    delay_ms: u64,
    gen_watch: Arc<std::sync::atomic::AtomicU64>,
    expected_gen: u64,
) {
    #[cfg(windows)]
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(Duration::from_millis(delay_ms))
            .await;
        if gen_watch.load(std::sync::atomic::Ordering::SeqCst) == expected_gen {
            win_sys::trim_working_set();
        }
    })
    .detach();
    #[cfg(not(windows))]
    let _ = (cx, delay_ms, gen_watch, expected_gen);
}

pub(crate) fn open_main_window(
    state: &gpui::Entity<qzyrium_gpui::AppState>,
    has_tray: bool,
    shutting_down: &Arc<std::sync::atomic::AtomicBool>,
    ui_cmd_tx: &tokio::sync::mpsc::UnboundedSender<UiWindowCmd>,
    cx: &mut gpui::App,
) -> Option<gpui::WindowHandle<Root>> {
    ensure_fonts_registered(cx);
    state.update(cx, |s, cx| s.set_view_suspended(false, cx));

    let bounds = Bounds::centered(None, size(px(1040.0), px(720.0)), cx);
    let options = WindowOptions {
        app_id: Some("com.misqzy.qzyrium.clash.blaze".into()),
        show: true,
        focus: true,
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(840.0), px(620.0))),
        ..TitleBar::window_options()
    };

    let state_clone = state.clone();
    let cmd_close = ui_cmd_tx.clone();
    let shutdown_flag = shutting_down.clone();
    cx.open_window(options, move |window, cx| {
        window.set_window_title(qzyrium_desktop::PRODUCT_NAME);
        let root_view = cx.new(|cx| {
            cx.observe_window_activation(window, |this: &mut QzyriumRootView, window, cx| {
                if window.is_window_active() {
                    this.state.update(cx, |s, cx| s.check_clipboard(cx));
                }
            })
            .detach();
            QzyriumRootView::from_state(state_clone.clone(), window, cx)
        });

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
                } else if close_action == "core-only" || low_memory {
                    let _ = cmd_tx.send(UiWindowCmd::EnterHeadless);
                    false
                } else {
                    show_main_window(window, false);
                    st_close.update(cx, |s, cx| s.set_view_suspended(true, cx));
                    #[cfg(windows)]
                    cx.spawn(async move |cx| {
                        cx.background_executor()
                            .timer(Duration::from_millis(150))
                            .await;
                        win_sys::trim_working_set();
                    })
                    .detach();
                    false
                }
            });
        }

        cx.new(|cx| Root::new(root_view, window, cx))
    })
    .ok()
}

pub(crate) fn restore_window(
    state: &gpui::Entity<qzyrium_gpui::AppState>,
    window: &mut gpui::Window,
    cx: &mut gpui::App,
) {
    state.update(cx, |s, cx| s.set_view_suspended(false, cx));
    if window.root::<gpui::EmptyView>().flatten().is_some() {
        window.replace_root(cx, |window, cx| {
            let root = cx.new(|cx| {
                cx.observe_window_activation(window, |this: &mut QzyriumRootView, window, cx| {
                    if window.is_window_active() {
                        this.state.update(cx, |s, cx| s.check_clipboard(cx));
                    }
                })
                .detach();
                QzyriumRootView::from_state(state.clone(), window, cx)
            });
            Root::new(root, window, cx)
        });
    }
    show_main_window(window, true);
}

/// Serialized window & GPU lifecycle coordinator (real WindowingRequest::Headless detach_gpu!).
#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn_window_coordinator(
    state_entity: gpui::Entity<qzyrium_gpui::AppState>,
    has_tray: bool,
    shutdown_flag_main: Arc<std::sync::atomic::AtomicBool>,
    ui_cmd_tx: tokio::sync::mpsc::UnboundedSender<UiWindowCmd>,
    mut ui_cmd_rx: tokio::sync::mpsc::UnboundedReceiver<UiWindowCmd>,
    main_window_alive: Arc<std::sync::atomic::AtomicBool>,
    initial_main_window: Option<gpui::WindowHandle<Root>>,
    cx: &mut gpui::App,
) {
    cx.spawn(async move |cx| {
        let mut main_win: Option<gpui::WindowHandle<Root>> = initial_main_window;
        let mut popup_win: Option<gpui::WindowHandle<Root>> = None;
        let hover_gen = Arc::new(std::sync::atomic::AtomicU64::new(0));

        while let Some(cmd) = ui_cmd_rx.recv().await {
            match cmd {
                UiWindowCmd::OpenMain(maybe_url) => {
                    hover_gen.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    if let Some(pop) = popup_win.take() {
                        let _ = pop.update(cx, |_, window, cx| {
                            window.replace_root(cx, |_, _| gpui::EmptyView);
                            window.remove_window();
                        });
                    }
                    if cx.update(|cx| cx.graphical_environment()).is_none() {
                        if let Err(e) = cx
                            .update(|cx| {
                                cx.request_windowing(WindowingRequest::Windowed(
                                    GraphicalEnvironment::detect(),
                                ))
                            })
                            .await
                        {
                            error!("Failed to re-attach GPU windowing: {e}");
                            continue;
                        }
                    }
                    let restored = if let Some(ref handle) = main_win {
                        handle
                            .update(cx, |_, window, cx| {
                                restore_window(&state_entity, window, cx);
                            })
                            .is_ok()
                    } else {
                        false
                    };
                    if !restored {
                        main_win = cx.update(|cx| {
                            open_main_window(
                                &state_entity,
                                has_tray,
                                &shutdown_flag_main,
                                &ui_cmd_tx,
                                cx,
                            )
                        });
                    }
                    main_window_alive
                        .store(main_win.is_some(), std::sync::atomic::Ordering::SeqCst);
                    if let Some(deep) = maybe_url {
                        apply_deep_link_async(&state_entity, &deep, cx);
                    }
                }
                UiWindowCmd::EnterHeadless => {
                    let gen_at_cmd =
                        hover_gen.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                    let had_any = popup_win.is_some() || main_win.is_some();
                    if let Some(pop) = popup_win.take() {
                        let _ = pop.update(cx, |_, window, cx| {
                            window.replace_root(cx, |_, _| gpui::EmptyView);
                            window.remove_window();
                        });
                    }
                    if let Some(win) = main_win.take() {
                        let _ = win.update(cx, |_, window, cx| {
                            window.replace_root(cx, |_, _| gpui::EmptyView);
                            window.remove_window();
                        });
                    }
                    main_window_alive.store(false, std::sync::atomic::Ordering::SeqCst);
                    state_entity.update(cx, |s, cx| s.set_view_suspended(true, cx));
                    if had_any {
                        // Allow WindowsWindow::drop's async DestroyWindow task to release
                        // DXGI swapchains & backbuffers before detaching the GPU device.
                        cx.background_executor()
                            .timer(Duration::from_millis(60))
                            .await;
                    }
                    if cx.update(|cx| cx.windows().is_empty())
                        && cx.update(|cx| cx.graphical_environment()).is_some()
                    {
                        if let Err(e) = cx
                            .update(|cx| cx.request_windowing(WindowingRequest::Headless))
                            .await
                        {
                            warn!("Failed to detach GPU to headless mode: {e}");
                        }
                    }
                    schedule_memory_trim_guarded(cx, 180, hover_gen.clone(), gen_at_cmd);
                    schedule_memory_trim_guarded(cx, 800, hover_gen.clone(), gen_at_cmd);
                }
                UiWindowCmd::HidePopup => {
                    let gen_at_hide =
                        hover_gen.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                    let had_popup = popup_win.is_some();
                    if let Some(pop) = popup_win.take() {
                        let _ = pop.update(cx, |_, window, cx| {
                            window.replace_root(cx, |_, _| gpui::EmptyView);
                            window.remove_window();
                        });
                    }
                    if had_popup {
                        // Give WindowsWindow::drop's spawned DestroyWindow task a turn to
                        // release the tray popup's swapchain/surfaces before detaching GPU
                        // or trimming the process working set.
                        cx.background_executor()
                            .timer(Duration::from_millis(60))
                            .await;
                        if main_win.is_none()
                            && cx.update(|cx| cx.windows().is_empty())
                            && cx.update(|cx| cx.graphical_environment()).is_some()
                        {
                            let _ = cx
                                .update(|cx| cx.request_windowing(WindowingRequest::Headless))
                                .await;
                        }
                        schedule_memory_trim_guarded(cx, 180, hover_gen.clone(), gen_at_hide);
                        schedule_memory_trim_guarded(cx, 800, hover_gen.clone(), gen_at_hide);
                    }
                }
                UiWindowCmd::HoverEnter {
                    x,
                    y,
                    width,
                    height,
                } => {
                    if popup_win
                        .as_ref()
                        .is_some_and(|h| h.update(cx, |_, _, _| ()).is_ok())
                    {
                        continue;
                    }
                    popup_win = None;
                    if cx.update(|cx| cx.graphical_environment()).is_none() {
                        if let Err(e) = cx
                            .update(|cx| {
                                cx.request_windowing(WindowingRequest::Windowed(
                                    GraphicalEnvironment::detect(),
                                ))
                            })
                            .await
                        {
                            warn!("Failed to attach GPU for tray popup: {e}");
                            continue;
                        }
                    }
                    let scale = main_win
                        .as_ref()
                        .and_then(|h| h.update(cx, |_, w, _| w.scale_factor()).ok())
                        .unwrap_or_else(|| {
                            #[cfg(windows)]
                            {
                                tray_popup::win_hover::system_scale_factor()
                            }
                            #[cfg(not(windows))]
                            {
                                1.0
                            }
                        })
                        .max(1.0);

                    let st_pop = state_entity.clone();
                    let tx_open = ui_cmd_tx.clone();
                    let tx_close = ui_cmd_tx.clone();
                    let opened = cx.update(|cx| {
                        ensure_fonts_registered(cx);
                        let popup_w = tray_popup::TRAY_POPUP_WIDTH;
                        let popup_h = tray_popup::TRAY_POPUP_HEIGHT;
                        let popup_size = size(px(popup_w), px(popup_h));

                        let tray_logical = tray_popup::LogicalRect {
                            x: (x as f32) / scale,
                            y: (y as f32) / scale,
                            width: (width as f32) / scale,
                            height: (height as f32) / scale,
                        };

                        #[cfg(windows)]
                        let work_area = tray_popup::win_hover::primary_work_area_physical()
                            .map(|wa| tray_popup::LogicalRect {
                                x: wa.x / scale,
                                y: wa.y / scale,
                                width: wa.width / scale,
                                height: wa.height / scale,
                            })
                            .unwrap_or_else(|| {
                                if let Some(d) = cx.primary_display() {
                                    let b = d.bounds();
                                    tray_popup::LogicalRect {
                                        x: f32::from(b.origin.x),
                                        y: f32::from(b.origin.y),
                                        width: f32::from(b.size.width),
                                        height: (f32::from(b.size.height) - 48.0).max(200.0),
                                    }
                                } else {
                                    tray_popup::LogicalRect {
                                        x: 0.0,
                                        y: 0.0,
                                        width: 1920.0,
                                        height: 1032.0,
                                    }
                                }
                            });
                        #[cfg(not(windows))]
                        let work_area = if let Some(d) = cx.primary_display() {
                            let b = d.bounds();
                            tray_popup::LogicalRect {
                                x: f32::from(b.origin.x),
                                y: f32::from(b.origin.y),
                                width: f32::from(b.size.width),
                                height: f32::from(b.size.height),
                            }
                        } else {
                            tray_popup::LogicalRect {
                                x: 0.0,
                                y: 0.0,
                                width: 1920.0,
                                height: 1032.0,
                            }
                        };

                        let (pos_x, pos_y) = tray_popup::compute_tray_popup_position(
                            tray_logical,
                            work_area,
                            popup_w,
                            popup_h,
                        );
                        let bounds = Bounds {
                            origin: Point {
                                x: px(pos_x),
                                y: px(pos_y),
                            },
                            size: popup_size,
                        };
                        let opts = WindowOptions {
                            window_bounds: Some(WindowBounds::Windowed(bounds)),
                            kind: WindowKind::PopUp,
                            titlebar: None,
                            is_resizable: false,
                            is_minimizable: false,
                            show: true,
                            focus: false,
                            ..Default::default()
                        };
                        let on_open: tray_popup::OpenMainCallback = Arc::new(move |_cx| {
                            let _ = tx_open.send(UiWindowCmd::OpenMain(None));
                        });
                        let tx_close_win = tx_close.clone();
                        let on_close: tray_popup::ClosePopupCallback =
                            Arc::new(move |_window, _cx| {
                                let _ = tx_close.send(UiWindowCmd::HidePopup);
                            });
                        cx.open_window(opts, |window, cx| {
                            window.set_window_title(qzyrium_desktop::PRODUCT_NAME);
                            window.on_window_should_close(cx, move |_, _| {
                                let _ = tx_close_win.send(UiWindowCmd::HidePopup);
                                false
                            });
                            let view = cx.new(|cx| {
                                tray_popup::TrayPopupView::new(st_pop, on_open, on_close, cx)
                            });
                            cx.new(|cx| Root::new(view, window, cx))
                        })
                        .ok()
                    });

                    if let Some(handle) = opened {
                        popup_win = Some(handle);
                        let my_gen =
                            hover_gen.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                        let gen_watch = hover_gen.clone();
                        let st_watch = state_entity.clone();
                        #[cfg(windows)]
                        let tx_hide = ui_cmd_tx.clone();

                        // Auto-hide 200ms after cursor leaves both tray icon & popup window
                        cx.spawn(async move |cx| {
                            #[cfg(windows)]
                            let mut outside_ticks = 0u32;
                            loop {
                                cx.background_executor()
                                    .timer(Duration::from_millis(200))
                                    .await;
                                if gen_watch.load(std::sync::atomic::Ordering::SeqCst) != my_gen {
                                    break;
                                }
                                st_watch.update(cx, |s, cx| {
                                    if s.core_status == qzyrium_gpui::CoreState::Running {
                                        cx.notify();
                                    }
                                });
                                #[cfg(windows)]
                                {
                                    let Some((cx_pos, cy_pos)) =
                                        tray_popup::win_hover::cursor_pos_physical()
                                    else {
                                        continue;
                                    };
                                    let in_icon = tray_popup::win_hover::point_in_rect(
                                        cx_pos, cy_pos, x, y, width, height, 14.0,
                                    );
                                    let pop_rect = handle
                                        .update(cx, |_, window, _| {
                                            tray_popup::win_hover::window_rect_physical(window)
                                        })
                                        .ok()
                                        .flatten();
                                    let in_popup = pop_rect.is_some_and(|(px0, py0, pw, ph)| {
                                        tray_popup::win_hover::point_in_rect(
                                            cx_pos, cy_pos, px0, py0, pw, ph, 16.0,
                                        )
                                    });
                                    if in_icon || in_popup {
                                        outside_ticks = 0;
                                    } else {
                                        outside_ticks += 1;
                                        if outside_ticks >= 2 {
                                            let _ = tx_hide.send(UiWindowCmd::HidePopup);
                                            break;
                                        }
                                    }
                                }
                            }
                        })
                        .detach();
                    } else if main_win.is_none()
                        && cx.update(|cx| cx.windows().is_empty())
                        && cx.update(|cx| cx.graphical_environment()).is_some()
                    {
                        let _ = cx
                            .update(|cx| cx.request_windowing(WindowingRequest::Headless))
                            .await;
                    }
                }
            }
        }
    })
    .detach();
}
