use super::DesktopBridgeHooks;
#[cfg(windows)]
use crate::paths::locate_service_exe;
use anyhow::Result;
use std::path::Path;
#[cfg(windows)]
use std::time::Duration;
#[cfg(windows)]
use tracing::info;

#[cfg(windows)]
fn cached_sha256_file(path: &Path) -> Result<String> {
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::sync::{Mutex, OnceLock};
    use std::time::SystemTime;

    type CacheKey = (PathBuf, Option<SystemTime>, u64);
    static CACHE: OnceLock<Mutex<HashMap<CacheKey, String>>> = OnceLock::new();

    let meta = std::fs::metadata(path)?;
    let key = (path.to_path_buf(), meta.modified().ok(), meta.len());
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock() {
        if let Some(sha) = guard.get(&key) {
            return Ok(sha.clone());
        }
    }
    let sha = qzyrium_core::atomic::sha256_file(path)?;
    if let Ok(mut guard) = cache.lock() {
        if guard.len() >= 16 {
            guard.clear();
        }
        guard.insert(key, sha.clone());
    }
    Ok(sha)
}

#[derive(Clone, Copy)]
pub(super) enum ServiceSyncMode {
    /// Ensure `QzyriumTunService` is installed, matches the app version, and is pinned to `binary_path`.
    #[cfg_attr(not(windows), allow(dead_code))]
    EnsureInstalled,
    /// Sync `binary_path` into an already-installed `QzyriumTunService` ONLY when TUN mode is enabled
    /// or the service is currently active (unless `force` is true, e.g. during rollback).
    SyncIfInstalled {
        #[cfg_attr(not(windows), allow(dead_code))]
        force: bool,
    },
}

