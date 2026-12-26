use crate::protocol::{CoreHandleInfo, ServiceStatus, PROTOCOL_VERSION, SERVICE_REVISION};
use crate::security::{verify_manifest_and_mihomo, KillOnCloseJob};
use anyhow::{bail, Context, Result};
use qzyrium_core::config_builder::{allocate_direct_probe_port, ActiveConfigBuilder};
use qzyrium_core::models::{CustomRuleItem, EffectiveCoreSummary};
use qzyrium_core::process::{build_mihomo_command, ConfigStager};
use qzyrium_core::settings::{generate_controller_secret, validate_settings_value};
use qzyrium_core::MihomoApiClient;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::process::Child;
use tokio::sync::Mutex;

pub(super) const MAX_LOG_LINES: usize = 500;

#[inline]
fn cancel_reason(abandoned: &AtomicBool, shutdown: &AtomicBool) -> Option<&'static str> {
    if shutdown.load(Ordering::Acquire) {
        Some("service shutdown")
    } else if abandoned.load(Ordering::Acquire) {
        Some("IPC client timeout")
    } else {
        None
    }
}

async fn cleanup_staged_async(stager: &ConfigStager) {
    let s = stager.clone();
    if let Err(err) = tokio::task::spawn_blocking(move || s.cleanup_staged()).await {
        tracing::warn!("cleanup_staged worker panicked: {}", err);
    }
}

async fn cleanup_backup_async(stager: &ConfigStager) {
    let s = stager.clone();
    if let Err(err) = tokio::task::spawn_blocking(move || s.cleanup_backup()).await {
        tracing::warn!("cleanup_backup worker panicked: {}", err);
    }
}

async fn backup_exists_async(stager: &ConfigStager) -> bool {
    let s = stager.clone();
    tokio::task::spawn_blocking(move || s.backup_path().exists())
        .await
        .unwrap_or(false)
}

async fn rollback_if_needed(stager: &ConfigStager, had_backup: bool, context: &str) {
    if !had_backup {
        return;
    }
    let s = stager.clone();
    match tokio::task::spawn_blocking(move || s.rollback()).await {
        Ok(Ok(())) => {}
        Ok(Err(rb_err)) => {
            tracing::warn!(
                "Failed to roll back promoted config after {}: {:#}",
                context,
                rb_err
            );
        }
        Err(join_err) => {
            tracing::warn!(
                "Config rollback worker panicked after {}: {}",
                context,
                join_err
            );
        }
    }
}

fn spawn_log_drain<R: AsyncRead + Unpin + Send + 'static>(
    reader: R,
    logs: Arc<Mutex<VecDeque<String>>>,
) {
    tokio::spawn(async move {
        let mut lines = BufReader::new(reader).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            CoreManager::push_log(&logs, line).await;
        }
    });
}

struct PreparedConfig {
    mihomo_bin: PathBuf,
    stager: ConfigStager,
    effective: EffectiveCoreSummary,
}

struct RunningCore {
    child: Child,
    pid: u32,
    controller_port: u16,
    mixed_port: u16,
    direct_probe_port: Option<u16>,
    secret: String,
    low_mem: bool,
}

pub(super) struct CoreManager {
    root_dir: PathBuf,
    running: Option<RunningCore>,
    api_client: MihomoApiClient,
    logs: Arc<Mutex<VecDeque<String>>>,
    status_snapshot: Arc<RwLock<ServiceStatus>>,
    mihomo_sha256: String,
    mihomo_version: Option<String>,
}

impl CoreManager {
    pub(super) fn new(
        root_dir: PathBuf,
        mihomo_sha256: String,
        logs: Arc<Mutex<VecDeque<String>>>,
        status_snapshot: Arc<RwLock<ServiceStatus>>,
    ) -> Self {
        let mgr = Self {
            root_dir,
            running: None,
            api_client: MihomoApiClient::new(0, None),
            logs,
            status_snapshot,
            mihomo_sha256,
            mihomo_version: None,
        };
        mgr.publish_snapshot();
        mgr
    }

