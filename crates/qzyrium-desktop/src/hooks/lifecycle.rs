#[cfg(windows)]
use super::service_sync::ServiceSyncMode;
use super::DesktopBridgeHooks;
use crate::paths::locate_sidecar_for_channel;
#[cfg(target_os = "linux")]
use crate::paths::{channel_binary_path, core_binary_name};
#[cfg(windows)]
use crate::win_sys;
use anyhow::Result;
use qzyrium_core::process::ConfigStager;
use qzyrium_core::ActiveConfigBuilder;
#[cfg(any(windows, target_os = "linux"))]
use qzyrium_desktop::is_elevated;
use qzyrium_desktop::MihomoSupervisor;
use std::path::PathBuf;
use std::time::Duration;
#[cfg(windows)]
use tracing::info;
use tracing::warn;

impl DesktopBridgeHooks {
    pub(super) async fn restore_saved_proxy_selections(&self, s: &serde_json::Value) {
        use futures_util::stream::{self, StreamExt};

        let Some(map) = s["selectedGroupProxies"].as_object() else {
            return;
        };
        let saved_pairs: Vec<(String, String)> = map
            .iter()
            .filter_map(|(group, proxy_val)| {
                proxy_val
                    .as_str()
                    .filter(|p| !p.is_empty())
                    .map(|p| (group.clone(), p.to_string()))
            })
            .collect();
        if saved_pairs.is_empty() {
            return;
        }

        // Skip already-applied and absent pairs when a fresh snapshot is available (without
        // deleting stale entries belonging to other profiles from settings).
        let pairs_to_apply: Vec<(String, String)> =
            match tokio::time::timeout(Duration::from_secs(1), self.api_client.get_proxies()).await
            {
                Ok(Ok((groups, _))) => saved_pairs
                    .into_iter()
                    .filter(|(group, target)| {
                        groups.iter().any(|g| {
                            let needs_apply =
                                if qzyrium_core::is_manual_override_group(&g.group_type) {
                                    g.fixed.as_deref() != Some(target.as_str())
                                } else {
                                    g.now != *target
                                };
                            g.name == *group
                                && qzyrium_core::is_manually_selectable_group(&g.group_type)
                                && needs_apply
                                && g.all.iter().any(|cand| cand == target)
                        })
                    })
                    .collect(),
                _ => saved_pairs,
            };

        if pairs_to_apply.is_empty() {
            return;
        }
        let api = self.api_client.clone();
        let _ = tokio::time::timeout(Duration::from_secs(3), async move {
            stream::iter(pairs_to_apply)
                .map(|(group, proxy)| {
                    let api = api.clone();
                    async move {
                        let _ = tokio::time::timeout(
                            Duration::from_millis(1500),
                            api.select_proxy(&group, &proxy),
                        )
                        .await;
                    }
                })
                .buffer_unordered(8)
                .collect::<Vec<()>>()
                .await
        })
        .await;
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
            let _ = tokio::task::spawn_blocking(win_sys::stop_proxy_watchdog).await;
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

    fn config_stager(&self) -> ConfigStager {
        ConfigStager::new(&self.run_dir, &self.config_path)
    }

    async fn stage_and_validate_candidate(&self, rendered: String) -> Result<ConfigStager> {
        let stager = self.config_stager();
        let stager_stage = stager.clone();
        let bytes = rendered.into_bytes();
        tokio::task::spawn_blocking(move || {
            stager_stage.stage(&bytes)?;
            Ok::<(), anyhow::Error>(())
        })
        .await??;

        if let Err(e) = self
            .supervisor
            .validate_config(stager.run_dir(), stager.staged_path())
            .await
        {
            stager.cleanup_staged();
            return Err(e);
        }
        Ok(stager)
    }

    async fn promote_staged(&self, stager: &ConfigStager) -> Result<bool> {
        let stager_promote = stager.clone();
        tokio::task::spawn_blocking(move || stager_promote.promote()).await?
    }

    pub(super) async fn validate_rendered_temp(
        &self,
        prefix: &'static str,
        rendered: String,
    ) -> Result<()> {
        if !self.supervisor.binary_path().await.exists() {
            return Ok(());
        }
        self.validate_rendered_temp_with(&self.supervisor, prefix, rendered)
            .await
    }

    pub(super) async fn validate_rendered_temp_with(
        &self,
        supervisor: &MihomoSupervisor,
        prefix: &'static str,
        rendered: String,
    ) -> Result<()> {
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
        supervisor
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
                .with_strict_service_mode(true)
                .render_with_rules(&profile_yaml, &custom_rules)?;
            self.validate_rendered_temp(".validate-svc-", pre_rendered)
                .await?;
        }
        let selected_channel = s["kernel"]["channel"].as_str().unwrap_or("stable");
        let expected_bin = locate_sidecar_for_channel(&self.data_dir, selected_channel);
        let mihomo_exe = if expected_bin.is_file() {
            expected_bin
        } else {
            self.supervisor.binary_path().await
        };
        self.ensure_or_sync_tun_service(&mihomo_exe, ServiceSyncMode::EnsureInstalled, None)
            .await?;
        // Keep service-owned GeoDB fresh when SERVICE_REVISION is unchanged (no-op if mtime/size match).
        if let Err(e) = qzyrium_service::client::sync_geo(&self.run_dir).await {
            warn!("Failed to sync geodata to Qzyrium TUN Service during activation: {e}");
        }
        if !is_reload || !was_using_service {
            let _ = self.clear_proxy().await;
            let _ = tokio::task::spawn_blocking(win_sys::stop_proxy_watchdog).await;
            self.supervisor.stop_graceful(&self.api_client).await?;
            self.mark_core_stopped();
        }
        let handle = if is_reload {
            qzyrium_service::client::reload_core(profile_yaml, s.clone(), custom_rules).await?
        } else {
            qzyrium_service::client::start_core(profile_yaml, s.clone(), custom_rules).await?
        };
        self.api_client
            .reconfigure(handle.controller_port, Some(handle.secret.clone()));
        self.set_direct_probe(handle.direct_probe_port, Some(&handle.secret));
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

    #[cfg(target_os = "linux")]
    async fn ensure_linux_tun_binary_ready(
        &self,
        current_bin: PathBuf,
        selected_channel: &str,
    ) -> Result<(PathBuf, bool)> {
        if is_elevated() {
            return Ok((current_bin, false));
        }
        let bin_check = current_bin.clone();
        let has_caps = tokio::task::spawn_blocking(move || {
            qzyrium_desktop::elevation::binary_has_tun_caps(&bin_check)
        })
        .await
        .map_err(|e| anyhow::anyhow!("Linux TUN capability check panicked: {e}"))?;
        if has_caps {
            return Ok((current_bin, false));
        }
        // Derive channel from explicit binary path if it lives under `<data_dir>/cores/<channel>/`
        // (e.g. `cores/local/mihomo` from local core import) so we never clobber `cores/release/mihomo`.
        let cores_root = self.data_dir.join("cores");
        let effective_channel = current_bin
            .strip_prefix(&cores_root)
            .ok()
            .and_then(|rel| rel.components().next())
            .and_then(|c| c.as_os_str().to_str())
            .filter(|ch| !ch.is_empty() && *ch != core_binary_name())
            .unwrap_or(selected_channel);
        let writable_dest = channel_binary_path(&self.data_dir, effective_channel);

        if current_bin != writable_dest {
            // Bundled AppImage/read-only sidecars cannot accept xattr capabilities in place;
            // always stage a fresh copy into a temp file beside `writable_dest`, apply `pkexec setcap`
            // BEFORE promoting it or switching `active_binary_path`, and clean up on failure.
            let src = current_bin.clone();
            let dst = writable_dest.clone();
            tokio::task::spawn_blocking(move || -> Result<()> {
                use std::os::unix::fs::PermissionsExt;
                let parent = dst
                    .parent()
                    .ok_or_else(|| anyhow::anyhow!("Invalid target core path"))?;
                std::fs::create_dir_all(parent)?;
                // Restrict directory and capability-bearing binary to owner-only (`0o700`) so
                // other local users on multi-user Linux systems cannot invoke `mihomo` with
                // `CAP_NET_ADMIN` / `CAP_NET_BIND_SERVICE` and an attacker-controlled `-f`.
                let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
                let (file, staged_path) = tempfile::Builder::new()
                    .prefix(".mihomo-tun-")
                    .tempfile_in(parent)?
                    .keep()
                    .map_err(|e| e.error)?;
                drop(file);
                let stage_res = (|| -> Result<()> {
                    std::fs::copy(&src, &staged_path)?;
                    std::fs::set_permissions(&staged_path, std::fs::Permissions::from_mode(0o700))?;
                    qzyrium_desktop::elevation::grant_linux_tun_caps(&staged_path)?;
                    qzyrium_core::atomic::rename_with_retry(&staged_path, &dst)?;
                    Ok(())
                })();
                if let Err(e) = stage_res {
                    let _ = std::fs::remove_file(&staged_path);
                    return Err(e);
                }
                Ok(())
            })
            .await
            .map_err(|e| anyhow::anyhow!("Linux TUN capability task panicked: {e}"))??;
            self.set_active_binary(writable_dest.clone()).await;
            return Ok((writable_dest, true));
        }

        let bin_for_cap = current_bin.clone();
        tokio::task::spawn_blocking(move || {
            use std::os::unix::fs::PermissionsExt;
            if let Some(parent) = bin_for_cap.parent() {
                let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
            }
            let _ = std::fs::set_permissions(&bin_for_cap, std::fs::Permissions::from_mode(0o700));
            qzyrium_desktop::elevation::grant_linux_tun_caps(&bin_for_cap)
        })
        .await
        .map_err(|e| anyhow::anyhow!("Linux TUN capability task panicked: {e}"))??;
        Ok((current_bin, true))
    }

    pub(super) async fn start_core_impl(&self) -> Result<()> {
        self.start_core_with_binary(None).await
    }

    pub(super) async fn start_core_with_binary(
        &self,
        explicit_binary: Option<PathBuf>,
    ) -> Result<()> {
        let s = self.settings.get_value().await;
        let expected_bin = match explicit_binary {
            Some(bin) => bin,
            None => {
                let selected_channel = s["kernel"]["channel"].as_str().unwrap_or("stable");
                locate_sidecar_for_channel(&self.data_dir, selected_channel)
            }
        };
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
        #[cfg(target_os = "linux")]
        if tun_enable && !is_elevated() {
            let selected_channel = s["kernel"]["channel"].as_str().unwrap_or("stable");
            let _ = self
                .ensure_linux_tun_binary_ready(expected_bin, selected_channel)
                .await?;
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

        let base_builder = ActiveConfigBuilder::from_settings(s.clone());
        let preview = base_builder.resolve_effective_core(&profile_yaml);
        let probe_port = if tun_enable {
            qzyrium_core::config_builder::allocate_direct_probe_port(&[
                preview.mixed_port,
                preview.controller_port,
            ])
        } else {
            None
        };
        let secret = s["kernel"]["controllerSecret"].as_str().map(String::from);
        let (rendered, effective) = base_builder
            .with_direct_probe_port(probe_port)
            .render_with_rules_and_effective(&profile_yaml, &custom_rules)?;
        let mixed_port = effective.mixed_port;
        let controller_port = effective.controller_port;

        if tun_enable {
            let _ = self.clear_proxy().await;
        }

        async fn rollback_staged_config(stager: ConfigStager, had_backup: bool) {
            if had_backup {
                let _ = tokio::task::spawn_blocking(move || stager.rollback()).await;
            } else {
                stager.cleanup_backup();
            }
        }

        // Validate candidate config via `mihomo -t` before replacing active config.yaml.
        // Keep the `.prev` backup until `wait_controller_ready` succeeds so failures roll back cleanly.
        let stager = self.stage_and_validate_candidate(rendered).await?;
        let had_backup = self.promote_staged(&stager).await?;

        self.supervisor
            .set_low_memory_mode(s["general"]["lowMemoryMode"].as_bool().unwrap_or(false));
        self.api_client.reconfigure(controller_port, secret.clone());
        if let Err(e) = self
            .supervisor
            .start_with_controller(&self.run_dir, &self.config_path, Some(controller_port))
            .await
        {
            rollback_staged_config(stager, had_backup).await;
            return Err(e);
        }

        if let Err(e) = self
            .supervisor
            .wait_controller_ready(&self.api_client, Duration::from_secs(10))
            .await
        {
            let _ = self.supervisor.stop_graceful(&self.api_client).await;
            rollback_staged_config(stager, had_backup).await;
            return Err(e);
        }
        stager.cleanup_backup();

        self.set_direct_probe(effective.direct_probe_port, secret.as_deref());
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
        #[cfg(target_os = "linux")]
        if tun_enable && !is_elevated() {
            let selected_channel = s["kernel"]["channel"].as_str().unwrap_or("stable");
            let expected_bin = locate_sidecar_for_channel(&self.data_dir, selected_channel);
            let cur_bin = if expected_bin.is_file() {
                expected_bin
            } else {
                self.supervisor.binary_path().await
            };
            let (ready_bin, needs_restart) = self
                .ensure_linux_tun_binary_ready(cur_bin, selected_channel)
                .await?;
            if needs_restart {
                self.stop_core_impl().await?;
                return self.start_core_with_binary(Some(ready_bin)).await;
            }
        }

        #[cfg(windows)]
        if self.using_service.load(std::sync::atomic::Ordering::SeqCst) {
            // Leaving service TUN mode -> switch cleanly back to local core
            self.stop_core_impl().await?;
            return self.start_core_impl().await;
        }

        let base_builder = ActiveConfigBuilder::from_settings(s.clone());
        let preview = base_builder.resolve_effective_core(&profile_yaml);
        let probe_port = if tun_enable {
            self.current_direct_probe_port()
                .filter(|&p| p != preview.mixed_port && p != preview.controller_port)
                .or_else(|| {
                    qzyrium_core::config_builder::allocate_direct_probe_port(&[
                        preview.mixed_port,
                        preview.controller_port,
                    ])
                })
        } else {
            None
        };
        let secret = s["kernel"]["controllerSecret"].as_str().map(String::from);
        let (rendered, effective) = base_builder
            .with_direct_probe_port(probe_port)
            .render_with_rules_and_effective(&profile_yaml, &custom_rules)?;
        let mixed_port = effective.mixed_port;
        let controller_port = effective.controller_port;

        // Check whether a full process restart is required BEFORE staging/validating with `mihomo -t`
        // so we never render and validate twice on binary/endpoint/low-mem/stopped restarts.
        // Only treat the binary as changed when the selected channel's binary actually exists on disk,
        // so selecting an uninstalled channel while running never kills the live core on reload.
        let selected_channel = s["kernel"]["channel"].as_str().unwrap_or("stable");
        let expected_bin = locate_sidecar_for_channel(&self.data_dir, selected_channel);
        let binary_changed =
            expected_bin.is_file() && self.supervisor.binary_path().await != expected_bin;
        let new_low_mem = s["general"]["lowMemoryMode"].as_bool().unwrap_or(false);
        let low_mem_changed = self.supervisor.low_memory_mode() != new_low_mem;
        let endpoint_changed = self.api_client.ws_url()
            != format!("ws://127.0.0.1:{controller_port}")
            || self.api_client.secret() != secret;
        let is_running = self.supervisor.is_running().await;
        if binary_changed || endpoint_changed || low_mem_changed || !is_running {
            // When restarting for endpoint/low-mem changes while live, validate the candidate
            // config BEFORE stopping the healthy running core.
            if !binary_changed && is_running && (endpoint_changed || low_mem_changed) {
                let _ = self.stage_and_validate_candidate(rendered.clone()).await?;
            }
            self.stop_core_impl().await?;
            return self.start_core_impl().await;
        }

        // Validate candidate BEFORE touching system proxy or the live `config.yaml`!
        let stager = self.stage_and_validate_candidate(rendered).await?;

        // Clear System Proxy BEFORE activating TUN to prevent transient routing loops,
        // snapshotting the active proxy so we can restore it if hot-reload fails while
        // the old core remains running.
        let prev_proxy_to_restore = if tun_enable {
            let snap = self.snapshot_active_sys_proxy(&s, mixed_port).await;
            let _ = self.clear_proxy().await;
            snap
        } else {
            None
        };

        // Write validated config to `config.yaml` (keeping backup for rollback)
        // so Mihomo's active config path always points to `config.yaml`, never a deleted temp file.
        let had_backup = match self.promote_staged(&stager).await {
            Ok(had) => had,
            Err(promote_err) => {
                if let Some((prev_settings, prev_port)) = prev_proxy_to_restore {
                    if let Err(e) = self
                        .apply_sys_proxy_from_settings(true, &prev_settings, prev_port)
                        .await
                    {
                        warn!("Failed to restore previous system proxy after stage promote failure: {e}");
                    }
                }
                return Err(promote_err);
            }
        };

        let cfg_str = stager.active_path().to_string_lossy().to_string();
        if let Err(reload_err) = self.api_client.reload_config(&cfg_str).await {
            if had_backup {
                let stager_rb = stager.clone();
                let _ = tokio::task::spawn_blocking(move || stager_rb.rollback()).await;
            }
            // If core is still alive and rejected hot-reload, keep the healthy core running!
            if self.supervisor.is_running().await {
                if let Some((prev_settings, prev_port)) = prev_proxy_to_restore {
                    if let Err(e) = self
                        .apply_sys_proxy_from_settings(true, &prev_settings, prev_port)
                        .await
                    {
                        warn!(
                            "Failed to restore previous system proxy after hot-reload failure: {e}"
                        );
                    }
                }
                return Err(reload_err);
            }
            self.stop_core_impl().await?;
            return self.start_core_impl().await;
        }
        stager.cleanup_backup();

        if s["general"]["autoCloseConnection"]
            .as_bool()
            .unwrap_or(false)
        {
            let _ = self.api_client.close_all_connections().await;
        }
        self.set_direct_probe(effective.direct_probe_port, secret.as_deref());
        self.mark_core_started(None);
        self.restore_saved_proxy_selections(&s).await;
        self.apply_sys_proxy_from_settings(sys_proxy_enable && !tun_enable, &s, mixed_port)
            .await
    }
}
