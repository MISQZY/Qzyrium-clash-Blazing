use super::UiWindowCmd;
use crate::tray_popup;
use gpui::{px, size, AppContext, Bounds, Point, WindowBounds, WindowKind, WindowOptions};
use gpui_component::Root;
use qzyrium_gpui::ensure_fonts_registered;
use std::sync::Arc;
use std::time::Duration;

pub(super) struct OpenedPopup {
    pub(super) handle: gpui::AnyWindowHandle,
    pub(super) view: gpui::Entity<tray_popup::TrayPopupView>,
    #[cfg(windows)]
    pub(super) hwnd: isize,
}

pub(super) fn fallback_scale_factor() -> f32 {
    #[cfg(windows)]
    {
        tray_popup::win_hover::system_scale_factor()
    }
    #[cfg(not(windows))]
    {
        1.0
    }
}

fn resolve_logical_work_area(
    scale: f32,
    tray_physical: Option<(i32, i32)>,
    cx: &gpui::App,
) -> tray_popup::LogicalRect {
    #[cfg(windows)]
    {
        let wa_opt = match tray_physical {
            Some((px, py)) => tray_popup::win_hover::work_area_for_point_physical(px, py),
            None => tray_popup::win_hover::primary_work_area_physical(),
        };
        if let Some(wa) = wa_opt {
            return tray_popup::LogicalRect {
                x: wa.x / scale,
                y: wa.y / scale,
                width: wa.width / scale,
                height: wa.height / scale,
            };
        }
    }
    #[cfg(not(windows))]
    let _ = (scale, tray_physical);

    if let Some(d) = cx.primary_display() {
        let b = d.bounds();
        let height = if cfg!(windows) {
            (f32::from(b.size.height) - 48.0).max(200.0)
        } else {
            f32::from(b.size.height)
        };
        tray_popup::LogicalRect {
            x: f32::from(b.origin.x),
            y: f32::from(b.origin.y),
            width: f32::from(b.size.width),
            height,
        }
    } else {
        tray_popup::LogicalRect {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1032.0,
        }
    }
}

pub(super) fn resolve_scale_for_tray_rect(rect: tray_popup::PhysicalRect, fallback: f32) -> f32 {
    #[cfg(windows)]
    {
        if rect.width > 0.0 && rect.height > 0.0 {
            let cx_i = (rect.x + rect.width / 2.0).round() as i32;
            let cy_i = (rect.y + rect.height / 2.0).round() as i32;
            return tray_popup::win_hover::scale_factor_for_point_physical(cx_i, cy_i).max(1.0);
        }
    }
    #[cfg(not(windows))]
    let _ = rect;
    fallback.max(1.0)
}

pub(super) fn compute_popup_origin(
    rect: tray_popup::PhysicalRect,
    scale: f32,
    cx: &gpui::App,
) -> (f32, f32) {
    let popup_w = tray_popup::TRAY_POPUP_WIDTH;
    let popup_h = tray_popup::TRAY_POPUP_HEIGHT;
    let tray_logical = tray_popup::LogicalRect {
        x: (rect.x as f32) / scale,
        y: (rect.y as f32) / scale,
        width: (rect.width as f32) / scale,
        height: (rect.height as f32) / scale,
    };
    let tray_center_phys = (rect.width > 0.0 && rect.height > 0.0).then_some((
        (rect.x + rect.width / 2.0).round() as i32,
        (rect.y + rect.height / 2.0).round() as i32,
    ));
    let work_area = resolve_logical_work_area(scale, tray_center_phys, cx);
    tray_popup::compute_tray_popup_position(tray_logical, work_area, popup_w, popup_h)
}

