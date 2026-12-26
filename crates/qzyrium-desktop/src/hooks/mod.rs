mod binary;
mod lifecycle;
mod service_sync;
mod sysproxy;

#[cfg(windows)]
use crate::paths::locate_service_exe;
use crate::paths::locate_sidecar_for_channel;
#[cfg(windows)]
use crate::win_sys;
use anyhow::Result;
use qzyrium_core::service_check::run_service_checks_isolated;
use qzyrium_core::{
    ActiveConfigBuilder, MihomoApiClient, ProfileManager, ProxyIpInfo, ServiceCheckResult,
    ServiceCheckTarget, SettingService,
};
#[cfg(windows)]
use qzyrium_desktop::DesktopSysProxy;
use qzyrium_desktop::{is_elevated, restart_as_admin, set_auto_start, MihomoSupervisor, PacServer};
use qzyrium_gpui::state::BoxFuture;
use qzyrium_gpui::DesktopHooks;
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::{watch, Mutex};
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
    pub(crate) direct_probe_endpoint: Arc<std::sync::RwLock<Option<(u16, String)>>>,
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

impl DesktopBridgeHooks {
    pub(super) fn mark_core_started(&self, service_pid: Option<u32>) {
        let seq = self
            .core_epoch_counter
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            .wrapping_add(1);
        let _ = self
            .core_epoch_tx
            .send(Some(CoreEpoch { seq, service_pid }));
    }

    pub(super) fn set_direct_probe(&self, port: Option<u16>, secret: Option<&str>) {
        let next = port.filter(|&p| p > 0).and_then(|p| {
            secret
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| (p, s.to_string()))
        });
        if let Ok(mut guard) = self.direct_probe_endpoint.write() {
            *guard = next;
        }
    }

    pub(super) fn current_direct_probe_port(&self) -> Option<u16> {
        self.direct_probe_endpoint
            .read()
            .ok()
            .and_then(|g| g.as_ref().map(|(p, _)| *p))
    }

    pub(super) fn mark_core_stopped(&self) {
        self.set_direct_probe(None, None);
        let _ = self.core_epoch_tx.send(None);
    }

    pub(super) async fn set_active_binary(&self, path: PathBuf) {
        self.supervisor.set_binary_path(path.clone()).await;
        if let Ok(mut guard) = self.active_binary_path.write() {
            *guard = path;
        }
    }

    pub(super) async fn run_serialized_op<T, F, Fut>(
        &self,
        reject_if_shutting_down: bool,
        op: F,
    ) -> Result<T>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<T>>,
    {
        let _guard = self.operation.lock().await;
        if reject_if_shutting_down && self.shutting_down.load(std::sync::atomic::Ordering::SeqCst) {
            anyhow::bail!("Application is shutting down");
        }
        op().await
    }

    fn boxed_serialized_op<T: 'static, F, Fut>(
        &self,
        reject_if_shutting_down: bool,
        op: F,
    ) -> BoxFuture<Result<T>>
    where
        F: FnOnce(Self) -> Fut + Send + 'static,
        Fut: Future<Output = Result<T>> + Send,
    {
        let this = self.clone();
        Box::pin(async move {
            this.run_serialized_op(reject_if_shutting_down, || op(this.clone()))
                .await
        })
    }

    /// Mark the application as shutting down, stop any running local/service core under the
    /// serialized operation lock, restore Windows system proxy if owned by this PID, and stop
    /// the crash-recovery proxy watchdog.
    pub(crate) async fn shutdown_and_restore_proxy(&self) -> Result<()> {
        self.shutting_down
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let _guard = self.operation.lock().await;
        #[cfg(windows)]
        {
            let stop_res = self.stop_core_impl().await;
            let data_dir = self.data_dir.clone();
            let _ = tokio::task::spawn_blocking(move || {
                let _ = DesktopSysProxy::restore_if_owned_by(std::process::id(), Some(&data_dir));
                win_sys::stop_proxy_watchdog();
            })
            .await;
            stop_res
        }
        #[cfg(not(windows))]
        {
            self.stop_core_impl().await
        }
    }
}

impl DesktopHooks for DesktopBridgeHooks {
    fn start_core(&self) -> BoxFuture<Result<()>> {
        self.boxed_serialized_op(true, |this| async move { this.start_core_impl().await })
    }

