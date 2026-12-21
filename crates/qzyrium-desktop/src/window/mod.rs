mod main_window;
mod popup_controller;

pub(crate) use main_window::{open_main_window, quit_all_windows};

use crate::ipc::apply_deep_link_async;
#[cfg(windows)]
use crate::tray_popup;
#[cfg(windows)]
use crate::win_sys;
use gpui::{GraphicalEnvironment, WindowingRequest};
use gpui_component::Root;
use main_window::restore_window;
use popup_controller::{open_tray_popup, spawn_popup_auto_hide, PhysicalTrayRect};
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
    OpenPopupNow {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        expected_gen: u64,
    },
    HidePopup,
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

async fn ensure_windowed(cx: &mut gpui::AsyncApp) -> anyhow::Result<()> {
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
    wait_for_destroy: bool,
    allow_detach: bool,
    trim: Option<(Arc<std::sync::atomic::AtomicU64>, u64)>,
) {
    if wait_for_destroy {
        // Wait up to 500ms for WindowsWindow::drop / DestroyWindow to release DXGI swapchains
        // & backbuffers before detaching the GPU device (a fixed 60ms wait can be missed when a
        // Win32 tray context menu briefly blocks the message loop).
        for _ in 0..10 {
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
            if cx.update(|cx| cx.windows().is_empty()) {
                break;
            }
        }
    }
    if allow_detach
        && cx.update(|cx| cx.windows().is_empty())
        && cx.update(|cx| cx.graphical_environment()).is_some()
    {
        if let Err(e) = cx
            .update(|cx| cx.request_windowing(WindowingRequest::Headless))
            .await
        {
            warn!("Failed to detach GPU to headless mode: {e}");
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
    shutdown_flag_main: Arc<std::sync::atomic::AtomicBool>,
    ui_cmd_tx: tokio::sync::mpsc::UnboundedSender<UiWindowCmd>,
    mut ui_cmd_rx: tokio::sync::mpsc::UnboundedReceiver<UiWindowCmd>,
    main_window_alive: Arc<std::sync::atomic::AtomicBool>,
    popup_visible: Arc<std::sync::atomic::AtomicBool>,
    traffic_active_tx: tokio::sync::watch::Sender<bool>,
    initial_main_window: Option<gpui::WindowHandle<Root>>,
    cx: &mut gpui::App,
) {
    cx.spawn(async move |cx| {
        let mut main_win: Option<gpui::WindowHandle<Root>> = initial_main_window;
        let mut popup_win: Option<gpui::WindowHandle<Root>> = None;
        let hover_gen = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let set_popup_visible = |visible: bool, cx: &mut gpui::AsyncApp| {
            popup_visible.store(visible, std::sync::atomic::Ordering::SeqCst);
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

        while let Some(cmd) = ui_cmd_rx.recv().await {
            match cmd {
                UiWindowCmd::OpenMain(maybe_url) => {
                    hover_gen.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    if let Some(pop) = popup_win.take() {
                        close_window(pop, cx);
                    }
                    set_popup_visible(false, cx);
                    if let Err(e) = ensure_windowed(cx).await {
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
                        close_window(pop, cx);
                    }
                    if let Some(win) = main_win.take() {
                        close_window(win, cx);
                    }
                    main_window_alive.store(false, std::sync::atomic::Ordering::SeqCst);
                    state_entity.update(cx, |s, cx| s.set_view_suspended(true, cx));
                    set_popup_visible(false, cx);
                    detach_gpu_if_empty_and_trim(
                        cx,
                        had_any,
                        cfg!(windows),
                        Some((hover_gen.clone(), gen_at_cmd)),
                    )
                    .await;
                }
                UiWindowCmd::HidePopup => {
                    let gen_at_hide =
                        hover_gen.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                    if let Some(pop) = popup_win.take() {
                        close_window(pop, cx);
                        set_popup_visible(false, cx);
                        detach_gpu_if_empty_and_trim(
                            cx,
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
                    // 180ms hover dwell debounce: right-clicking the tray icon for the Win32
                    // context menu fires Enter right before Click(Right) -> HidePopup; waiting
                    // 180ms prevents waking the DirectX GPU and allocating a popup on right-click.
                    let pending_gen =
                        hover_gen.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                    let gen_check = hover_gen.clone();
                    let tx_open_now = ui_cmd_tx.clone();
                    cx.spawn(async move |cx| {
                        cx.background_executor()
                            .timer(Duration::from_millis(180))
                            .await;
                        if gen_check.load(std::sync::atomic::Ordering::SeqCst) != pending_gen {
                            return;
                        }
                        #[cfg(windows)]
                        if let Some((cx_pos, cy_pos)) = tray_popup::win_hover::cursor_pos_physical()
                        {
                            if !tray_popup::win_hover::point_in_rect(
                                cx_pos, cy_pos, x, y, width, height, 18.0,
                            ) {
                                return;
                            }
                        }
                        let _ = tx_open_now.send(UiWindowCmd::OpenPopupNow {
                            x,
                            y,
                            width,
                            height,
                            expected_gen: pending_gen,
                        });
                    })
                    .detach();
                }
                UiWindowCmd::OpenPopupNow {
                    x,
                    y,
                    width,
                    height,
                    expected_gen,
                } => {
                    if hover_gen.load(std::sync::atomic::Ordering::SeqCst) != expected_gen {
                        continue;
                    }
                    if popup_win
                        .as_ref()
                        .is_some_and(|h| h.update(cx, |_, _, _| ()).is_ok())
                    {
                        continue;
                    }
                    popup_win = None;
                    if let Err(e) = ensure_windowed(cx).await {
                        warn!("Failed to attach GPU for tray popup: {e}");
                        continue;
                    }
                    let rect = PhysicalTrayRect {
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

                    if let Some((handle, popup_view)) = opened {
                        popup_win = Some(handle);
                        set_popup_visible(true, cx);
                        let my_gen =
                            hover_gen.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                        spawn_popup_auto_hide(
                            handle,
                            popup_view,
                            rect,
                            scale,
                            hover_gen.clone(),
                            my_gen,
                            state_entity.clone(),
                            ui_cmd_tx.clone(),
                            cx,
                        );
                    } else {
                        detach_gpu_if_empty_and_trim(cx, false, main_win.is_none(), None).await;
                    }
                }
            }
        }
    })
    .detach();
}
