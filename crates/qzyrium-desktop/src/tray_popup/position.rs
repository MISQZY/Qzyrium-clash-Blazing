const POPUP_MARGIN: f32 = 8.0;

#[derive(Debug, Clone, Copy)]
pub struct LogicalRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// Ported 1-to-1 from `QzyriumVPN/src/main/utils/tray-popup-position.ts`.
pub fn compute_tray_popup_position(
    tray: LogicalRect,
    work_area: LogicalRect,
    popup_w: f32,
    popup_h: f32,
) -> (f32, f32) {
    let margin = POPUP_MARGIN;
    let clamp = |v: f32, lo: f32, hi: f32| if hi < lo { lo } else { v.clamp(lo, hi) };

    if tray.width <= 0.0 || tray.height <= 0.0 {
        return (
            work_area.x + work_area.width - popup_w - margin,
            work_area.y + work_area.height - popup_h - margin,
        );
    }

    let centered_x = (tray.x + tray.width / 2.0 - popup_w / 2.0).round();
    let centered_y = (tray.y + tray.height / 2.0 - popup_h / 2.0).round();
    let min_x = work_area.x + margin;
    let max_x = work_area.x + work_area.width - popup_w - margin;
    let min_y = work_area.y + margin;
    let max_y = work_area.y + work_area.height - popup_h - margin;

    // Taskbar at bottom
    if tray.y >= work_area.y + work_area.height {
        return (clamp(centered_x, min_x, max_x), max_y);
    }
    // Taskbar at top
    if tray.y + tray.height <= work_area.y {
        return (clamp(centered_x, min_x, max_x), min_y);
    }
    // Taskbar at left
    if tray.x + tray.width <= work_area.x {
        return (min_x, clamp(centered_y, min_y, max_y));
    }
    // Taskbar at right
    if tray.x >= work_area.x + work_area.width {
        return (max_x, clamp(centered_y, min_y, max_y));
    }

    // Icon inside overflow flyout — keep popup clear of icon so it doesn't intercept pointer
    let above = tray.y - popup_h - margin;
    let below = tray.y + tray.height + margin;
    let left = tray.x - popup_w - margin;
    let right = tray.x + tray.width + margin;
    if above >= min_y {
        return (clamp(centered_x, min_x, max_x), above);
    }
    if below <= max_y {
        return (clamp(centered_x, min_x, max_x), below);
    }
    if left >= min_x {
        return (left, clamp(centered_y, min_y, max_y));
    }
    if right <= max_x {
        return (right, clamp(centered_y, min_y, max_y));
    }
    (clamp(centered_x, min_x, max_x), clamp(above, min_y, max_y))
}

#[cfg(windows)]
pub mod win_hover {
    use super::LogicalRect;
    use windows::Win32::Foundation::{HWND, POINT, RECT};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, GetWindowRect, SystemParametersInfoW, SPI_GETWORKAREA,
        SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    };

    // `Win32_UI_HiDpi` is not enabled in `crates/qzyrium-desktop/Cargo.toml` (`--locked`).
    #[link(name = "user32")]
    extern "system" {
        fn GetDpiForSystem() -> u32;
    }

    pub fn system_scale_factor() -> f32 {
        let dpi = unsafe { GetDpiForSystem() };
        if dpi >= 96 {
            (dpi as f32 / 96.0).max(1.0)
        } else {
            1.0
        }
    }

    pub fn cursor_pos_physical() -> Option<(f64, f64)> {
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt) }.is_ok() {
            Some((pt.x as f64, pt.y as f64))
        } else {
            None
        }
    }

    pub fn primary_work_area_physical() -> Option<LogicalRect> {
        let mut r = RECT::default();
        if unsafe {
            SystemParametersInfoW(
                SPI_GETWORKAREA,
                0,
                Some(&mut r as *mut _ as *mut _),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
        }
        .is_ok()
        {
            Some(LogicalRect {
                x: r.left as f32,
                y: r.top as f32,
                width: (r.right - r.left).max(1) as f32,
                height: (r.bottom - r.top).max(1) as f32,
            })
        } else {
            None
        }
    }

    pub fn window_rect_physical(window: &gpui::Window) -> Option<(f64, f64, f64, f64)> {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let handle = HasWindowHandle::window_handle(window).ok()?;
        let RawWindowHandle::Win32(raw) = handle.as_raw() else {
            return None;
        };
        let mut r = RECT::default();
        if unsafe { GetWindowRect(HWND(raw.hwnd.get() as *mut _), &mut r) }.is_ok() {
            Some((
                r.left as f64,
                r.top as f64,
                (r.right - r.left) as f64,
                (r.bottom - r.top) as f64,
            ))
        } else {
            None
        }
    }

    pub fn point_in_rect(px: f64, py: f64, rx: f64, ry: f64, rw: f64, rh: f64, pad: f64) -> bool {
        rw > 0.0
            && rh > 0.0
            && px >= rx - pad
            && px <= rx + rw + pad
            && py >= ry - pad
            && py <= ry + rh + pad
    }
}
