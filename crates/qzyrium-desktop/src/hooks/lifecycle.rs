#[cfg(windows)]
use super::service_sync::ServiceSyncMode;
use super::DesktopBridgeHooks;
use crate::paths::locate_sidecar_for_channel;
#[cfg(windows)]
use crate::win_sys;
use anyhow::Result;
use qzyrium_core::ActiveConfigBuilder;
#[cfg(windows)]
use qzyrium_desktop::is_elevated;
use std::path::PathBuf;
use std::time::Duration;
#[cfg(windows)]
use tracing::info;
#[cfg(windows)]
use tracing::warn;

impl DesktopBridgeHooks {
    pub(super) async fn render_active_config(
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

    pub(super) async fn restore_saved_proxy_selections(&self, s: &serde_json::Value) {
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

    pub(super) async fn is_any_core_running_with_clear(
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

    pub(super) async fn stop_core_impl(&self) -> Result<()> {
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

    pub(super) async fn validate_rendered_temp(
        &self,
        prefix: &'static str,
        rendered: String,
    ) -> Result<()> {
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

    /// Split-Privilege TUN Service activation shared by both `start_core_impl` and `reload_core_impl`:
    /// UI remains unprivileged in ANY folder while the admin-only `QzyriumTunService` safely runs pinned Mihomo.
    #[cfg(windows)]
    async fn activate_service_core(
        &self,
        is_reload: bool,
        profile_yaml: String,
        s: &serde_json::Value,
        custom_rules: Vec<qzyrium_core::CustomRuleItem>,
    ) -> Result<()> {
        let was_using_service = self.using_service.load(std::sync::atomic::Ordering::SeqCst);
        if is_reload && !was_using_service && self.supervisor.is_running().await {
            let pre_rendered = ActiveConfigBuilder::from_settings(s.clone())
                .render_with_rules(&profile_yaml, &custom_rules)?;
            self.validate_rendered_temp(".validate-svc-", pre_rendered)
                .await?;
        }
        let mihomo_exe = self.supervisor.binary_path().await;
        self.ensure_or_sync_tun_service(&mihomo_exe, ServiceSyncMode::EnsureInstalled, None)
            .await?;
        if !is_reload || !was_using_service {
            let _ = self.clear_proxy().await;
            win_sys::stop_proxy_watchdog();
            self.supervisor.stop_graceful(&self.api_client).await?;
        }
        let handle = if is_reload {
            qzyrium_service::client::reload_core(profile_yaml, s.clone(), custom_rules).await?
        } else {
            qzyrium_service::client::start_core(profile_yaml, s.clone(), custom_rules).await?
        };
        self.api_client
            .reconfigure(handle.controller_port, Some(handle.secret));
        self.using_service
            .store(true, std::sync::atomic::Ordering::SeqCst);
        self.mark_core_started(Some(handle.pid));
        info!(
            "Mihomo core {} via Qzyrium TUN Service (PID {}, ctrl 127.0.0.1:{})",
            if is_reload { "reloaded" } else { "started" },
            handle.pid,
            handle.controller_port
        );
        if is_reload
            && s["general"]["autoCloseConnection"]
                .as_bool()
                .unwrap_or(false)
        {
            let _ = self.api_client.close_all_connections().await;
        }
        self.restore_saved_proxy_selections(s).await;
        Ok(())
    }

    pub(super) async fn start_core_impl(&self) -> Result<()> {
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
            return self
                .activate_service_core(false, profile_yaml, &s, custom_rules)
                .await;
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

    pub(super) async fn reload_core_impl(&self) -> Result<()> {
        let s = self.settings.get_value().await;
        let (profile, profile_yaml) = self.profiles.get_active_profile_with_content().await?;
        let custom_rules = profile.custom_rules;
        let tun_enable = s["kernel"]["tun"]["enable"].as_bool().unwrap_or(false);
        let sys_proxy_enable = s["sysProxy"]["enable"].as_bool().unwrap_or(false);

        #[cfg(windows)]
        if tun_enable && !is_elevated() {
            return self
                .activate_service_core(true, profile_yaml, &s, custom_rules)
                .await;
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
}
