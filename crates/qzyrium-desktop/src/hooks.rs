#[cfg(windows)]
use crate::paths::locate_service_exe;
use crate::paths::{channel_dir, core_binary_name, locate_sidecar_for_channel};
#[cfg(windows)]
use crate::win_sys;
use anyhow::Result;
use qzyrium_core::service_check::run_service_checks_isolated;
use qzyrium_core::updater::{
    download_and_install_core_for_source_with_proxy, resolve_core_source_from_settings,
};
use qzyrium_core::{
    ActiveConfigBuilder, MihomoApiClient, ProfileManager, ProxyIpInfo, ServiceCheckResult,
    ServiceCheckTarget, SettingService,
};
use qzyrium_desktop::{
    generate_default_pac_script, is_elevated, render_custom_pac_script, restart_as_admin,
    set_auto_start, DesktopSysProxy, MihomoSupervisor, PacServer,
};
use qzyrium_gpui::state::BoxFuture;
use qzyrium_gpui::DesktopHooks;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{watch, Mutex};
#[cfg(windows)]
use tracing::info;
use tracing::warn;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CoreEpoch {
    #[allow(dead_code)]
    pub(crate) seq: u64,
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) service_pid: Option<u32>,
}

#[derive(Clone)]
pub(crate) struct DesktopBridgeHooks {
    pub(crate) operation: Arc<Mutex<()>>,
    pub(crate) shutting_down: Arc<std::sync::atomic::AtomicBool>,
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) using_service: Arc<std::sync::atomic::AtomicBool>,
    pub(crate) core_epoch_counter: Arc<std::sync::atomic::AtomicU64>,
    pub(crate) core_epoch_tx: watch::Sender<Option<CoreEpoch>>,
    pub(crate) active_binary_path: Arc<std::sync::RwLock<PathBuf>>,
    pub(crate) data_dir: PathBuf,
    pub(crate) settings: Arc<SettingService>,
    pub(crate) profiles: Arc<ProfileManager>,
    pub(crate) supervisor: Arc<MihomoSupervisor>,
    pub(crate) api_client: Arc<MihomoApiClient>,
    pub(crate) pac_server: Arc<Mutex<Option<PacServer>>>,
    pub(crate) run_dir: PathBuf,
    pub(crate) config_path: PathBuf,
    pub(crate) core_only_tx: tokio::sync::mpsc::UnboundedSender<()>,
}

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

fn rename_with_retry(src: &std::path::Path, dst: &std::path::Path) -> Result<()> {
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    loop {
        match std::fs::rename(src, dst) {
            Ok(()) => return Ok(()),
            Err(err) if std::time::Instant::now() < deadline => {
                let is_lock = err.kind() == std::io::ErrorKind::PermissionDenied
                    || (cfg!(windows) && matches!(err.raw_os_error(), Some(5 | 32 | 33)));
                if !is_lock {
                    return Err(err.into());
                }
                std::thread::sleep(Duration::from_millis(120));
            }
            Err(err) => return Err(err.into()),
        }
    }
}

impl DesktopBridgeHooks {
    fn mark_core_started(&self, service_pid: Option<u32>) {
        let seq = self
            .core_epoch_counter
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            .wrapping_add(1);
        let _ = self.core_epoch_tx.send(Some(CoreEpoch { seq, service_pid }));
    }

    fn mark_core_stopped(&self) {
        let _ = self.core_epoch_tx.send(None);
    }

    async fn set_active_binary(&self, path: PathBuf) {
        self.supervisor.set_binary_path(path.clone()).await;
        if let Ok(mut guard) = self.active_binary_path.write() {
            *guard = path;
        }
    }
    async fn render_active_config(
        &self,
    ) -> Result<(serde_json::Value, String, u16, u16, Option<String>)> {
        let s = self.settings.get_value().await;
        let (profile, profile_yaml) = self.profiles.get_active_profile_with_content().await?;
        let custom_rules = profile.custom_rules;

        let builder = ActiveConfigBuilder::from_settings(s.clone());
        let secret = s["kernel"]["controllerSecret"].as_str().map(String::from);
        let (rendered, effective) =
            builder.render_with_rules_and_effective(&profile_yaml, &custom_rules)?;
        Ok((
            s,
            rendered,
            effective.mixed_port,
            effective.controller_port,
            secret,
        ))
    }

