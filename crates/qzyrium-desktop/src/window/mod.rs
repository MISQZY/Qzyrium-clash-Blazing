mod main_window;
mod popup_controller;

pub(crate) use main_window::{open_main_window, quit_all_windows};

use crate::ipc::apply_deep_link_async;
use crate::tray_popup;
#[cfg(windows)]
use crate::win_sys;
use gpui::{GraphicalEnvironment, WindowingRequest};
use gpui_component::Root;
use main_window::restore_window;
use popup_controller::{open_tray_popup, spawn_popup_watchers};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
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
    HoverMove {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    },
    HoverLeave,
    OpenPopupNow {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        expected_gen: u64,
    },
    HidePopup,
    #[cfg(windows)]
    ReleaseIdlePopup {
        expected_gen: u64,
    },
    #[cfg(windows)]
    RescheduleIdlePopup {
        expected_gen: u64,
    },
}

struct WarmPopup {
    handle: gpui::AnyWindowHandle,
    #[cfg(windows)]
    hwnd: isize,
    #[cfg(windows)]
    scale: f32,
    visible: bool,
}

struct DwellGuard {
    dwell_gen: Arc<AtomicU64>,
    my_gen: u64,
}

impl Drop for DwellGuard {
    fn drop(&mut self) {
        let _ = self
            .dwell_gen
            .compare_exchange(self.my_gen, 0, Ordering::SeqCst, Ordering::SeqCst);
    }
}

#[cfg(any(windows, all(target_os = "linux", target_env = "gnu")))]
fn trim_process_memory() {
    #[cfg(windows)]
    win_sys::trim_working_set();
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    unsafe {
        libc::malloc_trim(0);
    }
}

fn schedule_memory_trim_guarded(
    cx: &mut gpui::AsyncApp,
    delay_ms: u64,
    gen_watch: Arc<std::sync::atomic::AtomicU64>,
    expected_gen: u64,
) {
    #[cfg(any(windows, all(target_os = "linux", target_env = "gnu")))]
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(Duration::from_millis(delay_ms))
            .await;
        if gen_watch.load(std::sync::atomic::Ordering::SeqCst) == expected_gen {
            trim_process_memory();
        }
    })
    .detach();
    #[cfg(not(any(windows, all(target_os = "linux", target_env = "gnu"))))]
    let _ = (cx, delay_ms, gen_watch, expected_gen);
}

fn close_window(handle: gpui::WindowHandle<Root>, cx: &mut gpui::AsyncApp) {
    let _ = handle.update(cx, |_, window, _| {
        window.remove_window();
    });
}

fn close_any_window(handle: gpui::AnyWindowHandle, cx: &mut gpui::AsyncApp) {
    let _ = handle.update(cx, |_, window, _| {
        window.remove_window();
    });
}

async fn ensure_windowed(
    cx: &mut gpui::AsyncApp,
    windowing_lock: &Arc<tokio::sync::Mutex<()>>,
) -> anyhow::Result<()> {
    let _guard = windowing_lock.lock().await;
    if cx.update(|cx| cx.graphical_environment()).is_none() {
        cx.update(|cx| {
            cx.request_windowing(WindowingRequest::Windowed(GraphicalEnvironment::detect()))
        })
        .await?;
    }
    Ok(())
}

