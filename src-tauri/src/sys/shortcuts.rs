use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
use tokio::sync::Mutex;

const ACTIONS: &[&str] = &[
    "showWindow",
    "sysProxy",
    "tun",
    "ruleMode",
    "globalMode",
    "directMode",
];

pub struct ShortcutManager {
    recording: AtomicBool,
    shortcuts: Mutex<HashMap<String, String>>,
    operation: Mutex<()>,
}

pub fn parse_shortcuts(value: &serde_json::Value) -> Result<HashMap<String, String>, String> {
    let mut result = HashMap::new();
    let mut ids = std::collections::HashSet::new();
    for (action, accelerator) in value.as_object().ok_or("Shortcuts must be an object")? {
        if !ACTIONS.contains(&action.as_str()) {
            return Err(format!("Unknown shortcut action: {action}"));
        }
        let accelerator = accelerator
            .as_str()
            .ok_or("Shortcut must be a string")?
            .trim();
        if accelerator.is_empty() {
            continue;
        }
        let shortcut: Shortcut = accelerator
            .parse()
            .map_err(|e| format!("Invalid shortcut: {e}"))?;
        if !ids.insert(shortcut.id()) {
            return Err("Duplicate keyboard shortcut".into());
        }
        result.insert(action.clone(), accelerator.to_string());
    }
    Ok(result)
}

impl ShortcutManager {
    pub fn new() -> Self {
        Self {
            recording: AtomicBool::new(false),
            shortcuts: Mutex::new(HashMap::new()),
            operation: Mutex::new(()),
        }
    }
    pub fn is_recording(&self) -> bool {
        self.recording.load(Ordering::SeqCst)
    }
    pub fn set_recording(&self, recording: bool) {
        self.recording.store(recording, Ordering::SeqCst);
    }

    fn register(
        app: &AppHandle,
        shortcuts: HashMap<String, String>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), String>> + Send>> {
        let app = app.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                app.global_shortcut()
                    .unregister_all()
                    .map_err(|e| e.to_string())?;
                for (action, accelerator) in shortcuts {
                    if let Err(error) = app.global_shortcut().on_shortcut(
                        accelerator.as_str(),
                        move |app, _, event| {
                            if event.state != ShortcutState::Pressed {
                                return;
                            }
                            let app = app.clone();
                            let action = action.clone();
                            tauri::async_runtime::spawn(async move {
                                if let Some(state) = app.try_state::<crate::runtime::AppState>() {
                                    state.shortcut_mgr.trigger(&app, &action).await;
                                }
                            });
                        },
                    ) {
                        let _ = app.global_shortcut().unregister_all();
                        return Err(error.to_string());
                    }
                }
                Ok(())
            })
            .await
            .map_err(|e| e.to_string())?
        })
    }

    pub async fn configure(
        &self,
        app: &AppHandle,
        shortcuts: HashMap<String, String>,
    ) -> Result<(), String> {
        let _operation = self.operation.lock().await;
        let previous = self.shortcuts.lock().await.clone();
        if !self.is_recording() {
            if let Err(error) = Self::register(app, shortcuts.clone()).await {
                Self::register(app, previous)
                    .await
                    .map_err(|restore| format!("{error}; restoring shortcuts failed: {restore}"))?;
                return Err(error);
            }
        }
        *self.shortcuts.lock().await = shortcuts;
        Ok(())
    }

    pub async fn set_recording_with_app(
        &self,
        app: &AppHandle,
        recording: bool,
    ) -> Result<(), String> {
        let _operation = self.operation.lock().await;
        if self.is_recording() == recording {
            return Ok(());
        }
        if recording {
            self.set_recording(true);
            if let Err(error) = Self::register(app, HashMap::new()).await {
                self.set_recording(false);
                return Err(error);
            }
        } else {
            Self::register(app, self.shortcuts.lock().await.clone()).await?;
            self.set_recording(false);
        }
        Ok(())
    }

    pub async fn trigger(&self, app: &AppHandle, action: &str) {
        if self.is_recording() {
            return;
        }
        let Some(state) = app.try_state::<crate::runtime::AppState>() else {
            return;
        };
        if action == "showWindow" {
            if let Err(error) = crate::runtime::windows::show(app).await {
                let _ = app.emit("event:warning", error);
            }
            return;
        }
        let settings = state.settings_service.get_value().await;
        let patch = match action {
            "sysProxy" => {
                serde_json::json!({"sysProxy": {"enable": settings["sysProxy"]["enable"] != true}, "kernel": {"tun": {"enable": false}}})
            }
            "tun" => {
                serde_json::json!({"kernel": {"tun": {"enable": settings["kernel"]["tun"]["enable"] != true}}})
            }
            "ruleMode" | "globalMode" | "directMode" => {
                let mode = match action {
                    "globalMode" => "global",
                    "directMode" => "direct",
                    _ => "rule",
                };
                serde_json::json!({"kernel": {"mode": mode}})
            }
            _ => return,
        };
        if let Err(error) = crate::core::runtime_settings::update(app, &state, patch).await {
            let _ = app.emit("event:warning", error);
        }
        if let Some(tray) = app.try_state::<tauri::tray::TrayIcon>() {
            crate::tray::refresh_tray_menu(app, &tray, &state).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn shortcut_configuration_rejects_conflicts_and_invalid_actions() {
        assert!(parse_shortcuts(&json!({"showWindow":"Ctrl+Alt+S"})).is_ok());
        assert!(parse_shortcuts(&json!({"showWindow":"Ctrl+Alt+S", "tun":"Alt+Ctrl+S"})).is_err());
        assert!(parse_shortcuts(&json!({"unknown":"Ctrl+S"})).is_err());
        assert!(parse_shortcuts(&json!({"tun":"not-a-key"})).is_err());
        assert!(parse_shortcuts(&json!({"tun":false})).is_err());
    }
}
