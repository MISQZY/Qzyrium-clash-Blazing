#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod shortcuts;
mod tray_popup;

use anyhow::Result;
use gpui::{
    px, size, AppContext, Bounds, GraphicalEnvironment, Point, QuitMode, WindowBounds, WindowKind,
    WindowOptions, WindowingRequest,
};
use gpui_component::{Root, TitleBar};
use qzyrium_core::service_check::run_service_checks_isolated;
use qzyrium_core::updater::download_and_install_core;
use qzyrium_core::{
    ActiveConfigBuilder, LogMessage, LogSource, MihomoApiClient, ProfileManager, ProxyIpInfo,
    ServiceCheckResult, ServiceCheckTarget, SettingService, ThemeStore, TrafficSample, VpnMode,
};
use qzyrium_desktop::{
    elevation::{
        acquire_startup_lock, ensure_elevation_task, notify_running_instance, register_uri_schemes,
        spawn_single_instance_ipc_server,
    },
    ensure_child_job, generate_default_pac_script, is_elevated, render_custom_pac_script,
    resolve_resource_file, restart_as_admin, set_auto_start, DesktopSysProxy, FileLogger,
    MihomoSupervisor, PacServer, TrayAction, TrayController,
};
use qzyrium_gpui::format::format_speed_locale;
use qzyrium_gpui::i18n::ActiveI18n;
use qzyrium_gpui::state::BoxFuture;
use qzyrium_gpui::{
    ensure_fonts_registered, init_gpui, init_gpui_headless, CoreServices, CustomThemePack,
    DesktopHooks, QzyriumAssets, QzyriumRootView, TunnelMode,
};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock, RwLock};
use std::time::Duration;
use tokio::sync::Mutex;
use tracing::{error, info, warn};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

static APP_TRACE_TX: OnceLock<tokio::sync::mpsc::UnboundedSender<LogMessage>> = OnceLock::new();

struct AppLogVisitor(String);
impl tracing::field::Visit for AppLogVisitor {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.0 = format!("{:?}", value);
        } else if self.0.is_empty() {
            self.0 = format!("{}={:?}", field.name(), value);
        } else {
            self.0.push_str(&format!(" {}={:?}", field.name(), value));
        }
    }
    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        if field.name() == "message" {
            self.0 = value.to_string();
        } else if self.0.is_empty() {
            self.0 = format!("{}={}", field.name(), value);
        } else {
            self.0.push_str(&format!(" {}={}", field.name(), value));
        }
    }
}

struct AppTracingLayer;
impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for AppTracingLayer {
    fn on_event(
        &self,
        event: &tracing::Event<'_>,
        _ctx: tracing_subscriber::layer::Context<'_, S>,
    ) {
        let Some(tx) = APP_TRACE_TX.get() else {
            return;
        };
        let meta = event.metadata();
        let target = meta.target();
        if !target.starts_with("qzyrium") {
            return;
        }
        let mut visitor = AppLogVisitor(String::new());
        event.record(&mut visitor);
        if visitor.0.is_empty() {
            return;
        }
        let level = match *meta.level() {
            tracing::Level::ERROR => "error",
            tracing::Level::WARN => "warning",
            tracing::Level::DEBUG | tracing::Level::TRACE => "debug",
            tracing::Level::INFO => "info",
        };
        let _ = tx.send(LogMessage {
            log_type: level.to_string(),
            payload: visitor.0,
            time: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
            source: LogSource::App,
            timestamp_ms: chrono::Utc::now().timestamp_millis(),
        });
    }
}

#[derive(Clone, Copy)]
struct LogRuntimeConfig {
    app_enabled: bool,
    app_max_mb: u64,
    app_archives: usize,
    app_retention_days: u64,
    conn_enabled: bool,
    conn_max_mb: u64,
    conn_archives: usize,
    conn_retention_days: u64,
}

impl LogRuntimeConfig {
    fn from_settings(s: &serde_json::Value) -> Self {
        let g = &s["general"];
        Self {
            app_enabled: g["appLogEnabled"].as_bool().unwrap_or(true),
            app_max_mb: g["appLogMaxSizeMb"].as_u64().unwrap_or(10),
            app_archives: g["appLogArchives"].as_u64().unwrap_or(20) as usize,
            app_retention_days: g["appLogRetentionDays"].as_u64().unwrap_or(30),
            conn_enabled: g["connectionLogEnabled"].as_bool().unwrap_or(true),
            conn_max_mb: g["connectionLogMaxSizeMb"].as_u64().unwrap_or(10),
            conn_archives: g["connectionLogArchives"].as_u64().unwrap_or(20) as usize,
            conn_retention_days: g["connectionLogRetentionDays"].as_u64().unwrap_or(30),
        }
    }
}

#[cfg(windows)]
mod win_sys {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetTickCount64() -> u64;
        fn QueryUnbiasedInterruptTime(unbiased_time: *mut u64) -> i32;
        fn SetProcessWorkingSetSize(process: isize, min_size: usize, max_size: usize) -> i32;
        fn GetCurrentProcess() -> isize;
        fn GetProcessHeap() -> isize;
        fn HeapCompact(h_heap: isize, dw_flags: u32) -> usize;
        fn SetConsoleCtrlHandler(
            handler: Option<unsafe extern "system" fn(u32) -> i32>,
            add: i32,
        ) -> i32;
        fn OpenProcess(dw_desired_access: u32, b_inherit_handle: i32, dw_process_id: u32) -> isize;
        fn WaitForSingleObject(h_handle: isize, dw_milliseconds: u32) -> u32;
        fn CloseHandle(h_object: isize) -> i32;
        fn GetLastError() -> u32;
    }

    pub fn run_proxy_watchdog(parent_pid: u32, data_dir: std::path::PathBuf) {
        const SYNCHRONIZE: u32 = 0x0010_0000;
        const INFINITE: u32 = 0xFFFF_FFFF;
        const ERROR_INVALID_PARAMETER: u32 = 87;
        let should_restore = unsafe {
            let handle = OpenProcess(SYNCHRONIZE, 0, parent_pid);
            if handle != 0 {
                let _ = WaitForSingleObject(handle, INFINITE);
                let _ = CloseHandle(handle);
                true
            } else {
                // Only restore if the parent PID is already gone (ERROR_INVALID_PARAMETER).
                // Never kill a live VPN's proxy if EDR/AV denied OpenProcess (ERROR_ACCESS_DENIED).
                GetLastError() == ERROR_INVALID_PARAMETER
            }
        };
        if !should_restore {
            return;
        }
        // Parent exited (possibly killed via Task Manager / crash) — restore proxy cleanly
        // ONLY if the recovery journal still belongs to `parent_pid`.
        let _ = qzyrium_desktop::DesktopSysProxy::restore_if_owned_by(parent_pid, Some(&data_dir));
    }

    static WATCHDOG_CHILD: std::sync::Mutex<Option<std::process::Child>> =
        std::sync::Mutex::new(None);

    pub fn ensure_proxy_watchdog_spawned(data_dir: &std::path::Path) {
        use std::os::windows::process::CommandExt;
        let Ok(mut guard) = WATCHDOG_CHILD.lock() else {
            return;
        };
        if let Some(ref mut child) = *guard {
            if matches!(child.try_wait(), Ok(None)) {
                return;
            }
        }
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        const DETACHED_PROCESS: u32 = 0x00000008;
        if let Ok(child) = std::process::Command::new(exe)
            .args([
                "--proxy-watchdog",
                &std::process::id().to_string(),
                &data_dir.to_string_lossy(),
            ])
            .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
            .spawn()
        {
            *guard = Some(child);
        }
    }

    /// Terminate the crash-recovery watchdog during a clean shutdown (after proxy was
    /// already restored) so it never races with a newly launched elevated child or holds
    /// an open executable handle in portable NSIS `$PLUGINSDIR`.
    pub fn stop_proxy_watchdog() {
        if let Ok(mut guard) = WATCHDOG_CHILD.lock() {
            if let Some(mut child) = guard.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }

    /// Returns `(total_ms_including_sleep, awake_ms_excluding_sleep)`.
    pub fn sleep_clock_pair() -> (u64, u64) {
        unsafe {
            let total_ms = GetTickCount64();
            let mut unbiased_100ns = 0u64;
            let awake_ms = if QueryUnbiasedInterruptTime(&mut unbiased_100ns) != 0 {
                unbiased_100ns / 10_000
            } else {
                total_ms
            };
            (total_ms, awake_ms)
        }
    }

    pub fn trim_working_set() {
        unsafe {
            let heap = GetProcessHeap();
            if heap != 0 {
                let _ = HeapCompact(heap, 0);
            }
            let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
        }
    }

    static CLEANUP_DATA_DIR: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

    fn perform_emergency_proxy_cleanup() {
        if let Some(dir) = CLEANUP_DATA_DIR.get() {
            let _ = qzyrium_desktop::DesktopSysProxy::restore_if_owned_by(
                std::process::id(),
                Some(dir),
            );
        }
    }

    unsafe extern "system" fn ctrl_handler(_ctrl_type: u32) -> i32 {
        perform_emergency_proxy_cleanup();
        0
    }

    unsafe extern "system" fn session_end_wndproc(
        hwnd: windows::Win32::Foundation::HWND,
        msg: u32,
        wparam: windows::Win32::Foundation::WPARAM,
        lparam: windows::Win32::Foundation::LPARAM,
    ) -> windows::Win32::Foundation::LRESULT {
        use windows::Win32::Foundation::LRESULT;
        use windows::Win32::UI::WindowsAndMessaging::{
            DefWindowProcW, WM_ENDSESSION, WM_QUERYENDSESSION,
        };
        match msg {
            WM_QUERYENDSESSION => {
                perform_emergency_proxy_cleanup();
                LRESULT(1)
            }
            WM_ENDSESSION => {
                if wparam.0 != 0 {
                    perform_emergency_proxy_cleanup();
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    pub fn install_termination_proxy_cleanup(data_dir: std::path::PathBuf) {
        let _ = CLEANUP_DATA_DIR.set(data_dir);
        unsafe {
            let _ = SetConsoleCtrlHandler(Some(ctrl_handler), 1);
        }
        // Release GUI apps (`windows_subsystem = "windows"`) never receive SetConsoleCtrlHandler
        // events on Windows logoff/shutdown. Spawn a hidden top-level Win32 window to receive
        // WM_QUERYENDSESSION / WM_ENDSESSION and restore the system proxy reliably.
        std::thread::spawn(|| unsafe {
            use windows::core::w;
            use windows::Win32::System::LibraryLoader::GetModuleHandleW;
            use windows::Win32::UI::WindowsAndMessaging::*;
            let Ok(hinstance) = GetModuleHandleW(None) else {
                return;
            };
            let class_name = w!("QzyriumSessionEndCleanupClass");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(session_end_wndproc),
                hInstance: hinstance.into(),
                lpszClassName: class_name,
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
            let Ok(_hwnd) = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class_name,
                w!("QzyriumSessionCleanup"),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                None,
                None,
                hinstance,
                None,
            ) else {
                return;
            };
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        });
    }
}

fn get_app_data_dir() -> PathBuf {
    // Ignore user-controlled QZYRIUM_USER_DATA when running elevated to prevent LPE redirection
    if !is_elevated() {
        if let Some(override_dir) = std::env::var_os("QZYRIUM_USER_DATA")
            .map(PathBuf::from)
            .filter(|p| !p.as_os_str().is_empty())
        {
            return override_dir;
        }
    }
    #[cfg(target_os = "macos")]
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        return home
            .join("Library")
            .join("Application Support")
            .join("qzyrium-clash-blazing");
    }
    #[cfg(target_os = "linux")]
    if let Some(base) = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
    {
        return base.join("qzyrium-clash-blazing");
    }
    #[cfg(windows)]
    if let Ok(roaming) = std::env::var("APPDATA") {
        return PathBuf::from(roaming).join(qzyrium_desktop::PRODUCT_NAME);
    }
    std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("artifacts")
        .join("data")
}

fn core_binary_name() -> &'static str {
    if cfg!(windows) {
        "mihomo.exe"
    } else {
        "mihomo"
    }
}

fn channel_dir(data_dir: &std::path::Path, channel: &str) -> PathBuf {
    let ch = if channel == "alpha" { "alpha" } else { "release" };
    data_dir.join("cores").join(ch)
}

fn locate_sidecar_for_channel(data_dir: &std::path::Path, channel: &str) -> PathBuf {
    let bin = core_binary_name();
    let ch_core = channel_dir(data_dir, channel).join(bin);
    if ch_core.exists() {
        return ch_core;
    }
    let user_core = data_dir.join("cores").join(bin);
    if user_core.exists() {
        return user_core;
    }
    if let Some(bundled) = resolve_resource_file(&format!("sidecar/{}", bin)) {
        return bundled;
    }
    ch_core
}

#[cfg(windows)]
fn locate_service_exe() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let direct = dir.join("qzyrium-service.exe");
            if direct.is_file() {
                return Some(direct);
            }
            let sidecar = dir.join("resources").join("sidecar").join("qzyrium-service.exe");
            if sidecar.is_file() {
                return Some(sidecar);
            }
        }
    }
    if let Some(res) = resolve_resource_file("sidecar/qzyrium-service.exe") {
        return Some(res);
    }
    None
}