    fn build_status(&self) -> ServiceStatus {
        ServiceStatus {
            protocol_version: PROTOCOL_VERSION,
            service_revision: SERVICE_REVISION,
            service_version: env!("CARGO_PKG_VERSION").to_string(),
            mihomo_sha256: self.mihomo_sha256.clone(),
            core_running: self.running.is_some(),
            core_pid: self.running.as_ref().map(|c| c.pid),
            controller_port: self.running.as_ref().map(|c| c.controller_port),
            mixed_port: self.running.as_ref().map(|c| c.mixed_port),
            direct_probe_port: self.running.as_ref().and_then(|c| c.direct_probe_port),
            mihomo_version: self.mihomo_version.clone(),
        }
    }

    fn publish_snapshot(&self) {
        if let Ok(mut guard) = self.status_snapshot.write() {
            *guard = self.build_status();
        }
    }

    async fn push_log(logs: &Arc<Mutex<VecDeque<String>>>, mut line: String) {
        const MAX_LOG_LINE_BYTES: usize = 8192;
        if line.len() > MAX_LOG_LINE_BYTES {
            let mut end = MAX_LOG_LINE_BYTES;
            while end > 0 && !line.is_char_boundary(end) {
                end -= 1;
            }
            line.truncate(end);
            line.push_str("...[truncated]");
        }
        let mut guard = logs.lock().await;
        if guard.len() >= MAX_LOG_LINES {
            guard.pop_front();
        }
        guard.push_back(line);
    }

    fn check_alive(&mut self) {
        if let Some(ref mut core) = self.running {
            if let Ok(Some(_)) = core.child.try_wait() {
                self.running = None;
                self.publish_snapshot();
            }
        }
    }

    pub(super) fn status(&mut self) -> ServiceStatus {
        self.check_alive();
        let st = self.build_status();
        if let Ok(mut guard) = self.status_snapshot.write() {
            *guard = st.clone();
        }
        st
    }

    pub(super) fn running_identity(&self) -> Option<(u32, String)> {
        self.running.as_ref().map(|c| (c.pid, c.secret.clone()))
    }

    pub(super) async fn stop_core(&mut self) {
        let Some(mut core) = self.running.take() else {
            self.publish_snapshot();
            return;
        };
        self.api_client
            .reconfigure(core.controller_port, Some(core.secret.clone()));
        // Gracefully disable TUN and flush connections so Wintun tears down routes/DNS cleanly
        self.api_client.graceful_teardown_tun().await;
        let _ = core.child.kill().await;
        let _ = tokio::time::timeout(Duration::from_secs(3), core.child.wait()).await;
        self.publish_snapshot();
    }

