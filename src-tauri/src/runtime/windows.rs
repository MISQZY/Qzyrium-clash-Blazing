use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, WebviewWindowBuilder};
use tokio::sync::Mutex;

pub struct WindowManager {
    operation: Mutex<()>,
    saved: Mutex<Option<tauri::utils::config::WindowConfig>>,
    pub releasing: AtomicBool,
    pub release_blocked: AtomicBool,
}
impl WindowManager {
    pub fn new() -> Self {
        Self {
            operation: Mutex::new(()),
            saved: Mutex::new(None),
            releasing: AtomicBool::new(false),
            release_blocked: AtomicBool::new(false),
        }
    }
}
impl Default for WindowManager {
    fn default() -> Self {
        Self::new()
    }
}

pub async fn show(app: &AppHandle) -> Result<(), String> {
    let state = app
        .try_state::<crate::runtime::AppState>()
        .ok_or("Application is not ready")?;
    let _operation = state.window_mgr.operation.lock().await;
    if state.shutting_down.load(Ordering::SeqCst) {
        return Err("Application is shutting down".into());
    }
    let window = match app.get_webview_window("main") {
        Some(window) => window,
        None => {
            state
                .window_mgr
                .release_blocked
                .store(false, Ordering::SeqCst);
            let config = state
                .window_mgr
                .saved
                .lock()
                .await
                .clone()
                .or_else(|| {
                    app.config()
                        .app
                        .windows
                        .iter()
                        .find(|window| window.label == "main")
                        .cloned()
                })
                .ok_or("Main window configuration is missing")?;
            WebviewWindowBuilder::from_config(app, &config)
                .map_err(|e| e.to_string())?
                .visible(true)
                .build()
                .map_err(|e| e.to_string())?
        }
    };
    window.show().map_err(|e| e.to_string())?;
    window.unminimize().map_err(|e| e.to_string())?;
    window.set_focus().map_err(|e| e.to_string())?;
    state.core_only.store(false, Ordering::SeqCst);
    let _ = app.emit("event:window-visibility", true);
    if let Some(tray) = app.try_state::<tauri::tray::TrayIcon>() { crate::tray::refresh_tray_menu(app, &tray, &state).await; }
    Ok(())
}

pub async fn toggle(app: &AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("main") {
        if window.is_visible().unwrap_or(false)
            && window.is_focused().unwrap_or(false)
            && !window.is_minimized().unwrap_or(false)
        {
            window.hide().map_err(|e| e.to_string())?;
            let _ = app.emit("event:window-visibility", false);
            return Ok(());
        }
    }
    show(app).await
}

pub async fn release(app: &AppHandle) -> Result<(), String> {
    let state = app
        .try_state::<crate::runtime::AppState>()
        .ok_or("Application is not ready")?;
    let _operation = state.window_mgr.operation.lock().await;
    if state.shutting_down.load(Ordering::SeqCst) {
        return Ok(());
    }
    if state.window_mgr.release_blocked.load(Ordering::SeqCst) {
        return Err("Save or close open editors before releasing the interface".into());
    }
    if let Some(window) = app.get_webview_window("main") {
        let mut config = app
            .config()
            .app
            .windows
            .iter()
            .find(|window| window.label == "main")
            .cloned()
            .ok_or("Main window configuration is missing")?;
        if let (Ok(size), Ok(factor)) = (window.inner_size(), window.scale_factor()) {
            let logical = size.to_logical::<f64>(factor);
            config.width = logical.width;
            config.height = logical.height;
        }
        config.maximized = window.is_maximized().unwrap_or(false);
        *state.window_mgr.saved.lock().await = Some(config);
        state.import_ready.store(false, Ordering::SeqCst);
        state.window_mgr.releasing.store(true, Ordering::SeqCst);
        state.core_only.store(true, Ordering::SeqCst);
        if let Err(error) = window.destroy() {
            state.window_mgr.releasing.store(false, Ordering::SeqCst);
            state.core_only.store(false, Ordering::SeqCst);
            return Err(error.to_string());
        }
        let gone = tokio::time::timeout(Duration::from_secs(3), async {
            while app.get_webview_window("main").is_some() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await;
        state.window_mgr.releasing.store(false, Ordering::SeqCst);
        gone.map_err(|_| "Timed out releasing the interface")?;
    }
    state.core_only.store(true, Ordering::SeqCst);
    let _ = app.emit("event:window-visibility", false);
    if let Some(tray) = app.try_state::<tauri::tray::TrayIcon>() { crate::tray::refresh_tray_menu(app, &tray, &state).await; }
    Ok(())
}

pub fn release_delay(settings: &serde_json::Value) -> Option<Duration> {
    if settings["general"]["autoReleaseWindow"] == true {
        return Some(Duration::from_secs(
            settings["general"]["autoReleaseWindowMinutes"]
                .as_u64()
                .unwrap_or(5)
                .clamp(1, 1440)
                * 60,
        ));
    }
    (settings["general"]["lowMemoryMode"] == true).then(|| Duration::from_secs(30))
}

pub async fn run(app: AppHandle) {
    let mut hidden_since = None::<Instant>;
    loop {
        tokio::time::sleep(Duration::from_secs(2)).await;
        let Some(state) = app.try_state::<crate::runtime::AppState>() else {
            continue;
        };
        if state.shutting_down.load(Ordering::SeqCst) {
            break;
        }
        let settings = state.settings_service.get_value().await;
        let hidden = app
            .get_webview_window("main")
            .is_some_and(|window| !window.is_visible().unwrap_or(true));
        if let (true, Some(delay)) = (
            hidden && !state.window_mgr.release_blocked.load(Ordering::SeqCst),
            release_delay(&settings),
        ) {
            let since = hidden_since.get_or_insert_with(Instant::now);
            if since.elapsed() >= delay {
                if let Err(error) = release(&app).await {
                    tracing::warn!("Cannot release interface: {error}");
                }
                hidden_since = None;
            }
        } else {
            hidden_since = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn release_policy_honors_explicit_delay_and_memory_mode() {
        assert_eq!(release_delay(&json!({"general":{}})), None);
        assert_eq!(
            release_delay(&json!({"general":{"lowMemoryMode":true}})),
            Some(Duration::from_secs(30))
        );
        assert_eq!(
            release_delay(
                &json!({"general":{"lowMemoryMode":true,"autoReleaseWindow":true,"autoReleaseWindowMinutes":2}})
            ),
            Some(Duration::from_secs(120))
        );
    }
}
