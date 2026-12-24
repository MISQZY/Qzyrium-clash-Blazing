#[cfg(windows)]
use crate::win_sys;
use gpui::{GraphicalEnvironment, WindowingRequest};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tracing::warn;

pub(super) struct WarmPopup {
    pub(super) handle: gpui::AnyWindowHandle,
    #[cfg(windows)]
    pub(super) hwnd: isize,
    #[cfg(windows)]
    pub(super) scale: f32,
    pub(super) visible: bool,
}

pub(super) struct DwellGuard {
    pub(super) dwell_gen: Arc<AtomicU64>,
    pub(super) my_gen: u64,
}

impl Drop for DwellGuard {
    fn drop(&mut self) {
        let _ = self
            .dwell_gen
            .compare_exchange(self.my_gen, 0, Ordering::SeqCst, Ordering::SeqCst);
    }
}

#[cfg(any(windows, all(target_os = "linux", target_env = "gnu")))]
pub(super) fn trim_process_memory() {
    #[cfg(windows)]
    win_sys::trim_working_set();
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    unsafe {
        libc::malloc_trim(0);
    }
}

pub(super) fn schedule_memory_trim_guarded(
    cx: &mut gpui::AsyncApp,
    delay_ms: u64,
    gen_watch: Arc<AtomicU64>,
    expected_gen: u64,
) {
    #[cfg(any(windows, all(target_os = "linux", target_env = "gnu")))]
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(Duration::from_millis(delay_ms))
            .await;
        if gen_watch.load(Ordering::SeqCst) == expected_gen {
            trim_process_memory();
        }
    })
    .detach();
    #[cfg(not(any(windows, all(target_os = "linux", target_env = "gnu"))))]
    let _ = (cx, delay_ms, gen_watch, expected_gen);
}

pub(super) fn close_any_window(handle: gpui::AnyWindowHandle, cx: &mut gpui::AsyncApp) {
    let _ = handle.update(cx, |_, window, _| {
        window.remove_window();
    });
}

pub(super) async fn ensure_windowed(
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

pub(super) async fn detach_gpu_if_empty_and_trim(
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
