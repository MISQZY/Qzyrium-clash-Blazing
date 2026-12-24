use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_INVALID_PARAMETER};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, SetProcessWorkingSetSize, WaitForSingleObject, INFINITE,
    PROCESS_SYNCHRONIZE,
};

// Minimal FFI for APIs whose `windows` crate features (`SystemInformation`, `Memory`, `Console`)
// are not enabled in `crates/qzyrium-desktop/Cargo.toml` (`--locked`).
#[link(name = "kernel32")]
extern "system" {
    fn GetTickCount64() -> u64;
    fn QueryUnbiasedInterruptTime(unbiased_time: *mut u64) -> i32;
    fn GetProcessHeap() -> isize;
    fn HeapCompact(h_heap: isize, dw_flags: u32) -> usize;
    fn SetConsoleCtrlHandler(
        handler: Option<unsafe extern "system" fn(u32) -> i32>,
        add: i32,
    ) -> i32;
}

pub(crate) fn run_proxy_watchdog(parent_pid: u32, data_dir: std::path::PathBuf) {
    let should_restore = unsafe {
        match OpenProcess(PROCESS_SYNCHRONIZE, false, parent_pid) {
            Ok(handle) if !handle.is_invalid() => {
                let _ = WaitForSingleObject(handle, INFINITE);
                let _ = CloseHandle(handle);
                true
            }
            _ => {
                // Only restore if the parent PID is already gone (ERROR_INVALID_PARAMETER).
                // Never kill a live VPN's proxy if EDR/AV denied OpenProcess (ERROR_ACCESS_DENIED).
                GetLastError() == ERROR_INVALID_PARAMETER
            }
        }
    };
    if !should_restore {
        return;
    }
    // Parent exited (possibly killed via Task Manager / crash) — restore proxy cleanly
    // ONLY if the recovery journal still belongs to `parent_pid`.
    let _ = qzyrium_desktop::DesktopSysProxy::restore_if_owned_by(parent_pid, Some(&data_dir));
}

static WATCHDOG_CHILD: std::sync::Mutex<Option<std::process::Child>> = std::sync::Mutex::new(None);

