use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::Mutex;
use tracing::info;

pub struct ShortcutManager {
    recording: AtomicBool,
    shortcuts: Mutex<HashMap<String, String>>,
}

impl ShortcutManager {
    pub fn new() -> Self {
        Self {
            recording: AtomicBool::new(false),
            shortcuts: Mutex::new(HashMap::new()),
        }
    }

    pub fn is_recording(&self) -> bool {
        self.recording.load(Ordering::SeqCst)
    }

    pub fn set_recording(&self, recording: bool) {
        self.recording.store(recording, Ordering::SeqCst);
    }

    pub async fn apply_shortcuts(&self, new_shortcuts: HashMap<String, String>) {
        let mut guard = self.shortcuts.lock().await;
        *guard = new_shortcuts;
    }

    pub async fn trigger(&self, app: &AppHandle, action: &str) {
        if self.is_recording() {
            return;
        }

        info!("Triggering shortcut action: {action}");
        let state = match app.try_state::<crate::commands::AppState>() {
            Some(s) => s,
            None => return,
        };

        match action {
            "showWindow" => {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.show();
                    let _ = w.unminimize();
                    let _ = w.set_focus();
                    let _ = app.emit("event:window-visibility", true);
                }
            }
            "sysProxy" => {
                let current = state.sys_proxy.lock().await.get_status().unwrap_or(false);
                let _ = state.sys_proxy.lock().await.set_proxy(!current);
                let _ = state.settings_service.update_value(serde_json::json!({
                    "sysProxy": { "enable": !current }
                })).await;
            }
            "tun" => {
                let settings = state.settings_service.get_value().await;
                let current_tun = settings.pointer("/kernel/tun/enable").and_then(|v| v.as_bool()).unwrap_or(false);
                let _ = state.settings_service.update_value(serde_json::json!({
                    "kernel": { "tun": { "enable": !current_tun } }
                })).await;
            }
            "ruleMode" | "globalMode" | "directMode" => {
                let mode = match action {
                    "globalMode" => "global",
                    "directMode" => "direct",
                    _ => "rule",
                };
                let _ = state.settings_service.update_value(serde_json::json!({
                    "kernel": { "mode": mode }
                })).await;
            }
            _ => {}
        }
    }
}
