use super::service_sync::ServiceSyncMode;
use super::DesktopBridgeHooks;
use crate::paths::{channel_dir, core_binary_name, locate_sidecar_for_channel};
use anyhow::Result;
use qzyrium_core::atomic::rename_with_retry;
use qzyrium_core::updater::{
    download_and_install_core_for_source_with_proxy, resolve_core_source_from_settings,
};
use qzyrium_desktop::MihomoSupervisor;
use std::future::Future;
use std::path::{Path, PathBuf};

fn is_recognized_core_version(version: &str) -> bool {
    let lower = version.trim().to_ascii_lowercase();
    if matches!(lower.as_str(), "" | "unknown" | "not installed") {
        return false;
    }
    lower.contains("mihomo")
        || lower.contains("prizrak")
        || lower.contains("clash")
        || lower.contains("meta")
}

impl DesktopBridgeHooks {
    async fn validate_candidate_binary(&self, candidate: &MihomoSupervisor) -> Result<String> {
        let version = candidate.get_binary_version().await;
        anyhow::ensure!(
            is_recognized_core_version(&version),
            "Invalid Mihomo-compatible core binary (failed `-v` check)"
        );
        if self.config_path.exists() {
            candidate
                .validate_config(&self.run_dir, &self.config_path)
                .await?;
        } else {
            tokio::fs::create_dir_all(&self.run_dir).await?;
            let run_dir = self.run_dir.clone();
            let temp_cfg =
                tokio::task::spawn_blocking(move || -> Result<tempfile::NamedTempFile> {
                    use std::io::Write;
                    let mut f = tempfile::Builder::new()
                        .prefix(".validate-bin-")
                        .suffix(".yaml")
                        .tempfile_in(&run_dir)?;
                    f.write_all(b"mixed-port: 0\nproxies: []\nrules:\n  - MATCH,DIRECT\n")?;
                    f.flush()?;
                    Ok(f)
                })
                .await??;
            candidate
                .validate_config(&self.run_dir, temp_cfg.path())
                .await?;
        }
        Ok(version)
    }

    /// Transactionally swap the active core binary (optionally moving files in `prepare_target`),
    /// sync `QzyriumTunService` if applicable, and restart the core if it was running — rolling back
    /// files, active binary path, service binary, and running core on any failure.
    /// Caller must already hold `self.operation`.
    async fn transactional_binary_swap<F, Fut, R, RFut>(
        &self,
        label: &'static str,
        previous: PathBuf,
        target: PathBuf,
        running: bool,
        prepare_target: F,
        rollback_target: R,
    ) -> Result<()>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<()>>,
        R: FnOnce() -> RFut,
        RFut: Future<Output = ()>,
    {
        if running {
            self.stop_core_impl().await?;
        }
        let mut svc_updated = false;
        let swap_res: Result<()> = async {
            prepare_target().await?;
            self.set_active_binary(target.clone()).await;
            self.ensure_or_sync_tun_service(
                &target,
                ServiceSyncMode::SyncIfInstalled { force: false },
                Some(&mut svc_updated),
            )
            .await?;
            if running {
                self.start_core_impl().await?;
            }
            Ok(())
        }
        .await;

        if let Err(failure) = swap_res {
            rollback_target().await;
            self.set_active_binary(previous.clone()).await;
            if svc_updated && previous.is_file() {
                let _ = self
                    .ensure_or_sync_tun_service(
                        &previous,
                        ServiceSyncMode::SyncIfInstalled { force: true },
                        None,
                    )
                    .await;
            }
            if running {
                self.start_core_impl().await.map_err(|rollback| {
                    anyhow::anyhow!(
                        "{label} failed: {failure}. Restarting previous core failed: {rollback}"
                    )
                })?;
            }
            return Err(failure);
        }
        Ok(())
    }

