const POPUP_MARGIN: f32 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LogicalRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PhysicalRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg(any(windows, test))]
pub enum HoverZoneHit {
    Popup,
    Icon,
    Bridge,
    Outside,
}

#[cfg(any(windows, test))]
pub fn point_in_rect(px: f64, py: f64, rx: f64, ry: f64, rw: f64, rh: f64, pad: f64) -> bool {
    rw > 0.0
        && rh > 0.0
        && px >= rx - pad
        && px <= rx + rw + pad
        && py >= ry - pad
        && py <= ry + rh + pad
}

/// Classify cursor position relative to the tray icon, popup window, and a tight
/// trapezoid safe-aim bridge strictly between their facing edges.
///
/// Crucially, the bridge stays narrowed to `[ix0 - icon_tol, ix1 + icon_tol]`
/// inside the taskbar strip so hovering neighboring tray icons always yields `Outside`.
#[cfg(any(windows, test))]
pub fn classify_hover_zone(
    cx: f64,
    cy: f64,
    icon: PhysicalRect,
    popup: PhysicalRect,
    scale: f64,
    icon_present: bool,
) -> HoverZoneHit {
    let s = scale.max(1.0);
    let popup_tol = 3.0 * s;
    let icon_tol = 1.5 * s;
    let margin_phys = f64::from(POPUP_MARGIN) * s;

    if point_in_rect(
        cx,
        cy,
        popup.x,
        popup.y,
        popup.width,
        popup.height,
        popup_tol,
    ) {
        return HoverZoneHit::Popup;
    }

    if icon.width <= 0.0 || icon.height <= 0.0 {
        return HoverZoneHit::Outside;
    }

    if icon_present && point_in_rect(cx, cy, icon.x, icon.y, icon.width, icon.height, icon_tol) {
        return HoverZoneHit::Icon;
    }

    if popup.width <= 0.0 || popup.height <= 0.0 {
        return HoverZoneHit::Outside;
    }

    let (ix0, iy0) = (icon.x, icon.y);
    let (ix1, iy1) = (icon.x + icon.width, icon.y + icon.height);
    let (px0, py0) = (popup.x, popup.y);
    let (px1, py1) = (popup.x + popup.width, popup.y + popup.height);

    // Popup above icon
    if py1 <= iy0 + icon_tol && cy >= py1 - popup_tol && cy < iy0 {
        let anchor = (py1 + margin_phys).min(iy0);
        let t = if cy >= anchor || anchor <= py1 {
            0.0
        } else {
            ((anchor - cy) / (anchor - py1)).clamp(0.0, 1.0)
        };
        let left = ix0 + (px0 - ix0) * t - icon_tol;
        let right = ix1 + (px1 - ix1) * t + icon_tol;
        if cx >= left && cx <= right {
            return HoverZoneHit::Bridge;
        }
    }

    // Popup below icon
    if py0 >= iy1 - icon_tol && cy > iy1 && cy <= py0 + popup_tol {
        let anchor = (py0 - margin_phys).max(iy1);
        let t = if cy <= anchor || py0 <= anchor {
            0.0
        } else {
            ((cy - anchor) / (py0 - anchor)).clamp(0.0, 1.0)
        };
        let left = ix0 + (px0 - ix0) * t - icon_tol;
        let right = ix1 + (px1 - ix1) * t + icon_tol;
        if cx >= left && cx <= right {
            return HoverZoneHit::Bridge;
        }
    }

    // Popup right of icon
    if px0 >= ix1 - icon_tol && cx > ix1 && cx <= px0 + popup_tol {
        let anchor = (px0 - margin_phys).max(ix1);
        let t = if cx <= anchor || px0 <= anchor {
            0.0
        } else {
            ((cx - anchor) / (px0 - anchor)).clamp(0.0, 1.0)
        };
        let top = iy0 + (py0 - iy0) * t - icon_tol;
        let bottom = iy1 + (py1 - iy1) * t + icon_tol;
        if cy >= top && cy <= bottom {
            return HoverZoneHit::Bridge;
        }
    }

    // Popup left of icon
    if px1 <= ix0 + icon_tol && cx >= px1 - popup_tol && cx < ix0 {
        let anchor = (px1 + margin_phys).min(ix0);
        let t = if cx >= anchor || anchor <= px1 {
            0.0
        } else {
            ((anchor - cx) / (anchor - px1)).clamp(0.0, 1.0)
        };
        let top = iy0 + (py0 - iy0) * t - icon_tol;
        let bottom = iy1 + (py1 - iy1) * t + icon_tol;
        if cy >= top && cy <= bottom {
            return HoverZoneHit::Bridge;
        }
    }

    HoverZoneHit::Outside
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
    pub use super::point_in_rect;
    use super::{LogicalRect, PhysicalRect};
    use windows::Win32::Foundation::{HWND, POINT, RECT};
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, GetWindowRect, IsWindowVisible, SetWindowPos, ShowWindow,
        SystemParametersInfoW, HWND_TOPMOST, SPI_GETWORKAREA, SWP_NOACTIVATE, SWP_NOSIZE,
        SWP_SHOWWINDOW, SW_HIDE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    };

    const MONITOR_DEFAULTTONEAREST: u32 = 2;

    // `Win32_UI_HiDpi` and `Win32_Graphics_Gdi` are not enabled in
    // `crates/qzyrium-desktop/Cargo.toml` (`--locked`).
    #[link(name = "user32")]
    extern "system" {
        fn GetDpiForSystem() -> u32;
        fn MonitorFromPoint(pt: POINT, dw_flags: u32) -> isize;
        fn RedrawWindow(
            hwnd: isize,
            lprc_update: *const core::ffi::c_void,
            hrgn_update: *mut core::ffi::c_void,
            flags: u32,
        ) -> i32;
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

        const MDT_EFFECTIVE_DPI: i32 = 0;

        type GetDpiForMonitorFn = unsafe extern "system" fn(
            hmonitor: isize,
            dpi_type: i32,
            dpi_x: *mut u32,
            dpi_y: *mut u32,
        ) -> i32;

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

        #[link(name = "user32")]
        extern "system" {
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

    pub fn window_hwnd(window: &gpui::Window) -> Option<isize> {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let handle = HasWindowHandle::window_handle(window).ok()?;
        let RawWindowHandle::Win32(raw) = handle.as_raw() else {
            return None;
        };
        Some(raw.hwnd.get())
    }

    pub fn hwnd_rect_physical(hwnd_raw: isize) -> Option<PhysicalRect> {
        if hwnd_raw == 0 {
            return None;
        }
        let mut r = RECT::default();
        if unsafe { GetWindowRect(HWND(hwnd_raw as *mut _), &mut r) }.is_ok() {
            Some(PhysicalRect {
                x: r.left as f64,
                y: r.top as f64,
                width: (r.right - r.left) as f64,
                height: (r.bottom - r.top) as f64,
            })
        } else {
            None
        }
    }

    pub fn is_hwnd_visible(hwnd_raw: isize) -> bool {
        if hwnd_raw == 0 {
            return false;
        }
        unsafe { IsWindowVisible(HWND(hwnd_raw as *mut _)).as_bool() }
    }

    pub fn hide_popup_hwnd(hwnd_raw: isize) {
        if hwnd_raw == 0 {
            return;
        }
        unsafe {
            let _ = ShowWindow(HWND(hwnd_raw as *mut _), SW_HIDE);
        }
    }

    pub fn position_and_show_popup(hwnd_raw: isize, x: i32, y: i32) {
        if hwnd_raw == 0 {
            return;
        }
        const RDW_INVALIDATE: u32 = 0x0001;
        const RDW_UPDATENOW: u32 = 0x0100;
        unsafe {
            let hwnd = HWND(hwnd_raw as *mut _);
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            let _ = RedrawWindow(
                hwnd_raw,
                core::ptr::null(),
                core::ptr::null_mut(),
                RDW_INVALIDATE | RDW_UPDATENOW,
            );
        }
    }

    pub fn mouse_buttons_down() -> (bool, bool) {
        unsafe {
            let l_down = GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0;
            let r_down = GetAsyncKeyState(VK_RBUTTON.0 as i32) < 0;
            (l_down, r_down)
        }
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
            LogicalRect {
                x: 1700.0,
                y: 1040.0,
                width: 24.0,
                height: 24.0,
            },
            wa,
            320.0,
            400.0,
        );
        assert_eq!((x, y), (1552.0, 624.0));

        // Top taskbar
        let wa_top = LogicalRect {
            x: 0.0,
            y: 40.0,
            width: 1920.0,
            height: 1040.0,
        };
        let (_, y_top) = compute_tray_popup_position(
            LogicalRect {
                x: 1700.0,
                y: 8.0,
                width: 24.0,
                height: 24.0,
            },
            wa_top,
            320.0,
            400.0,
        );
        assert_eq!(y_top, 48.0);

        // Left taskbar
        let wa_left = LogicalRect {
            x: 64.0,
            y: 0.0,
            width: 1856.0,
            height: 1080.0,
        };
        let (x_left, _) = compute_tray_popup_position(
            LogicalRect {
                x: 16.0,
                y: 900.0,
                width: 24.0,
                height: 24.0,
            },
            wa_left,
            320.0,
            400.0,
        );
        assert_eq!(x_left, 72.0);

        // Right taskbar
        let wa_right = LogicalRect {
            x: 0.0,
            y: 0.0,
            width: 1856.0,
            height: 1080.0,
        };
        let (x_right, _) = compute_tray_popup_position(
            LogicalRect {
                x: 1872.0,
                y: 900.0,
                width: 24.0,
                height: 24.0,
            },
            wa_right,
            320.0,
            400.0,
        );
        assert_eq!(x_right, 1528.0);

        // Secondary monitor with negative X coordinates
        let wa_neg = LogicalRect {
            x: -1920.0,
            y: 0.0,
            width: 1920.0,
            height: 1032.0,
        };
        let (x_neg, y_neg) = compute_tray_popup_position(
            LogicalRect {
                x: -100.0,
                y: 1040.0,
                width: 24.0,
                height: 24.0,
            },
            wa_neg,
            320.0,
            400.0,
        );
        assert_eq!((x_neg, y_neg), (-328.0, 624.0));

        // Overflow flyout inside work area places popup above icon
        let (_, y_fly) = compute_tray_popup_position(
            LogicalRect {
                x: 1700.0,
                y: 900.0,
                width: 24.0,
                height: 24.0,
            },
            wa,
            320.0,
            400.0,
        );
        assert_eq!(y_fly, 492.0);
    }

    #[test]
    fn classify_hover_zone_bottom_taskbar_and_neighbors() {
        // Bottom taskbar: work area ends at y=1032, taskbar strip 1032..1080, icon at 1700..1724, 1044..1068
        // Popup bottom at 1032 - 8 = 1024 (248x266 -> x=1588..1836, y=758..1024)
        let icon = PhysicalRect {
            x: 1700.0,
            y: 1044.0,
            width: 24.0,
            height: 24.0,
        };
        let popup = PhysicalRect {
            x: 1588.0,
            y: 758.0,
            width: 248.0,
            height: 266.0,
        };

        // Inside icon and popup
        assert_eq!(
            classify_hover_zone(1712.0, 1056.0, icon, popup, 1.0, true),
            HoverZoneHit::Icon
        );
        assert_eq!(
            classify_hover_zone(1712.0, 900.0, icon, popup, 1.0, true),
            HoverZoneHit::Popup
        );

        // Neighboring tray icons left and right must be Outside (even close!)
        assert_eq!(
            classify_hover_zone(1690.0, 1056.0, icon, popup, 1.0, true),
            HoverZoneHit::Outside
        );
        assert_eq!(
            classify_hover_zone(1734.0, 1056.0, icon, popup, 1.0, true),
            HoverZoneHit::Outside
        );

        // Taskbar top padding strip directly under popup but over neighboring icon must be Outside
        assert_eq!(
            classify_hover_zone(1650.0, 1038.0, icon, popup, 1.0, true),
            HoverZoneHit::Outside
        );
        assert_eq!(
            classify_hover_zone(1780.0, 1038.0, icon, popup, 1.0, true),
            HoverZoneHit::Outside
        );

        // Directly between icon top and popup bottom is Bridge
        assert_eq!(
            classify_hover_zone(1712.0, 1030.0, icon, popup, 1.0, true),
            HoverZoneHit::Bridge
        );
        // Diagonal move right under popup edge toward top corners stays inside trapezoid bridge
        // (y=1028 is outside popup_tol=3px below py1=1024, t=0.5 -> x in [1642.5, 1781.5]).
        assert_eq!(
            classify_hover_zone(1660.0, 1028.0, icon, popup, 1.0, true),
            HoverZoneHit::Bridge
        );
        // Far outside
        assert_eq!(
            classify_hover_zone(1500.0, 900.0, icon, popup, 1.0, true),
            HoverZoneHit::Outside
        );

        // Closed overflow flyout (icon_present = false): icon itself is Outside,
        // gap bridge still keeps popup alive during icon->popup transit, popup stays Popup.
        assert_eq!(
            classify_hover_zone(1712.0, 1056.0, icon, popup, 1.0, false),
            HoverZoneHit::Outside
        );
        assert_eq!(
            classify_hover_zone(1712.0, 1030.0, icon, popup, 1.0, false),
            HoverZoneHit::Bridge
        );
        assert_eq!(
            classify_hover_zone(1712.0, 900.0, icon, popup, 1.0, false),
            HoverZoneHit::Popup
        );
    }

    #[test]
    fn classify_hover_zone_top_left_right_and_hidpi() {
        // Top taskbar: popup below icon
        let icon_top = PhysicalRect {
            x: 1000.0,
            y: 8.0,
            width: 24.0,
            height: 24.0,
        };
        let popup_below = PhysicalRect {
            x: 888.0,
            y: 48.0,
            width: 248.0,
            height: 266.0,
        };
        assert_eq!(
            classify_hover_zone(1012.0, 40.0, icon_top, popup_below, 1.0, true),
            HoverZoneHit::Bridge
        );
        assert_eq!(
            classify_hover_zone(930.0, 36.0, icon_top, popup_below, 1.0, true),
            HoverZoneHit::Outside
        );

        // Left taskbar: popup right of icon
        let icon_left = PhysicalRect {
            x: 16.0,
            y: 500.0,
            width: 24.0,
            height: 24.0,
        };
        let popup_right = PhysicalRect {
            x: 72.0,
            y: 379.0,
            width: 248.0,
            height: 266.0,
        };
        assert_eq!(
            classify_hover_zone(55.0, 512.0, icon_left, popup_right, 1.0, true),
            HoverZoneHit::Bridge
        );
        assert_eq!(
            classify_hover_zone(50.0, 440.0, icon_left, popup_right, 1.0, true),
            HoverZoneHit::Outside
        );

        // Right taskbar: popup left of icon
        let icon_right = PhysicalRect {
            x: 1872.0,
            y: 500.0,
            width: 24.0,
            height: 24.0,
        };
        let popup_left = PhysicalRect {
            x: 1600.0,
            y: 379.0,
            width: 248.0,
            height: 266.0,
        };
        assert_eq!(
            classify_hover_zone(1858.0, 512.0, icon_right, popup_left, 1.0, true),
            HoverZoneHit::Bridge
        );
        assert_eq!(
            classify_hover_zone(1865.0, 440.0, icon_right, popup_left, 1.0, true),
            HoverZoneHit::Outside
        );

        // High DPI (scale = 1.5)
        let icon_hd = PhysicalRect {
            x: 1700.0,
            y: 1044.0,
            width: 36.0,
            height: 36.0,
        };
        let popup_hd = PhysicalRect {
            x: 1532.0,
            y: 621.0,
            width: 372.0,
            height: 399.0,
        };
        // At 1.5x, margin_phys = 12px (anchor = 1032), popup_tol = 4.5px, icon_tol = 2.25px
        assert_eq!(
            classify_hover_zone(1718.0, 1026.0, icon_hd, popup_hd, 1.5, true),
            HoverZoneHit::Bridge
        );
        // Neighboring icon 10px away must still be Outside
        assert_eq!(
            classify_hover_zone(1688.0, 1062.0, icon_hd, popup_hd, 1.5, true),
            HoverZoneHit::Outside
        );
    }
}