fn build_tray_popup_view(
    state: gpui::Entity<qzyrium_gpui::AppState>,
    shutting_down: Arc<std::sync::atomic::AtomicBool>,
    ui_cmd_tx: &tokio::sync::mpsc::UnboundedSender<UiWindowCmd>,
    window: &mut gpui::Window,
    cx: &mut gpui::App,
) -> gpui::Entity<tray_popup::TrayPopupView> {
    let tx_open = ui_cmd_tx.clone();
    let on_open: tray_popup::OpenMainCallback = Arc::new(move |_cx| {
        let _ = tx_open.send(UiWindowCmd::OpenMain(None));
    });
    let tx_close = ui_cmd_tx.clone();
    let on_close: tray_popup::ClosePopupCallback = Arc::new(move |_window, _cx| {
        let _ = tx_close.send(UiWindowCmd::HidePopup);
    });
    cx.new(|cx| {
        tray_popup::TrayPopupView::new(state, shutting_down, on_open, on_close, window, cx)
    })
}

pub(super) fn open_tray_popup(
    state: gpui::Entity<qzyrium_gpui::AppState>,
    shutting_down: Arc<std::sync::atomic::AtomicBool>,
    rect: tray_popup::PhysicalRect,
    scale: f32,
    ui_cmd_tx: &tokio::sync::mpsc::UnboundedSender<UiWindowCmd>,
    cx: &mut gpui::App,
) -> Option<OpenedPopup> {
    ensure_fonts_registered(cx);
    let scale = resolve_scale_for_tray_rect(rect, scale);
    let popup_w = tray_popup::TRAY_POPUP_WIDTH;
    let popup_h = tray_popup::TRAY_POPUP_HEIGHT;
    let popup_size = size(px(popup_w), px(popup_h));
    let (pos_x, pos_y) = compute_popup_origin(rect, scale, cx);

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

    let tx_close_win = ui_cmd_tx.clone();
    let tx_view = ui_cmd_tx.clone();
    let popup_view_slot: Arc<std::sync::Mutex<Option<gpui::Entity<tray_popup::TrayPopupView>>>> =
        Arc::new(std::sync::Mutex::new(None));
    let slot_for_open = popup_view_slot.clone();
    #[cfg(windows)]
    let hwnd_slot = Arc::new(std::sync::atomic::AtomicIsize::new(0));
    #[cfg(windows)]
    let hwnd_for_open = hwnd_slot.clone();
    let win_res = cx
        .open_window(opts, |window, cx| {
            window.set_window_title(qzyrium_desktop::PRODUCT_NAME);
            window.on_window_should_close(cx, move |_, _| {
                let _ = tx_close_win.send(UiWindowCmd::HidePopup);
                false
            });
            #[cfg(windows)]
            if let Some(h) = tray_popup::win_hover::window_hwnd(window) {
                hwnd_for_open.store(h, std::sync::atomic::Ordering::SeqCst);
            }
            let view = build_tray_popup_view(state, shutting_down, &tx_view, window, cx);
            if let Ok(mut g) = slot_for_open.lock() {
                *g = Some(view.clone());
            }
            cx.new(|cx| Root::new(view, window, cx))
        })
        .ok()?;
    let view = popup_view_slot.lock().ok().and_then(|mut g| g.take())?;
    Some(OpenedPopup {
        handle: win_res.into(),
        view,
        #[cfg(windows)]
        hwnd: hwnd_slot.load(std::sync::atomic::Ordering::SeqCst),
    })
}

#[cfg(windows)]
pub(super) fn remount_tray_popup(
    handle: gpui::AnyWindowHandle,
    state: gpui::Entity<qzyrium_gpui::AppState>,
    shutting_down: Arc<std::sync::atomic::AtomicBool>,
    ui_cmd_tx: &tokio::sync::mpsc::UnboundedSender<UiWindowCmd>,
    cx: &mut gpui::App,
) -> Option<gpui::Entity<tray_popup::TrayPopupView>> {
    let tx_view = ui_cmd_tx.clone();
    handle
        .update(cx, |_, window, cx| {
            let mut view_out = None;
            window.replace_root(cx, |window, cx| {
                let view = build_tray_popup_view(state, shutting_down, &tx_view, window, cx);
                view_out = Some(view.clone());
                Root::new(view, window, cx)
            });
            view_out
        })
        .ok()
        .flatten()
}