#[derive(Clone)]
struct DesktopBridgeHooks {
    operation: Arc<Mutex<()>>,
    shutting_down: Arc<std::sync::atomic::AtomicBool>,
    #[cfg_attr(not(windows), allow(dead_code))]
    using_service: Arc<std::sync::atomic::AtomicBool>,
    data_dir: PathBuf,
    settings: Arc<SettingService>,
    profiles: Arc<ProfileManager>,
    supervisor: Arc<MihomoSupervisor>,
    api_client: Arc<MihomoApiClient>,
    pac_server: Arc<Mutex<Option<PacServer>>>,
    run_dir: PathBuf,
    config_path: PathBuf,
    core_only_tx: tokio::sync::mpsc::UnboundedSender<()>,
}

impl DesktopBridgeHooks {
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
        let host = s["sysProxy"]["host"].as_str().unwrap_or("127.0.0.1").to_string();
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
        Box::pin(async move { this.is_any_core_running().await })
    }

    fn is_elevated(&self) -> bool {
        #[cfg(windows)]
        {
            is_elevated()
                || qzyrium_service::installer::is_service_running()
                || locate_service_exe().is_some()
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
        locate_sidecar_for_channel(&self.data_dir, "release")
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
            let dir = channel_dir(&this.data_dir, &channel);
            tokio::fs::create_dir_all(&dir).await?;
            let staging = tempfile::tempdir_in(&dir)?;
            let name = core_binary_name();
            let candidate = staging.path().join(name);
            download_and_install_core(&download_url, &candidate).await?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&candidate, std::fs::Permissions::from_mode(0o755))?;
            }
            let check = MihomoSupervisor::with_binary(candidate.clone());
            let version = check.get_binary_version().await;
            anyhow::ensure!(
                !matches!(version.as_str(), "unknown" | "not installed" | ""),
                "Invalid Mihomo version"
            );
            let _guard = this.operation.lock().await;
            if this.shutting_down.load(std::sync::atomic::Ordering::SeqCst) {
                anyhow::bail!("Application is shutting down");
            }
            let previous = this.supervisor.binary_path().await;
            let dest = dir.join(name);
            let backup = dir.join(format!("{name}.previous"));
            let had_user_binary = dest.try_exists()?;
            if had_user_binary {
                std::fs::copy(&dest, &backup)?;
            }
            let running = this.is_any_core_running().await;
            if this.config_path.exists() {
                if let Err(e) = check
                    .validate_config(&this.run_dir, &this.config_path)
                    .await
                {
                    if had_user_binary {
                        let _ = std::fs::remove_file(&backup);
                    }
                    return Err(e);
                }
            }
            if running {
                this.stop_core_impl().await?;
            }
            let result: Result<()> = async {
                std::fs::rename(&candidate, &dest)?;
                this.supervisor.set_binary_path(dest.clone()).await;
                #[cfg(windows)]
                if qzyrium_service::installer::is_service_installed() {
                    if let Some(svc_exe) = locate_service_exe() {
                        let dest_for_svc = dest.clone();
                        let _ = tokio::task::spawn_blocking(move || {
                            qzyrium_service::installer::request_update_mihomo_via_uac(
                                &svc_exe,
                                &dest_for_svc,
                            )
                        })
                        .await;
                    }
                }
                if running {
                    this.start_core_impl().await?;
                }
                Ok(())
            }
            .await;
            if let Err(failure) = result {
                if !candidate.exists() {
                    if had_user_binary {
                        let _ = std::fs::rename(&backup, &dest);
                    } else {
                        let _ = std::fs::rename(&dest, &candidate);
                    }
                }
                this.supervisor.set_binary_path(previous).await;
                if running {
                    this.start_core_impl().await.map_err(|rollback| {
                        anyhow::anyhow!(
                            "Update failed: {failure}. Restarting previous core failed: {rollback}"
                        )
                    })?;
                }
                return Err(failure);
            }
            if had_user_binary {
                let _ = std::fs::remove_file(&backup);
            }
            Ok(version)
        })
    }

    fn switch_core_channel(&self, channel: String) -> BoxFuture<Result<String>> {
        let this = self.clone();
        Box::pin(async move {
            let target = locate_sidecar_for_channel(&this.data_dir, &channel);
            let _guard = this.operation.lock().await;
            let current = this.supervisor.binary_path().await;
            if current != target && target.exists() {
                let running = this.supervisor.is_running().await;
                if running {
                    this.stop_core_impl().await?;
                }
                this.supervisor.set_binary_path(target).await;
                if running {
                    this.start_core_impl().await?;
                }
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
            let Ok((_, profile_yaml)) = this.profiles.get_active_profile_with_content().await else {
                return None;
            };
            match run_service_checks_isolated(&binary, &this.run_dir, &profile_yaml, &node, &targets)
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
            let binary = this.supervisor.binary_path().await;
            if binary.exists() {
                tokio::fs::create_dir_all(&this.run_dir).await?;
                let run_dir = this.run_dir.clone();
                let bytes = rendered.into_bytes();
                let temp_file = tokio::task::spawn_blocking(move || -> Result<tempfile::NamedTempFile> {
                    use std::io::Write;
                    let mut f = tempfile::Builder::new()
                        .prefix(".validate-yaml-")
                        .suffix(".yaml")
                        .tempfile_in(&run_dir)?;
                    f.write_all(&bytes)?;
                    f.flush()?;
                    Ok(f)
                })
                .await??;
                this.supervisor
                    .validate_config(&this.run_dir, temp_file.path())
                    .await?;
            }
            Ok(())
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
                let _ = DesktopSysProxy::restore_if_owned_by(
                    std::process::id(),
                    Some(&this.data_dir),
                );
                win_sys::stop_proxy_watchdog();
            }
            Ok(())
        })
    }
}