async fn detach_gpu_if_empty_and_trim(
    cx: &mut gpui::AsyncApp,
    windowing_lock: &Arc<tokio::sync::Mutex<()>>,
    wait_for_destroy: bool,
    allow_detach: bool,
    trim: Option<(Arc<AtomicU64>, u64)>,
) {
    if wait_for_destroy {
        // Wait up to 500ms for WindowsWindow::drop / DestroyWindow to release DXGI swapchains
        // & backbuffers before detaching the GPU device (a fixed 60ms wait can be missed when a
        // Win32 tray context menu briefly blocks the message loop).
        for _ in 0..10 {
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
            if let Some((ref gen_watch, expected_gen)) = trim {
                if gen_watch.load(Ordering::SeqCst) != expected_gen {
                    return;
                }
            }
            if cx.update(|cx| cx.windows().is_empty()) {
                break;
            }
        }
    }
    if allow_detach {
        let _guard = windowing_lock.lock().await;
        if let Some((ref gen_watch, expected_gen)) = trim {
            if gen_watch.load(Ordering::SeqCst) != expected_gen {
                return;
            }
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
    }
    if let Some((gen_watch, expected_gen)) = trim {
        schedule_memory_trim_guarded(cx, 180, gen_watch.clone(), expected_gen);
        schedule_memory_trim_guarded(cx, 800, gen_watch, expected_gen);
    }
}

/// Serialized window & GPU lifecycle coordinator (real WindowingRequest::Headless detach_gpu!).
#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn_window_coordinator(
    state_entity: gpui::Entity<qzyrium_gpui::AppState>,
    has_tray: bool,
    tokio_handle: tokio::runtime::Handle,
    shutdown_flag_main: Arc<AtomicBool>,
    ui_cmd_tx: tokio::sync::mpsc::UnboundedSender<UiWindowCmd>,
    mut ui_cmd_rx: tokio::sync::mpsc::UnboundedReceiver<UiWindowCmd>,
    main_window_alive: Arc<AtomicBool>,
    popup_visible: Arc<AtomicBool>,
    traffic_active_tx: tokio::sync::watch::Sender<bool>,
    initial_main_window: Option<gpui::WindowHandle<Root>>,
    cx: &mut gpui::App,
) {
    cx.spawn(async move |cx| {
        let mut main_win: Option<gpui::WindowHandle<Root>> = initial_main_window;
        let mut popup_win: Option<WarmPopup> = None;
        let hover_gen = Arc::new(AtomicU64::new(0));
        let dwell_gen = Arc::new(AtomicU64::new(0));
        let icon_hovered = Arc::new(AtomicBool::new(false));
        let windowing_lock = Arc::new(tokio::sync::Mutex::new(()));
        let mut suppress_move_until: Option<Instant> = None;

        let set_popup_visible = |visible: bool, cx: &mut gpui::AsyncApp| {
            popup_visible.store(visible, Ordering::SeqCst);
            let needed = state_entity.read_with(cx, |s, _| {
                crate::monitors::compute_traffic_needed(s, visible, has_tray)
            });
            traffic_active_tx.send_if_modified(|cur| {
                if *cur != needed {
                    *cur = needed;
                    true
                } else {
                    false
                }
            });
        };

        #[cfg(windows)]
        let is_low_memory = |cx: &mut gpui::AsyncApp| {
            state_entity.read_with(cx, |s, _| {
                s.settings["general"]["lowMemoryMode"]
                    .as_bool()
                    .unwrap_or(false)
            })
        };

        #[cfg(windows)]
        let schedule_idle_release = |expected_gen: u64, main_open: bool| {
            let delay = if main_open {
                Duration::from_secs(60)
            } else {
                Duration::from_secs(20)
            };
            let tx_rel = ui_cmd_tx.clone();
            let gen_rel = hover_gen.clone();
            tokio_handle.spawn(async move {
                tokio::time::sleep(delay).await;
                if gen_rel.load(Ordering::SeqCst) == expected_gen {
                    let _ = tx_rel.send(UiWindowCmd::ReleaseIdlePopup { expected_gen });
                }
            });
        };

        let schedule_hover_dwell = |x: f64,
                                    y: f64,
                                    width: f64,
                                    height: f64,
                                    main_win_ref: &Option<gpui::WindowHandle<Root>>,
                                    cx: &mut gpui::AsyncApp| {
            let pending_gen = hover_gen.fetch_add(1, Ordering::SeqCst) + 1;
            dwell_gen.store(pending_gen, Ordering::SeqCst);
            let gen_check = hover_gen.clone();
            let dwell_check = dwell_gen.clone();
            let tx_open_now = ui_cmd_tx.clone();
            let fallback_scale = main_win_ref
                .as_ref()
                .and_then(|h| h.update(cx, |_, w, _| w.scale_factor()).ok())
                .unwrap_or_else(popup_controller::fallback_scale_factor)
                .max(1.0);
            cx.spawn(async move |cx| {
                let _guard = DwellGuard {
                    dwell_gen: dwell_check,
                    my_gen: pending_gen,
                };
                // Short 50ms dwell avoids opening during accidental fly-by across tray icons
                // while feeling near-instant on deliberate hover.
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
                if gen_check.load(Ordering::SeqCst) != pending_gen {
                    return;
                }
                #[cfg(windows)]
                {
                    let rect = tray_popup::PhysicalRect {
                        x,
                        y,
                        width,
                        height,
                    };
                    let scale =
                        popup_controller::resolve_scale_for_tray_rect(rect, fallback_scale);
                    let pad = 2.0 * f64::from(scale);
                    if let Some((cx_pos, cy_pos)) = tray_popup::win_hover::cursor_pos_physical() {
                        if !tray_popup::win_hover::point_in_rect(
                            cx_pos, cy_pos, x, y, width, height, pad,
                        ) {
                            let _ = tx_open_now.send(UiWindowCmd::RescheduleIdlePopup {
                                expected_gen: pending_gen,
                            });
                            return;
                        }
                    }
                }
                #[cfg(not(windows))]
                let _ = fallback_scale;
                let _ = tx_open_now.send(UiWindowCmd::OpenPopupNow {
                    x,
                    y,
                    width,
                    height,
                    expected_gen: pending_gen,
                });
            })
            .detach();
        };

        while let Some(cmd) = ui_cmd_rx.recv().await {
            match cmd {
                UiWindowCmd::OpenMain(maybe_url) => {
                    let gen_at_open = hover_gen.fetch_add(1, Ordering::SeqCst) + 1;
                    dwell_gen.store(0, Ordering::SeqCst);
                    suppress_move_until = Some(Instant::now() + Duration::from_millis(500));
                    #[cfg(windows)]
                    if is_low_memory(cx) {
                        if let Some(pop) = popup_win.take() {
                            if pop.visible {
                                tray_popup::win_hover::hide_popup_hwnd(pop.hwnd);
                            }
                            close_any_window(pop.handle, cx);
                            set_popup_visible(false, cx);
                        }
                    } else if let Some(ref mut warm) = popup_win {
                        if warm.visible {
                            tray_popup::win_hover::hide_popup_hwnd(warm.hwnd);
                            let _ = warm.handle.update(cx, |_, window, cx| {
                                window.replace_root(cx, |_, _| gpui::EmptyView);
                            });
                            warm.visible = false;
                            set_popup_visible(false, cx);
                        }
                        schedule_idle_release(gen_at_open, true);
                    }
                    #[cfg(not(windows))]
                    {
                        let _ = gen_at_open;
                        if let Some(pop) = popup_win.take() {
                            close_any_window(pop.handle, cx);
                            set_popup_visible(false, cx);
                        }
                    }
                    if let Err(e) = ensure_windowed(cx, &windowing_lock).await {
                        error!("Failed to re-attach GPU windowing: {e}");
                        continue;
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
                    main_window_alive.store(main_win.is_some(), Ordering::SeqCst);
                    if let Some(deep) = maybe_url {
                        apply_deep_link_async(&state_entity, &deep, cx);
                    }
                }
                UiWindowCmd::EnterHeadless => {
                    let gen_at_cmd = hover_gen.fetch_add(1, Ordering::SeqCst) + 1;
                    dwell_gen.store(0, Ordering::SeqCst);
                    let had_any = popup_win.is_some() || main_win.is_some();
                    if let Some(pop) = popup_win.take() {
                        close_any_window(pop.handle, cx);
                    }
                    if let Some(win) = main_win.take() {
                        close_window(win, cx);
                    }
                    main_window_alive.store(false, Ordering::SeqCst);
                    state_entity.update(cx, |s, cx| s.set_view_suspended(true, cx));
                    set_popup_visible(false, cx);
                    detach_gpu_if_empty_and_trim(
                        cx,
                        &windowing_lock,
                        had_any,
                        cfg!(windows),
                        Some((hover_gen.clone(), gen_at_cmd)),
                    )
                    .await;
                }
                UiWindowCmd::HidePopup => {
                    let gen_at_hide = hover_gen.fetch_add(1, Ordering::SeqCst) + 1;
                    dwell_gen.store(0, Ordering::SeqCst);
                    #[cfg(windows)]
                    {
                        if is_low_memory(cx) {
                            if let Some(pop) = popup_win.take() {
                                if pop.visible {
                                    // Hide HWND before closing so visual dismiss is instant
                                    // and Win32 messages never re-enter `AppCell`.
                                    tray_popup::win_hover::hide_popup_hwnd(pop.hwnd);
                                }
                                close_any_window(pop.handle, cx);
                                set_popup_visible(false, cx);
                                if main_win.is_none() {
                                    let gen_detach = hover_gen.clone();
                                    let lock_detach = windowing_lock.clone();
                                    cx.spawn(async move |cx| {
                                        detach_gpu_if_empty_and_trim(
                                            cx,
                                            &lock_detach,
                                            true,
                                            true,
                                            Some((gen_detach, gen_at_hide)),
                                        )
                                        .await;
                                    })
                                    .detach();
                                } else {
                                    schedule_memory_trim_guarded(
                                        cx,
                                        250,
                                        hover_gen.clone(),
                                        gen_at_hide,
                                    );
                                }
                            } else {
                                set_popup_visible(false, cx);
                                schedule_memory_trim_guarded(
                                    cx,
                                    250,
                                    hover_gen.clone(),
                                    gen_at_hide,
                                );
                            }
                        } else if let Some(ref mut warm) = popup_win {
                            if warm.visible {
                                // Hide HWND before touching GPUI so Win32 messages never re-enter `AppCell`.
                                tray_popup::win_hover::hide_popup_hwnd(warm.hwnd);
                                let _ = warm.handle.update(cx, |_, window, cx| {
                                    window.replace_root(cx, |_, _| gpui::EmptyView);
                                });
                                warm.visible = false;
                                set_popup_visible(false, cx);
                            }
                            schedule_idle_release(gen_at_hide, main_win.is_some());
                        } else {
                            set_popup_visible(false, cx);
                            schedule_memory_trim_guarded(cx, 250, hover_gen.clone(), gen_at_hide);
                        }
                    }
                    #[cfg(not(windows))]
                    {
                        if let Some(pop) = popup_win.take() {
                            close_any_window(pop.handle, cx);
                            set_popup_visible(false, cx);
                            detach_gpu_if_empty_and_trim(
                                cx,
                                &windowing_lock,
                                true,
                                main_win.is_none(),
                                Some((hover_gen.clone(), gen_at_hide)),
                            )
                            .await;
                        } else {
                            set_popup_visible(false, cx);
                            schedule_memory_trim_guarded(cx, 250, hover_gen.clone(), gen_at_hide);
                        }
                    }
                }
                #[cfg(windows)]
                UiWindowCmd::ReleaseIdlePopup { expected_gen } => {
                    if hover_gen.load(Ordering::SeqCst) != expected_gen {
                        continue;
                    }
                    if popup_win.as_ref().is_some_and(|w| w.visible) {
                        continue;
                    }
                    if let Some(pop) = popup_win.take() {
                        close_any_window(pop.handle, cx);
                        if main_win.is_none() {
                            let gen_detach = hover_gen.clone();
                            let lock_detach = windowing_lock.clone();
                            cx.spawn(async move |cx| {
                                detach_gpu_if_empty_and_trim(
                                    cx,
                                    &lock_detach,
                                    true,
                                    cfg!(windows),
                                    Some((gen_detach, expected_gen)),
                                )
                                .await;
                            })
                            .detach();
                        } else {
                            schedule_memory_trim_guarded(cx, 250, hover_gen.clone(), expected_gen);
                        }
                    }
                }
                #[cfg(windows)]
                UiWindowCmd::RescheduleIdlePopup { expected_gen } => {
                    if hover_gen.load(Ordering::SeqCst) == expected_gen
                        && popup_win.as_ref().is_some_and(|w| !w.visible)
                    {
                        schedule_idle_release(expected_gen, main_win.is_some());
                    }
                }
                UiWindowCmd::HoverEnter {
                    x,
                    y,
                    width,
                    height,
                } => {
                    icon_hovered.store(true, Ordering::SeqCst);
                    suppress_move_until = None;
                    if popup_win.as_ref().is_some_and(|w| w.visible) {
                        continue;
                    }
                    schedule_hover_dwell(x, y, width, height, &main_win, cx);
                }
                UiWindowCmd::HoverMove {
                    x,
                    y,
                    width,
                    height,
                } => {
                    icon_hovered.store(true, Ordering::SeqCst);
                    if popup_win.as_ref().is_some_and(|w| w.visible) {
                        continue;
                    }
                    if suppress_move_until.is_some_and(|until| Instant::now() < until) {
                        continue;
                    }
                    if dwell_gen.load(Ordering::SeqCst) != 0 {
                        continue;
                    }
                    schedule_hover_dwell(x, y, width, height, &main_win, cx);
                }
                UiWindowCmd::HoverLeave => {
                    icon_hovered.store(false, Ordering::SeqCst);
                    if !popup_win.as_ref().is_some_and(|w| w.visible) {
                        let gen_at_leave = hover_gen.fetch_add(1, Ordering::SeqCst) + 1;
                        dwell_gen.store(0, Ordering::SeqCst);
                        #[cfg(windows)]
                        if popup_win.is_some() {
                            schedule_idle_release(gen_at_leave, main_win.is_some());
                        }
                        #[cfg(not(windows))]
                        let _ = gen_at_leave;
                    }
                }
                UiWindowCmd::OpenPopupNow {
                    x,
                    y,
                    width,
                    height,
                    expected_gen,
                } => {
                    if hover_gen.load(Ordering::SeqCst) != expected_gen {
                        continue;
                    }
                    if popup_win.as_ref().is_some_and(|w| w.visible) {
                        continue;
                    }
                    if let Err(e) = ensure_windowed(cx, &windowing_lock).await {
                        warn!("Failed to attach GPU for tray popup: {e}");
                        continue;
                    }
                    let rect = tray_popup::PhysicalRect {
                        x,
                        y,
                        width,
                        height,
                    };
                    let fallback_scale = main_win
                        .as_ref()
                        .and_then(|h| h.update(cx, |_, w, _| w.scale_factor()).ok())
                        .unwrap_or_else(popup_controller::fallback_scale_factor)
                        .max(1.0);
                    let scale = popup_controller::resolve_scale_for_tray_rect(rect, fallback_scale);

                    #[cfg(windows)]
                    let mut reused: Option<(isize, gpui::Entity<tray_popup::TrayPopupView>)> = None;
                    #[cfg(windows)]
                    if let Some(mut warm) = popup_win.take() {
                        if (warm.scale - scale).abs() < 0.001 && warm.hwnd != 0 {
                            let remounted = cx.update(|cx| {
                                popup_controller::remount_tray_popup(
                                    warm.handle,
                                    state_entity.clone(),
                                    shutdown_flag_main.clone(),
                                    &ui_cmd_tx,
                                    cx,
                                )
                            });
                            if let Some(view) = remounted {
                                let (pos_x, pos_y) = cx.update(|cx| {
                                    popup_controller::compute_popup_origin(rect, scale, cx)
                                });
                                let phys_x = (pos_x * scale).round() as i32;
                                let phys_y = (pos_y * scale).round() as i32;
                                // Position/show outside `cx.update` so Win32 `WM_MOVE`/`WM_PAINT`
                                // cannot re-enter an active `AppCell` borrow.
                                tray_popup::win_hover::position_and_show_popup(
                                    warm.hwnd, phys_x, phys_y,
                                );
                                warm.visible = true;
                                reused = Some((warm.hwnd, view));
                                popup_win = Some(warm);
                            } else {
                                close_any_window(warm.handle, cx);
                            }
                        } else {
                            close_any_window(warm.handle, cx);
                        }
                    }

                    #[cfg(windows)]
                    let active_popup = if let Some(pair) = reused {
                        Some(pair)
                    } else {
                        let opened = cx.update(|cx| {
                            open_tray_popup(
                                state_entity.clone(),
                                shutdown_flag_main.clone(),
                                rect,
                                scale,
                                &ui_cmd_tx,
                                cx,
                            )
                        });
                        opened.map(|op| {
                            let hwnd = op.hwnd;
                            let view = op.view;
                            popup_win = Some(WarmPopup {
                                handle: op.handle,
                                hwnd,
                                scale,
                                visible: true,
                            });
                            (hwnd, view)
                        })
                    };

                    #[cfg(not(windows))]
                    let active_popup = {
                        let opened = cx.update(|cx| {
                            open_tray_popup(
                                state_entity.clone(),
                                shutdown_flag_main.clone(),
                                rect,
                                scale,
                                &ui_cmd_tx,
                                cx,
                            )
                        });
                        opened.map(|op| {
                            let view = op.view;
                            popup_win = Some(WarmPopup {
                                handle: op.handle,
                                visible: true,
                            });
                            view
                        })
                    };

                    if let Some(active) = active_popup {
                        set_popup_visible(true, cx);
                        let my_gen = hover_gen.fetch_add(1, Ordering::SeqCst) + 1;
                        #[cfg(windows)]
                        let (popup_hwnd, popup_view) = active;
                        #[cfg(not(windows))]
                        let popup_view = active;
                        spawn_popup_watchers(
                            #[cfg(windows)]
                            popup_hwnd,
                            popup_view,
                            rect,
                            icon_hovered.clone(),
                            scale,
                            hover_gen.clone(),
                            my_gen,
                            &tokio_handle,
                            ui_cmd_tx.clone(),
                            cx,
                        );
                    } else {
                        detach_gpu_if_empty_and_trim(
                            cx,
                            &windowing_lock,
                            false,
                            main_win.is_none(),
                            None,
                        )
                        .await;
                    }
                }
            }
        }
    })
    .detach();
}
