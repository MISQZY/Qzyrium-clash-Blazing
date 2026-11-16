use tauri::{AppHandle, Manager};

#[cfg(windows)]
static OBSERVER_WINDOW: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

#[cfg(all(windows, debug_assertions))]
pub fn inject_test_event(suspend: bool) -> Result<(), String> {
    use windows::Win32::{Foundation::{HWND, LPARAM, WPARAM}, UI::WindowsAndMessaging::{IsWindow, PostMessageW, WM_POWERBROADCAST}};
    let window = HWND(OBSERVER_WINDOW.load(std::sync::atomic::Ordering::SeqCst) as *mut _);
    unsafe {
        if !IsWindow(window).as_bool() { return Err("Power observer window is unavailable".into()); }
        PostMessageW(window, WM_POWERBROADCAST, WPARAM(if suspend {4} else {18}), LPARAM(0)).map_err(|e| e.to_string())
    }
}


#[derive(Clone, Copy)]
enum PowerEvent {
    Suspend,
    Resume,
}

#[cfg(windows)]
pub fn start(app: AppHandle) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::{
        Foundation::*, System::LibraryLoader::GetModuleHandleW, UI::WindowsAndMessaging::*,
    };
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<PowerEvent>();
    std::thread::Builder::new()
        .name("power-events".into())
        .spawn(move || {
            unsafe extern "system" fn procedure(
                hwnd: HWND,
                message: u32,
                wparam: WPARAM,
                lparam: LPARAM,
            ) -> LRESULT {
                if message == WM_NCCREATE {
                    let create = &*(lparam.0 as *const CREATESTRUCTW);
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, create.lpCreateParams as isize);
                }
                if message == WM_POWERBROADCAST {
                    let sender = GetWindowLongPtrW(hwnd, GWLP_USERDATA)
                        as *const tokio::sync::mpsc::UnboundedSender<PowerEvent>;
                    if !sender.is_null() {
                        let event = match wparam.0 {
                            4 => Some(PowerEvent::Suspend),
                            7 | 18 => Some(PowerEvent::Resume),
                            _ => None,
                        };
                        if let Some(event) = event {
                            let _ = (*sender).send(event);
                        }
                    }
                    return LRESULT(1);
                }
                if message == WM_NCDESTROY {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                }
                DefWindowProcW(hwnd, message, wparam, lparam)
            }
            let run = || -> windows::core::Result<()> {
                // A hidden top-level window receives WM_POWERBROADCAST independently
                // of the WebView, including while the interface has been released.
                let name: Vec<u16> = format!("Qzyrium power observer {}", std::process::id())
                    .encode_utf16()
                    .chain(Some(0))
                    .collect();
                let sender = Box::new(tx);
                unsafe {
                    let instance = GetModuleHandleW(None)?;
                    let class = WNDCLASSW {
                        lpfnWndProc: Some(procedure),
                        hInstance: instance.into(),
                        lpszClassName: PCWSTR(name.as_ptr()),
                        ..Default::default()
                    };
                    if RegisterClassW(&class) == 0 {
                        return Err(windows::core::Error::from_win32());
                    }
                    let window = CreateWindowExW(
                        WINDOW_EX_STYLE::default(),
                        PCWSTR(name.as_ptr()),
                        PCWSTR(name.as_ptr()),
                        WINDOW_STYLE::default(),
                        0,
                        0,
                        0,
                        0,
                        None,
                        None,
                        instance,
                        Some(
                            (&*sender as *const tokio::sync::mpsc::UnboundedSender<PowerEvent>)
                                .cast(),
                        ),
                    )?;
                    OBSERVER_WINDOW.store(window.0 as isize, std::sync::atomic::Ordering::SeqCst);
                    tracing::info!("Native power observer ready for process {}", std::process::id());
                let mut message = MSG::default();
                    while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                        let _ = TranslateMessage(&message);
                        DispatchMessageW(&message);
                    }
                    OBSERVER_WINDOW.store(0, std::sync::atomic::Ordering::SeqCst);
                    tracing::info!("Native power observer message loop stopped");
                }
                Ok(())
            };
            if let Err(error) = run() {
                tracing::error!("Power observer failed: {error}");
            }
        })
        .map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn(async move {
        let mut suspended = false;
        while let Some(event) = rx.recv().await {
            let Some(state) = app.try_state::<crate::runtime::AppState>() else {
                continue;
            };
            if state
                .shutting_down
                .load(std::sync::atomic::Ordering::SeqCst)
            {
                break;
            }
            match event {
                PowerEvent::Suspend if !suspended => {
                    suspended = true;
                    state
                        .power_mgr
                        .on_suspend(
                            state.process_mgr.get_state().await == crate::core::CoreState::Running,
                        )
                        .await;
                }
                PowerEvent::Resume if suspended => {
                    suspended = false;
                    state.power_mgr.on_resume(app.clone()).await;
                }
                _ => {}
            }
        }
    });
    Ok(())
}

#[cfg(not(windows))]
pub fn start(app: AppHandle) -> Result<(), String> {
    // Monotonic/wall-clock gaps also cover suspend on systems without a native
    // power event adapter. Check API health before attempting a reconnection.
    tauri::async_runtime::spawn(async move {
        let mut last = std::time::SystemTime::now();
        let mut was_running = false;
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            let Some(state) = app.try_state::<crate::runtime::AppState>() else {
                continue;
            };
            if state
                .shutting_down
                .load(std::sync::atomic::Ordering::SeqCst)
            {
                break;
            }
            let now = std::time::SystemTime::now();
            if now.duration_since(last).unwrap_or_default() > std::time::Duration::from_secs(15) {
                state.power_mgr.on_suspend(was_running).await;
                state.power_mgr.on_resume(app.clone()).await;
            }
            was_running = state.process_mgr.get_state().await == crate::core::CoreState::Running;
            last = now;
        }
    });
    Ok(())
}