impl DesktopBridgeHooks {
    async fn is_any_core_running(&self) -> bool {
        #[cfg(windows)]
        if self.using_service.load(std::sync::atomic::Ordering::SeqCst) {
            if qzyrium_service::client::status()
                .await
                .is_ok_and(|s| s.core_running)
            {
                return true;
            }
            self.using_service
                .store(false, std::sync::atomic::Ordering::SeqCst);
            return false;
        }
        self.supervisor.is_running().await
    }

    #[cfg(windows)]
    async fn ensure_tun_service_ready(&self) -> Result<()> {
        if let Ok(st) = qzyrium_service::client::ping().await {
            if st.protocol_version == qzyrium_service::protocol::PROTOCOL_VERSION {
                return Ok(());
            }
        }
        let Some(svc_exe) = locate_service_exe() else {
            anyhow::bail!(
                "TUN mode requires Qzyrium TUN Service (qzyrium-service.exe) or Administrator privileges on Windows"
            );
        };
        let mihomo_exe = self.supervisor.binary_path().await;
        let geo_dir = self.run_dir.clone();
        // Ensure geo resources are populated before syncing them into the service's run directory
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

        for _ in 0..25 {
            if qzyrium_service::client::ping().await.is_ok() {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        anyhow::bail!("Qzyrium TUN Service installed but did not respond on IPC pipe")
    }

    async fn clear_proxy(&self) -> Result<()> {
        self.apply_sys_proxy_from_settings(false, &serde_json::Value::Null, 0)
            .await
    }

    async fn stop_core_impl(&self) -> Result<()> {
        let proxy_result = self.clear_proxy().await;
        #[cfg(windows)]
        if self.using_service.swap(false, std::sync::atomic::Ordering::SeqCst) {
            let _ = qzyrium_service::client::stop_core().await;
        }
        self.supervisor.stop_graceful(&self.api_client).await?;
        proxy_result
    }

    async fn start_core_impl(&self) -> Result<()> {
        let s = self.settings.get_value().await;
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
            self.supervisor.stop_graceful(&self.api_client).await?;
            let handle =
                qzyrium_service::client::start_core(profile_yaml, s.clone(), custom_rules).await?;
            self.api_client
                .reconfigure(handle.controller_port, Some(handle.secret));
            self.using_service
                .store(true, std::sync::atomic::Ordering::SeqCst);
            self.restore_saved_proxy_selections(&s).await;
            return Ok(());
        }

        // Switching to local unprivileged core: make sure any prior service core is stopped
        #[cfg(windows)]
        if self.using_service.swap(false, std::sync::atomic::Ordering::SeqCst) {
            let _ = qzyrium_service::client::stop_core().await;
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

        tokio::fs::create_dir_all(&self.run_dir).await?;
        let candidate_path = self.run_dir.join("config.candidate.yaml");
        let cand_clone = candidate_path.clone();
        let bytes = rendered.into_bytes();
        tokio::task::spawn_blocking(move || {
            qzyrium_core::atomic::write_atomic(&cand_clone, &bytes, false)
        })
        .await??;

        // Validate candidate config via `mihomo -t` before replacing active config.yaml
        let val_res = self
            .supervisor
            .validate_config(&self.run_dir, &candidate_path)
            .await;
        if let Err(e) = val_res {
            let _ = tokio::fs::remove_file(&candidate_path).await;
            return Err(e);
        }
        let cfg_path = self.config_path.clone();
        let cand_move = candidate_path.clone();
        tokio::task::spawn_blocking(move || {
            let content = std::fs::read(&cand_move)?;
            qzyrium_core::atomic::write_atomic(&cfg_path, &content, false)?;
            let _ = std::fs::remove_file(&cand_move);
            Ok::<_, anyhow::Error>(())
        })
        .await??;

        self.supervisor.set_low_memory_mode(
            s["general"]["lowMemoryMode"].as_bool().unwrap_or(false),
        );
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
            // Pre-validate candidate config before stopping the local core or clearing SysProxy
            // so switching SysProxy -> service TUN with a broken config leaves the session intact.
            let pre_rendered = ActiveConfigBuilder::from_settings(s.clone())
                .render_with_rules(&profile_yaml, &custom_rules)?;
            if self.supervisor.binary_path().await.exists() {
                tokio::fs::create_dir_all(&self.run_dir).await?;
                let run_dir = self.run_dir.clone();
                let bytes = pre_rendered.into_bytes();
                let temp_file = tokio::task::spawn_blocking(move || -> Result<tempfile::NamedTempFile> {
                    use std::io::Write;
                    let mut f = tempfile::Builder::new()
                        .prefix(".validate-svc-")
                        .suffix(".yaml")
                        .tempfile_in(&run_dir)?;
                    f.write_all(&bytes)?;
                    f.flush()?;
                    Ok(f)
                })
                .await??;
                self.supervisor
                    .validate_config(&self.run_dir, temp_file.path())
                    .await?;
            }
            self.ensure_tun_service_ready().await?;
            let _ = self.clear_proxy().await;
            self.supervisor.stop_graceful(&self.api_client).await?;
            let handle =
                qzyrium_service::client::reload_core(profile_yaml, s.clone(), custom_rules)
                    .await?;
            self.api_client
                .reconfigure(handle.controller_port, Some(handle.secret));
            self.using_service
                .store(true, std::sync::atomic::Ordering::SeqCst);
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

        tokio::fs::create_dir_all(&self.run_dir).await?;
        let candidate_path = self.run_dir.join("config.candidate.yaml");
        let cand_clone = candidate_path.clone();
        let bytes = rendered.into_bytes();
        tokio::task::spawn_blocking(move || {
            qzyrium_core::atomic::write_atomic(&cand_clone, &bytes, false)
        })
        .await??;

        // Validate candidate BEFORE touching system proxy or the live `config.yaml`!
        if let Err(e) = self
            .supervisor
            .validate_config(&self.run_dir, &candidate_path)
            .await
        {
            let _ = tokio::fs::remove_file(&candidate_path).await;
            return Err(e);
        }

        // Clear System Proxy BEFORE activating TUN to prevent transient routing loops
        if tun_enable {
            let _ = self.clear_proxy().await;
        }

        let endpoint_changed = self.api_client.ws_url()
            != format!("ws://127.0.0.1:{controller_port}")
            || self.api_client.secret() != secret;
        if endpoint_changed || !self.supervisor.is_running().await {
            let _ = tokio::fs::remove_file(&candidate_path).await;
            self.stop_core_impl().await?;
            return self.start_core_impl().await;
        }

        // Write validated config to `config.yaml` (keeping in-memory backup for rollback)
        // so Mihomo's active config path always points to `config.yaml`, never a deleted temp file.
        let cfg_path = self.config_path.clone();
        let cand_move = candidate_path.clone();
        let prev_config = tokio::task::spawn_blocking(move || {
            let prev = std::fs::read(&cfg_path).ok();
            let content = std::fs::read(&cand_move)?;
            qzyrium_core::atomic::write_atomic(&cfg_path, &content, false)?;
            let _ = std::fs::remove_file(&cand_move);
            Ok::<Option<Vec<u8>>, anyhow::Error>(prev)
        })
        .await??;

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

        if s["general"]["autoCloseConnection"].as_bool().unwrap_or(false) {
            let _ = self.api_client.close_all_connections().await;
        }
        self.restore_saved_proxy_selections(&s).await;
        self.apply_sys_proxy_from_settings(sys_proxy_enable && !tun_enable, &s, mixed_port)
            .await
    }
}

fn main() {
    qzyrium_service::security::harden_dll_search_order();
    #[cfg(windows)]
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--proxy-watchdog")) {
        let pid = std::env::args()
            .nth(2)
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0);
        let data_dir = std::env::args()
            .nth(3)
            .map(PathBuf::from)
            .unwrap_or_else(get_app_data_dir);
        if pid != 0 {
            win_sys::run_proxy_watchdog(pid, data_dir);
        }
        return;
    }
    // Packaging smoke test. Never touch the live profile, proxy or single-instance lock.
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--check-bundle")) {
        let exe = std::env::current_exe().expect("executable path");
        let resources = exe.parent().unwrap().join("resources");
        let core = if cfg!(windows) { "sidecar/mihomo.exe" } else { "sidecar/mihomo" };
        for file in [core, "files/country.mmdb", "files/geoip.dat", "files/geosite.dat"] {
            if !resources.join(file).metadata().is_ok_and(|m| m.is_file() && m.len() > 0) {
                eprintln!("Missing resource: {file}");
                std::process::exit(1);
            }
        }
        return;
    }
    tracing_subscriber::registry()
        .with(tracing_subscriber::EnvFilter::new("info"))
        .with(tracing_subscriber::fmt::layer())
        .with(AppTracingLayer)
        .init();
    std::panic::set_hook(Box::new(|info| {
        let bt = std::backtrace::Backtrace::force_capture();
        let msg = format!(
            "[{}] PANIC: {}\nBacktrace:\n{}\n\n",
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
            info,
            bt
        );
        eprintln!("{}", msg);
        let log_dir = get_app_data_dir().join("logs").join("app");
        let _ = std::fs::create_dir_all(&log_dir);
        let _ = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_dir.join("panic.log"))
            .and_then(|mut f| std::io::Write::write_all(&mut f, msg.as_bytes()));
    }));
    if let Err(e) = run_app() {
        error!("Fatal application error: {:?}", e);
        eprintln!("Fatal application error: {:?}", e);
    }
    #[cfg(windows)]
    qzyrium_desktop::elevation::wait_for_portable_child();
}

