use super::UiWindowCmd;
use crate::tray_popup;
use gpui::{px, size, AppContext, Bounds, Point, WindowBounds, WindowKind, WindowOptions};
use gpui_component::Root;
use qzyrium_gpui::ensure_fonts_registered;
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, Copy)]
pub(super) struct PhysicalTrayRect {
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) width: f64,
    pub(super) height: f64,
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

pub(super) fn resolve_scale_for_tray_rect(rect: PhysicalTrayRect, fallback: f32) -> f32 {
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

pub(super) fn open_tray_popup(
    state: gpui::Entity<qzyrium_gpui::AppState>,
    shutting_down: Arc<std::sync::atomic::AtomicBool>,
    rect: PhysicalTrayRect,
    scale: f32,
    ui_cmd_tx: &tokio::sync::mpsc::UnboundedSender<UiWindowCmd>,
    cx: &mut gpui::App,
) -> Option<(
    gpui::WindowHandle<Root>,
    gpui::Entity<tray_popup::TrayPopupView>,
)> {
    ensure_fonts_registered(cx);
    let scale = resolve_scale_for_tray_rect(rect, scale);
    let popup_w = tray_popup::TRAY_POPUP_WIDTH;
    let popup_h = tray_popup::TRAY_POPUP_HEIGHT;
    let popup_size = size(px(popup_w), px(popup_h));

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
    let (pos_x, pos_y) =
        tray_popup::compute_tray_popup_position(tray_logical, work_area, popup_w, popup_h);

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

    let tx_open = ui_cmd_tx.clone();
    let on_open: tray_popup::OpenMainCallback = Arc::new(move |_cx| {
        let _ = tx_open.send(UiWindowCmd::OpenMain(None));
    });
    let tx_close = ui_cmd_tx.clone();
    let tx_close_win = ui_cmd_tx.clone();
    let on_close: tray_popup::ClosePopupCallback = Arc::new(move |_window, _cx| {
        let _ = tx_close.send(UiWindowCmd::HidePopup);
    });

    let popup_view_slot: Arc<std::sync::Mutex<Option<gpui::Entity<tray_popup::TrayPopupView>>>> =
        Arc::new(std::sync::Mutex::new(None));
    let slot_for_open = popup_view_slot.clone();
    let win_res = cx
        .open_window(opts, |window, cx| {
            window.set_window_title(qzyrium_desktop::PRODUCT_NAME);
            window.on_window_should_close(cx, move |_, _| {
                let _ = tx_close_win.send(UiWindowCmd::HidePopup);
                false
            });
            let view = cx.new(|cx| {
                tray_popup::TrayPopupView::new(state, shutting_down, on_open, on_close, cx)
            });
            if let Ok(mut g) = slot_for_open.lock() {
                *g = Some(view.clone());
            }
            cx.new(|cx| Root::new(view, window, cx))
        })
        .ok();
    let view_ent = popup_view_slot.lock().ok().and_then(|mut g| g.take());
    win_res.zip(view_ent)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn spawn_popup_auto_hide(
    handle: gpui::WindowHandle<Root>,
    popup_view: gpui::Entity<tray_popup::TrayPopupView>,
    rect: PhysicalTrayRect,
    scale: f32,
    gen_watch: Arc<std::sync::atomic::AtomicU64>,
    my_gen: u64,
    st_watch: gpui::Entity<qzyrium_gpui::AppState>,
    tx_hide: tokio::sync::mpsc::UnboundedSender<UiWindowCmd>,
    cx: &mut gpui::AsyncApp,
) {
    #[cfg(not(windows))]
    let _ = (handle, rect, scale, tx_hide);

    // Auto-hide 200ms after cursor leaves both tray icon & popup window.
    // Refresh ONLY the popup view at 1Hz (never broadcast `AppState::notify`
    // at 5Hz, which repainted the hidden main window and leaked frame buffers).
    cx.spawn(async move |cx| {
        #[cfg(windows)]
        let mut outside_ticks = 0u32;
        let mut tick_count = 0u32;
        #[cfg(windows)]
        let icon_pad = 14.0 * f64::from(scale.max(1.0));
        #[cfg(windows)]
        let popup_pad = 16.0 * f64::from(scale.max(1.0));
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(200))
                .await;
            if gen_watch.load(std::sync::atomic::Ordering::SeqCst) != my_gen {
                break;
            }
            tick_count = tick_count.wrapping_add(1);
            if tick_count.is_multiple_of(5) {
                let is_running = st_watch
                    .update(cx, |s, _| s.core_status == qzyrium_gpui::CoreState::Running);
                if is_running {
                    popup_view.update(cx, |_, cx| cx.notify());
                }
            }
            #[cfg(windows)]
            {
                let Some((cx_pos, cy_pos)) = tray_popup::win_hover::cursor_pos_physical() else {
                    continue;
                };
                let in_icon = tray_popup::win_hover::point_in_rect(
                    cx_pos,
                    cy_pos,
                    rect.x,
                    rect.y,
                    rect.width,
                    rect.height,
                    icon_pad,
                );
                let pop_rect = handle
                    .update(cx, |_, window, _| {
                        tray_popup::win_hover::window_rect_physical(window)
                    })
                    .ok()
                    .flatten();
                let in_popup = pop_rect.is_some_and(|(px0, py0, pw, ph)| {
                    tray_popup::win_hover::point_in_rect(
                        cx_pos, cy_pos, px0, py0, pw, ph, popup_pad,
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
}