#[allow(clippy::too_many_arguments)]
pub(super) fn spawn_popup_watchers(
    #[cfg(windows)] popup_hwnd: isize,
    popup_view: gpui::Entity<tray_popup::TrayPopupView>,
    rect: tray_popup::PhysicalRect,
    icon_hovered: Arc<std::sync::atomic::AtomicBool>,
    scale: f32,
    gen_watch: Arc<std::sync::atomic::AtomicU64>,
    my_gen: u64,
    tokio_handle: &tokio::runtime::Handle,
    tx_hide: tokio::sync::mpsc::UnboundedSender<UiWindowCmd>,
    cx: &mut gpui::AsyncApp,
) {
    #[cfg(not(windows))]
    let _ = (rect, icon_hovered, scale, tokio_handle, tx_hide);

    // Windows hover watcher runs completely on Tokio (35ms cadence, 0 GPUI main-thread wakeups
    // while hovering). Uses tight trapezoid safe-aim geometry so neighboring tray icons dismiss fast.
    #[cfg(windows)]
    {
        let gen_bg = gen_watch.clone();
        let hovered_bg = icon_hovered;
        let tx_hide_bg = tx_hide;
        let scale_f64 = f64::from(scale.max(1.0));
        tokio_handle.spawn(async move {
            let mut seen_in_popup = false;
            let mut drag_from_popup = false;
            let mut outside_ticks = 0u32;
            loop {
                tokio::time::sleep(Duration::from_millis(35)).await;
                if gen_bg.load(std::sync::atomic::Ordering::SeqCst) != my_gen {
                    break;
                }
                if !tray_popup::win_hover::is_hwnd_visible(popup_hwnd) {
                    let _ = tx_hide_bg.send(UiWindowCmd::HidePopup);
                    break;
                }
                let Some((cx_pos, cy_pos)) = tray_popup::win_hover::cursor_pos_physical() else {
                    continue;
                };
                let Some(pop_rect) = tray_popup::win_hover::hwnd_rect_physical(popup_hwnd) else {
                    continue;
                };
                let (l_down, r_down) = tray_popup::win_hover::mouse_buttons_down();
                let hit = tray_popup::classify_hover_zone(
                    cx_pos,
                    cy_pos,
                    rect,
                    pop_rect,
                    scale_f64,
                    hovered_bg.load(std::sync::atomic::Ordering::SeqCst),
                );
                match hit {
                    tray_popup::HoverZoneHit::Popup => {
                        seen_in_popup = true;
                        outside_ticks = 0;
                        drag_from_popup = l_down;
                    }
                    tray_popup::HoverZoneHit::Icon | tray_popup::HoverZoneHit::Bridge => {
                        outside_ticks = 0;
                        if !l_down {
                            drag_from_popup = false;
                        }
                    }
                    tray_popup::HoverZoneHit::Outside => {
                        if drag_from_popup && l_down {
                            continue;
                        }
                        if l_down || r_down {
                            let _ = tx_hide_bg.send(UiWindowCmd::HidePopup);
                            break;
                        }
                        outside_ticks += 1;
                        let threshold = if seen_in_popup { 3 } else { 2 };
                        if outside_ticks >= threshold {
                            let _ = tx_hide_bg.send(UiWindowCmd::HidePopup);
                            break;
                        }
                    }
                }
            }
        });
    }

    // Refresh ONLY the popup view at 1Hz, and skip repaint when speed/delay are unchanged.
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_secs(1))
                .await;
            if gen_watch.load(std::sync::atomic::Ordering::SeqCst) != my_gen {
                break;
            }
            popup_view.update(cx, |view, cx| view.refresh_if_changed(cx));
        }
    })
    .detach();
}