    async fn prepare_and_validate_config(
        &mut self,
        profile_yaml: &str,
        mut settings: serde_json::Value,
        custom_rules: &[CustomRuleItem],
        runtime_secret: &str,
        required_ctrl_port: Option<u16>,
        preferred_probe_port: Option<u16>,
    ) -> Result<Option<PreparedConfig>> {
        // Verify pinned admin-only mihomo.exe SHA-256 on blocking pool before touching any running core
        let root_for_verify = self.root_dir.clone();
        let (mihomo_bin, manifest) =
            tokio::task::spawn_blocking(move || verify_manifest_and_mihomo(&root_for_verify))
                .await
                .context("verify_manifest_and_mihomo worker failed")??;
        self.mihomo_sha256 = manifest.mihomo_sha256;
        self.publish_snapshot();

        validate_settings_value(&settings)?;
        let Some(root_obj) = settings.as_object_mut() else {
            bail!("Service settings must be a JSON object");
        };
        let kernel_val = root_obj
            .entry("kernel".to_string())
            .or_insert_with(|| serde_json::json!({}));
        let Some(k) = kernel_val.as_object_mut() else {
            bail!("Service settings.kernel must be a JSON object");
        };
        k.insert(
            "controllerSecret".to_string(),
            serde_json::Value::String(runtime_secret.to_string()),
        );
        if let Some(res) = k.get_mut("resources").and_then(|v| v.as_object_mut()) {
            res.remove("geox-url");
            res.remove("geo-auto-update");
            res.remove("geo-update-interval");
        }

        let profile_yaml_owned = profile_yaml.to_string();
        let custom_rules_owned = custom_rules.to_vec();
        let (rendered, effective) = tokio::task::spawn_blocking(move || {
            let base_builder =
                ActiveConfigBuilder::from_settings(settings).with_strict_service_mode(true);
            let preview = base_builder.resolve_effective_core(&profile_yaml_owned);
            let probe_port = if preview.tun_enabled {
                preferred_probe_port
                    .filter(|&p| p > 0 && p != preview.mixed_port && p != preview.controller_port)
                    .or_else(|| {
                        allocate_direct_probe_port(&[preview.mixed_port, preview.controller_port])
                    })
            } else {
                None
            };
            base_builder
                .with_direct_probe_port(probe_port)
                .render_with_rules_and_effective(&profile_yaml_owned, &custom_rules_owned)
        })
        .await
        .context("Config render worker panicked")??;

        if let Some(expected_port) = required_ctrl_port {
            if effective.controller_port != expected_port {
                return Ok(None);
            }
        }

        let run_dir = self.root_dir.join("run");
        let config_path = run_dir.join("config.yaml");
        let stager = ConfigStager::new(run_dir, config_path);
        stager
            .stage_and_validate(&mihomo_bin, rendered.as_bytes())
            .await?;

        Ok(Some(PreparedConfig {
            mihomo_bin,
            stager,
            effective,
        }))
    }

    async fn start_with_prepared(
        &mut self,
        prepared: PreparedConfig,
        runtime_secret: String,
        low_mem: bool,
        already_promoted: bool,
        abandoned: &AtomicBool,
        shutdown: &AtomicBool,
    ) -> Result<CoreHandleInfo> {
        if let Some(reason) = cancel_reason(abandoned, shutdown) {
            if !already_promoted {
                cleanup_staged_async(&prepared.stager).await;
            }
            bail!("Core startup cancelled due to {}", reason);
        }

        self.stop_core().await;
        if let Some(reason) = cancel_reason(abandoned, shutdown) {
            if !already_promoted {
                cleanup_staged_async(&prepared.stager).await;
            }
            bail!("Core startup cancelled due to {}", reason);
        }
        let had_backup = if !already_promoted {
            let stager_p = prepared.stager.clone();
            tokio::task::spawn_blocking(move || stager_p.promote())
                .await
                .context("Config promote worker panicked")??
        } else {
            backup_exists_async(&prepared.stager).await
        };

        {
            let mut logs = self.logs.lock().await;
            logs.clear();
        }

        let mut cmd = build_mihomo_command(
            &prepared.mihomo_bin,
            prepared.stager.run_dir(),
            prepared.stager.active_path(),
            Some(prepared.effective.controller_port),
            low_mem,
        );

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(err) => {
                rollback_if_needed(&prepared.stager, had_backup, "spawn failure").await;
                return Err(err)
                    .with_context(|| format!("Failed to spawn {}", prepared.mihomo_bin.display()));
            }
        };
        if let Err(err) = KillOnCloseJob::assign_global(&child) {
            let _ = child.kill().await;
            let _ = tokio::time::timeout(Duration::from_secs(3), child.wait()).await;
            rollback_if_needed(&prepared.stager, had_backup, "job assignment failure").await;
            return Err(err);
        }
        let pid = child.id().unwrap_or(0);

        if let Some(stdout) = child.stdout.take() {
            spawn_log_drain(stdout, self.logs.clone());
        }
        if let Some(stderr) = child.stderr.take() {
            spawn_log_drain(stderr, self.logs.clone());
        }

