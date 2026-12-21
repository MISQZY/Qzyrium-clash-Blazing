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

    pub fn scale_factor_for_point_physical(px: i32, py: i32) -> f32 {
        use std::sync::OnceLock;
        use windows::core::{s, w};
        use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

        const MONITOR_DEFAULTTONEAREST: u32 = 2;
        const MDT_EFFECTIVE_DPI: i32 = 0;

        type GetDpiForMonitorFn = unsafe extern "system" fn(
            hmonitor: isize,
            dpi_type: i32,
            dpi_x: *mut u32,
            dpi_y: *mut u32,
        ) -> i32;

        #[link(name = "user32")]
        extern "system" {
            fn MonitorFromPoint(pt: POINT, dw_flags: u32) -> isize;
        }

        static GET_DPI_FOR_MONITOR: OnceLock<Option<GetDpiForMonitorFn>> = OnceLock::new();
        let get_dpi = *GET_DPI_FOR_MONITOR.get_or_init(|| unsafe {
            let module = LoadLibraryW(w!("shcore.dll")).ok()?;
            let proc = GetProcAddress(module, s!("GetDpiForMonitor"))?;
            Some(core::mem::transmute::<
                unsafe extern "system" fn() -> isize,
                GetDpiForMonitorFn,
            >(proc))
        });

        if let Some(func) = get_dpi {
            let mon = unsafe { MonitorFromPoint(POINT { x: px, y: py }, MONITOR_DEFAULTTONEAREST) };
            if mon != 0 {
                let mut dpi_x = 0u32;
                let mut dpi_y = 0u32;
                if unsafe { func(mon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) } == 0
                    && dpi_x >= 96
                {
                    return (dpi_x as f32 / 96.0).max(1.0);
                }
            }
        }
        system_scale_factor()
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

    pub fn work_area_for_point_physical(px: i32, py: i32) -> Option<LogicalRect> {
        #[repr(C)]
        struct MonitorInfo {
            cb_size: u32,
            rc_monitor: RECT,
            rc_work: RECT,
            dw_flags: u32,
        }
        const MONITOR_DEFAULTTONEAREST: u32 = 2;

        #[link(name = "user32")]
        extern "system" {
            fn MonitorFromPoint(pt: POINT, dw_flags: u32) -> isize;
            fn GetMonitorInfoW(hmonitor: isize, lpmi: *mut MonitorInfo) -> i32;
        }

        let mon = unsafe { MonitorFromPoint(POINT { x: px, y: py }, MONITOR_DEFAULTTONEAREST) };
        if mon == 0 {
            return primary_work_area_physical();
        }
        let mut info = MonitorInfo {
            cb_size: core::mem::size_of::<MonitorInfo>() as u32,
            rc_monitor: RECT::default(),
            rc_work: RECT::default(),
            dw_flags: 0,
        };
        if unsafe { GetMonitorInfoW(mon, &mut info) } != 0 {
            let r = info.rc_work;
            Some(LogicalRect {
                x: r.left as f32,
                y: r.top as f32,
                width: (r.right - r.left).max(1) as f32,
                height: (r.bottom - r.top).max(1) as f32,
            })
        } else {
            primary_work_area_physical()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compute_tray_popup_position_handles_all_edges_and_negative_monitors() {
        let wa = LogicalRect {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1032.0,
        };
        // Bottom taskbar
        let (x, y) = compute_tray_popup_position(
            LogicalRect { x: 1700.0, y: 1040.0, width: 24.0, height: 24.0 },
            wa,
            320.0,
            400.0,
        );
        assert_eq!((x, y), (1552.0, 624.0));

        // Top taskbar
        let wa_top = LogicalRect { x: 0.0, y: 40.0, width: 1920.0, height: 1040.0 };
        let (_, y_top) = compute_tray_popup_position(
            LogicalRect { x: 1700.0, y: 8.0, width: 24.0, height: 24.0 },
            wa_top,
            320.0,
            400.0,
        );
        assert_eq!(y_top, 48.0);

        // Left taskbar
        let wa_left = LogicalRect { x: 64.0, y: 0.0, width: 1856.0, height: 1080.0 };
        let (x_left, _) = compute_tray_popup_position(
            LogicalRect { x: 16.0, y: 900.0, width: 24.0, height: 24.0 },
            wa_left,
            320.0,
            400.0,
        );
        assert_eq!(x_left, 72.0);

        // Right taskbar
        let wa_right = LogicalRect { x: 0.0, y: 0.0, width: 1856.0, height: 1080.0 };
        let (x_right, _) = compute_tray_popup_position(
            LogicalRect { x: 1872.0, y: 900.0, width: 24.0, height: 24.0 },
            wa_right,
            320.0,
            400.0,
        );
        assert_eq!(x_right, 1528.0);

        // Secondary monitor with negative X coordinates
        let wa_neg = LogicalRect { x: -1920.0, y: 0.0, width: 1920.0, height: 1032.0 };
        let (x_neg, y_neg) = compute_tray_popup_position(
            LogicalRect { x: -100.0, y: 1040.0, width: 24.0, height: 24.0 },
            wa_neg,
            320.0,
            400.0,
        );
        assert_eq!((x_neg, y_neg), (-328.0, 624.0));

        // Overflow flyout inside work area places popup above icon
        let (_, y_fly) = compute_tray_popup_position(
            LogicalRect { x: 1700.0, y: 900.0, width: 24.0, height: 24.0 },
            wa,
            320.0,
            400.0,
        );
        assert_eq!(y_fly, 492.0);
    }
}