fn start_hidden(has_tray: bool, deep_link: bool, mut args: impl Iterator<Item = String>) -> bool {
    has_tray && !deep_link && args.any(|arg| matches!(arg.as_str(), "--silent" | "-s"))
}

fn show_main_window(window: &gpui::Window, visible: bool) {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{
            IsIconic, ShowWindow, SW_HIDE, SW_RESTORE, SW_SHOW,
        };
        if let Ok(handle) = HasWindowHandle::window_handle(window) {
            if let RawWindowHandle::Win32(raw) = handle.as_raw() {
                let hwnd = HWND(raw.hwnd.get() as *mut _);
                // GPUI owns the handle and runs this callback on its window thread.
                unsafe {
                    let cmd = if !visible {
                        SW_HIDE
                    } else if IsIconic(hwnd).as_bool() {
                        SW_RESTORE
                    } else {
                        SW_SHOW
                    };
                    let _ = ShowWindow(hwnd, cmd);
                }
            }
        }
    }
    if visible {
        window.activate_window();
    }
    #[cfg(not(windows))]
    if !visible {
        window.minimize_window();
    }
}

fn schedule_memory_trim_guarded(
    cx: &mut gpui::AsyncApp,
    delay_ms: u64,
    gen_watch: Arc<std::sync::atomic::AtomicU64>,
    expected_gen: u64,
) {
    #[cfg(windows)]
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(Duration::from_millis(delay_ms))
            .await;
        if gen_watch.load(std::sync::atomic::Ordering::SeqCst) == expected_gen {
            win_sys::trim_working_set();
        }
    })
    .detach();
    #[cfg(not(windows))]
    let _ = (cx, delay_ms, gen_watch, expected_gen);
}

pub(crate) enum UiWindowCmd {
    OpenMain(Option<String>),
    EnterHeadless,
    HoverEnter {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    },
    HidePopup,
}

fn open_main_window(
    state: &gpui::Entity<qzyrium_gpui::AppState>,
    has_tray: bool,
    shutting_down: &Arc<std::sync::atomic::AtomicBool>,
    ui_cmd_tx: &tokio::sync::mpsc::UnboundedSender<UiWindowCmd>,
    cx: &mut gpui::App,
) -> Option<gpui::WindowHandle<Root>> {
    ensure_fonts_registered(cx);
    state.update(cx, |s, cx| s.set_view_suspended(false, cx));

    let bounds = Bounds::centered(None, size(px(1040.0), px(720.0)), cx);
    let options = WindowOptions {
        app_id: Some("com.misqzy.qzyrium.clash.blaze".into()),
        show: true,
        focus: true,
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(840.0), px(620.0))),
        ..TitleBar::window_options()
    };

    let state_clone = state.clone();
    let cmd_close = ui_cmd_tx.clone();
    let shutdown_flag = shutting_down.clone();
    cx.open_window(options, move |window, cx| {
        window.set_window_title(qzyrium_desktop::PRODUCT_NAME);
        let root_view = cx.new(|cx| {
            cx.observe_window_activation(window, |this: &mut QzyriumRootView, window, cx| {
                if window.is_window_active() {
                    this.state.update(cx, |s, cx| s.check_clipboard(cx));
                }
            })
            .detach();
            QzyriumRootView::from_state(state_clone.clone(), window, cx)
        });

        // Respect user's `closeAction` setting ("tray" | "quit" | "core-only")
        {
            let st_close = state_clone.clone();
            let cmd_tx = cmd_close.clone();
            let shutting_down = shutdown_flag.clone();
            window.on_window_should_close(cx, move |window, cx| {
                if shutting_down.load(std::sync::atomic::Ordering::SeqCst) {
                    cx.quit();
                    return true;
                }
                let (close_action, low_memory) = {
                    let s = st_close.read(cx);
                    (
                        s.settings["general"]["closeAction"]
                            .as_str()
                            .unwrap_or("tray")
                            .to_string(),
                        s.settings["general"]["lowMemoryMode"]
                            .as_bool()
                            .unwrap_or(false),
                    )
                };
                if close_action == "quit" || !has_tray {
                    shutting_down.store(true, std::sync::atomic::Ordering::SeqCst);
                    cx.quit();
                    true
                } else if close_action == "core-only" || low_memory {
                    let _ = cmd_tx.send(UiWindowCmd::EnterHeadless);
                    false
                } else {
                    show_main_window(window, false);
                    st_close.update(cx, |s, cx| s.set_view_suspended(true, cx));
                    #[cfg(windows)]
                    cx.spawn(async move |cx| {
                        cx.background_executor()
                            .timer(Duration::from_millis(150))
                            .await;
                        win_sys::trim_working_set();
                    })
                    .detach();
                    false
                }
            });
        }

        cx.new(|cx| Root::new(root_view, window, cx))
    })
    .ok()
}

pub(crate) fn restore_window(
    state: &gpui::Entity<qzyrium_gpui::AppState>,
    window: &mut gpui::Window,
    cx: &mut gpui::App,
) {
    state.update(cx, |s, cx| s.set_view_suspended(false, cx));
    if window.root::<gpui::EmptyView>().flatten().is_some() {
        window.replace_root(cx, |window, cx| {
            let root = cx.new(|cx| {
                cx.observe_window_activation(window, |this: &mut QzyriumRootView, window, cx| {
                    if window.is_window_active() {
                        this.state.update(cx, |s, cx| s.check_clipboard(cx));
                    }
                })
                .detach();
                QzyriumRootView::from_state(state.clone(), window, cx)
            });
            Root::new(root, window, cx)
        });
    }
    show_main_window(window, true);
}

