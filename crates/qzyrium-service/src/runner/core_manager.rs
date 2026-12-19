use crate::protocol::{CoreHandleInfo, ServiceStatus, PROTOCOL_VERSION};
use crate::security::{verify_manifest_and_mihomo, KillOnCloseJob};
use anyhow::{bail, Context, Result};
use qzyrium_core::atomic::write_atomic;
use qzyrium_core::config_builder::ActiveConfigBuilder;
use qzyrium_core::models::{CustomRuleItem, EffectiveCoreSummary};
use qzyrium_core::process::{
    build_mihomo_command, format_mihomo_test_error, run_mihomo_config_test,
};
use qzyrium_core::settings::{generate_controller_secret, validate_settings_value};
use qzyrium_core::MihomoApiClient;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::process::Child;
use tokio::sync::Mutex;

pub(super) const MAX_LOG_LINES: usize = 500;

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
    run_dir: PathBuf,
    candidate_path: PathBuf,
    config_path: PathBuf,
    rendered: String,
    effective: EffectiveCoreSummary,
}

struct RunningCore {
    child: Child,
    pid: u32,
    controller_port: u16,
    mixed_port: u16,
    secret: String,
    low_mem: bool,
}

pub(super) struct CoreManager {
    root_dir: PathBuf,
    running: Option<RunningCore>,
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
            service_version: env!("CARGO_PKG_VERSION").to_string(),
            mihomo_sha256: self.mihomo_sha256.clone(),
            core_running: self.running.is_some(),
            core_pid: self.running.as_ref().map(|c| c.pid),
            controller_port: self.running.as_ref().map(|c| c.controller_port),
            mixed_port: self.running.as_ref().map(|c| c.mixed_port),
            mihomo_version: self.mihomo_version.clone(),
        }
    }

    fn publish_snapshot(&self) {
        if let Ok(mut guard) = self.status_snapshot.write() {
            *guard = self.build_status();
        }
    }

    async fn push_log(logs: &Arc<Mutex<VecDeque<String>>>, line: String) {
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

    pub(super) async fn stop_core(&mut self) {
        let Some(mut core) = self.running.take() else {
            self.publish_snapshot();
            return;
        };
        self.publish_snapshot();
        let api = MihomoApiClient::new(core.controller_port, Some(core.secret.clone()));
        // Gracefully disable TUN and flush connections so Wintun tears down routes/DNS cleanly
        api.graceful_teardown_tun().await;
        let _ = core.child.kill().await;
        let _ = tokio::time::timeout(Duration::from_secs(3), core.child.wait()).await;
        self.publish_snapshot();
    }

    async fn validate_config(mihomo_bin: &Path, run_dir: &Path, config_path: &Path) -> Result<()> {
        let out =
            run_mihomo_config_test(mihomo_bin, run_dir, config_path, Duration::from_secs(15))
                .await?;
        if !out.status.success() {
            bail!(
                "Mihomo configuration validation failed: {}",
                format_mihomo_test_error(&out)
            );
        }
        Ok(())
    }

    async fn prepare_and_validate_config(
        &mut self,
        profile_yaml: &str,
        mut settings: serde_json::Value,
        custom_rules: &[CustomRuleItem],
        runtime_secret: &str,
        required_ctrl_port: Option<u16>,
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

        let builder = ActiveConfigBuilder::from_settings(settings);
        let (rendered, effective) =
            builder.render_with_rules_and_effective(profile_yaml, custom_rules)?;

        if let Some(expected_port) = required_ctrl_port {
            if effective.controller_port != expected_port {
                return Ok(None);
            }
        }

        let run_dir = self.root_dir.join("run");
        std::fs::create_dir_all(&run_dir)?;
        let candidate_path = run_dir.join("config.candidate.yaml");
        let config_path = run_dir.join("config.yaml");
        write_atomic(&candidate_path, rendered.as_bytes(), false)?;

        if let Err(err) = Self::validate_config(&mihomo_bin, &run_dir, &candidate_path).await {
            let _ = std::fs::remove_file(&candidate_path);
            return Err(err);
        }

        Ok(Some(PreparedConfig {
            mihomo_bin,
            run_dir,
            candidate_path,
            config_path,
            rendered,
            effective,
        }))
    }

    async fn start_with_prepared(
        &mut self,
        prepared: PreparedConfig,
        runtime_secret: String,
        low_mem: bool,
    ) -> Result<CoreHandleInfo> {
        self.stop_core().await;
        write_atomic(&prepared.config_path, prepared.rendered.as_bytes(), false)?;
        let _ = std::fs::remove_file(&prepared.candidate_path);

        {
            let mut logs = self.logs.lock().await;
            logs.clear();
        }

        let mut cmd = build_mihomo_command(
            &prepared.mihomo_bin,
            &prepared.run_dir,
            &prepared.config_path,
            Some(prepared.effective.controller_port),
            low_mem,
        );

        let mut child = cmd
            .spawn()
            .with_context(|| format!("Failed to spawn {}", prepared.mihomo_bin.display()))?;
        if let Err(err) = KillOnCloseJob::assign_global(&child) {
            let _ = child.kill().await;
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
        let api = MihomoApiClient::new(
            prepared.effective.controller_port,
            Some(runtime_secret.clone()),
        );
        let mut exit_status = None;
        let ready = api
            .wait_ready(Duration::from_secs(10), || match child.try_wait() {
                Ok(Some(status)) => {
                    exit_status = Some(status);
                    false
                }
                _ => true,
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
                    bail!("Mihomo exited during startup ({}): {}", exit, tail);
                }
                // Gracefully tear down TUN before killing on timeout
                api.graceful_teardown_tun().await;
                let _ = child.kill().await;
                let _ = tokio::time::timeout(Duration::from_secs(3), child.wait()).await;
                return Err(err);
            }
        };
        self.mihomo_version = Some(ver);
        self.running = Some(RunningCore {
            child,
            pid,
            controller_port: prepared.effective.controller_port,
            mixed_port: prepared.effective.mixed_port,
            secret: runtime_secret.clone(),
            low_mem,
        });
        self.publish_snapshot();
        Ok(CoreHandleInfo {
            pid,
            controller_port: prepared.effective.controller_port,
            mixed_port: prepared.effective.mixed_port,
            secret: runtime_secret,
        })
    }

    pub(super) async fn start_or_restart(
        &mut self,
        profile_yaml: &str,
        settings: serde_json::Value,
        custom_rules: &[CustomRuleItem],
    ) -> Result<CoreHandleInfo> {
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
            )
            .await?
            .expect("prepare_and_validate_config with no required port always returns Some");

        self.start_with_prepared(prepared, runtime_secret, low_mem)
            .await
    }

    pub(super) async fn reload_core(
        &mut self,
        profile_yaml: &str,
        settings: serde_json::Value,
        custom_rules: &[CustomRuleItem],
    ) -> Result<CoreHandleInfo> {
        self.check_alive();
        let low_mem = settings["general"]["lowMemoryMode"]
            .as_bool()
            .unwrap_or(false);
        let Some(ref core) = self.running else {
            return self
                .start_or_restart(profile_yaml, settings, custom_rules)
                .await;
        };
        // Process env vars (GOGC/GOMEMLIMIT) only take effect on spawn
        if core.low_mem != low_mem {
            return self
                .start_or_restart(profile_yaml, settings, custom_rules)
                .await;
        }
        // Preserve the active runtime secret & verify whether controller port changed
        let runtime_secret = core.secret.clone();
        let current_ctrl_port = core.controller_port;

        let Some(prepared) = self
            .prepare_and_validate_config(
                profile_yaml,
                settings.clone(),
                custom_rules,
                &runtime_secret,
                Some(current_ctrl_port),
            )
            .await?
        else {
            return self
                .start_or_restart(profile_yaml, settings, custom_rules)
                .await;
        };

        let prev_config = std::fs::read(&prepared.config_path).ok();
        write_atomic(&prepared.config_path, prepared.rendered.as_bytes(), false)?;
        let _ = std::fs::remove_file(&prepared.candidate_path);

        let api = MihomoApiClient::new(current_ctrl_port, Some(runtime_secret.clone()));
        match api
            .reload_config(&prepared.config_path.to_string_lossy())
            .await
        {
            Ok(()) => {
                if let Some(ref mut c) = self.running {
                    c.mixed_port = prepared.effective.mixed_port;
                    let info = CoreHandleInfo {
                        pid: c.pid,
                        controller_port: c.controller_port,
                        mixed_port: c.mixed_port,
                        secret: c.secret.clone(),
                    };
                    self.publish_snapshot();
                    return Ok(info);
                }
            }
            Err(reload_err) => {
                if let Some(prev) = prev_config {
                    let _ = write_atomic(&prepared.config_path, &prev, false);
                }
                self.check_alive();
                if self.running.is_some() {
                    return Err(reload_err);
                }
            }
        }
        // Core exited during reload; reuse the already-validated PreparedConfig without running mihomo -t twice
        self.start_with_prepared(prepared, runtime_secret, low_mem)
            .await
    }
}