pub(crate) fn ensure_proxy_watchdog_spawned(data_dir: &std::path::Path) {
    use std::os::windows::process::CommandExt;
    let Ok(mut guard) = WATCHDOG_CHILD.lock() else {
        return;
    };
    if let Some(ref mut child) = *guard {
        if matches!(child.try_wait(), Ok(None)) {
            return;
        }
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    const DETACHED_PROCESS: u32 = 0x00000008;
    if let Ok(child) = std::process::Command::new(exe)
        .arg("--proxy-watchdog")
        .arg(std::process::id().to_string())
        .arg(data_dir)
        .creation_flags(qzyrium_core::process::CREATE_NO_WINDOW | DETACHED_PROCESS)
        .spawn()
    {
        *guard = Some(child);
    }
}

/// Terminate the crash-recovery watchdog during a clean shutdown (after proxy was
/// already restored) so it never races with a newly launched elevated child or holds
/// an open executable handle in portable NSIS `$PLUGINSDIR`.
pub(crate) fn stop_proxy_watchdog() {
    if let Ok(mut guard) = WATCHDOG_CHILD.lock() {
        if let Some(mut child) = guard.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Returns `(total_ms_including_sleep, awake_ms_excluding_sleep)`.
pub(crate) fn sleep_clock_pair() -> (u64, u64) {
    unsafe {
        let total_ms = GetTickCount64();
        let mut unbiased_100ns = 0u64;
        let awake_ms = if QueryUnbiasedInterruptTime(&mut unbiased_100ns) != 0 {
            unbiased_100ns / 10_000
        } else {
            total_ms
        };
        (total_ms, awake_ms)
    }
}

pub(crate) fn trim_working_set() {
    unsafe {
        let heap = GetProcessHeap();
        if heap != 0 {
            let _ = HeapCompact(heap, 0);
        }
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

static CLEANUP_DATA_DIR: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
static POWER_WAKE_TX: std::sync::OnceLock<tokio::sync::watch::Sender<u64>> =
    std::sync::OnceLock::new();

pub(crate) fn subscribe_power_wake() -> tokio::sync::watch::Receiver<u64> {
    POWER_WAKE_TX
        .get_or_init(|| tokio::sync::watch::channel(0u64).0)
        .subscribe()
}

fn perform_emergency_proxy_cleanup() {
    if let Some(dir) = CLEANUP_DATA_DIR.get() {
        let _ =
            qzyrium_desktop::DesktopSysProxy::restore_if_owned_by(std::process::id(), Some(dir));
    }
}

unsafe extern "system" fn ctrl_handler(_ctrl_type: u32) -> i32 {
    perform_emergency_proxy_cleanup();
    0
}

unsafe extern "system" fn session_end_wndproc(
    hwnd: windows::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::Foundation::LRESULT;
    use windows::Win32::UI::WindowsAndMessaging::{
        DefWindowProcW, WM_ENDSESSION, WM_QUERYENDSESSION,
    };
    const WM_POWERBROADCAST: u32 = 0x0218;
    const PBT_APMRESUMESUSPEND: usize = 0x0007;
    const PBT_APMRESUMEAUTOMATIC: usize = 0x0012;
    match msg {
        WM_QUERYENDSESSION => LRESULT(1),
        WM_ENDSESSION => {
            if wparam.0 != 0 {
                perform_emergency_proxy_cleanup();
            }
            LRESULT(0)
        }
        WM_POWERBROADCAST
            if matches!(wparam.0, PBT_APMRESUMESUSPEND | PBT_APMRESUMEAUTOMATIC) =>
        {
            if let Some(tx) = POWER_WAKE_TX.get() {
                tx.send_modify(|n| *n = n.wrapping_add(1));
            }
            LRESULT(1)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub(crate) fn install_termination_proxy_cleanup(data_dir: std::path::PathBuf) {
    let _ = CLEANUP_DATA_DIR.set(data_dir);
    unsafe {
        let _ = SetConsoleCtrlHandler(Some(ctrl_handler), 1);
    }
    // Release GUI apps (`windows_subsystem = "windows"`) never receive SetConsoleCtrlHandler
    // events on Windows logoff/shutdown. Spawn a hidden top-level Win32 window to receive
    // WM_QUERYENDSESSION / WM_ENDSESSION and restore the system proxy reliably.
    std::thread::spawn(|| unsafe {
        use windows::core::w;
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows::Win32::UI::WindowsAndMessaging::*;
        let Ok(hinstance) = GetModuleHandleW(None) else {
            return;
        };
        let class_name = w!("QzyriumSessionEndCleanupClass");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(session_end_wndproc),
            hInstance: hinstance.into(),
            lpszClassName: class_name,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);
        let Ok(_hwnd) = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class_name,
            w!("QzyriumSessionCleanup"),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            None,
            None,
            hinstance,
            None,
        ) else {
            return;
        };
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
}

pub(crate) fn set_app_user_model_id() {
    let app_id = windows::core::HSTRING::from(qzyrium_desktop::APP_ID);
    unsafe {
        let _ = windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(
            windows::core::PCWSTR(app_id.as_ptr()),
        );
    }
}

pub(crate) fn is_window_minimized(window: &gpui::Window) -> bool {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::IsIconic;
    if let Ok(handle) = HasWindowHandle::window_handle(window) {
        if let RawWindowHandle::Win32(raw) = handle.as_raw() {
            let hwnd = HWND(raw.hwnd.get() as *mut _);
            return unsafe { IsIconic(hwnd).as_bool() };
        }
    }
    false
}

pub(crate) fn show_window(window: &gpui::Window, visible: bool) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        IsIconic, ShowWindowAsync, SW_HIDE, SW_RESTORE, SW_SHOW,
    };
    if let Ok(handle) = HasWindowHandle::window_handle(window) {
        if let RawWindowHandle::Win32(raw) = handle.as_raw() {
            let hwnd = HWND(raw.hwnd.get() as *mut _);
            // Use ShowWindowAsync so Win32 never re-enters WndProc synchronously while GPUI holds AppCell.
            unsafe {
                let cmd = if !visible {
                    SW_HIDE
                } else if IsIconic(hwnd).as_bool() {
                    SW_RESTORE
                } else {
                    SW_SHOW
                };
                let _ = ShowWindowAsync(hwnd, cmd);
            }
        }
    }
}