    fn stop_core(&self) -> BoxFuture<Result<()>> {
        self.boxed_serialized_op(false, |this| async move { this.stop_core_impl().await })
    }

    fn restart_core(&self) -> BoxFuture<Result<()>> {
        self.boxed_serialized_op(true, |this| async move {
            this.stop_core_impl().await?;
            this.start_core_impl().await
        })
    }

    fn reload_core(&self) -> BoxFuture<Result<()>> {
        self.boxed_serialized_op(true, |this| async move { this.reload_core_impl().await })
    }

    fn set_sys_proxy(&self, enabled: bool) -> BoxFuture<Result<()>> {
        self.boxed_serialized_op(false, move |this| async move {
            if this.shutting_down.load(std::sync::atomic::Ordering::SeqCst) {
                return Ok(());
            }
            if !enabled {
                return this.clear_proxy().await;
            }
            anyhow::ensure!(this.is_any_core_running().await, "Mihomo is not running");
            let s = this.settings.get_value().await;
            let inherit_mixed = s["kernel"]["inheritMixedPort"].as_bool().unwrap_or(false);
            let mixed_port = if inherit_mixed {
                let profile_yaml = this
                    .profiles
                    .get_active_profile_content()
                    .await
                    .unwrap_or_default();
                ActiveConfigBuilder::from_settings(s.clone())
                    .resolve_effective_core(&profile_yaml)
                    .mixed_port
            } else {
                s["kernel"]["mixedPort"]
                    .as_u64()
                    .and_then(|p| u16::try_from(p).ok())
                    .filter(|&p| p > 0)
                    .unwrap_or(qzyrium_core::settings::DEFAULT_MIXED_PORT)
            };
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

    fn direct_probe_proxy_url(&self) -> Option<String> {
        self.direct_probe_endpoint.read().ok().and_then(|g| {
            g.as_ref().and_then(|(port, secret)| {
                qzyrium_core::config_builder::format_direct_probe_proxy_url(*port, secret)
            })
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
        #[cfg(target_os = "linux")]
        {
            is_elevated() || qzyrium_desktop::elevation::has_linux_cap_tools()
        }
        #[cfg(not(any(windows, target_os = "linux")))]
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
            .unwrap_or_else(|_| {
                locate_sidecar_for_channel(
                    &self.data_dir,
                    qzyrium_core::updater::CoreChannel::Stable.as_str(),
                )
            })
    }

    fn install_core_binary(&self, download_url: String) -> BoxFuture<Result<String>> {
        self.install_core_binary_for_channel(
            download_url,
            qzyrium_core::updater::CoreChannel::Stable
                .as_str()
                .to_string(),
        )
    }

    fn install_core_binary_for_channel(
        &self,
        download_url: String,
        channel: String,
    ) -> BoxFuture<Result<String>> {
        let this = self.clone();
        Box::pin(async move {
            this.install_core_binary_for_channel_impl(download_url, channel)
                .await
        })
    }

    fn import_local_core_binary(&self, source_path: PathBuf) -> BoxFuture<Result<String>> {
        let this = self.clone();
        Box::pin(async move { this.import_local_core_binary_impl(source_path).await })
    }

    fn switch_core_channel(&self, channel: String) -> BoxFuture<Result<String>> {
        self.boxed_serialized_op(true, move |this| async move {
            this.switch_core_channel_impl(&channel).await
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
            if let Err(e) = this.shutdown_and_restore_proxy().await {
                this.shutting_down
                    .store(false, std::sync::atomic::Ordering::SeqCst);
                return Err(e);
            }
            Ok(())
        })
    }

    fn cancel_app_update_exit(&self) {
        self.shutting_down
            .store(false, std::sync::atomic::Ordering::SeqCst);
    }

    fn open_path(&self, path: PathBuf) -> Result<()> {
        let canonical = std::fs::canonicalize(&path).map_err(|e| {
            anyhow::anyhow!(
                "Path does not exist or cannot be accessed ({}): {e}",
                path.display()
            )
        })?;
        let is_allowed = canonical.is_dir()
            || std::fs::canonicalize(&self.data_dir)
                .is_ok_and(|data_root| canonical.starts_with(&data_root));
        anyhow::ensure!(
            is_allowed,
            "Refusing to open path outside data directory: {}",
            canonical.display()
        );
        #[cfg(unix)]
        if unsafe { libc::geteuid() } == 0 {
            anyhow::bail!("Refusing to open paths in a desktop shell while running as root");
        }
        #[cfg(windows)]
        if qzyrium_desktop::elevation::is_elevated() {
            anyhow::bail!("Refusing to launch Explorer shell while running elevated");
        }
        let target = canonical.to_string_lossy().into_owned();
        #[cfg(windows)]
        let target = target.strip_prefix(r"\\?\").unwrap_or(&target).to_string();
        spawn_platform_open(target);
        Ok(())
    }

    fn open_external_url(&self, url: String) -> Result<()> {
        let target = qzyrium_core::net::validate_external_open_url(&url)?;
        #[cfg(unix)]
        if unsafe { libc::geteuid() } == 0 {
            anyhow::bail!("Refusing to launch external browser while running as root");
        }
        spawn_platform_open(target);
        Ok(())
    }

    fn sync_geodata_to_service(&self) -> BoxFuture<Result<()>> {
        #[cfg(windows)]
        {
            let run_dir = self.run_dir.clone();
            Box::pin(async move {
                let installed =
                    tokio::task::spawn_blocking(qzyrium_service::installer::is_service_installed)
                        .await
                        .unwrap_or(false);
                if installed {
                    if let Err(e) = qzyrium_service::client::sync_geo(&run_dir).await {
                        warn!("Failed to sync geodata to Qzyrium TUN Service: {e}");
                    }
                }
                Ok(())
            })
        }
        #[cfg(not(windows))]
        {
            Box::pin(async { Ok(()) })
        }
    }
}

#[cfg(windows)]
fn windows_explorer_exe() -> PathBuf {
    // Resolve Windows directory from `GetSystemDirectoryW` (via `system32_binary`), never
    // trusting user-modifiable `SystemRoot` / `WINDIR` env vars while elevated.
    let sys32_probe = qzyrium_core::process::system32_binary("cmd.exe");
    let win_dir = sys32_probe
        .parent()
        .and_then(|sys32| sys32.parent())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let candidate = win_dir.join("explorer.exe");
    if candidate.is_file() {
        candidate
    } else {
        PathBuf::from(r"C:\Windows\explorer.exe")
    }
}

fn spawn_platform_open(target: String) {
    // Never invoke ShellExecuteW synchronously on the GPUI UI thread: Win32 shell calls
    // can pump nested window messages and re-enter GPUI while App RefCell is mutably borrowed.
    std::thread::spawn(move || {
        #[cfg(windows)]
        {
            if is_elevated() {
                let explorer = windows_explorer_exe();
                if let Err(e) = std::process::Command::new(&explorer).arg(&target).spawn() {
                    warn!(
                        "Failed to open {:?} via {}: {}",
                        target,
                        explorer.display(),
                        e
                    );
                }
            } else {
                use windows::core::{w, HSTRING};
                use windows::Win32::UI::Shell::ShellExecuteW;
                use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
                let wide_target = HSTRING::from(target.as_str());
                let rc = unsafe {
                    ShellExecuteW(None, w!("open"), &wide_target, None, None, SW_SHOWNORMAL).0
                        as isize
                };
                if rc <= 32 {
                    warn!("ShellExecuteW failed for {:?} (code {})", target, rc);
                }
            }
        }
        #[cfg(target_os = "macos")]
        {
            if let Err(e) = std::process::Command::new("/usr/bin/open")
                .arg(&target)
                .spawn()
            {
                warn!("Failed to open {:?}: {}", target, e);
            }
        }
        #[cfg(target_os = "linux")]
        {
            match qzyrium_core::process::find_unix_bin(&["/usr/bin/xdg-open", "xdg-open"]) {
                Some(bin) => {
                    if let Err(e) = std::process::Command::new(bin).arg(&target).spawn() {
                        warn!("Failed to open {:?}: {}", target, e);
                    }
                }
                None => warn!("xdg-open not found; cannot open {:?}", target),
            }
        }
    });
}