        // Wait up to 10s for Mihomo controller API to respond with our runtime secret
        self.api_client.reconfigure(
            prepared.effective.controller_port,
            Some(runtime_secret.clone()),
        );
        let api = &self.api_client;
        let mut exit_status = None;
        let mut cancelled_during_wait: Option<&'static str> = None;
        let ready = api
            .wait_ready(Duration::from_secs(10), || {
                if let Some(reason) = cancel_reason(abandoned, shutdown) {
                    cancelled_during_wait = Some(reason);
                    return false;
                }
                match child.try_wait() {
                    Ok(Some(status)) => {
                        exit_status = Some(status);
                        false
                    }
                    _ => true,
                }
            })
            .await;
        let ver = match ready {
            Ok(ver) => ver,
            Err(err) => {
                if let Some(exit) = exit_status {
                    tokio::time::sleep(Duration::from_millis(120)).await;
                    let tail = self
                        .logs
                        .lock()
                        .await
                        .iter()
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(" | ");
                    rollback_if_needed(&prepared.stager, had_backup, "startup exit").await;
                    bail!("Mihomo exited during startup ({}): {}", exit, tail);
                }
                // Gracefully tear down TUN before killing on timeout, client abandonment, or shutdown
                api.graceful_teardown_tun().await;
                let _ = child.kill().await;
                let _ = tokio::time::timeout(Duration::from_secs(3), child.wait()).await;
                rollback_if_needed(&prepared.stager, had_backup, "startup failure").await;
                if let Some(reason) = cancelled_during_wait {
                    bail!("Core startup cancelled due to {}", reason);
                }
                return Err(err);
            }
        };
        if let Some(reason) = cancel_reason(abandoned, shutdown) {
            api.graceful_teardown_tun().await;
            let _ = child.kill().await;
            let _ = tokio::time::timeout(Duration::from_secs(3), child.wait()).await;
            rollback_if_needed(&prepared.stager, had_backup, "startup cancellation").await;
            bail!("Core startup cancelled due to {}", reason);
        }
        // Delete backup only AFTER wait_ready confirms the new config started cleanly.
        cleanup_backup_async(&prepared.stager).await;
        self.mihomo_version = Some(ver);
        self.running = Some(RunningCore {
            child,
            pid,
            controller_port: prepared.effective.controller_port,
            mixed_port: prepared.effective.mixed_port,
            direct_probe_port: prepared.effective.direct_probe_port,
            secret: runtime_secret.clone(),
            low_mem,
        });
        self.publish_snapshot();
        Ok(CoreHandleInfo {
            pid,
            controller_port: prepared.effective.controller_port,
            mixed_port: prepared.effective.mixed_port,
            secret: runtime_secret,
            direct_probe_port: prepared.effective.direct_probe_port,
        })
    }

    pub(super) async fn start_or_restart(
        &mut self,
        profile_yaml: &str,
        settings: serde_json::Value,
        custom_rules: &[CustomRuleItem],
        abandoned: &AtomicBool,
        shutdown: &AtomicBool,
    ) -> Result<CoreHandleInfo> {
        if let Some(reason) = cancel_reason(abandoned, shutdown) {
            bail!("Core startup cancelled due to {}", reason);
        }
        let low_mem = settings["general"]["lowMemoryMode"]
            .as_bool()
            .unwrap_or(false);
        let runtime_secret = generate_controller_secret();
        let prepared = self
            .prepare_and_validate_config(
                profile_yaml,
                settings,
                custom_rules,
                &runtime_secret,
                None,
                None,
            )
            .await?
            .ok_or_else(|| anyhow::anyhow!("Config validation did not return a prepared config"))?;

        if let Some(reason) = cancel_reason(abandoned, shutdown) {
            cleanup_staged_async(&prepared.stager).await;
            bail!("Core startup cancelled due to {}", reason);
        }

        self.start_with_prepared(
            prepared,
            runtime_secret,
            low_mem,
            false,
            abandoned,
            shutdown,
        )
        .await
    }

    async fn apply_promoted_reload(
        &mut self,
        stager: &ConfigStager,
        ctrl_port: u16,
        runtime_secret: &str,
        new_mixed_port: u16,
        new_direct_probe_port: Option<u16>,
    ) -> Result<Option<CoreHandleInfo>> {
        let stager_p = stager.clone();
        let had_backup = tokio::task::spawn_blocking(move || stager_p.promote())
            .await
            .context("Config promote worker panicked")??;

        self.api_client
            .reconfigure(ctrl_port, Some(runtime_secret.to_string()));
        match self
            .api_client
            .reload_config(&stager.active_path().to_string_lossy())
            .await
        {
            Ok(()) => {
                cleanup_backup_async(stager).await;
                if let Some(ref mut c) = self.running {
                    c.mixed_port = new_mixed_port;
                    c.direct_probe_port = new_direct_probe_port;
                    let info = CoreHandleInfo {
                        pid: c.pid,
                        controller_port: c.controller_port,
                        mixed_port: c.mixed_port,
                        secret: c.secret.clone(),
                        direct_probe_port: c.direct_probe_port,
                    };
                    self.publish_snapshot();
                    return Ok(Some(info));
                }
                Ok(None)
            }
            Err(reload_err) => {
                self.check_alive();
                if self.running.is_some() {
                    rollback_if_needed(stager, had_backup, "hot-reload error").await;
                    return Err(reload_err);
                }
                Ok(None)
            }
        }
    }

    pub(super) async fn reload_core(
        &mut self,
        profile_yaml: &str,
        settings: serde_json::Value,
        custom_rules: &[CustomRuleItem],
        abandoned: &AtomicBool,
        shutdown: &AtomicBool,
    ) -> Result<CoreHandleInfo> {
        if let Some(reason) = cancel_reason(abandoned, shutdown) {
            bail!("Core reload cancelled due to {}", reason);
        }
        self.check_alive();
        let low_mem = settings["general"]["lowMemoryMode"]
            .as_bool()
            .unwrap_or(false);
        let Some(ref core) = self.running else {
            return self
                .start_or_restart(profile_yaml, settings, custom_rules, abandoned, shutdown)
                .await;
        };
        // Process env vars (GOGC/GOMEMLIMIT) only take effect on spawn
        if core.low_mem != low_mem {
            return self
                .start_or_restart(profile_yaml, settings, custom_rules, abandoned, shutdown)
                .await;
        }
        // Preserve the active runtime secret & verify whether controller port changed
        let runtime_secret = core.secret.clone();
        let current_ctrl_port = core.controller_port;
        let current_probe_port = core.direct_probe_port;

        let Some(prepared) = self
            .prepare_and_validate_config(
                profile_yaml,
                settings.clone(),
                custom_rules,
                &runtime_secret,
                Some(current_ctrl_port),
                current_probe_port,
            )
            .await?
        else {
            return self
                .start_or_restart(profile_yaml, settings, custom_rules, abandoned, shutdown)
                .await;
        };

        if let Some(reason) = cancel_reason(abandoned, shutdown) {
            cleanup_staged_async(&prepared.stager).await;
            bail!("Core reload cancelled due to {}", reason);
        }

        if let Some(info) = self
            .apply_promoted_reload(
                &prepared.stager,
                current_ctrl_port,
                &runtime_secret,
                prepared.effective.mixed_port,
                prepared.effective.direct_probe_port,
            )
            .await?
        {
            return Ok(info);
        }
        // Core exited during reload; reuse the already-validated & promoted config without running mihomo -t twice
        self.start_with_prepared(prepared, runtime_secret, low_mem, true, abandoned, shutdown)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::ServiceManifest;
    use crate::security::sha256_file;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn spawn_dummy_alive_child() -> Child {
        qzyrium_core::process::hidden_tokio_command(qzyrium_core::process::system32_binary(
            "ping.exe",
        ))
        .args(["-n", "60", "127.0.0.1"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .expect("spawn dummy long-lived child process")
    }

    async fn spawn_failing_reload_controller(
        config_path: PathBuf,
    ) -> (u16, tokio::task::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let task = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 2048];
            let _ = sock.read(&mut buf).await;
            let seen_on_disk = std::fs::read_to_string(&config_path).unwrap_or_default();
            let _ = sock
                .write_all(
                    b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 19\r\nConnection: close\r\n\r\nhot reload rejected",
                )
                .await;
            let _ = sock.shutdown().await;
            seen_on_disk
        });
        (port, task)
    }

    fn make_manager_with_running_dummy(
        root_dir: PathBuf,
        sha: String,
        ctrl_port: u16,
        mixed_port: u16,
    ) -> CoreManager {
        let logs = Arc::new(Mutex::new(VecDeque::new()));
        let snap = Arc::new(RwLock::new(ServiceStatus {
            protocol_version: PROTOCOL_VERSION,
            service_revision: SERVICE_REVISION,
            service_version: env!("CARGO_PKG_VERSION").to_string(),
            mihomo_sha256: sha.clone(),
            core_running: false,
            core_pid: None,
            controller_port: None,
            mixed_port: None,
            direct_probe_port: None,
            mihomo_version: None,
        }));
        let mut mgr = CoreManager::new(root_dir, sha, logs, snap);
        let child = spawn_dummy_alive_child();
        let pid = child.id().unwrap_or(1);
        mgr.running = Some(RunningCore {
            child,
            pid,
            controller_port: ctrl_port,
            mixed_port,
            direct_probe_port: None,
            secret: "test-runtime-secret".to_string(),
            low_mem: false,
        });
        mgr
    }

    #[tokio::test]
    async fn apply_promoted_reload_rolls_back_config_and_removes_prev_when_controller_rejects() {
        let root =
            std::env::temp_dir().join(format!("qzyrium-core-mgr-rb-unit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let run_dir = root.join("run");
        std::fs::create_dir_all(&run_dir).unwrap();
        let active_cfg = run_dir.join("config.yaml");
        std::fs::write(&active_cfg, b"mode: rule\n# original-config\n").unwrap();

        let (ctrl_port, server_task) = spawn_failing_reload_controller(active_cfg.clone()).await;
        let mut mgr =
            make_manager_with_running_dummy(root.clone(), "0".repeat(64), ctrl_port, 7895);

        let stager = ConfigStager::new(&run_dir, &active_cfg);
        stager
            .stage(b"mode: global\n# promoted-candidate\n")
            .unwrap();

        let err = mgr
            .apply_promoted_reload(&stager, ctrl_port, "test-runtime-secret", 7896, None)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("500"));

        let seen_during_reload = server_task.await.unwrap();
        assert!(
            seen_during_reload.contains("# promoted-candidate"),
            "candidate config must have been promoted before PUT /configs"
        );
        assert_eq!(
            std::fs::read_to_string(&active_cfg).unwrap(),
            "mode: rule\n# original-config\n",
            "config.yaml must be restored from .prev on hot-reload failure"
        );
        assert!(
            !stager.backup_path().exists(),
            "config.yaml.prev must be removed after rollback"
        );
        assert!(
            mgr.running.is_some(),
            "running core must remain tracked when hot-reload fails"
        );

        mgr.stop_core().await;
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn reload_core_rolls_back_config_when_reload_config_fails_post_promotion() {
        let src_mihomo = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("resources")
            .join("sidecar")
            .join("mihomo.exe");
        if !src_mihomo.is_file() {
            return;
        }

        let root =
            std::env::temp_dir().join(format!("qzyrium-core-mgr-rb-e2e-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let run_dir = root.join("run");
        std::fs::create_dir_all(&run_dir).unwrap();

        let dst_mihomo = root.join("mihomo.exe");
        std::fs::copy(&src_mihomo, &dst_mihomo).unwrap();
        let sha = sha256_file(&dst_mihomo).unwrap();
        let manifest = ServiceManifest {
            protocol_version: PROTOCOL_VERSION,
            service_version: env!("CARGO_PKG_VERSION").to_string(),
            mihomo_sha256: sha.clone(),
            owner_sid: None,
        };
        std::fs::write(
            root.join("service-manifest.json"),
            serde_json::to_vec_pretty(&manifest).unwrap(),
        )
        .unwrap();

        let active_cfg = run_dir.join("config.yaml");
        let original = "mode: rule\n# original-active-before-reload\n";
        std::fs::write(&active_cfg, original).unwrap();

        let (ctrl_port, server_task) = spawn_failing_reload_controller(active_cfg.clone()).await;
        let mut mgr = make_manager_with_running_dummy(root.clone(), sha, ctrl_port, 17895);

        let settings = serde_json::json!({
            "general": { "lowMemoryMode": false },
            "kernel": {
                "mode": "global",
                "mixedPort": 17895,
                "controllerPort": ctrl_port,
                "tun": { "enable": false }
            }
        });
        let abandoned = AtomicBool::new(false);
        let shutdown = AtomicBool::new(false);
        let err = mgr
            .reload_core(
                "proxies: []\nrules:\n  - MATCH,DIRECT\n",
                settings,
                &[],
                &abandoned,
                &shutdown,
            )
            .await
            .unwrap_err();
        assert!(err.to_string().contains("500"));

        let seen_during_reload = server_task.await.unwrap();
        assert!(
            seen_during_reload.contains("mode: global"),
            "validated config should have been promoted before PUT /configs"
        );
        assert_eq!(
            std::fs::read_to_string(&active_cfg).unwrap(),
            original,
            "config.yaml must be restored from .prev when reload_config fails"
        );
        assert!(
            !run_dir.join("config.yaml.prev").exists(),
            "config.yaml.prev must be removed after rollback"
        );
        assert!(
            !run_dir.join("config.candidate.yaml").exists(),
            "config.candidate.yaml must not remain after reload"
        );

        mgr.stop_core().await;
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn start_with_prepared_rolls_back_config_when_wait_ready_fails() {
        let root =
            std::env::temp_dir().join(format!("qzyrium-core-mgr-start-rb-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let run_dir = root.join("run");
        std::fs::create_dir_all(&run_dir).unwrap();
        let active_cfg = run_dir.join("config.yaml");
        std::fs::write(&active_cfg, b"mode: rule\n# last-known-good\n").unwrap();

        let fake_bin = root.join("fail-immediately.cmd");
        std::fs::write(
            &fake_bin,
            "@echo off\r\necho fatal startup error 1>&2\r\nexit /b 1\r\n",
        )
        .unwrap();

        let stager = ConfigStager::new(&run_dir, &active_cfg);
        stager.stage(b"mode: global\n# bad-candidate\n").unwrap();

        let logs = Arc::new(Mutex::new(VecDeque::new()));
        let snap = Arc::new(RwLock::new(ServiceStatus {
            protocol_version: PROTOCOL_VERSION,
            service_revision: SERVICE_REVISION,
            service_version: env!("CARGO_PKG_VERSION").to_string(),
            mihomo_sha256: "0".repeat(64),
            core_running: false,
            core_pid: None,
            controller_port: None,
            mixed_port: None,
            direct_probe_port: None,
            mihomo_version: None,
        }));
        let mut mgr = CoreManager::new(root.clone(), "0".repeat(64), logs, snap);

        let prepared = PreparedConfig {
            mihomo_bin: fake_bin,
            stager,
            effective: EffectiveCoreSummary {
                mixed_port: 17895,
                mixed_port_source: "override".into(),
                controller_port: 19095,
                log_level: "info".into(),
                log_level_source: "override".into(),
                mode: "global".into(),
                tun_enabled: false,
                allow_lan: false,
                direct_probe_port: None,
            },
        };

        let abandoned = AtomicBool::new(false);
        let shutdown = AtomicBool::new(false);
        let err = mgr
            .start_with_prepared(
                prepared,
                "secret".into(),
                false,
                false,
                &abandoned,
                &shutdown,
            )
            .await
            .unwrap_err();
        assert!(
            err.to_string().contains("Mihomo exited during startup"),
            "unexpected error: {err:#}"
        );
        assert_eq!(
            std::fs::read_to_string(&active_cfg).unwrap(),
            "mode: rule\n# last-known-good\n",
            "config.yaml must be rolled back from .prev when wait_ready fails"
        );
        assert!(
            !run_dir.join("config.yaml.prev").exists(),
            "config.yaml.prev must be cleaned up after rollback"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn start_with_prepared_aborts_without_touching_running_core_when_abandoned() {
        let root =
            std::env::temp_dir().join(format!("qzyrium-core-mgr-abandoned-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let run_dir = root.join("run");
        std::fs::create_dir_all(&run_dir).unwrap();
        let active_cfg = run_dir.join("config.yaml");
        std::fs::write(&active_cfg, b"mode: rule\n# running-active\n").unwrap();

        let mut mgr = make_manager_with_running_dummy(root.clone(), "0".repeat(64), 19095, 17895);
        let prev_identity = mgr.running_identity().expect("running core identity");

        let stager = ConfigStager::new(&run_dir, &active_cfg);
        stager
            .stage(b"mode: global\n# abandoned-candidate\n")
            .unwrap();

        let prepared = PreparedConfig {
            mihomo_bin: root.join("unused.exe"),
            stager,
            effective: EffectiveCoreSummary {
                mixed_port: 17896,
                mixed_port_source: "override".into(),
                controller_port: 19096,
                log_level: "info".into(),
                log_level_source: "override".into(),
                mode: "global".into(),
                tun_enabled: false,
                allow_lan: false,
                direct_probe_port: None,
            },
        };

        let abandoned = AtomicBool::new(true);
        let shutdown = AtomicBool::new(false);
        let err = mgr
            .start_with_prepared(
                prepared,
                "new-secret".into(),
                false,
                false,
                &abandoned,
                &shutdown,
            )
            .await
            .unwrap_err();
        assert!(
            err.to_string().contains("cancelled"),
            "unexpected error: {err:#}"
        );
        assert_eq!(
            mgr.running_identity(),
            Some(prev_identity),
            "previous running core must remain untouched when start is already abandoned"
        );
        assert_eq!(
            std::fs::read_to_string(&active_cfg).unwrap(),
            "mode: rule\n# running-active\n",
            "active config must remain untouched"
        );
        assert!(
            !run_dir.join("config.candidate.yaml").exists(),
            "staged candidate must be cleaned up"
        );

        mgr.stop_core().await;
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn start_with_prepared_aborts_without_touching_running_core_when_shutdown() {
        let root =
            std::env::temp_dir().join(format!("qzyrium-core-mgr-shutdown-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let run_dir = root.join("run");
        std::fs::create_dir_all(&run_dir).unwrap();
        let active_cfg = run_dir.join("config.yaml");
        std::fs::write(&active_cfg, b"mode: rule\n# running-active\n").unwrap();

        let mut mgr = make_manager_with_running_dummy(root.clone(), "0".repeat(64), 19095, 17895);
        let prev_identity = mgr.running_identity().expect("running core identity");

        let stager = ConfigStager::new(&run_dir, &active_cfg);
        stager
            .stage(b"mode: global\n# shutdown-candidate\n")
            .unwrap();

        let prepared = PreparedConfig {
            mihomo_bin: root.join("unused.exe"),
            stager,
            effective: EffectiveCoreSummary {
                mixed_port: 17896,
                mixed_port_source: "override".into(),
                controller_port: 19096,
                log_level: "info".into(),
                log_level_source: "override".into(),
                mode: "global".into(),
                tun_enabled: false,
                allow_lan: false,
                direct_probe_port: None,
            },
        };

        let abandoned = AtomicBool::new(false);
        let shutdown = AtomicBool::new(true);
        let err = mgr
            .start_with_prepared(
                prepared,
                "new-secret".into(),
                false,
                false,
                &abandoned,
                &shutdown,
            )
            .await
            .unwrap_err();
        assert!(
            err.to_string().contains("service shutdown"),
            "unexpected error: {err:#}"
        );
        assert_eq!(
            mgr.running_identity(),
            Some(prev_identity),
            "previous running core must remain untouched until explicit stop_core"
        );
        assert_eq!(
            std::fs::read_to_string(&active_cfg).unwrap(),
            "mode: rule\n# running-active\n",
            "active config must remain untouched"
        );
        assert!(
            !run_dir.join("config.candidate.yaml").exists(),
            "staged candidate must be cleaned up"
        );

        mgr.stop_core().await;
        let _ = std::fs::remove_dir_all(&root);
    }
}