impl DesktopBridgeHooks {
    #[cfg(windows)]
    async fn wait_for_service_ready_with_hash(
        &self,
        expected_sha: &str,
        require_exact_service_revision: bool,
    ) -> Result<()> {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        while tokio::time::Instant::now() < deadline {
            if let Ok(st) =
                qzyrium_service::client::ping_with_timeout(Duration::from_millis(500)).await
            {
                let ver_ok = st.protocol_version == qzyrium_service::protocol::PROTOCOL_VERSION
                    && (!require_exact_service_revision || st.is_compatible_revision());
                if ver_ok && st.mihomo_sha256.eq_ignore_ascii_case(expected_sha) {
                    return Ok(());
                }
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        anyhow::bail!("Qzyrium TUN Service installed but did not respond on IPC pipe")
    }

    /// Unified TUN service readiness & binary sync helper.
    /// Sets `*svc_updated = true` as soon as the elevated helper succeeds so callers can roll back
    /// the previous service binary even if the post-sync readiness check fails.
    pub(super) async fn ensure_or_sync_tun_service(
        &self,
        binary_path: &Path,
        mode: ServiceSyncMode,
        svc_updated: Option<&mut bool>,
    ) -> Result<()> {
        #[cfg(windows)]
        {
            let ensure_installed = matches!(mode, ServiceSyncMode::EnsureInstalled);
            if let ServiceSyncMode::SyncIfInstalled { force } = mode {
                if !force {
                    let s = self.settings.get_value().await;
                    let tun_en = s["kernel"]["tun"]["enable"].as_bool().unwrap_or(false);
                    let using_svc = self.using_service.load(std::sync::atomic::Ordering::SeqCst);
                    if !tun_en && !using_svc {
                        return Ok(());
                    }
                }
                let installed =
                    tokio::task::spawn_blocking(qzyrium_service::installer::is_service_installed)
                        .await
                        .unwrap_or(false);
                if !installed {
                    return Ok(());
                }
            } else if !binary_path.is_file() {
                anyhow::bail!("Core binary for the selected channel is not installed");
            }

            let bin_for_hash = binary_path.to_path_buf();
            let local_sha = tokio::task::spawn_blocking(move || cached_sha256_file(&bin_for_hash))
                .await
                .map_err(|e| anyhow::anyhow!("SHA-256 task panicked: {e}"))??;

            let ping_timeout = if ensure_installed {
                Duration::from_secs(2)
            } else {
                Duration::from_millis(800)
            };
            let mut ping_res = qzyrium_service::client::ping_with_timeout(ping_timeout).await;
            if ping_res.is_err() && ensure_installed {
                // On cold Windows boot (`SERVICE_AUTO_START`), the service may still be in
                // `SERVICE_START_PENDING` or binding its Named Pipe for a few seconds. Wait for it
                // instead of showing a spurious UAC prompt.
                let boot_deadline = tokio::time::Instant::now() + Duration::from_secs(8);
                while tokio::time::Instant::now() < boot_deadline {
                    if self
                        .shutting_down
                        .load(std::sync::atomic::Ordering::SeqCst)
                    {
                        anyhow::bail!("Application is shutting down");
                    }
                    let starting_or_running = tokio::task::spawn_blocking(
                        qzyrium_service::installer::is_service_starting_or_running,
                    )
                    .await
                    .unwrap_or(false);
                    if !starting_or_running {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(250)).await;
                    if self
                        .shutting_down
                        .load(std::sync::atomic::Ordering::SeqCst)
                    {
                        anyhow::bail!("Application is shutting down");
                    }
                    ping_res =
                        qzyrium_service::client::ping_with_timeout(Duration::from_millis(500))
                            .await;
                    if ping_res.is_ok() {
                        break;
                    }
                }
            }
            let version_matches = |st: &qzyrium_service::protocol::ServiceStatus| {
                st.is_compatible_revision()
            };
            if let Ok(ref st) = ping_res {
                if version_matches(st) && st.mihomo_sha256.eq_ignore_ascii_case(&local_sha) {
                    return Ok(());
                }
            }

            let needs_full_install = match ping_res {
                Ok(ref st) => !version_matches(st),
                Err(_) => ensure_installed,
            };

            let Some(svc_exe) = locate_service_exe() else {
                if ensure_installed {
                    anyhow::bail!(
                        "TUN mode requires Qzyrium TUN Service (qzyrium-service.exe) or Administrator privileges on Windows"
                    );
                } else {
                    anyhow::bail!(
                        "Qzyrium TUN Service is installed but qzyrium-service.exe could not be located to sync the core binary"
                    );
                }
            };

            if self
                .shutting_down
                .load(std::sync::atomic::Ordering::SeqCst)
            {
                anyhow::bail!("Application is shutting down");
            }
            let bin_for_uac = binary_path.to_path_buf();
            if needs_full_install {
                let geo_dir = self.run_dir.clone();
                if ensure_installed {
                    let gd = geo_dir.clone();
                    let _ = tokio::task::spawn_blocking(move || {
                        qzyrium_desktop::process_manager::install_geo_resources(&gd);
                    })
                    .await;
                }
                tokio::task::spawn_blocking(move || {
                    qzyrium_service::installer::request_install_via_uac(
                        &svc_exe,
                        &bin_for_uac,
                        Some(&geo_dir),
                    )
                })
                .await
                .map_err(|e| anyhow::anyhow!("TUN service installation task panicked: {e}"))??;
            } else {
                tokio::task::spawn_blocking(move || {
                    qzyrium_service::installer::request_update_mihomo_via_uac(
                        &svc_exe,
                        &bin_for_uac,
                    )
                })
                .await
                .map_err(|e| anyhow::anyhow!("TUN service binary sync task panicked: {e}"))??;
            }

            if let Some(flag) = svc_updated {
                *flag = true;
            }
            self.wait_for_service_ready_with_hash(&local_sha, ensure_installed || needs_full_install)
                .await
        }
        #[cfg(not(windows))]
        {
            let _ = (binary_path, mode, svc_updated);
            Ok(())
        }
    }

    #[cfg(windows)]
    pub(crate) async fn stop_service_core_if_running(&self, force: bool) -> Result<()> {
        let should_stop = if force {
            true
        } else {
            let svc_running =
                tokio::task::spawn_blocking(qzyrium_service::installer::is_service_running)
                    .await
                    .unwrap_or(false);
            svc_running
                && qzyrium_service::client::status()
                    .await
                    .is_ok_and(|s| s.core_running)
        };
        if should_stop {
            qzyrium_service::client::stop_core().await?;
            info!("Stopped Mihomo core via Qzyrium TUN Service");
        }
        Ok(())
    }
}