    async fn install_staged_core_binary(&self, dir: &Path, candidate: PathBuf) -> Result<String> {
        let check = MihomoSupervisor::with_binary(candidate.clone());
        let version = self.validate_candidate_binary(&check).await?;
        self.run_serialized_op(true, || async {
            let previous = self.supervisor.binary_path().await;
            let name = core_binary_name();
            let dest = dir.join(name);
            let backup = dir.join(format!("{name}.previous"));
            let had_user_binary = dest.try_exists()?;
            if had_user_binary {
                let d = dest.clone();
                let b = backup.clone();
                tokio::task::spawn_blocking(move || std::fs::copy(&d, &b)).await??;
            }
            let running = self.is_any_core_running().await;
            let cand_mv = candidate.clone();
            let dest_mv = dest.clone();
            let cand_rb = candidate.clone();
            let dest_rb = dest.clone();
            let bak_rb = backup.clone();
            let swap_res = self
                .transactional_binary_swap(
                    "Update",
                    previous,
                    dest.clone(),
                    running,
                    move || async move {
                        tokio::task::spawn_blocking(move || rename_with_retry(&cand_mv, &dest_mv))
                            .await??;
                        Ok(())
                    },
                    move || async move {
                        let _ = tokio::task::spawn_blocking(move || {
                            if !cand_rb.exists() {
                                if had_user_binary {
                                    let _ = rename_with_retry(&bak_rb, &dest_rb);
                                } else {
                                    let _ = rename_with_retry(&dest_rb, &cand_rb);
                                }
                            } else if had_user_binary {
                                let _ = std::fs::remove_file(&bak_rb);
                            }
                        })
                        .await;
                    },
                )
                .await;
            if let Err(err) = swap_res {
                if had_user_binary {
                    let _ = tokio::fs::remove_file(&backup).await;
                }
                return Err(err);
            }
            if had_user_binary {
                let _ = tokio::fs::remove_file(&backup).await;
            }
            Ok(version)
        })
        .await
    }

    pub(super) async fn install_core_binary_for_channel_impl(
        &self,
        download_url: String,
        channel: String,
    ) -> Result<String> {
        // Download outside the lifecycle lock so Quit and Stop remain responsive.
        let settings = self.settings.get_value().await;
        let source = resolve_core_source_from_settings(&settings, Some(&channel))?;
        let fallback_proxy = if self.is_any_core_running_with_clear(false, None).await {
            let mp = settings["kernel"]["mixedPort"].as_u64().unwrap_or(7895);
            if mp > 0 && mp <= 65535 {
                Some(format!("http://127.0.0.1:{mp}"))
            } else {
                None
            }
        } else {
            None
        };
        let dir = channel_dir(&self.data_dir, &channel);
        tokio::fs::create_dir_all(&dir).await?;
        let staging = tempfile::tempdir_in(&dir)?;
        let candidate = staging.path().join(core_binary_name());
        download_and_install_core_for_source_with_proxy(
            &download_url,
            &source,
            &candidate,
            fallback_proxy.as_deref(),
        )
        .await?;
        self.install_staged_core_binary(&dir, candidate).await
    }

    pub(super) async fn import_local_core_binary_impl(
        &self,
        source_path: PathBuf,
    ) -> Result<String> {
        const MAX_LOCAL_CORE_BYTES: u64 = 200 * 1024 * 1024;
        let meta = tokio::fs::metadata(&source_path).await?;
        anyhow::ensure!(meta.is_file(), "Selected core path is not a regular file");
        anyhow::ensure!(
            meta.len() > 0 && meta.len() <= MAX_LOCAL_CORE_BYTES,
            "Selected core binary size is invalid (max 200 MiB)"
        );
        let dir = channel_dir(&self.data_dir, "local");
        tokio::fs::create_dir_all(&dir).await?;
        let staging = tempfile::tempdir_in(&dir)?;
        let candidate = staging.path().join(core_binary_name());
        let src_clone = source_path.clone();
        let cand_clone = candidate.clone();
        tokio::task::spawn_blocking(move || -> Result<()> {
            use std::io::Read;
            let file = std::fs::File::open(&src_clone)?;
            let mut bytes = Vec::new();
            file.take(MAX_LOCAL_CORE_BYTES + 1).read_to_end(&mut bytes)?;
            anyhow::ensure!(
                !bytes.is_empty() && (bytes.len() as u64) <= MAX_LOCAL_CORE_BYTES,
                "Selected core binary size is invalid (max 200 MiB)"
            );
            qzyrium_core::atomic::write_atomic_executable(&cand_clone, &bytes, false)
        })
        .await??;
        self.install_staged_core_binary(&dir, candidate).await
    }

    pub(super) async fn switch_core_channel_impl(&self, channel: &str) -> Result<String> {
        let target = locate_sidecar_for_channel(&self.data_dir, channel);
        let running = self.is_any_core_running().await;
        if !target.exists() {
            if !running {
                self.set_active_binary(target).await;
            }
            return Ok("not installed".to_string());
        }
        let current = self.supervisor.binary_path().await;
        if current != target {
            let target_check = MihomoSupervisor::with_binary(target.clone());
            let target_ver = self.validate_candidate_binary(&target_check).await?;
            self.transactional_binary_swap(
                "Channel switch",
                current,
                target,
                running,
                || async { Ok(()) },
                || async {},
            )
            .await?;
            return Ok(target_ver);
        }
        Ok(self.supervisor.get_binary_version().await)
    }
}
