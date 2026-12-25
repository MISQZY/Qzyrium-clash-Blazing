use super::service_sync::ServiceSyncMode;
use super::DesktopBridgeHooks;
use crate::paths::{channel_dir, core_binary_name, locate_sidecar_for_channel};
use anyhow::Result;
use qzyrium_core::atomic::rename_with_retry;
use qzyrium_core::updater::{
    download_and_install_core_for_source_with_proxy, resolve_core_source_from_settings,
};
use qzyrium_core::ActiveConfigBuilder;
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

struct SwapTarget {
    label: &'static str,
    previous: PathBuf,
    target: PathBuf,
    running: bool,
}

trait BinarySwapBackend {
    fn stop_core(&self) -> impl Future<Output = Result<()>>;
    fn set_active_binary(&self, path: PathBuf) -> impl Future<Output = ()>;
    fn sync_service(&self, path: PathBuf, force: bool) -> impl Future<Output = (Result<()>, bool)>;
    fn start_core(&self, path: PathBuf) -> impl Future<Output = Result<()>>;
}

impl BinarySwapBackend for DesktopBridgeHooks {
    fn stop_core(&self) -> impl Future<Output = Result<()>> {
        self.stop_core_impl()
    }

    fn set_active_binary(&self, path: PathBuf) -> impl Future<Output = ()> {
        DesktopBridgeHooks::set_active_binary(self, path)
    }

    async fn sync_service(&self, path: PathBuf, force: bool) -> (Result<()>, bool) {
        let mut updated = false;
        let res = self
            .ensure_or_sync_tun_service(
                &path,
                ServiceSyncMode::SyncIfInstalled { force },
                Some(&mut updated),
            )
            .await;
        (res, updated)
    }

    fn start_core(&self, path: PathBuf) -> impl Future<Output = Result<()>> {
        self.start_core_with_binary(Some(path))
    }
}

async fn execute_transactional_binary_swap<B, F, Fut, R, RFut>(
    backend: &B,
    spec: SwapTarget,
    prepare_target: F,
    rollback_target: R,
) -> Result<()>
where
    B: BinarySwapBackend,
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<()>>,
    R: FnOnce() -> RFut,
    RFut: Future<Output = ()>,
{
    let SwapTarget {
        label,
        previous,
        target,
        running,
    } = spec;

    if running {
        backend.stop_core().await?;
    }
    let mut svc_updated = false;
    let swap_res: Result<()> = async {
        prepare_target().await?;
        backend.set_active_binary(target.clone()).await;
        let (sync_res, updated) = backend.sync_service(target.clone(), false).await;
        if updated {
            svc_updated = true;
        }
        sync_res?;
        if running {
            backend.start_core(target.clone()).await?;
        }
        Ok(())
    }
    .await;

    if let Err(failure) = swap_res {
        rollback_target().await;
        backend.set_active_binary(previous.clone()).await;
        if svc_updated && previous.is_file() {
            let _ = backend.sync_service(previous.clone(), true).await;
        }
        if running {
            backend
                .start_core(previous.clone())
                .await
                .map_err(|rollback| {
                    anyhow::anyhow!(
                        "{label} failed: {failure}. Restarting previous core failed: {rollback}"
                    )
                })?;
        }
        return Err(failure);
    }
    Ok(())
}

fn rollback_staged_install_files(
    candidate: &Path,
    dest: &Path,
    backup: &Path,
    had_user_binary: bool,
) -> bool {
    if !candidate.exists() {
        if had_user_binary {
            rename_with_retry(backup, dest).is_ok()
        } else {
            rename_with_retry(dest, candidate).is_ok()
        }
    } else if had_user_binary {
        let _ = std::fs::remove_file(backup);
        true
    } else {
        true
    }
}