    async fn apply_sys_proxy_from_settings(
        &self,
        enable: bool,
        s: &serde_json::Value,
        mixed_port: u16,
    ) -> Result<()> {
        if !enable {
            let dir = self.data_dir.clone();
            tokio::task::spawn_blocking(move || {
                DesktopSysProxy::apply_manual(false, "127.0.0.1", 0, &[], Some(&dir))
            })
            .await??;
            *self.pac_server.lock().await = None;
            return Ok(());
        }
        let mode = s["sysProxy"]["mode"].as_str().unwrap_or("manual");
        let host = s["sysProxy"]["host"]
            .as_str()
            .unwrap_or("127.0.0.1")
            .to_string();
        let bypass: Vec<String> = s["sysProxy"]["bypass"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();

        if mode == "pac" {
            let custom_pac = s["sysProxy"]["pacScript"].as_str().unwrap_or("").trim();
            let script = if custom_pac.is_empty() {
                generate_default_pac_script(&host, mixed_port, &bypass)
            } else {
                render_custom_pac_script(custom_pac, &host, mixed_port)?
            };
            let mut guard = self.pac_server.lock().await;
            let pac_url = if let Some(ref srv) = *guard {
                srv.update_script(script);
                srv.pac_url()
            } else {
                let srv = PacServer::start(script).await?;
                let url = srv.pac_url();
                *guard = Some(srv);
                url
            };
            let dir = self.data_dir.clone();
            let res = tokio::task::spawn_blocking(move || {
                DesktopSysProxy::apply_pac(true, &pac_url, Some(&dir))
            })
            .await?;
            #[cfg(windows)]
            if res.is_ok() {
                win_sys::ensure_proxy_watchdog_spawned(&self.data_dir);
            }
            res
        } else {
            let dir = self.data_dir.clone();
            tokio::task::spawn_blocking(move || {
                DesktopSysProxy::apply_manual(true, &host, mixed_port, &bypass, Some(&dir))
            })
            .await??;
            #[cfg(windows)]
            win_sys::ensure_proxy_watchdog_spawned(&self.data_dir);
            *self.pac_server.lock().await = None;
            Ok(())
        }
    }

    async fn restore_saved_proxy_selections(&self, s: &serde_json::Value) {
        if let Some(map) = s["selectedGroupProxies"].as_object() {
            for (group, proxy_val) in map {
                if let Some(proxy) = proxy_val.as_str() {
                    if !proxy.is_empty() {
                        let _ = self.api_client.select_proxy(group, proxy).await;
                    }
                }
            }
        }
    }

    pub(crate) async fn is_any_core_running(&self) -> bool {
        self.is_any_core_running_with_clear(true, None).await
    }

    async fn is_any_core_running_with_clear(
        &self,
        allow_clear: bool,
        expected_epoch: Option<u64>,
    ) -> bool {
        let can_clear = || {
            if !allow_clear {
                return false;
            }
            if let Some(exp) = expected_epoch {
                self.operation.try_lock().is_ok()
                    && self
                        .core_epoch_counter
                        .load(std::sync::atomic::Ordering::SeqCst)
                        == exp
            } else {
                true
            }
        };
        #[cfg(windows)]
        if self.using_service.load(std::sync::atomic::Ordering::SeqCst) {
            match qzyrium_service::client::status().await {
                Ok(s) if s.core_running => return true,
                Ok(_) => {
                    if can_clear() {
                        self.using_service
                            .store(false, std::sync::atomic::Ordering::SeqCst);
                        self.mark_core_stopped();
                    }
                    return false;
                }
                Err(first_err) => {
                    warn!("TUN service status check failed transiently ({first_err}); retrying");
                    tokio::time::sleep(Duration::from_millis(250)).await;
                    match qzyrium_service::client::status().await {
                        Ok(s) if s.core_running => return true,
                        Ok(_) => {
                            if can_clear() {
                                self.using_service
                                    .store(false, std::sync::atomic::Ordering::SeqCst);
                                self.mark_core_stopped();
                            }
                            return false;
                        }
                        Err(second_err) => {
                            // Fall back to direct controller ping before declaring core dead
                            if self.api_client.get_version().await.is_ok() {
                                return true;
                            }
                            warn!("TUN service unreachable ({second_err}) and controller down");
                            if can_clear() {
                                self.using_service
                                    .store(false, std::sync::atomic::Ordering::SeqCst);
                                self.mark_core_stopped();
                            }
                            return false;
                        }
                    }
                }
            }
        }
        let running = self.supervisor.is_running().await;
        if !running && self.core_epoch_tx.borrow().is_some() && can_clear() {
            self.mark_core_stopped();
        }
        running
    }

    #[cfg(windows)]
    async fn wait_for_service_ready_with_hash(
        &self,
        expected_sha: &str,
        require_exact_service_version: bool,
    ) -> Result<()> {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        while tokio::time::Instant::now() < deadline {
            if let Ok(st) =
                qzyrium_service::client::ping_with_timeout(Duration::from_millis(500)).await
            {
                let ver_ok = st.protocol_version == qzyrium_service::protocol::PROTOCOL_VERSION
                    && (!require_exact_service_version
                        || st.service_version == env!("CARGO_PKG_VERSION"));
                if ver_ok && st.mihomo_sha256.eq_ignore_ascii_case(expected_sha) {
                    return Ok(());
                }
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        anyhow::bail!("Qzyrium TUN Service installed but did not respond on IPC pipe")
    }

    #[cfg(windows)]
    async fn ensure_tun_service_ready(&self) -> Result<()> {
        let mihomo_exe = self.supervisor.binary_path().await;
        if !mihomo_exe.is_file() {
            anyhow::bail!("Core binary for the selected channel is not installed");
        }
        let p = mihomo_exe.clone();
        let local_sha = tokio::task::spawn_blocking(move || qzyrium_service::security::sha256_file(&p))
            .await
            .map_err(|e| anyhow::anyhow!("SHA-256 task panicked: {e}"))??;

        if let Ok(st) =
            qzyrium_service::client::ping_with_timeout(Duration::from_secs(2)).await
        {
            if st.protocol_version == qzyrium_service::protocol::PROTOCOL_VERSION
                && st.service_version == env!("CARGO_PKG_VERSION")
            {
                if st.mihomo_sha256.eq_ignore_ascii_case(&local_sha) {
                    return Ok(());
                }
                let Some(svc_exe) = locate_service_exe() else {
                    anyhow::bail!(
                        "TUN mode requires Qzyrium TUN Service (qzyrium-service.exe) or Administrator privileges on Windows"
                    );
                };
                let bin_for_uac = mihomo_exe.clone();
                tokio::task::spawn_blocking(move || {
                    qzyrium_service::installer::request_update_mihomo_via_uac(
                        &svc_exe,
                        &bin_for_uac,
                    )
                })
                .await
                .map_err(|e| anyhow::anyhow!("TUN service binary sync task panicked: {e}"))??;
                return self
                    .wait_for_service_ready_with_hash(&local_sha, true)
                    .await;
            }
        }
        let Some(svc_exe) = locate_service_exe() else {
            anyhow::bail!(
                "TUN mode requires Qzyrium TUN Service (qzyrium-service.exe) or Administrator privileges on Windows"
            );
        };
        let geo_dir = self.run_dir.clone();
        let gd = geo_dir.clone();
        let _ = tokio::task::spawn_blocking(move || {
            qzyrium_desktop::process_manager::install_geo_resources(&gd);
        })
        .await;
        tokio::task::spawn_blocking(move || {
            qzyrium_service::installer::request_install_via_uac(
                &svc_exe,
                &mihomo_exe,
                Some(&geo_dir),
            )
        })
        .await
        .map_err(|e| anyhow::anyhow!("TUN service installation task panicked: {e}"))??;

        self.wait_for_service_ready_with_hash(&local_sha, true)
            .await
    }

    pub(crate) async fn clear_proxy(&self) -> Result<()> {
        self.apply_sys_proxy_from_settings(false, &serde_json::Value::Null, 0)
            .await
    }

    #[cfg(windows)]
    async fn stop_service_core_if_running(&self, force: bool) -> Result<()> {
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

    async fn stop_core_impl(&self) -> Result<()> {
        let proxy_result = self.clear_proxy().await;
        #[cfg(windows)]
        {
            win_sys::stop_proxy_watchdog();
            let was_service = self.using_service.load(std::sync::atomic::Ordering::SeqCst);
            if let Err(e) = self.stop_service_core_if_running(was_service).await {
                warn!("Failed to stop Qzyrium TUN Service core: {e}");
                if was_service {
                    let _ = self.supervisor.stop_graceful(&self.api_client).await;
                    return Err(e);
                }
            }
            self.using_service
                .store(false, std::sync::atomic::Ordering::SeqCst);
        }
        self.mark_core_stopped();
        self.supervisor.stop_graceful(&self.api_client).await?;
        proxy_result
    }

    async fn stage_and_validate_candidate(&self, rendered: String) -> Result<PathBuf> {
        tokio::fs::create_dir_all(&self.run_dir).await?;
        let candidate_path = self.run_dir.join("config.candidate.yaml");
        let cand_clone = candidate_path.clone();
        let bytes = rendered.into_bytes();
        tokio::task::spawn_blocking(move || {
            qzyrium_core::atomic::write_atomic(&cand_clone, &bytes, false)
        })
        .await??;

        if let Err(e) = self
            .supervisor
            .validate_config(&self.run_dir, &candidate_path)
            .await
        {
            let _ = tokio::fs::remove_file(&candidate_path).await;
            return Err(e);
        }
        Ok(candidate_path)
    }

    async fn promote_candidate(&self, candidate_path: PathBuf) -> Result<Option<Vec<u8>>> {
        let cfg_path = self.config_path.clone();
        tokio::task::spawn_blocking(move || {
            let prev = std::fs::read(&cfg_path).ok();
            let content = std::fs::read(&candidate_path)?;
            qzyrium_core::atomic::write_atomic(&cfg_path, &content, false)?;
            let _ = std::fs::remove_file(&candidate_path);
            Ok::<Option<Vec<u8>>, anyhow::Error>(prev)
        })
        .await?
    }

    async fn validate_rendered_temp(&self, prefix: &'static str, rendered: String) -> Result<()> {
        if !self.supervisor.binary_path().await.exists() {
            return Ok(());
        }
        tokio::fs::create_dir_all(&self.run_dir).await?;
        let run_dir = self.run_dir.clone();
        let bytes = rendered.into_bytes();
        let temp_file = tokio::task::spawn_blocking(move || -> Result<tempfile::NamedTempFile> {
            use std::io::Write;
            let mut f = tempfile::Builder::new()
                .prefix(prefix)
                .suffix(".yaml")
                .tempfile_in(&run_dir)?;
            f.write_all(&bytes)?;
            f.flush()?;
            Ok(f)
        })
        .await??;
        self.supervisor
            .validate_config(&self.run_dir, temp_file.path())
            .await
    }

    async fn start_core_impl(&self) -> Result<()> {
        let s = self.settings.get_value().await;
        let selected_channel = s["kernel"]["channel"].as_str().unwrap_or("stable");
        let expected_bin = locate_sidecar_for_channel(&self.data_dir, selected_channel);
        if self.supervisor.binary_path().await != expected_bin {
            self.set_active_binary(expected_bin.clone()).await;
        }
        if !expected_bin.is_file() {
            anyhow::bail!("Core binary for the selected channel is not installed");
        }
        let (profile, profile_yaml) = self.profiles.get_active_profile_with_content().await?;
        let custom_rules = profile.custom_rules;
        let tun_enable = s["kernel"]["tun"]["enable"].as_bool().unwrap_or(false);
        let sys_proxy_enable = s["sysProxy"]["enable"].as_bool().unwrap_or(false);

        #[cfg(windows)]
        if tun_enable && !is_elevated() {
            // Split-Privilege TUN Service Mode: UI remains unprivileged in ANY folder while
            // the admin-only QzyriumTunService safely runs pinned Mihomo for TUN.
            self.ensure_tun_service_ready().await?;
            let _ = self.clear_proxy().await;
            win_sys::stop_proxy_watchdog();
            self.supervisor.stop_graceful(&self.api_client).await?;
            let handle =
                qzyrium_service::client::start_core(profile_yaml, s.clone(), custom_rules).await?;
            self.api_client
                .reconfigure(handle.controller_port, Some(handle.secret));
            self.using_service
                .store(true, std::sync::atomic::Ordering::SeqCst);
            self.mark_core_started(Some(handle.pid));
            info!(
                "Mihomo core started via Qzyrium TUN Service (PID {}, ctrl 127.0.0.1:{})",
                handle.pid, handle.controller_port
            );
            self.restore_saved_proxy_selections(&s).await;
            return Ok(());
        }

        // Switching to local unprivileged core: make sure any prior/orphaned service core is stopped
        #[cfg(windows)]
        {
            let was_service = self
                .using_service
                .swap(false, std::sync::atomic::Ordering::SeqCst);
            if let Err(e) = self.stop_service_core_if_running(was_service).await {
                warn!("Failed to stop previous Qzyrium TUN Service core: {e}");
            }
        }

        let builder = ActiveConfigBuilder::from_settings(s.clone());
        let secret = s["kernel"]["controllerSecret"].as_str().map(String::from);
        let (rendered, effective) =
            builder.render_with_rules_and_effective(&profile_yaml, &custom_rules)?;
        let mixed_port = effective.mixed_port;
        let controller_port = effective.controller_port;

        if tun_enable {
            let _ = self.clear_proxy().await;
        }

        // Validate candidate config via `mihomo -t` before replacing active config.yaml
        let candidate_path = self.stage_and_validate_candidate(rendered).await?;
        let _ = self.promote_candidate(candidate_path).await?;

        self.supervisor
            .set_low_memory_mode(s["general"]["lowMemoryMode"].as_bool().unwrap_or(false));
        self.api_client.reconfigure(controller_port, secret);
        self.supervisor
            .start_with_controller(&self.run_dir, &self.config_path, Some(controller_port))
            .await?;

        if let Err(e) = self
            .supervisor
            .wait_controller_ready(&self.api_client, Duration::from_secs(10))
            .await
        {
            let _ = self.supervisor.stop_graceful(&self.api_client).await;
            return Err(e);
        }

        self.mark_core_started(None);
        self.restore_saved_proxy_selections(&s).await;

        if let Err(e) = self
            .apply_sys_proxy_from_settings(sys_proxy_enable && !tun_enable, &s, mixed_port)
            .await
        {
            self.stop_core_impl().await?;
            return Err(e);
        }
        Ok(())
    }

    async fn reload_core_impl(&self) -> Result<()> {
        let s = self.settings.get_value().await;
        let (profile, profile_yaml) = self.profiles.get_active_profile_with_content().await?;
        let custom_rules = profile.custom_rules;
        let tun_enable = s["kernel"]["tun"]["enable"].as_bool().unwrap_or(false);
        let sys_proxy_enable = s["sysProxy"]["enable"].as_bool().unwrap_or(false);

        #[cfg(windows)]
        if tun_enable && !is_elevated() {
            let was_using_service = self.using_service.load(std::sync::atomic::Ordering::SeqCst);
            if !was_using_service && self.supervisor.is_running().await {
                let pre_rendered = ActiveConfigBuilder::from_settings(s.clone())
                    .render_with_rules(&profile_yaml, &custom_rules)?;
                self.validate_rendered_temp(".validate-svc-", pre_rendered)
                    .await?;
            }
            self.ensure_tun_service_ready().await?;
            if !was_using_service {
                let _ = self.clear_proxy().await;
                win_sys::stop_proxy_watchdog();
                self.supervisor.stop_graceful(&self.api_client).await?;
            }
            let handle =
                qzyrium_service::client::reload_core(profile_yaml, s.clone(), custom_rules).await?;
            self.api_client
                .reconfigure(handle.controller_port, Some(handle.secret));
            self.using_service
                .store(true, std::sync::atomic::Ordering::SeqCst);
            self.mark_core_started(Some(handle.pid));
            info!(
                "Mihomo core reloaded via Qzyrium TUN Service (PID {}, ctrl 127.0.0.1:{})",
                handle.pid, handle.controller_port
            );
            if s["general"]["autoCloseConnection"]
                .as_bool()
                .unwrap_or(false)
            {
                let _ = self.api_client.close_all_connections().await;
            }
            self.restore_saved_proxy_selections(&s).await;
            return Ok(());
        }

        #[cfg(windows)]
        if self.using_service.load(std::sync::atomic::Ordering::SeqCst) {
            // Leaving service TUN mode -> switch cleanly back to local core
            self.stop_core_impl().await?;
            return self.start_core_impl().await;
        }

        let builder = ActiveConfigBuilder::from_settings(s.clone());
        let secret = s["kernel"]["controllerSecret"].as_str().map(String::from);
        let (rendered, effective) =
            builder.render_with_rules_and_effective(&profile_yaml, &custom_rules)?;
        let mixed_port = effective.mixed_port;
        let controller_port = effective.controller_port;

        // Validate candidate BEFORE touching system proxy or the live `config.yaml`!
        let candidate_path = self.stage_and_validate_candidate(rendered).await?;

        // Clear System Proxy BEFORE activating TUN to prevent transient routing loops
        if tun_enable {
            let _ = self.clear_proxy().await;
        }

        let new_low_mem = s["general"]["lowMemoryMode"].as_bool().unwrap_or(false);
        let low_mem_changed = self.supervisor.low_memory_mode() != new_low_mem;
        let endpoint_changed = self.api_client.ws_url()
            != format!("ws://127.0.0.1:{controller_port}")
            || self.api_client.secret() != secret;
        if endpoint_changed || low_mem_changed || !self.supervisor.is_running().await {
            let _ = tokio::fs::remove_file(&candidate_path).await;
            self.stop_core_impl().await?;
            return self.start_core_impl().await;
        }

        // Write validated config to `config.yaml` (keeping in-memory backup for rollback)
        // so Mihomo's active config path always points to `config.yaml`, never a deleted temp file.
        let prev_config = self.promote_candidate(candidate_path).await?;

        let cfg_str = self.config_path.to_string_lossy().to_string();
        if let Err(reload_err) = self.api_client.reload_config(&cfg_str).await {
            if let Some(prev) = prev_config {
                let cfg_rollback = self.config_path.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    qzyrium_core::atomic::write_atomic(&cfg_rollback, &prev, false)
                })
                .await;
            }
            // If core is still alive and rejected hot-reload, keep the healthy core running!
            if self.supervisor.is_running().await {
                return Err(reload_err);
            }
            self.stop_core_impl().await?;
            return self.start_core_impl().await;
        }

        if s["general"]["autoCloseConnection"]
            .as_bool()
            .unwrap_or(false)
        {
            let _ = self.api_client.close_all_connections().await;
        }
        self.mark_core_started(None);
        self.restore_saved_proxy_selections(&s).await;
        self.apply_sys_proxy_from_settings(sys_proxy_enable && !tun_enable, &s, mixed_port)
            .await
    }

    /// Sync `binary_path` into `QzyriumTunService` ONLY when TUN mode is enabled (or service was
    /// active); users currently in System Proxy mode are never blocked by an unexpected UAC prompt
    /// because `ensure_tun_service_ready()` verifies and syncs the hash on demand when TUN starts.
    /// Sets `*svc_updated = true` as soon as the elevated helper succeeds so rollback always restores
    /// the previous binary even if the post-sync readiness check fails.
    async fn sync_service_binary(
        &self,
        binary_path: &std::path::Path,
        force_sync: bool,
        svc_updated: &mut bool,
    ) -> Result<()> {
        #[cfg(windows)]
        {
            if !force_sync {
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
            let bin_for_hash = binary_path.to_path_buf();
            let local_sha =
                tokio::task::spawn_blocking(move || qzyrium_service::security::sha256_file(&bin_for_hash))
                    .await
                    .map_err(|e| anyhow::anyhow!("SHA-256 task panicked: {e}"))??;
            let mut needs_full_upgrade = false;
            if let Ok(st) =
                qzyrium_service::client::ping_with_timeout(Duration::from_millis(800)).await
            {
                if st.protocol_version == qzyrium_service::protocol::PROTOCOL_VERSION
                    && st.service_version == env!("CARGO_PKG_VERSION")
                    && st.mihomo_sha256.eq_ignore_ascii_case(&local_sha)
                {
                    return Ok(());
                }
                if st.service_version != env!("CARGO_PKG_VERSION")
                    || st.protocol_version != qzyrium_service::protocol::PROTOCOL_VERSION
                {
                    needs_full_upgrade = true;
                }
            }
            let Some(svc_exe) = locate_service_exe() else {
                anyhow::bail!(
                    "Qzyrium TUN Service is installed but qzyrium-service.exe could not be located to sync the core binary"
                );
            };
            let dest_for_svc = binary_path.to_path_buf();
            if needs_full_upgrade {
                let geo_dir = self.run_dir.clone();
                tokio::task::spawn_blocking(move || {
                    qzyrium_service::installer::request_install_via_uac(
                        &svc_exe,
                        &dest_for_svc,
                        Some(&geo_dir),
                    )
                })
                .await
                .map_err(|e| anyhow::anyhow!("TUN service upgrade task panicked: {e}"))??;
            } else {
                tokio::task::spawn_blocking(move || {
                    qzyrium_service::installer::request_update_mihomo_via_uac(
                        &svc_exe,
                        &dest_for_svc,
                    )
                })
                .await
                .map_err(|e| anyhow::anyhow!("TUN service binary sync task panicked: {e}"))??;
            }
            *svc_updated = true;
            self.wait_for_service_ready_with_hash(&local_sha, needs_full_upgrade)
                .await?;
            Ok(())
        }
        #[cfg(not(windows))]
        {
            let _ = (binary_path, force_sync, svc_updated);
            Ok(())
        }
    }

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
            let temp_cfg = tokio::task::spawn_blocking(move || -> Result<tempfile::NamedTempFile> {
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

    async fn install_staged_core_binary(
        &self,
        dir: &std::path::Path,
        candidate: PathBuf,
    ) -> Result<String> {
        let check = MihomoSupervisor::with_binary(candidate.clone());
        let version = self.validate_candidate_binary(&check).await?;
        let _guard = self.operation.lock().await;
        if self.shutting_down.load(std::sync::atomic::Ordering::SeqCst) {
            anyhow::bail!("Application is shutting down");
        }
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
        if running {
            if let Err(e) = self.stop_core_impl().await {
                if had_user_binary {
                    let _ = std::fs::remove_file(&backup);
                }
                return Err(e);
            }
        }
        let mut svc_updated = false;
        let result: Result<()> = async {
            let cand_mv = candidate.clone();
            let dest_mv = dest.clone();
            tokio::task::spawn_blocking(move || rename_with_retry(&cand_mv, &dest_mv)).await??;
            self.set_active_binary(dest.clone()).await;
            self.sync_service_binary(&dest, false, &mut svc_updated)
                .await?;
            if running {
                self.start_core_impl().await?;
            }
            Ok(())
        }
        .await;
        if let Err(failure) = result {
            let cand_rb = candidate.clone();
            let dest_rb = dest.clone();
            let bak_rb = backup.clone();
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
            self.set_active_binary(previous.clone()).await;
            if svc_updated && previous.is_file() {
                let mut rb_flag = false;
                let _ = self.sync_service_binary(&previous, true, &mut rb_flag).await;
            }
            if running {
                self.start_core_impl().await.map_err(|rollback| {
                    anyhow::anyhow!(
                        "Update failed: {failure}. Restarting previous core failed: {rollback}"
                    )
                })?;
            }
            return Err(failure);
        }
        if had_user_binary {
            let _ = tokio::fs::remove_file(&backup).await;
        }
        Ok(version)
    }
}

impl DesktopHooks for DesktopBridgeHooks {
    fn start_core(&self) -> BoxFuture<Result<()>> {
        let this = self.clone();
        Box::pin(async move {
            let _guard = this.operation.lock().await;
            if this.shutting_down.load(std::sync::atomic::Ordering::SeqCst) {
                anyhow::bail!("Application is shutting down");
            }
            this.start_core_impl().await
        })
    }

    fn stop_core(&self) -> BoxFuture<Result<()>> {
        let this = self.clone();
        Box::pin(async move {
            let _guard = this.operation.lock().await;
            this.stop_core_impl().await
        })
    }

    fn restart_core(&self) -> BoxFuture<Result<()>> {
        let this = self.clone();
        Box::pin(async move {
            let _guard = this.operation.lock().await;
            if this.shutting_down.load(std::sync::atomic::Ordering::SeqCst) {
                anyhow::bail!("Application is shutting down");
            }
            this.stop_core_impl().await?;
            this.start_core_impl().await
        })
    }

    fn reload_core(&self) -> BoxFuture<Result<()>> {
        let this = self.clone();
        Box::pin(async move {
            let _guard = this.operation.lock().await;
            if this.shutting_down.load(std::sync::atomic::Ordering::SeqCst) {
                anyhow::bail!("Application is shutting down");
            }
            this.reload_core_impl().await
        })
    }

    fn set_sys_proxy(&self, enabled: bool) -> BoxFuture<Result<()>> {
        let this = self.clone();
        Box::pin(async move {
            let _guard = this.operation.lock().await;
            if this.shutting_down.load(std::sync::atomic::Ordering::SeqCst) {
                return Ok(());
            }
            if !enabled {
                return this.clear_proxy().await;
            }
            anyhow::ensure!(this.is_any_core_running().await, "Mihomo is not running");
            let (s, _, mixed_port, _, _) = this.render_active_config().await?;
            this.apply_sys_proxy_from_settings(true, &s, mixed_port)
                .await
        })
    }

    fn is_core_running(&self) -> BoxFuture<bool> {
        let this = self.clone();
        Box::pin(async move {
            let epoch_before = this
                .core_epoch_counter
                .load(std::sync::atomic::Ordering::SeqCst);
            let allow_clear = this.operation.try_lock().is_ok();
            this.is_any_core_running_with_clear(allow_clear, Some(epoch_before))
                .await
        })
    }

    fn is_elevated(&self) -> bool {
        is_elevated()
    }

    fn can_use_tun(&self) -> bool {
        #[cfg(windows)]
        {
            is_elevated() || locate_service_exe().is_some()
        }
        #[cfg(not(windows))]
        {
            is_elevated()
        }
    }

    fn restart_as_admin(&self) -> Result<()> {
        restart_as_admin()
    }

    fn set_auto_start(&self, enabled: bool, as_admin: bool, silent: bool) -> Result<()> {
        set_auto_start(enabled, as_admin, silent)
    }

    fn get_core_binary_version(&self) -> BoxFuture<String> {
        let supervisor = self.supervisor.clone();
        Box::pin(async move { supervisor.get_binary_version().await })
    }

    fn get_core_binary_path(&self) -> PathBuf {
        self.active_binary_path
            .read()
            .map(|p| p.clone())
            .unwrap_or_else(|_| locate_sidecar_for_channel(&self.data_dir, "release"))
    }

    fn install_core_binary(&self, download_url: String) -> BoxFuture<Result<String>> {
        self.install_core_binary_for_channel(download_url, "release".to_string())
    }

    fn install_core_binary_for_channel(
        &self,
        download_url: String,
        channel: String,
    ) -> BoxFuture<Result<String>> {
        let this = self.clone();
        Box::pin(async move {
            // Download outside the lifecycle lock so Quit and Stop remain responsive.
            let settings = this.settings.get_value().await;
            let source = resolve_core_source_from_settings(&settings, Some(&channel))?;
            let fallback_proxy = if this.is_any_core_running_with_clear(false, None).await {
                let mp = settings["kernel"]["mixedPort"].as_u64().unwrap_or(7895);
                if mp > 0 && mp <= 65535 {
                    Some(format!("http://127.0.0.1:{mp}"))
                } else {
                    None
                }
            } else {
                None
            };
            let dir = channel_dir(&this.data_dir, &channel);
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
            this.install_staged_core_binary(&dir, candidate).await
        })
    }

    fn import_local_core_binary(&self, source_path: PathBuf) -> BoxFuture<Result<String>> {
        let this = self.clone();
        Box::pin(async move {
            const MAX_LOCAL_CORE_BYTES: u64 = 200 * 1024 * 1024;
            let meta = tokio::fs::metadata(&source_path).await?;
            anyhow::ensure!(meta.is_file(), "Selected core path is not a regular file");
            anyhow::ensure!(
                meta.len() > 0 && meta.len() <= MAX_LOCAL_CORE_BYTES,
                "Selected core binary size is invalid (max 200 MiB)"
            );
            let dir = channel_dir(&this.data_dir, "local");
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
            this.install_staged_core_binary(&dir, candidate).await
        })
    }

    fn switch_core_channel(&self, channel: String) -> BoxFuture<Result<String>> {
        let this = self.clone();
        Box::pin(async move {
            let target = locate_sidecar_for_channel(&this.data_dir, &channel);
            let _guard = this.operation.lock().await;
            if this.shutting_down.load(std::sync::atomic::Ordering::SeqCst) {
                anyhow::bail!("Application is shutting down");
            }
            let running = this.is_any_core_running().await;
            if !target.exists() {
                if !running {
                    this.set_active_binary(target).await;
                }
                return Ok("not installed".to_string());
            }
            let current = this.supervisor.binary_path().await;
            if current != target {
                let target_check = MihomoSupervisor::with_binary(target.clone());
                let target_ver = this.validate_candidate_binary(&target_check).await?;
                if running {
                    this.stop_core_impl().await?;
                }
                let mut svc_updated = false;
                let switch_res: Result<()> = async {
                    this.set_active_binary(target.clone()).await;
                    this.sync_service_binary(&target, false, &mut svc_updated)
                        .await?;
                    if running {
                        this.start_core_impl().await?;
                    }
                    Ok(())
                }
                .await;
                if let Err(failure) = switch_res {
                    this.set_active_binary(current.clone()).await;
                    if svc_updated && current.is_file() {
                        let mut rb_flag = false;
                        let _ = this.sync_service_binary(&current, true, &mut rb_flag).await;
                    }
                    if running {
                        this.start_core_impl().await.map_err(|rollback| {
                            anyhow::anyhow!(
                                "Channel switch failed: {failure}. Restarting previous core failed: {rollback}"
                            )
                        })?;
                    }
                    return Err(failure);
                }
                return Ok(target_ver);
            }
            Ok(this.supervisor.get_binary_version().await)
        })
    }

    fn run_isolated_service_check(
        &self,
        node: String,
        targets: Vec<ServiceCheckTarget>,
    ) -> BoxFuture<Option<(Option<ProxyIpInfo>, Vec<ServiceCheckResult>)>> {
        let this = self.clone();
        Box::pin(async move {
            let binary = this.supervisor.binary_path().await;
            if !binary.exists() {
                return None;
            }
            let Ok((_, profile_yaml)) = this.profiles.get_active_profile_with_content().await
            else {
                return None;
            };
            match run_service_checks_isolated(
                &binary,
                &this.run_dir,
                &profile_yaml,
                &node,
                &targets,
            )
            .await
            {
                Ok(result) => Some(result),
                Err(e) => {
                    warn!("Isolated service check failed, falling back to live controller: {e}");
                    None
                }
            }
        })
    }

    fn validate_profile_rules(
        &self,
        profile_yaml: String,
        rules: Vec<qzyrium_core::CustomRuleItem>,
    ) -> BoxFuture<Result<Vec<qzyrium_core::CustomRuleItem>>> {
        let this = self.clone();
        Box::pin(async move {
            let s = this.settings.get_value().await;
            let builder = ActiveConfigBuilder::from_settings(s);
            let binary = this.supervisor.binary_path().await;
            if binary.exists() {
                let run_dir_c = this.run_dir.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    qzyrium_desktop::process_manager::install_geo_resources(&run_dir_c);
                })
                .await;
                qzyrium_core::rule_editor::validate_rules_with_mihomo(
                    &builder,
                    &profile_yaml,
                    rules,
                    &binary,
                    &this.run_dir,
                )
                .await
            } else {
                Ok(qzyrium_core::rule_editor::quarantine_invalid_rules_local(
                    rules,
                ))
            }
        })
    }

    fn validate_profile_yaml(
        &self,
        profile_yaml: String,
        custom_rules: Vec<qzyrium_core::CustomRuleItem>,
    ) -> BoxFuture<Result<()>> {
        let this = self.clone();
        Box::pin(async move {
            let s = this.settings.get_value().await;
            let builder = ActiveConfigBuilder::from_settings(s);
            let rendered = builder.render_with_rules(&profile_yaml, &custom_rules)?;
            this.validate_rendered_temp(".validate-yaml-", rendered)
                .await
        })
    }

    fn enter_core_only(&self) {
        let _ = self.core_only_tx.send(());
    }

    fn prepare_app_update_exit(&self) -> BoxFuture<Result<()>> {
        let this = self.clone();
        Box::pin(async move {
            this.shutting_down
                .store(true, std::sync::atomic::Ordering::SeqCst);
            let _guard = this.operation.lock().await;
            let _ = this.stop_core_impl().await;
            #[cfg(windows)]
            {
                let _ =
                    DesktopSysProxy::restore_if_owned_by(std::process::id(), Some(&this.data_dir));
                win_sys::stop_proxy_watchdog();
            }
            Ok(())
        })
    }
}
