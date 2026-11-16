pub mod app_updater;
pub mod backup;
pub mod diagnostics;
pub mod logging;

pub use app_updater::{
    compare_versions, is_stable_version, AppUpdateManager, AppUpdaterStatus, WhatsNewEntry,
    WhatsNewPayload,
};
pub use backup::{apply_pending_backup, parse_backup, stage_backup_restore, Backup, BackupProfile};
pub use diagnostics::{create_diagnostics, redact_diagnostic_log, DiagnosticsInput};
pub use logging::{AppLogging, LogFile};

use crate::runtime::AppState;
use anyhow::{Context, Result};
use std::{fs, path::PathBuf};
use tauri::AppHandle;
use tauri_plugin_dialog::DialogExt;
use tokio::sync::Mutex;

pub struct MaintenanceManager {
    exclusive_lock: Mutex<()>,
}

impl Default for MaintenanceManager {
    fn default() -> Self {
        Self {
            exclusive_lock: Mutex::new(()),
        }
    }
}

impl MaintenanceManager {
    pub async fn export_backup(
        &self,
        app: &AppHandle,
        state: &AppState,
        override_path: Option<PathBuf>,
    ) -> Result<bool> {
        let _guard = self.exclusive_lock.lock().await;

        let save_path = if let Some(path) = override_path {
            path
        } else {
            let (tx, rx) = tokio::sync::oneshot::channel();
            let default_name = format!(
                "qzyrium-backup-{}.json",
                chrono::Utc::now().format("%Y-%m-%d")
            );
            app.dialog()
                .file()
                .set_title("Export backup")
                .set_file_name(default_name)
                .add_filter("JSON", &["json"])
                .save_file(move |path| {
                    let _ = tx.send(path);
                });
            let Some(file_path) = rx.await.ok().flatten() else {
                return Ok(false);
            };
            file_path.into_path()?
        };

        let settings = state.settings_service.get_value().await;
        let profile_items = state.profile_repo.get_list().await;
        let mut profiles = Vec::new();
        for profile in profile_items {
            let content = state
                .profile_repo
                .get_raw_config(&profile.id)
                .await?
                .unwrap_or_default();
            profiles.push(BackupProfile { profile, content });
        }
        let (themes, _) = state.theme_store.list_themes();

        let backup = Backup {
            format: "qzyrium-backup".into(),
            version: 1,
            created_at: chrono::Utc::now().to_rfc3339(),
            settings,
            profiles,
            themes,
        };

        let content = serde_json::to_string_pretty(&backup)?;
        // Validate before writing
        parse_backup(&content)?;

        if let Some(parent) = save_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&save_path, content.as_bytes())?;
        Ok(true)
    }

    pub async fn import_backup(
        &self,
        app: &AppHandle,
        state: &AppState,
        override_path: Option<PathBuf>,
    ) -> Result<bool> {
        let _guard = self.exclusive_lock.lock().await;
        let _is_override = override_path.is_some();

        let open_path = if let Some(path) = override_path {
            path
        } else {
            let (tx, rx) = tokio::sync::oneshot::channel();
            app.dialog()
                .file()
                .set_title("Restore backup")
                .add_filter("JSON", &["json"])
                .pick_file(move |path| {
                    let _ = tx.send(path);
                });
            let Some(file_path) = rx.await.ok().flatten() else {
                return Ok(false);
            };
            file_path.into_path()?
        };

        let content = fs::read_to_string(&open_path).context("Failed to read backup file")?;
        let backup = parse_backup(&content)?;

        let confirmed = if cfg!(test) || _is_override {
            true
        } else {
            let (tx, rx) = tokio::sync::oneshot::channel();
            app.dialog()
                .message("Replace the current settings and profiles with this backup? The application will restart. Keep a backup of your current configuration if you want to return to it later.")
                .title("Restore backup")
                .buttons(tauri_plugin_dialog::MessageDialogButtons::OkCancel)
                .show(move |res| {
                    let _ = tx.send(res);
                });
            rx.await.unwrap_or(false)
        };

        if !confirmed {
            return Ok(false);
        }

        stage_backup_restore(&state.data_dir, &backup)?;
        #[cfg(not(test))]
        if !_is_override {
            app.restart();
        }
        Ok(true)
    }

    pub async fn export_diagnostics(
        &self,
        app: &AppHandle,
        state: &AppState,
        override_path: Option<PathBuf>,
    ) -> Result<bool> {
        let _guard = self.exclusive_lock.lock().await;

        let save_path = if let Some(path) = override_path {
            path
        } else {
            let (tx, rx) = tokio::sync::oneshot::channel();
            let default_name = format!(
                "qzyrium-diagnostics-{}.zip",
                chrono::Utc::now().format("%Y-%m-%d")
            );
            app.dialog()
                .file()
                .set_title("Export diagnostics")
                .set_file_name(default_name)
                .add_filter("ZIP", &["zip"])
                .save_file(move |path| {
                    let _ = tx.send(path);
                });
            let Some(file_path) = rx.await.ok().flatten() else {
                return Ok(false);
            };
            file_path.into_path()?
        };

        let app_version = app.package_info().version.to_string();
        let is_running = state.process_mgr.get_state().await == crate::core::CoreState::Running;
        let core_status = if is_running { "running".into() } else { "stopped".into() };
        let client = state.api_client.lock().await.clone();
        let binary = crate::core::resources::resolve_mihomo_path(app, &state.data_dir);
        let ver_val = crate::core::service::CoreService::get_version(&client, is_running, &binary).await;
        let core_version = ver_val["version"].as_str().unwrap_or("unknown").to_string();

        let settings = state.settings_service.get_value().await;
        let profile_items = state.profile_repo.get_list().await;
        let mut profiles = Vec::new();
        for profile in profile_items {
            let content = state
                .profile_repo
                .get_raw_config(&profile.id)
                .await?
                .unwrap_or_default();
            profiles.push(BackupProfile { profile, content });
        }

        let zip_bytes = create_diagnostics(DiagnosticsInput {
            app_version,
            core_version,
            core_status,
            settings,
            profiles,
            logs_dir: state.data_dir.join("logs"),
        })?;

        if let Some(parent) = save_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&save_path, zip_bytes)?;
        Ok(true)
    }

    pub async fn open_config_file(
        &self,
        app: &AppHandle,
        override_path: Option<PathBuf>,
    ) -> Result<Option<(String, String)>> {
        let path = if let Some(p) = override_path {
            p
        } else {
            let (tx, rx) = tokio::sync::oneshot::channel();
            app.dialog()
                .file()
                .set_title("Open Configuration File")
                .add_filter("JSON", &["json"])
                .pick_file(move |path| {
                    let _ = tx.send(path);
                });
            let Some(file_path) = rx.await.ok().flatten() else {
                return Ok(None);
            };
            file_path.into_path()?
        };
        let file_name = path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "config.json".into());
        let content = fs::read_to_string(&path)?;
        Ok(Some((file_name, content)))
    }

    pub async fn save_config_file(
        &self,
        app: &AppHandle,
        default_file_name: &str,
        content: &str,
    ) -> Result<bool> {
        let path = if std::path::Path::new(default_file_name).is_absolute() {
            PathBuf::from(default_file_name)
        } else {
            let (tx, rx) = tokio::sync::oneshot::channel();
            app.dialog()
                .file()
                .set_title("Save Configuration File")
                .set_file_name(default_file_name)
                .add_filter("JSON", &["json"])
                .save_file(move |path| {
                    let _ = tx.send(path);
                });
            let Some(file_path) = rx.await.ok().flatten() else {
                return Ok(false);
            };
            file_path.into_path()?
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, content.as_bytes())?;
        Ok(true)
    }
}