impl DesktopBridgeHooks {
    async fn validate_candidate_binary(&self, candidate: &MihomoSupervisor) -> Result<String> {
        let version = candidate.get_binary_version().await;
        anyhow::ensure!(
            is_recognized_core_version(&version),
            "Invalid Mihomo-compatible core binary (failed `-v` check)"
        );
        // Render the active profile + current settings when available so Windows Service mode
        // does not validate against a stale or missing local `config.yaml`.
        let rendered_opt = match (
            self.profiles.get_active_profile_with_content().await,
            self.settings.get_value().await,
        ) {
            (Ok((profile, yaml)), s) => ActiveConfigBuilder::from_settings(s)
                .render_with_rules(&yaml, &profile.custom_rules)
                .ok(),
            _ => None,
        };
        if let Some(rendered) = rendered_opt {
            self.validate_rendered_temp_with(candidate, ".validate-bin-", rendered)
                .await?;
        } else if self.config_path.exists() {
            candidate
                .validate_config(&self.run_dir, &self.config_path)
                .await?;
        } else {
            self.validate_rendered_temp_with(
                candidate,
                ".validate-bin-",
                "mixed-port: 0\nproxies: []\nrules:\n  - MATCH,DIRECT\n".to_string(),
            )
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
        execute_transactional_binary_swap(
            self,
            SwapTarget {
                label,
                previous,
                target,
                running,
            },
            prepare_target,
            rollback_target,
        )
        .await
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
                tokio::task::spawn_blocking(move || -> std::io::Result<()> {
                    let _ = std::fs::remove_file(&b);
                    #[cfg(unix)]
                    if std::fs::hard_link(&d, &b).is_ok() {
                        return Ok(());
                    }
                    std::fs::copy(&d, &b)?;
                    Ok(())
                })
                .await??;
            }
            let running = self.is_any_core_running().await;
            let cand_mv = candidate.clone();
            let dest_mv = dest.clone();
            let cand_rb = candidate.clone();
            let dest_rb = dest.clone();
            let bak_rb = backup.clone();
            let rollback_ok = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let rb_flag = rollback_ok.clone();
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
                        let ok = tokio::task::spawn_blocking(move || {
                            rollback_staged_install_files(
                                &cand_rb,
                                &dest_rb,
                                &bak_rb,
                                had_user_binary,
                            )
                        })
                        .await
                        .unwrap_or(false);
                        rb_flag.store(ok, std::sync::atomic::Ordering::SeqCst);
                    },
                )
                .await;
            if let Err(err) = swap_res {
                if had_user_binary
                    && rollback_ok.load(std::sync::atomic::Ordering::SeqCst)
                    && dest.exists()
                {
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
            let effective_mp = self
                .profiles
                .get_active_profile_with_content()
                .await
                .map(|(_, yaml)| {
                    ActiveConfigBuilder::from_settings(settings.clone())
                        .resolve_effective_core(&yaml)
                        .mixed_port
                })
                .unwrap_or_else(|_| {
                    settings["kernel"]["mixedPort"]
                        .as_u64()
                        .and_then(|p| u16::try_from(p).ok())
                        .unwrap_or(qzyrium_core::settings::DEFAULT_MIXED_PORT)
                });
            (effective_mp > 0).then(|| format!("http://127.0.0.1:{effective_mp}"))
        } else {
            None
        };
        let dir = channel_dir(&self.data_dir, &channel);
        tokio::fs::create_dir_all(&dir).await?;
        let dir_tmp = dir.clone();
        let staging = tokio::task::spawn_blocking(move || tempfile::tempdir_in(&dir_tmp)).await??;
        let candidate = staging.path().join(core_binary_name());
        let res = async {
            download_and_install_core_for_source_with_proxy(
                &download_url,
                &source,
                &candidate,
                fallback_proxy.as_deref(),
            )
            .await?;
            self.install_staged_core_binary(&dir, candidate).await
        }
        .await;
        let _ = tokio::task::spawn_blocking(move || drop(staging)).await;
        res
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
        let dir_tmp = dir.clone();
        let staging = tokio::task::spawn_blocking(move || tempfile::tempdir_in(&dir_tmp)).await??;
        let candidate = staging.path().join(core_binary_name());
        let res = async {
            let src_clone = source_path.clone();
            let cand_clone = candidate.clone();
            tokio::task::spawn_blocking(move || -> Result<()> {
                let copied = qzyrium_core::atomic::copy_file_atomic_with_limit(
                    &src_clone,
                    &cand_clone,
                    MAX_LOCAL_CORE_BYTES,
                    None,
                    true,
                )?;
                anyhow::ensure!(
                    copied > 0,
                    "Selected core binary size is invalid (max 200 MiB)"
                );
                Ok(())
            })
            .await??;
            self.install_staged_core_binary(&dir, candidate).await
        }
        .await;
        let _ = tokio::task::spawn_blocking(move || drop(staging)).await;
        res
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct MockSwapBackend {
        events: Mutex<Vec<String>>,
        start_calls: std::sync::atomic::AtomicUsize,
        fail_sync: Option<(&'static str, bool)>,
        fail_start_target: Option<&'static str>,
        fail_start_previous: Option<&'static str>,
        sync_sets_updated: bool,
    }

    impl MockSwapBackend {
        fn new() -> Self {
            Self::default()
        }

        fn push(&self, ev: String) {
            self.events.lock().unwrap().push(ev);
        }

        fn take_events(&self) -> Vec<String> {
            self.events.lock().unwrap().clone()
        }
    }

    impl BinarySwapBackend for MockSwapBackend {
        async fn stop_core(&self) -> Result<()> {
            self.push("stop".into());
            Ok(())
        }

        async fn set_active_binary(&self, path: PathBuf) {
            self.push(format!(
                "set_active:{}",
                path.file_name().unwrap_or_default().to_string_lossy()
            ));
        }

        async fn sync_service(&self, path: PathBuf, force: bool) -> (Result<()>, bool) {
            self.push(format!(
                "sync:{}:force={}",
                path.file_name().unwrap_or_default().to_string_lossy(),
                force
            ));
            if !force {
                if let Some((msg, updated)) = self.fail_sync {
                    return (Err(anyhow::anyhow!(msg)), updated);
                }
            }
            (Ok(()), self.sync_sets_updated)
        }

        async fn start_core(&self, path: PathBuf) -> Result<()> {
            let idx = self
                .start_calls
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            self.push(format!(
                "start:{}",
                path.file_name().unwrap_or_default().to_string_lossy()
            ));
            if idx == 0 {
                if let Some(msg) = self.fail_start_target {
                    anyhow::bail!(msg);
                }
            } else if let Some(msg) = self.fail_start_previous {
                anyhow::bail!(msg);
            }
            Ok(())
        }
    }

    #[tokio::test]
    async fn swap_happy_path_starts_explicit_target_binary() {
        let dir = tempfile::tempdir().unwrap();
        let prev = dir.path().join("prev.bin");
        let target = dir.path().join("target.bin");
        std::fs::write(&prev, b"prev").unwrap();
        std::fs::write(&target, b"target").unwrap();

        let backend = MockSwapBackend::new();
        execute_transactional_binary_swap(
            &backend,
            SwapTarget {
                label: "Channel switch",
                previous: prev,
                target,
                running: true,
            },
            || async { Ok(()) },
            || async {},
        )
        .await
        .unwrap();

        assert_eq!(
            backend.take_events(),
            vec![
                "stop",
                "set_active:target.bin",
                "sync:target.bin:force=false",
                "start:target.bin",
            ]
        );
    }

    #[tokio::test]
    async fn swap_rolls_back_on_prepare_failure_without_touching_service() {
        let dir = tempfile::tempdir().unwrap();
        let prev = dir.path().join("prev.bin");
        let target = dir.path().join("target.bin");
        std::fs::write(&prev, b"prev").unwrap();

        let backend = MockSwapBackend::new();
        let rolled_back = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let rb_flag = rolled_back.clone();

        let err = execute_transactional_binary_swap(
            &backend,
            SwapTarget {
                label: "Update",
                previous: prev,
                target,
                running: true,
            },
            || async { anyhow::bail!("disk full during rename") },
            move || async move {
                rb_flag.store(true, std::sync::atomic::Ordering::SeqCst);
            },
        )
        .await
        .unwrap_err();

        assert!(err.to_string().contains("disk full during rename"));
        assert!(rolled_back.load(std::sync::atomic::Ordering::SeqCst));
        assert_eq!(
            backend.take_events(),
            vec!["stop", "set_active:prev.bin", "start:prev.bin"]
        );
    }

    #[tokio::test]
    async fn swap_rolls_back_service_when_sync_fails_after_helper_updated() {
        let dir = tempfile::tempdir().unwrap();
        let prev = dir.path().join("prev.bin");
        let target = dir.path().join("target.bin");
        std::fs::write(&prev, b"prev").unwrap();
        std::fs::write(&target, b"target").unwrap();

        // Case 1: helper updated service before readiness timeout -> must force-sync previous back
        let mut backend_updated = MockSwapBackend::new();
        backend_updated.fail_sync = Some(("service readiness timeout", true));
        let err = execute_transactional_binary_swap(
            &backend_updated,
            SwapTarget {
                label: "Update",
                previous: prev.clone(),
                target: target.clone(),
                running: true,
            },
            || async { Ok(()) },
            || async {},
        )
        .await
        .unwrap_err();
        assert!(err.to_string().contains("service readiness timeout"));
        assert_eq!(
            backend_updated.take_events(),
            vec![
                "stop",
                "set_active:target.bin",
                "sync:target.bin:force=false",
                "set_active:prev.bin",
                "sync:prev.bin:force=true",
                "start:prev.bin",
            ]
        );

        // Case 2: sync failed before helper updated service (e.g. UAC cancelled) -> no force-sync rollback
        let mut backend_not_updated = MockSwapBackend::new();
        backend_not_updated.fail_sync = Some(("UAC cancelled", false));
        let err2 = execute_transactional_binary_swap(
            &backend_not_updated,
            SwapTarget {
                label: "Update",
                previous: prev,
                target,
                running: true,
            },
            || async { Ok(()) },
            || async {},
        )
        .await
        .unwrap_err();
        assert!(err2.to_string().contains("UAC cancelled"));
        assert_eq!(
            backend_not_updated.take_events(),
            vec![
                "stop",
                "set_active:target.bin",
                "sync:target.bin:force=false",
                "set_active:prev.bin",
                "start:prev.bin",
            ]
        );
    }

    #[tokio::test]
    async fn swap_rolls_back_explicit_previous_on_start_failure_and_reports_double_failure() {
        let dir = tempfile::tempdir().unwrap();
        let prev = dir.path().join("prev.bin");
        let target = dir.path().join("target.bin");
        std::fs::write(&prev, b"prev").unwrap();
        std::fs::write(&target, b"target").unwrap();

        // Start target fails, rollback succeeds
        let mut backend = MockSwapBackend::new();
        backend.sync_sets_updated = true;
        backend.fail_start_target = Some("target crashed on boot");
        let err = execute_transactional_binary_swap(
            &backend,
            SwapTarget {
                label: "Channel switch",
                previous: prev.clone(),
                target: target.clone(),
                running: true,
            },
            || async { Ok(()) },
            || async {},
        )
        .await
        .unwrap_err();
        assert!(err.to_string().contains("target crashed on boot"));
        assert_eq!(
            backend.take_events(),
            vec![
                "stop",
                "set_active:target.bin",
                "sync:target.bin:force=false",
                "start:target.bin",
                "set_active:prev.bin",
                "sync:prev.bin:force=true",
                "start:prev.bin",
            ]
        );

        // Start target fails AND rollback restart of previous also fails -> combined error message
        let mut backend_double = MockSwapBackend::new();
        backend_double.fail_start_target = Some("target boom");
        backend_double.fail_start_previous = Some("previous port busy");
        let combined = execute_transactional_binary_swap(
            &backend_double,
            SwapTarget {
                label: "Channel switch",
                previous: prev,
                target,
                running: true,
            },
            || async { Ok(()) },
            || async {},
        )
        .await
        .unwrap_err();
        let msg = combined.to_string();
        assert!(msg.contains("Channel switch failed: target boom"));
        assert!(msg.contains("Restarting previous core failed: previous port busy"));
    }

    #[tokio::test]
    async fn swap_restores_staged_files_for_both_had_user_binary_branches() {
        // Branch A: had_user_binary = true -> backup restored over dest on post-prepare failure
        {
            let dir = tempfile::tempdir().unwrap();
            let dest = dir.path().join("mihomo.exe");
            let backup = dir.path().join("mihomo.exe.previous");
            let candidate = dir.path().join("staged.exe");
            std::fs::write(&dest, b"old-user-bin").unwrap();
            std::fs::copy(&dest, &backup).unwrap();
            std::fs::write(&candidate, b"new-candidate-bin").unwrap();

            let mut backend = MockSwapBackend::new();
            backend.fail_start_target = Some("new binary failed startup");
            let cand_mv = candidate.clone();
            let dest_mv = dest.clone();
            let cand_rb = candidate.clone();
            let dest_rb = dest.clone();
            let bak_rb = backup.clone();

            let err = execute_transactional_binary_swap(
                &backend,
                SwapTarget {
                    label: "Update",
                    previous: dest.clone(),
                    target: dest.clone(),
                    running: true,
                },
                move || async move {
                    rename_with_retry(&cand_mv, &dest_mv)?;
                    Ok(())
                },
                move || async move {
                    rollback_staged_install_files(&cand_rb, &dest_rb, &bak_rb, true);
                },
            )
            .await
            .unwrap_err();

            assert!(err.to_string().contains("new binary failed startup"));
            assert!(!err.to_string().contains("Restarting previous core failed"));
            assert_eq!(std::fs::read(&dest).unwrap(), b"old-user-bin");
            assert!(!backup.exists());
            assert!(!candidate.exists());
        }

        // Branch B: had_user_binary = false -> dest moved back to candidate, dest removed
        {
            let dir = tempfile::tempdir().unwrap();
            let bundled = dir.path().join("bundled.exe");
            let dest = dir.path().join("mihomo.exe");
            let backup = dir.path().join("mihomo.exe.previous");
            let candidate = dir.path().join("staged.exe");
            std::fs::write(&bundled, b"bundled-bin").unwrap();
            std::fs::write(&candidate, b"new-candidate-bin").unwrap();

            let mut backend = MockSwapBackend::new();
            backend.fail_start_target = Some("new binary failed startup");
            let cand_mv = candidate.clone();
            let dest_mv = dest.clone();
            let cand_rb = candidate.clone();
            let dest_rb = dest.clone();
            let bak_rb = backup.clone();

            let err = execute_transactional_binary_swap(
                &backend,
                SwapTarget {
                    label: "Update",
                    previous: bundled,
                    target: dest.clone(),
                    running: true,
                },
                move || async move {
                    rename_with_retry(&cand_mv, &dest_mv)?;
                    Ok(())
                },
                move || async move {
                    rollback_staged_install_files(&cand_rb, &dest_rb, &bak_rb, false);
                },
            )
            .await
            .unwrap_err();

            assert!(err.to_string().contains("new binary failed startup"));
            assert!(!err.to_string().contains("Restarting previous core failed"));
            assert!(!dest.exists());
            assert_eq!(std::fs::read(&candidate).unwrap(), b"new-candidate-bin");
            assert!(!backup.exists());
        }
    }
}