fn run_app() -> Result<()> {
    info!(
        "Starting Qzyrium VPN Native GPUI Host v{}...",
        env!("CARGO_PKG_VERSION")
    );

    // Detect deep-link URL passed as CLI arg (clash://, clash-meta://, clashmeta://, mihomo://, qzyrium://)
    let startup_deep_link = std::env::args().skip(1).find(|a| {
        let l = a.to_ascii_lowercase();
        l.starts_with("clash://")
            || l.starts_with("clash-meta://")
            || l.starts_with("clashmeta://")
            || l.starts_with("mihomo://")
            || l.starts_with("qzyrium://")
    });

    let _single_instance = match acquire_startup_lock() {
        Some(guard) => guard,
        None => {
            warn!("Another instance of Qzyrium VPN is already running; forwarding focus/deep-link.");
            let _ = notify_running_instance(startup_deep_link.as_deref());
            return Ok(());
        }
    };

    // Register URI schemes, migrate legacy autostart path, and refresh elevation helper off startup path
    std::thread::spawn(|| {
        register_uri_schemes();
        qzyrium_desktop::startup::refresh_auto_start_exe_path();
        ensure_elevation_task();
    });

    let mut ipc_rx = spawn_single_instance_ipc_server();

    #[cfg(windows)]
    unsafe {
        use windows::core::w;
        let _ = windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(w!(
            "com.misqzy.qzyrium.clash.blaze"
        ));
    }

    #[cfg(windows)]
    if let Err(e) = ensure_child_job() {
        error!("Windows Job Object initialization warning: {}", e);
    }

    // Use 2 MiB stacks so COM/ShellExecuteExW and recursive YAML parsing never risk stack overflow.
    let tokio_rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .max_blocking_threads(8)
        .thread_stack_size(2 * 1024 * 1024)
        .enable_all()
        .build()?;
    let tokio_handle = tokio_rt.handle().clone();

    let data_dir = get_app_data_dir();
    std::fs::create_dir_all(&data_dir)?;
    #[cfg(windows)]
    win_sys::install_termination_proxy_cleanup(data_dir.clone());
    if let Err(e) = DesktopSysProxy::apply_manual(false, "127.0.0.1", 0, &[], Some(&data_dir)) {
        warn!("Previous proxy settings could not be restored: {e}");
    }
    let run_dir = data_dir.join("run");
    std::fs::create_dir_all(&run_dir)?;
    let config_path = run_dir.join("config.yaml");

    let settings = Arc::new(SettingService::new(&data_dir));
    let profiles = Arc::new(ProfileManager::new(&data_dir));
    let file_logger = Arc::new(FileLogger::new(&data_dir));

    let (controller_port, secret, locale, theme_pref, silent_setting, core_channel, log_cfg_init) =
        tokio_rt.block_on(async {
            let s = settings.get_value().await;
            let cp = s["kernel"]["controllerPort"].as_u64().unwrap_or(9095) as u16;
            let sec = s["kernel"]["controllerSecret"].as_str().map(String::from);
            let lang = s["general"]["language"]
                .as_str()
                .unwrap_or("ru")
                .to_string();
            let theme = s["general"]["theme"].as_str().unwrap_or("dark").to_string();
            let silent = s["general"]["silentStart"].as_bool().unwrap_or(false);
            let channel = s["kernel"]["channel"]
                .as_str()
                .unwrap_or("stable")
                .to_string();
            let cfg = LogRuntimeConfig::from_settings(&s);
            (cp, sec, lang, theme, silent, channel, cfg)
        });
    let log_cfg = Arc::new(RwLock::new(log_cfg_init));

    let startup_themes: Vec<CustomThemePack> = ThemeStore::new(&data_dir)
        .load_all()
        .into_iter()
        .map(CustomThemePack::from)
        .collect();

    let sidecar_bin = locate_sidecar_for_channel(&data_dir, &core_channel);
    let supervisor = Arc::new(MihomoSupervisor::with_binary(sidecar_bin));
    let api_client = Arc::new(MihomoApiClient::new(controller_port, secret));
    let pac_server = Arc::new(Mutex::new(None));
    let (core_only_tx, mut core_only_rx) = tokio::sync::mpsc::unbounded_channel::<()>();

    let hooks = Arc::new(DesktopBridgeHooks {
        operation: Arc::new(Mutex::new(())),
        shutting_down: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        using_service: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        data_dir: data_dir.clone(),
        settings: settings.clone(),
        profiles: profiles.clone(),
        supervisor: supervisor.clone(),
        api_client: api_client.clone(),
        pac_server: pac_server.clone(),
        run_dir,
        config_path,
        core_only_tx,
    });

    let services = Arc::new(CoreServices {
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        tokio: tokio_handle.clone(),
        data_dir: data_dir.clone(),
        settings: settings.clone(),
        profiles,
        api_client: api_client.clone(),
        hooks: hooks.clone(),
    });

    let (traffic_tx, mut traffic_rx) = tokio::sync::mpsc::channel::<TrafficSample>(32);
    let (log_tx, mut log_rx) = tokio::sync::mpsc::channel::<LogMessage>(512);
    let (trace_tx, mut trace_rx) = tokio::sync::mpsc::unbounded_channel::<LogMessage>();
    let _ = APP_TRACE_TX.set(trace_tx);

    // Forward Rust `tracing` events into App Logs UI & logs/app/app.log (even in release builds!)
    {
        let tx = log_tx.clone();
        let fl = file_logger.clone();
        let cfg = log_cfg.clone();
        tokio_handle.spawn(async move {
            while let Some(msg) = trace_rx.recv().await {
                let c = *cfg.read().unwrap_or_else(|e| e.into_inner());
                if c.app_enabled {
                    fl.write_log_with_retention(
                        &msg,
                        c.app_max_mb,
                        c.app_archives,
                        c.app_retention_days,
                    );
                }
                if tx.send(msg).await.is_err() {
                    break;
                }
            }
        });
    }

    // Forward Mihomo process stdout/stderr into Mihomo Logs UI & logs/connections/connections.log
    // (single authoritative Mihomo log pipeline; respects kernel.logLevel with zero WS duplication!)
    {
        let mut proc_rx = supervisor.subscribe_logs();
        let tx = log_tx.clone();
        let fl = file_logger.clone();
        let cfg = log_cfg.clone();
        tokio_handle.spawn(async move {
            loop {
                let msg = match proc_rx.recv().await {
                    Ok(msg) => msg,
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => {
                        warn!("Skipped {n} core log messages");
                        continue;
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                };
                let c = *cfg.read().unwrap_or_else(|e| e.into_inner());
                if c.conn_enabled {
                    fl.write_log_with_retention(
                        &msg,
                        c.conn_max_mb,
                        c.conn_archives,
                        c.conn_retention_days,
                    );
                }
                if tx.send(msg).await.is_err() {
                    break;
                }
            }
        });
    }

    // Event-driven /traffic WebSocket stream (zero 500ms idle polling; handles Ping/Pong frames cleanly!)
    {
        let api = api_client.clone();
        let owner = supervisor.clone();
        let mut running_rx = supervisor.subscribe_running();
        tokio_handle.spawn(async move {
            let mut backoff = Duration::from_secs(1);
            loop {
                while !*running_rx.borrow() {
                    if running_rx.changed().await.is_err() {
                        return;
                    }
                }
                if !owner.is_running().await {
                    tokio::time::sleep(Duration::from_millis(250)).await;
                    continue;
                }
                let mut url = format!("{}/traffic", api.ws_url());
                if let Some(sec) = api.secret() {
                    if !sec.is_empty() {
                        url.push_str(&format!("?token={}", urlencoding::encode(&sec)));
                    }
                }
                if let Ok((mut ws, _)) = tokio_tungstenite::connect_async(&url).await {
                    use futures_util::{SinkExt, StreamExt};
                    use tokio_tungstenite::tungstenite::Message;
                    backoff = Duration::from_secs(1);
                    while let Some(frame) = ws.next().await {
                        match frame {
                            Ok(Message::Text(text)) => {
                                if let Ok(sample) = serde_json::from_str::<TrafficSample>(&text) {
                                    if traffic_tx.send(sample).await.is_err() {
                                        return;
                                    }
                                }
                            }
                            Ok(Message::Ping(payload)) => {
                                let _ = ws.send(Message::Pong(payload)).await;
                            }
                            Ok(Message::Pong(_) | Message::Binary(_) | Message::Frame(_)) => {}
                            Ok(Message::Close(_)) | Err(_) => break,
                        }
                    }
                }
                tokio::time::sleep(backoff).await;
                backoff = (backoff * 2).min(Duration::from_secs(6));
            }
        });
    }

    // The Linux tray backend needs a GTK event loop which GPUI does not provide.
    let tray = if cfg!(windows) { TrayController::new(&locale).ok() } else { None };
    let has_tray = tray.is_some();
    let monitor = hooks.clone();
    let hidden = cfg!(windows)
        && (start_hidden(
            has_tray,
            startup_deep_link.is_some(),
            std::env::args().skip(1),
        ) || (has_tray && startup_deep_link.is_none() && silent_setting));

    let mut app = gpui_platform::application()
        .with_assets(QzyriumAssets)
        .with_quit_mode(if has_tray {
            QuitMode::Explicit
        } else {
            QuitMode::LastWindowClosed
        });
    if hidden {
        app = app.with_windowing(WindowingRequest::Headless);
    }

    app.run(move |cx| {
        if hidden {
            init_gpui_headless(cx, &locale, &theme_pref, &startup_themes);
        } else {
            init_gpui(cx, &locale, &theme_pref, &startup_themes);
        }

        let state_entity = cx.new(|cx| qzyrium_gpui::AppState::new(services.clone(), cx));
        if hidden {
            state_entity.update(cx, |s, cx| s.set_view_suspended(true, cx));
        }
        let startup_appearance = cx.window_appearance();
        state_entity.update(cx, |s, cx| {
            s.load_initial_with_appearance(startup_appearance, cx);
            if !hidden {
                s.check_clipboard(cx);
            }
        });

        // Keep FileLogger runtime config synchronized with Settings changes
        {
            let cfg_obs = log_cfg.clone();
            cx.observe(&state_entity, move |entity, cx| {
                let s = &entity.read(cx).settings;
                if let Ok(mut guard) = cfg_obs.write() {
                    *guard = LogRuntimeConfig::from_settings(s);
                }
            })
            .detach();
        }

        // Handle startup clash:// deep link if launched via URI scheme
        if let Some(deep) = startup_deep_link {
            if let Some((url, name)) = qzyrium_core::parse_clash_deep_link(&deep) {
                state_entity.update(cx, |s, cx| {
                    s.profiles_ui.add_prefill_url = Some(url);
                    s.profiles_ui.add_prefill_name = name;
                    s.profiles_ui.add_dialog_open = true;
                    s.set_tab(qzyrium_gpui::NavTab::Profiles, cx);
                    cx.notify();
                });
            }
        }

        let (ui_cmd_tx, mut ui_cmd_rx) = tokio::sync::mpsc::unbounded_channel::<UiWindowCmd>();
        #[cfg(windows)]
        shortcuts::install(state_entity.clone(), ui_cmd_tx.clone(), cx);
        let main_window_alive = Arc::new(std::sync::atomic::AtomicBool::new(!hidden));
        let shutdown_flag_main = monitor.shutting_down.clone();
        let initial_main_window = if hidden {
            None
        } else {
            Some(
                open_main_window(&state_entity, has_tray, &shutdown_flag_main, &ui_cmd_tx, cx)
                    .expect("Failed to open Qzyrium GPUI window"),
            )
        };

        // Trim initial startup working set once silent headless launch settles
        if hidden {
            #[cfg(windows)]
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(600))
                    .await;
                win_sys::trim_working_set();
            })
            .detach();
        }

        // Serialized window & GPU lifecycle coordinator (real WindowingRequest::Headless detach_gpu!)
        {
            let st_win = state_entity.clone();
            let cmd_tx_self = ui_cmd_tx.clone();
            let main_alive_flag = main_window_alive.clone();
            cx.spawn(async move |cx| {
                let mut main_win: Option<gpui::WindowHandle<Root>> = initial_main_window;
                let mut popup_win: Option<gpui::WindowHandle<Root>> = None;
                let hover_gen = Arc::new(std::sync::atomic::AtomicU64::new(0));

                while let Some(cmd) = ui_cmd_rx.recv().await {
                    match cmd {
                        UiWindowCmd::OpenMain(maybe_url) => {
                            hover_gen.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                            if let Some(pop) = popup_win.take() {
                                let _ = pop.update(cx, |_, window, cx| {
                                    window.replace_root(cx, |_, _| gpui::EmptyView);
                                    window.remove_window();
                                });
                            }
                            if cx.update(|cx| cx.graphical_environment()).is_none() {
                                if let Err(e) = cx
                                    .update(|cx| {
                                        cx.request_windowing(WindowingRequest::Windowed(
                                            GraphicalEnvironment::detect(),
                                        ))
                                    })
                                    .await
                                {
                                    error!("Failed to re-attach GPU windowing: {e}");
                                    continue;
                                }
                            }
                            let restored = if let Some(ref handle) = main_win {
                                handle
                                    .update(cx, |_, window, cx| {
                                        restore_window(&st_win, window, cx);
                                    })
                                    .is_ok()
                            } else {
                                false
                            };
                            if !restored {
                                main_win = cx.update(|cx| {
                                    open_main_window(
                                        &st_win,
                                        has_tray,
                                        &shutdown_flag_main,
                                        &cmd_tx_self,
                                        cx,
                                    )
                                });
                            }
                            main_alive_flag.store(
                                main_win.is_some(),
                                std::sync::atomic::Ordering::SeqCst,
                            );
                            if let Some(deep) = maybe_url {
                                if let Some((url, name)) = qzyrium_core::parse_clash_deep_link(&deep)
                                {
                                    st_win.update(cx, |s, cx| {
                                        s.profiles_ui.add_prefill_url = Some(url);
                                        s.profiles_ui.add_prefill_name = name;
                                        s.profiles_ui.add_dialog_open = true;
                                        s.set_tab(qzyrium_gpui::NavTab::Profiles, cx);
                                        cx.notify();
                                    });
                                }
                            }
                        }
                        UiWindowCmd::EnterHeadless => {
                            let gen_at_cmd =
                                hover_gen.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                            let had_any = popup_win.is_some() || main_win.is_some();
                            if let Some(pop) = popup_win.take() {
                                let _ = pop.update(cx, |_, window, cx| {
                                    window.replace_root(cx, |_, _| gpui::EmptyView);
                                    window.remove_window();
                                });
                            }
                            if let Some(win) = main_win.take() {
                                let _ = win.update(cx, |_, window, cx| {
                                    window.replace_root(cx, |_, _| gpui::EmptyView);
                                    window.remove_window();
                                });
                            }
                            main_alive_flag.store(false, std::sync::atomic::Ordering::SeqCst);
                            st_win.update(cx, |s, cx| s.set_view_suspended(true, cx));
                            if had_any {
                                // Allow WindowsWindow::drop's async DestroyWindow task to release
                                // DXGI swapchains & backbuffers before detaching the GPU device.
                                cx.background_executor()
                                    .timer(Duration::from_millis(60))
                                    .await;
                            }
                            if cx.update(|cx| cx.windows().is_empty())
                                && cx.update(|cx| cx.graphical_environment()).is_some()
                            {
                                if let Err(e) = cx
                                    .update(|cx| cx.request_windowing(WindowingRequest::Headless))
                                    .await
                                {
                                    warn!("Failed to detach GPU to headless mode: {e}");
                                }
                            }
                            schedule_memory_trim_guarded(cx, 180, hover_gen.clone(), gen_at_cmd);
                            schedule_memory_trim_guarded(cx, 800, hover_gen.clone(), gen_at_cmd);
                        }
                        UiWindowCmd::HidePopup => {
                            let gen_at_hide =
                                hover_gen.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                            let had_popup = popup_win.is_some();
                            if let Some(pop) = popup_win.take() {
                                let _ = pop.update(cx, |_, window, cx| {
                                    window.replace_root(cx, |_, _| gpui::EmptyView);
                                    window.remove_window();
                                });
                            }
                            if had_popup {
                                // Give WindowsWindow::drop's spawned DestroyWindow task a turn to
                                // release the tray popup's swapchain/surfaces before detaching GPU
                                // or trimming the process working set.
                                cx.background_executor()
                                    .timer(Duration::from_millis(60))
                                    .await;
                                if main_win.is_none()
                                    && cx.update(|cx| cx.windows().is_empty())
                                    && cx.update(|cx| cx.graphical_environment()).is_some()
                                {
                                    let _ = cx
                                        .update(|cx| {
                                            cx.request_windowing(WindowingRequest::Headless)
                                        })
                                        .await;
                                }
                                schedule_memory_trim_guarded(
                                    cx,
                                    180,
                                    hover_gen.clone(),
                                    gen_at_hide,
                                );
                                schedule_memory_trim_guarded(
                                    cx,
                                    800,
                                    hover_gen.clone(),
                                    gen_at_hide,
                                );
                            }
                        }
                        UiWindowCmd::HoverEnter {
                            x,
                            y,
                            width,
                            height,
                        } => {
                            if popup_win
                                .as_ref()
                                .is_some_and(|h| h.update(cx, |_, _, _| ()).is_ok())
                            {
                                continue;
                            }
                            popup_win = None;
                            if cx.update(|cx| cx.graphical_environment()).is_none() {
                                if let Err(e) = cx
                                    .update(|cx| {
                                        cx.request_windowing(WindowingRequest::Windowed(
                                            GraphicalEnvironment::detect(),
                                        ))
                                    })
                                    .await
                                {
                                    warn!("Failed to attach GPU for tray popup: {e}");
                                    continue;
                                }
                            }
                            let scale = main_win
                                .as_ref()
                                .and_then(|h| h.update(cx, |_, w, _| w.scale_factor()).ok())
                                .unwrap_or_else(|| {
                                    #[cfg(windows)]
                                    {
                                        tray_popup::win_hover::system_scale_factor()
                                    }
                                    #[cfg(not(windows))]
                                    {
                                        1.0
                                    }
                                })
                                .max(1.0);

                            let st_pop = st_win.clone();
                            let tx_open = cmd_tx_self.clone();
                            let tx_close = cmd_tx_self.clone();
                            let opened = cx.update(|cx| {
                                ensure_fonts_registered(cx);
                                let popup_w = tray_popup::TRAY_POPUP_WIDTH;
                                let popup_h = tray_popup::TRAY_POPUP_HEIGHT;
                                let popup_size = size(px(popup_w), px(popup_h));

                                let tray_logical = tray_popup::LogicalRect {
                                    x: (x as f32) / scale,
                                    y: (y as f32) / scale,
                                    width: (width as f32) / scale,
                                    height: (height as f32) / scale,
                                };

                                #[cfg(windows)]
                                let work_area = tray_popup::win_hover::primary_work_area_physical()
                                    .map(|wa| tray_popup::LogicalRect {
                                        x: wa.x / scale,
                                        y: wa.y / scale,
                                        width: wa.width / scale,
                                        height: wa.height / scale,
                                    })
                                    .unwrap_or_else(|| {
                                        if let Some(d) = cx.primary_display() {
                                            let b = d.bounds();
                                            tray_popup::LogicalRect {
                                                x: f32::from(b.origin.x),
                                                y: f32::from(b.origin.y),
                                                width: f32::from(b.size.width),
                                                height: (f32::from(b.size.height) - 48.0).max(200.0),
                                            }
                                        } else {
                                            tray_popup::LogicalRect {
                                                x: 0.0,
                                                y: 0.0,
                                                width: 1920.0,
                                                height: 1032.0,
                                            }
                                        }
                                    });
                                #[cfg(not(windows))]
                                let work_area = if let Some(d) = cx.primary_display() {
                                    let b = d.bounds();
                                    tray_popup::LogicalRect {
                                        x: f32::from(b.origin.x),
                                        y: f32::from(b.origin.y),
                                        width: f32::from(b.size.width),
                                        height: f32::from(b.size.height),
                                    }
                                } else {
                                    tray_popup::LogicalRect {
                                        x: 0.0,
                                        y: 0.0,
                                        width: 1920.0,
                                        height: 1032.0,
                                    }
                                };

                                let (pos_x, pos_y) = tray_popup::compute_tray_popup_position(
                                    tray_logical,
                                    work_area,
                                    popup_w,
                                    popup_h,
                                );
                                let bounds = Bounds {
                                    origin: Point {
                                        x: px(pos_x),
                                        y: px(pos_y),
                                    },
                                    size: popup_size,
                                };
                                let opts = WindowOptions {
                                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                                    kind: WindowKind::PopUp,
                                    titlebar: None,
                                    is_resizable: false,
                                    is_minimizable: false,
                                    show: true,
                                    focus: false,
                                    ..Default::default()
                                };
                                let on_open: tray_popup::OpenMainCallback =
                                    Arc::new(move |_cx| {
                                        let _ = tx_open.send(UiWindowCmd::OpenMain(None));
                                    });
                                let tx_close_win = tx_close.clone();
                                let on_close: tray_popup::ClosePopupCallback =
                                    Arc::new(move |_window, _cx| {
                                        let _ = tx_close.send(UiWindowCmd::HidePopup);
                                    });
                                cx.open_window(opts, |window, cx| {
                                    window.set_window_title(qzyrium_desktop::PRODUCT_NAME);
                                    window.on_window_should_close(cx, move |_, _| {
                                        let _ = tx_close_win.send(UiWindowCmd::HidePopup);
                                        false
                                    });
                                    let view = cx.new(|cx| {
                                        tray_popup::TrayPopupView::new(
                                            st_pop, on_open, on_close, cx,
                                        )
                                    });
                                    cx.new(|cx| Root::new(view, window, cx))
                                })
                                .ok()
                            });

                            if let Some(handle) = opened {
                                popup_win = Some(handle);
                                let my_gen = hover_gen
                                    .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
                                    + 1;
                                let gen_watch = hover_gen.clone();
                                let st_watch = st_win.clone();
                                let tx_hide = cmd_tx_self.clone();

                                // Auto-hide 200ms after cursor leaves both tray icon & popup window
                                cx.spawn(async move |cx| {
                                    let mut outside_ticks = 0u32;
                                    loop {
                                        cx.background_executor()
                                            .timer(Duration::from_millis(200))
                                            .await;
                                        if gen_watch.load(std::sync::atomic::Ordering::SeqCst)
                                            != my_gen
                                        {
                                            break;
                                        }
                                        st_watch.update(cx, |s, cx| {
                                            if s.core_status == qzyrium_gpui::CoreState::Running {
                                                cx.notify();
                                            }
                                        });
                                        #[cfg(windows)]
                                        {
                                            let Some((cx_pos, cy_pos)) =
                                                tray_popup::win_hover::cursor_pos_physical()
                                            else {
                                                continue;
                                            };
                                            let in_icon = tray_popup::win_hover::point_in_rect(
                                                cx_pos, cy_pos, x, y, width, height, 14.0,
                                            );
                                            let pop_rect = handle
                                                .update(cx, |_, window, _| {
                                                    tray_popup::win_hover::window_rect_physical(
                                                        window,
                                                    )
                                                })
                                                .ok()
                                                .flatten();
                                            let in_popup =
                                                pop_rect.is_some_and(|(px0, py0, pw, ph)| {
                                                    tray_popup::win_hover::point_in_rect(
                                                        cx_pos, cy_pos, px0, py0, pw, ph, 16.0,
                                                    )
                                                });
                                            if in_icon || in_popup {
                                                outside_ticks = 0;
                                            } else {
                                                outside_ticks += 1;
                                                if outside_ticks >= 2 {
                                                    let _ = tx_hide.send(UiWindowCmd::HidePopup);
                                                    break;
                                                }
                                            }
                                        }
                                    }
                                })
                                .detach();
                            } else if main_win.is_none()
                                && cx.update(|cx| cx.windows().is_empty())
                                && cx.update(|cx| cx.graphical_environment()).is_some()
                            {
                                let _ = cx
                                    .update(|cx| cx.request_windowing(WindowingRequest::Headless))
                                    .await;
                            }
                        }
                    }
                }
            })
            .detach();
        }

            // Traffic stream consumer — ignores samples while core is stopped so external Mihomo traffic never leaks into Dashboard
            {
                let st_t = state_entity.clone();
                cx.spawn(async move |cx| {
                    while let Some(sample) = traffic_rx.recv().await {
                        st_t.update(cx, |s, cx| {
                            if s.core_status != qzyrium_gpui::CoreState::Running {
                                return;
                            }
                            s.session_upload += sample.up;
                            s.session_download += sample.down;
                            s.traffic = sample;
                            if !s.view_suspended && s.active_tab == qzyrium_gpui::NavTab::Dashboard
                            {
                                cx.notify();
                            }
                        });
                    }
                })
                .detach();
            }

            // Batched logs stream consumer (drains bursts every 150ms; only notifies on Logs tab)
            {
                let st_l = state_entity.clone();
                cx.spawn(async move |cx| {
                    while let Some(first) = log_rx.recv().await {
                        let mut batch = Vec::with_capacity(64);
                        batch.push(first);
                        cx.background_executor()
                            .timer(Duration::from_millis(150))
                            .await;
                        while let Ok(more) = log_rx.try_recv() {
                            batch.push(more);
                            if batch.len() >= 256 {
                                break;
                            }
                        }
                        st_l.update(cx, |s, cx| s.push_log_batch(batch, cx));
                    }
                })
                .detach();
            }

            // Observe the owned process on every tab, independently of API polling.
            // Never interpret a deliberate restart during update/reload as a crash.
            {
                let state = state_entity.clone();
                let rt = tokio_handle.clone();
                cx.spawn(async move |cx| loop {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    let watching = state.update(cx, |s, _| {
                        !s.busy && s.core_status == qzyrium_gpui::CoreState::Running
                    });
                    if !watching {
                        continue;
                    }
                    let hooks = monitor.clone();
                    let exited = rt
                        .spawn(async move {
                            let Ok(_guard) = hooks.operation.try_lock() else {
                                return false;
                            };
                            if hooks.is_any_core_running().await {
                                return false;
                            }
                            if let Err(e) = hooks.clear_proxy().await {
                                error!("Failed to restore proxy after core exited: {e}");
                            }
                            true
                        })
                        .await
                        .unwrap_or(false);
                    if exited {
                        state.update(cx, |s, cx| {
                            if !s.busy {
                                s.core_exited(cx);
                            }
                        });
                    }
                })
                .detach();
            }

            // 1-second timer for live Session Duration + OS sleep/resume detection (`reconnectAfterSleep`)
            {
                let st_tick = state_entity.clone();
                cx.spawn(async move |cx| {
                    #[cfg(windows)]
                    let (mut last_total_ms, mut last_awake_ms) = win_sys::sleep_clock_pair();
                    #[cfg(not(windows))]
                    let (mut last_wall, mut last_mono) =
                        (std::time::SystemTime::now(), std::time::Instant::now());
                    loop {
                        cx.background_executor().timer(Duration::from_secs(1)).await;
                        #[cfg(windows)]
                        let woke_from_sleep = {
                            let (now_total, now_awake) = win_sys::sleep_clock_pair();
                            let d_total = now_total.saturating_sub(last_total_ms);
                            let d_awake = now_awake.saturating_sub(last_awake_ms);
                            last_total_ms = now_total;
                            last_awake_ms = now_awake;
                            d_total > d_awake.saturating_add(15_000)
                        };
                        #[cfg(not(windows))]
                        let woke_from_sleep = {
                            let now_wall = std::time::SystemTime::now();
                            let wall_dt = now_wall
                                .duration_since(last_wall)
                                .unwrap_or(Duration::from_secs(1));
                            let mono_dt = last_mono.elapsed();
                            last_wall = now_wall;
                            last_mono = std::time::Instant::now();
                            wall_dt > mono_dt + Duration::from_secs(15)
                        };
                        let resume_delay = st_tick.update(cx, |s, cx| {
                            if !s.view_suspended
                                && s.session_started_at.is_some()
                                && s.active_tab == qzyrium_gpui::NavTab::Dashboard
                            {
                                cx.notify();
                            }
                            if woke_from_sleep
                                && s.core_status == qzyrium_gpui::CoreState::Running
                                && !s.busy
                                && s.settings["general"]["reconnectAfterSleep"]
                                    .as_bool()
                                    .unwrap_or(false)
                            {
                                Some(
                                    s.settings["general"]["resumeDelaySeconds"]
                                        .as_u64()
                                        .unwrap_or(5)
                                        .clamp(0, 30),
                                )
                            } else {
                                None
                            }
                        });

                        if let Some(delay_secs) = resume_delay {
                            let st_rec = st_tick.clone();
                            cx.spawn(async move |cx| {
                                if delay_secs > 0 {
                                    cx.background_executor()
                                        .timer(Duration::from_secs(delay_secs))
                                        .await;
                                }
                                st_rec.update(cx, |s, cx| {
                                    if s.core_status == qzyrium_gpui::CoreState::Running && !s.busy
                                    {
                                        s.restart_kernel(cx);
                                    }
                                });
                            })
                            .detach();
                        }
                    }
                })
                .detach();
            }

            // Startup & periodic remote profile updates (`updateProfilesOnStart` + `autoUpdateProfiles`)
            {
                let st_prof_upd = state_entity.clone();
                cx.spawn(async move |cx| {
                    cx.background_executor().timer(Duration::from_secs(3)).await;
                    let mut last_auto = std::time::Instant::now();
                    let should_startup = st_prof_upd.update(cx, |s, _| {
                        if !s.settings["general"]["updateProfilesOnStart"]
                            .as_bool()
                            .unwrap_or(false)
                        {
                            return false;
                        }
                        let max_age_secs = s.settings["general"]["profileStartupMaxAgeHours"]
                            .as_u64()
                            .unwrap_or(24)
                            .saturating_mul(3600) as i64;
                        let now_unix = chrono::Utc::now().timestamp();
                        s.profiles_ui.items.iter().any(|p| {
                            let updated_secs = if p.updated_at > 10_000_000_000 {
                                p.updated_at / 1000
                            } else {
                                p.updated_at
                            };
                            p.url.as_deref().is_some_and(|u| !u.is_empty())
                                && (updated_secs <= 0 || now_unix - updated_secs >= max_age_secs)
                        })
                    });
                    if should_startup {
                        st_prof_upd.update(cx, |s, cx| s.update_all_profiles(cx));
                        last_auto = std::time::Instant::now();
                    }

                    loop {
                        cx.background_executor().timer(Duration::from_secs(60)).await;
                        let due = st_prof_upd.update(cx, |s, _| {
                            if !s.settings["general"]["autoUpdateProfiles"]
                                .as_bool()
                                .unwrap_or(false)
                            {
                                return false;
                            }
                            let interval_mins = s.settings["general"]["profileUpdateInterval"]
                                .as_u64()
                                .unwrap_or(60)
                                .clamp(5, 10080);
                            last_auto.elapsed() >= Duration::from_secs(interval_mins * 60)
                        });
                        if due {
                            last_auto = std::time::Instant::now();
                            st_prof_upd.update(cx, |s, cx| s.update_all_profiles(cx));
                        }
                    }
                })
                .detach();
            }

            // Adaptive connections polling (respects connectionInterval, pauses when hidden, active on Connections/Dashboard/SplitTunneling)
            {
                let st_c = state_entity.clone();
                cx.spawn(async move |cx| {
                    let mut tick = 0u64;
                    loop {
                        let interval_ms = st_c.update(cx, |s, _| {
                            s.settings["general"]["connectionInterval"]
                                .as_u64()
                                .unwrap_or(2000)
                                .clamp(500, 15000)
                        });
                        cx.background_executor()
                            .timer(Duration::from_millis(interval_ms))
                            .await;
                        tick += 1;
                        st_c.update(cx, |s, cx| {
                            if s.core_status != qzyrium_gpui::CoreState::Running
                                || s.view_suspended
                            {
                                return;
                            }
                            let should_poll = match s.active_tab {
                                qzyrium_gpui::NavTab::Connections => true,
                                qzyrium_gpui::NavTab::Rules => s.split_tunnel_open,
                                qzyrium_gpui::NavTab::Dashboard => tick.is_multiple_of(2),
                                _ => false,
                            };
                            if should_poll {
                                s.fetch_connections(cx);
                            }
                        });
                    }
                })
                .detach();
            }

        // Handle IPC focus & deep-link events from secondary launches
        {
            let cmd_ipc = ui_cmd_tx.clone();
            cx.spawn(async move |_cx| {
                while let Some(maybe_url) = ipc_rx.recv().await {
                    let _ = cmd_ipc.send(UiWindowCmd::OpenMain(maybe_url));
                }
            })
            .detach();
        }

        // Handle programmatic "Enter Core-Only Mode" triggered from Settings UI
        {
            let cmd_co = ui_cmd_tx.clone();
            cx.spawn(async move |_cx| {
                while core_only_rx.recv().await.is_some() {
                    let _ = cmd_co.send(UiWindowCmd::EnterHeadless);
                }
            })
            .detach();
        }

        // Auto-release window & detach GPU after N minutes hidden in tray (`autoReleaseWindow`)
        {
            let st_ar = state_entity.clone();
            let cmd_ar = ui_cmd_tx.clone();
            let main_alive_ar = main_window_alive.clone();
            cx.spawn(async move |cx| {
                let mut hidden_since: Option<std::time::Instant> = None;
                loop {
                    cx.background_executor().timer(Duration::from_secs(15)).await;
                    let (suspended, enabled, mins) = st_ar.update(cx, |s, _| {
                        (
                            s.view_suspended,
                            s.settings["general"]["autoReleaseWindow"]
                                .as_bool()
                                .unwrap_or(true),
                            s.settings["general"]["autoReleaseWindowMinutes"]
                                .as_u64()
                                .unwrap_or(5)
                                .clamp(1, 240),
                        )
                    });
                    if suspended
                        && enabled
                        && main_alive_ar.load(std::sync::atomic::Ordering::SeqCst)
                    {
                        let start = *hidden_since.get_or_insert_with(std::time::Instant::now);
                        if start.elapsed() >= Duration::from_secs(mins * 60) {
                            let _ = cmd_ar.send(UiWindowCmd::EnterHeadless);
                            hidden_since = None;
                        }
                    } else {
                        hidden_since = None;
                    }
                }
            })
            .detach();
        }

        // Event-driven System Tray (zero 150ms polling!) + 2s state-diffed icon/tooltip sync
        if let Some(mut tray_ctrl) = tray {
            let init_hover_mode = state_entity.read(cx).settings["general"]["trayHoverMode"]
                .as_str()
                .unwrap_or("window")
                .to_string();
            tray_ctrl.set_hover_window_enabled(init_hover_mode == "window");

            let mut tray_rx = tray_ctrl.start_event_channel();
            let st_tray_ev = state_entity.clone();
            let st_tray_sync = state_entity;
            let cmd_tray = ui_cmd_tx.clone();

            // Instant tray hover/click/menu handler matching Electron TrayService.ts 1-to-1
            cx.spawn(async move |cx| {
                while let Some(action) = tray_rx.recv().await {
                    match action {
                        TrayAction::HidePopup => {
                            let _ = cmd_tray.send(UiWindowCmd::HidePopup);
                        }
                        TrayAction::Open => {
                            let _ = cmd_tray.send(UiWindowCmd::OpenMain(None));
                        }
                        TrayAction::HoverEnter {
                            x,
                            y,
                            width,
                            height,
                        } => {
                            let _ = cmd_tray.send(UiWindowCmd::HoverEnter {
                                x,
                                y,
                                width,
                                height,
                            });
                        }
                        TrayAction::ToggleVpn => {
                            st_tray_ev.update(cx, |s, cx| s.toggle_kernel(cx));
                        }
                        TrayAction::RestartCore => {
                            st_tray_ev.update(cx, |s, cx| s.restart_kernel(cx));
                        }
                        TrayAction::EnterCoreOnly => {
                            let _ = cmd_tray.send(UiWindowCmd::EnterHeadless);
                        }
                        TrayAction::SetRoutingOff => {
                            st_tray_ev.update(cx, |s, cx| s.set_connection_routing("off", cx));
                        }
                        TrayAction::SetRoutingProxy => {
                            st_tray_ev.update(cx, |s, cx| s.set_connection_routing("sysproxy", cx));
                        }
                        TrayAction::SetRoutingTun => {
                            st_tray_ev.update(cx, |s, cx| s.set_connection_routing("tun", cx));
                        }
                        TrayAction::SetMode(m) => {
                            let tm = match m {
                                VpnMode::Global => TunnelMode::Global,
                                VpnMode::Direct => TunnelMode::Direct,
                                VpnMode::Rule => TunnelMode::Rule,
                            };
                            st_tray_ev.update(cx, |s, cx| s.update_mode(tm, cx));
                        }
                        TrayAction::SelectProfile(id) => {
                            st_tray_ev.update(cx, |s, cx| s.activate_profile(id, cx));
                        }
                        TrayAction::SelectProxy(group, node) => {
                            st_tray_ev.update(cx, |s, cx| s.select_proxy(group, node, cx));
                        }
                        TrayAction::Quit => {
                            cx.update(|cx| {
                                let windows = cx.windows();
                                for handle in windows {
                                    let _ = handle.update(cx, |_, window, _| {
                                        window.remove_window();
                                    });
                                }
                                cx.quit();
                            });
                            return;
                        }
                    }
                }
            })
            .detach();

            // State-diffed tray icon/radio/tooltip/submenus sync every 2s
            cx.spawn(async move |cx| {
                let mut last_proxies_ver: u64 = u64::MAX;
                let mut last_profile_sig: (usize, Option<String>) = (usize::MAX, None);
                loop {
                    cx.background_executor().timer(Duration::from_secs(2)).await;
                    st_tray_sync.update(cx, |s, cx| {
                        let status = s.vpn_status_kind();
                        let prof = s
                            .active_profile()
                            .map(|p| p.name.as_str())
                            .unwrap_or(qzyrium_desktop::PRODUCT_NAME);
                        let locale = cx.locale().to_string();
                        let hover_mode = s.settings["general"]["trayHoverMode"]
                            .as_str()
                            .unwrap_or("window");
                        tray_ctrl.set_hover_window_enabled(hover_mode == "window");

                        let tooltip = if s.core_status == qzyrium_gpui::CoreState::Running {
                            format!(
                                "Qzyrium - Clash (Blaze) — {}\n↓ {}  ↑ {}",
                                prof,
                                format_speed_locale(s.traffic.down, &locale),
                                format_speed_locale(s.traffic.up, &locale)
                            )
                        } else {
                            format!("Qzyrium - Clash (Blaze) — {}", prof)
                        };
                        tray_ctrl.sync_state(
                            status,
                            s.tun_enabled,
                            s.sys_proxy_enabled,
                            s.mode.to_vpn_mode(),
                            &locale,
                            &tooltip,
                        );

                        let prof_sig = (s.profiles_ui.items.len(), s.profiles_ui.active_id.clone());
                        if s.proxies_version != last_proxies_ver || prof_sig != last_profile_sig {
                            last_proxies_ver = s.proxies_version;
                            last_profile_sig = prof_sig;
                            let prof_items: Vec<(String, String, bool)> = s
                                .profiles_ui
                                .items
                                .iter()
                                .map(|p| {
                                    (
                                        p.id.clone(),
                                        p.name.clone(),
                                        s.profiles_ui.active_id.as_deref() == Some(p.id.as_str()),
                                    )
                                })
                                .collect();
                            let primary_group = s
                                .proxies_ui
                                .groups
                                .iter()
                                .find(|g| g.group_type.eq_ignore_ascii_case("Selector"))
                                .map(|g| {
                                    let nodes: Vec<(String, bool)> = g
                                        .all
                                        .iter()
                                        .map(|n| (n.clone(), n == &g.now))
                                        .collect();
                                    (g.name.clone(), nodes)
                                });
                            let pg_ref = primary_group
                                .as_ref()
                                .map(|(name, nodes)| (name.as_str(), nodes.as_slice()));
                            tray_ctrl.sync_dynamic_submenus(&prof_items, pg_ref);
                        }
                    });
                }
            })
            .detach();
        }
    });

    // Final safety cleanup if window loop exits cleanly: mark shutting_down first so no queued
    // background task can re-enable Windows System Proxy after stop_core() completes.
    hooks
        .shutting_down
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let stop_res = tokio_rt.block_on(hooks.stop_core());
    tokio_rt.shutdown_timeout(Duration::from_secs(2));
    #[cfg(windows)]
    {
        let _ = DesktopSysProxy::restore_if_owned_by(std::process::id(), Some(&data_dir));
        win_sys::stop_proxy_watchdog();
    }
    file_logger.flush();
    stop_res?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn silent_requires_tray_and_never_hides_import() {
        for flag in ["--silent", "-s"] {
            let args = || std::iter::once(flag.to_owned());
            assert!(start_hidden(true, false, args()));
            assert!(!start_hidden(false, false, args()));
            assert!(!start_hidden(true, true, args()));
        }
        assert!(!start_hidden(true, false, std::iter::empty()));
    }
}
