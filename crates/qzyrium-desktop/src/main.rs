#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod shortcuts;

use anyhow::Result;
use gpui::{px, size, AppContext, Bounds, WindowBounds, WindowOptions};
use gpui_component::{Root, TitleBar};
use qzyrium_core::updater::download_and_install_core;
use qzyrium_core::{
    ActiveConfigBuilder, LogMessage, LogSource, MihomoApiClient, ProfileManager, SettingService,
    ThemeStore, TrafficSample, VpnMode,
};
use qzyrium_desktop::{
    acquire_single_instance_lock, ensure_child_job, generate_default_pac_script, is_elevated,
    resolve_resource_file, restart_as_admin, set_auto_start, DesktopSysProxy, FileLogger,
    MihomoSupervisor, PacServer, TrayAction, TrayController,
};
use qzyrium_gpui::format::format_speed_locale;
use qzyrium_gpui::i18n::ActiveI18n;
use qzyrium_gpui::state::BoxFuture;
use qzyrium_gpui::{
    init_gpui, CoreServices, CustomThemePack, DesktopHooks, QzyriumAssets, QzyriumRootView,
    TunnelMode,
};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex;
use tracing::{error, info, warn};

fn get_app_data_dir() -> PathBuf {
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
        return PathBuf::from(roaming).join("Qzyrium-clash");
    }
    std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("artifacts")
        .join("data")
}

fn locate_sidecar(data_dir: &std::path::Path) -> PathBuf {
    let bin = if cfg!(windows) {
        "mihomo.exe"
    } else {
        "mihomo"
    };
    let user_core = data_dir.join("cores").join(bin);
    if user_core.exists() {
        return user_core;
    }
    if let Some(bundled) = resolve_resource_file(&format!("sidecar/{}", bin)) {
        return bundled;
    }
    user_core
}

#[derive(Clone)]
struct DesktopBridgeHooks {
    operation: Arc<Mutex<()>>,
    data_dir: PathBuf,
    settings: Arc<SettingService>,
    profiles: Arc<ProfileManager>,
    supervisor: Arc<MihomoSupervisor>,
    api_client: Arc<MihomoApiClient>,
    pac_server: Arc<Mutex<Option<PacServer>>>,
    run_dir: PathBuf,
    config_path: PathBuf,
}

impl DesktopBridgeHooks {
    async fn render_active_config(
        &self,
    ) -> Result<(serde_json::Value, String, u16, u16, Option<String>)> {
        let s = self.settings.get_value().await;
        let (profile, profile_yaml) = self.profiles.get_active_profile_with_content().await?;
        let custom_rules = profile.custom_rules;

        let builder = ActiveConfigBuilder::from_settings(s.clone());
        let effective = builder.resolve_effective_core(&profile_yaml);
        let secret = s["kernel"]["controllerSecret"].as_str().map(String::from);
        let rendered = builder.render_with_rules(&profile_yaml, &custom_rules)?;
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
            DesktopSysProxy::apply_manual(false, "127.0.0.1", 0, &[], Some(&self.data_dir))?;
            *self.pac_server.lock().await = None;
            return Ok(());
        }
        let mode = s["sysProxy"]["mode"].as_str().unwrap_or("manual");
        let host = s["sysProxy"]["host"].as_str().unwrap_or("127.0.0.1");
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
                generate_default_pac_script(host, mixed_port, &bypass)
            } else {
                custom_pac.to_string()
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
            DesktopSysProxy::apply_pac(true, &pac_url, Some(&self.data_dir))
        } else {
            DesktopSysProxy::apply_manual(true, host, mixed_port, &bypass, Some(&self.data_dir))?;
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
            this.stop_core_impl().await?;
            this.start_core_impl().await
        })
    }

    fn reload_core(&self) -> BoxFuture<Result<()>> {
        let this = self.clone();
        Box::pin(async move {
            let _guard = this.operation.lock().await;
            this.reload_core_impl().await
        })
    }

    fn set_sys_proxy(&self, enabled: bool) -> BoxFuture<Result<()>> {
        let this = self.clone();
        Box::pin(async move {
            let _guard = this.operation.lock().await;
            if !enabled {
                return this.clear_proxy().await;
            }
            anyhow::ensure!(this.supervisor.is_running().await, "Mihomo is not running");
            let (s, _, mixed_port, _, _) = this.render_active_config().await?;
            this.apply_sys_proxy_from_settings(true, &s, mixed_port)
                .await
        })
    }

    fn is_core_running(&self) -> BoxFuture<bool> {
        let supervisor = self.supervisor.clone();
        Box::pin(async move { supervisor.is_running().await })
    }

    fn is_elevated(&self) -> bool {
        is_elevated()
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
        locate_sidecar(&self.data_dir)
    }

    fn install_core_binary(&self, download_url: String) -> BoxFuture<Result<String>> {
        let this = self.clone();
        Box::pin(async move {
            // Download outside the lifecycle lock so Quit and Stop remain responsive.
            let dir = this.data_dir.join("cores");
            tokio::fs::create_dir_all(&dir).await?;
            let staging = tempfile::tempdir_in(&dir)?;
            let name = if cfg!(windows) {
                "mihomo.exe"
            } else {
                "mihomo"
            };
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
            let previous = this.supervisor.binary_path().await;
            let dest = dir.join(name);
            let backup = dir.join(format!("{name}.previous"));
            let had_user_binary = dest.try_exists()?;
            if had_user_binary {
                std::fs::copy(&dest, &backup)?;
            }
            let running = this.supervisor.is_running().await;
            if running {
                check
                    .validate_config(&this.run_dir, &this.config_path)
                    .await?;
                this.stop_core_impl().await?;
            }
            let result: Result<()> = async {
                std::fs::rename(&candidate, &dest)?;
                this.supervisor.set_binary_path(dest.clone()).await;
                if running {
                    this.start_core_impl().await?;
                }
                Ok(())
            }
            .await;
            if let Err(failure) = result {
                if !candidate.exists() {
                    if had_user_binary {
                        std::fs::rename(&backup, &dest)?;
                    } else {
                        std::fs::rename(&dest, &candidate)?;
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
            Ok(version)
        })
    }
}

impl DesktopBridgeHooks {
    async fn clear_proxy(&self) -> Result<()> {
        self.apply_sys_proxy_from_settings(false, &serde_json::Value::Null, 0)
            .await
    }

    async fn stop_core_impl(&self) -> Result<()> {
        let proxy_result = self.clear_proxy().await;
        self.supervisor.stop_graceful(&self.api_client).await?;
        proxy_result
    }

    async fn start_core_impl(&self) -> Result<()> {
        let (s, rendered, mixed_port, controller_port, secret) =
            self.render_active_config().await?;
        let tun_enable = s["kernel"]["tun"]["enable"].as_bool().unwrap_or(false);
        let sys_proxy_enable = s["sysProxy"]["enable"].as_bool().unwrap_or(false);

        if tun_enable && !is_elevated() {
            anyhow::bail!("TUN mode requires Administrator privileges on Windows");
        }

        tokio::fs::create_dir_all(&self.run_dir).await?;
        qzyrium_core::atomic::write_atomic(&self.config_path, rendered.as_bytes(), false)?;

        // Validate config via `mihomo -t` before launching
        self.supervisor
            .validate_config(&self.run_dir, &self.config_path)
            .await?;

        self.api_client.reconfigure(controller_port, secret);
        self.supervisor
            .start_with_controller(&self.run_dir, &self.config_path, Some(controller_port))
            .await?;

        if let Err(e) = self
            .supervisor
            .wait_controller_ready(&self.api_client, Duration::from_secs(10))
            .await
        {
            self.supervisor.stop().await?;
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
        let (s, rendered, mixed_port, controller_port, secret) =
            self.render_active_config().await?;
        let tun_enable = s["kernel"]["tun"]["enable"].as_bool().unwrap_or(false);
        let sys_proxy_enable = s["sysProxy"]["enable"].as_bool().unwrap_or(false);

        if tun_enable && !is_elevated() {
            anyhow::bail!("TUN mode requires Administrator privileges on Windows");
        }

        tokio::fs::create_dir_all(&self.run_dir).await?;
        qzyrium_core::atomic::write_atomic(&self.config_path, rendered.as_bytes(), false)?;

        self.supervisor
            .validate_config(&self.run_dir, &self.config_path)
            .await?;
        let config_str = self.config_path.to_string_lossy().to_string();
        let endpoint_changed = self.api_client.ws_url()
            != format!("ws://127.0.0.1:{controller_port}")
            || self.api_client.secret() != secret;
        if endpoint_changed || self.api_client.reload_config(&config_str).await.is_err() {
            self.stop_core_impl().await?;
            return self.start_core_impl().await;
        }
        self.restore_saved_proxy_selections(&s).await;
        self.apply_sys_proxy_from_settings(sys_proxy_enable && !tun_enable, &s, mixed_port)
            .await
    }
}

fn main() {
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
    tracing_subscriber::fmt().with_env_filter("info").init();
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
}

fn start_hidden(has_tray: bool, deep_link: bool, mut args: impl Iterator<Item = String>) -> bool {
    has_tray && !deep_link && args.any(|arg| matches!(arg.as_str(), "--silent" | "-s"))
}

fn show_main_window(window: &gpui::Window, visible: bool) {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE, SW_SHOW};
        if let Ok(handle) = HasWindowHandle::window_handle(window) {
            if let RawWindowHandle::Win32(raw) = handle.as_raw() {
                // GPUI owns the handle and runs this callback on its window thread.
                unsafe {
                    let _ = ShowWindow(
                        HWND(raw.hwnd.get() as *mut _),
                        if visible { SW_SHOW } else { SW_HIDE },
                    );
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

fn restore_window(
    state: &gpui::Entity<qzyrium_gpui::AppState>,
    window: &mut gpui::Window,
    cx: &mut gpui::App,
) {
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

    let _single_instance = match acquire_single_instance_lock() {
        Some(guard) => guard,
        None => {
            warn!("Another instance of Qzyrium VPN is already running.");
            return Ok(());
        }
    };

    #[cfg(windows)]
    unsafe {
        use windows::core::w;
        let _ = windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(w!(
            "com.qzyrium.vpn"
        ));
    }

    #[cfg(windows)]
    if let Err(e) = ensure_child_job() {
        error!("Windows Job Object initialization warning: {}", e);
    }

    // Detect deep-link URL passed as CLI arg (clash://, mihomo://, qzyrium://)
    let startup_deep_link = std::env::args().skip(1).find(|a| {
        let l = a.to_ascii_lowercase();
        l.starts_with("clash://") || l.starts_with("mihomo://") || l.starts_with("qzyrium://")
    });

    let tokio_rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let tokio_handle = tokio_rt.handle().clone();

    let data_dir = get_app_data_dir();
    std::fs::create_dir_all(&data_dir)?;
    if let Err(e) = DesktopSysProxy::apply_manual(false, "127.0.0.1", 0, &[], Some(&data_dir)) {
        warn!("Previous proxy settings could not be restored: {e}");
    }
    let run_dir = data_dir.join("run");
    std::fs::create_dir_all(&run_dir)?;
    let config_path = run_dir.join("config.yaml");

    let settings = Arc::new(SettingService::new(&data_dir));
    let profiles = Arc::new(ProfileManager::new(&data_dir));
    let file_logger = Arc::new(FileLogger::new(&data_dir));

    let (controller_port, secret, locale, theme_pref, app_log_en, conn_log_en, max_mb, max_arch) =
        tokio_rt.block_on(async {
            let s = settings.get_value().await;
            let cp = s["kernel"]["controllerPort"].as_u64().unwrap_or(9095) as u16;
            let sec = s["kernel"]["controllerSecret"].as_str().map(String::from);
            let lang = s["general"]["language"]
                .as_str()
                .unwrap_or("ru")
                .to_string();
            let theme = s["general"]["theme"].as_str().unwrap_or("dark").to_string();
            let ale = s["general"]["appLogEnabled"].as_bool().unwrap_or(true);
            let cle = s["general"]["connectionLogEnabled"]
                .as_bool()
                .unwrap_or(true);
            let mb = s["general"]["appLogMaxSizeMb"].as_u64().unwrap_or(10);
            let arch = s["general"]["appLogArchives"].as_u64().unwrap_or(20) as usize;
            (cp, sec, lang, theme, ale, cle, mb, arch)
        });

    let startup_themes: Vec<CustomThemePack> = ThemeStore::new(&data_dir)
        .load_all()
        .into_iter()
        .map(CustomThemePack::from)
        .collect();

    let sidecar_bin = locate_sidecar(&data_dir);
    let supervisor = Arc::new(MihomoSupervisor::with_binary(sidecar_bin));
    let api_client = Arc::new(MihomoApiClient::new(controller_port, secret));
    let pac_server = Arc::new(Mutex::new(None));

    let hooks = Arc::new(DesktopBridgeHooks {
        operation: Arc::new(Mutex::new(())),
        data_dir: data_dir.clone(),
        settings: settings.clone(),
        profiles: profiles.clone(),
        supervisor: supervisor.clone(),
        api_client: api_client.clone(),
        pac_server: pac_server.clone(),
        run_dir,
        config_path,
    });

    let services = Arc::new(CoreServices {
        tokio: tokio_handle.clone(),
        data_dir: data_dir.clone(),
        settings: settings.clone(),
        profiles,
        api_client: api_client.clone(),
        hooks: hooks.clone(),
    });

    let (traffic_tx, mut traffic_rx) = tokio::sync::mpsc::channel::<TrafficSample>(32);
    let (log_tx, mut log_rx) = tokio::sync::mpsc::channel::<LogMessage>(512);

    // Forward Mihomo process stdout/stderr into App Logs stream & FileLogger
    {
        let mut proc_rx = supervisor.subscribe_logs();
        let tx = log_tx.clone();
        let fl = file_logger.clone();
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
                if app_log_en {
                    fl.write_log(&msg, max_mb, max_arch);
                }
                if tx.send(msg).await.is_err() {
                    break;
                }
            }
        });
    }

    // Dynamic /traffic WebSocket stream (re-reads current port & secret on each reconnect!)
    {
        let api = api_client.clone();
        let owner = supervisor.clone();
        tokio_handle.spawn(async move {
            let mut backoff = Duration::from_secs(1);
            loop {
                if !owner.is_running().await {
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    continue;
                }
                let mut url = format!("{}/traffic", api.ws_url());
                if let Some(sec) = api.secret() {
                    if !sec.is_empty() {
                        url.push_str(&format!("?token={}", urlencoding::encode(&sec)));
                    }
                }
                if let Ok((mut ws, _)) = tokio_tungstenite::connect_async(&url).await {
                    use futures_util::StreamExt;
                    backoff = Duration::from_secs(1);
                    while let Some(Ok(tokio_tungstenite::tungstenite::Message::Text(text))) =
                        ws.next().await
                    {
                        if let Ok(sample) = serde_json::from_str::<TrafficSample>(&text) {
                            if traffic_tx.send(sample).await.is_err() {
                                return;
                            }
                        }
                    }
                }
                tokio::time::sleep(backoff).await;
                backoff = (backoff * 2).min(Duration::from_secs(6));
            }
        });
    }

    // Dynamic /logs?level=debug WebSocket stream (receives ALL levels including debug!)
    {
        let api = api_client.clone();
        let owner = supervisor.clone();
        let fl = file_logger.clone();
        let tx = log_tx.clone();
        tokio_handle.spawn(async move {
            let mut backoff = Duration::from_secs(1);
            loop {
                if !owner.is_running().await {
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    continue;
                }
                let mut url = format!("{}/logs?level=debug", api.ws_url());
                if let Some(sec) = api.secret() {
                    if !sec.is_empty() {
                        url.push_str(&format!("&token={}", urlencoding::encode(&sec)));
                    }
                }
                if let Ok((mut ws, _)) = tokio_tungstenite::connect_async(&url).await {
                    use futures_util::StreamExt;
                    backoff = Duration::from_secs(1);
                    while let Some(Ok(tokio_tungstenite::tungstenite::Message::Text(text))) =
                        ws.next().await
                    {
                        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
                            let msg = LogMessage {
                                log_type: v["type"].as_str().unwrap_or("info").to_string(),
                                payload: v["payload"].as_str().unwrap_or("").to_string(),
                                time: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
                                source: LogSource::Mihomo,
                                timestamp_ms: chrono::Utc::now().timestamp_millis(),
                            };
                            if conn_log_en {
                                fl.write_log(&msg, max_mb, max_arch);
                            }
                            if tx.send(msg).await.is_err() {
                                return;
                            }
                        }
                    }
                }
                tokio::time::sleep(backoff).await;
                backoff = (backoff * 2).min(Duration::from_secs(6));
            }
        });
    }

    let app = gpui_platform::application().with_assets(QzyriumAssets);
    // The Linux tray backend needs a GTK event loop which GPUI does not provide.
    let tray = if cfg!(windows) { TrayController::new(&locale).ok() } else { None };
    let monitor = hooks.clone();
    let hidden = cfg!(windows)
        && start_hidden(
            tray.is_some(),
            startup_deep_link.is_some(),
            std::env::args().skip(1),
        );

    app.run(move |cx| {
        init_gpui(cx, &locale, &theme_pref, &startup_themes);

        let bounds = Bounds::centered(None, size(px(1040.0), px(720.0)), cx);
        let options = WindowOptions {
            show: !hidden,
            focus: !hidden,
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(840.0), px(620.0))),
            ..TitleBar::window_options()
        };

        cx.open_window(options, |window, cx| {
            let root_view = cx.new(|cx| QzyriumRootView::new(services.clone(), window, cx));
            let state_entity = root_view.read(cx).state.clone();
            #[cfg(windows)]
            shortcuts::install(state_entity.clone(), window, cx);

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

            // Respect user's `closeAction` setting ("tray" | "quit" | "core-only")
            {
                let st_close = state_entity.clone();
                let has_tray = tray.is_some();
                window.on_window_should_close(cx, move |window, cx| {
                    let close_action = st_close.read(cx).settings["general"]["closeAction"]
                        .as_str()
                        .unwrap_or("tray")
                        .to_string();
                    if close_action == "quit" || !has_tray {
                        cx.quit();
                        true
                    } else {
                        show_main_window(window, false);
                        if close_action == "core-only" {
                            window.replace_root(cx, |_, _| gpui::EmptyView);
                        }
                        false
                    }
                });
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
                            if s.active_tab == qzyrium_gpui::NavTab::Dashboard {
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
                            if hooks.supervisor.is_running().await {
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

            // 1-second timer for live Session Duration + system sleep/resume detection (`reconnectAfterSleep`)
            {
                let st_tick = state_entity.clone();
                cx.spawn(async move |cx| {
                    let mut last_wall = std::time::SystemTime::now();
                    let mut last_mono = std::time::Instant::now();
                    loop {
                        cx.background_executor().timer(Duration::from_secs(1)).await;
                        let now_wall = std::time::SystemTime::now();
                        let wall_dt = now_wall
                            .duration_since(last_wall)
                            .unwrap_or(Duration::from_secs(1));
                        let mono_dt = last_mono.elapsed();
                        last_wall = now_wall;
                        last_mono = std::time::Instant::now();

                        let woke_from_sleep = wall_dt > mono_dt + Duration::from_secs(15);
                        let resume_delay = st_tick.update(cx, |s, cx| {
                            if s.session_started_at.is_some()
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
                                        .unwrap_or(2)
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
                            .unwrap_or(6)
                            .saturating_mul(3600) as i64;
                        let now_unix = chrono::Utc::now().timestamp();
                        s.profiles_ui.items.iter().any(|p| {
                            p.url.as_deref().is_some_and(|u| !u.is_empty())
                                && (p.updated_at <= 0 || now_unix - p.updated_at >= max_age_secs)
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

            // Adaptive connections polling (2s on Connections, 4s on Dashboard, idle on static tabs)
            {
                let st_c = state_entity.clone();
                cx.spawn(async move |cx| {
                    let mut tick = 0u64;
                    loop {
                        cx.background_executor().timer(Duration::from_secs(2)).await;
                        tick += 1;
                        st_c.update(cx, |s, cx| {
                            if s.core_status != qzyrium_gpui::CoreState::Running {
                                return;
                            }
                            let should_poll = match s.active_tab {
                                qzyrium_gpui::NavTab::Connections => true,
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

            // Event-driven System Tray (zero 150ms polling!) + 2s state-diffed icon/tooltip sync
            if let Some(mut tray_ctrl) = tray {
                let mut tray_rx = tray_ctrl.start_event_channel();
                let st_tray_ev = state_entity.clone();
                let st_tray_sync = state_entity;
                let win_handle = window.window_handle();

                // Instant tray click/menu handler via blocking OS event receiver threads
                cx.spawn(async move |cx| {
                    while let Some(action) = tray_rx.recv().await {
                        match action {
                            TrayAction::Open => {
                                let _ = win_handle.update(cx, |_, window, cx| {
                                    restore_window(&st_tray_ev, window, cx);
                                });
                            }
                            TrayAction::ToggleVpn => {
                                st_tray_ev.update(cx, |s, cx| s.toggle_kernel(cx));
                            }
                            TrayAction::RestartCore => {
                                st_tray_ev.update(cx, |s, cx| s.restart_kernel(cx));
                            }
                            TrayAction::SetRoutingOff => {
                                st_tray_ev.update(cx, |s, cx| s.set_connection_routing("off", cx));
                            }
                            TrayAction::SetRoutingProxy => {
                                st_tray_ev
                                    .update(cx, |s, cx| s.set_connection_routing("sysproxy", cx));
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
                            TrayAction::Quit => {
                                cx.update(|cx| cx.quit());
                                return;
                            }
                        }
                    }
                })
                .detach();

                // State-diffed tray icon/radio/tooltip sync every 2s (only calls Win32 on real changes)
                cx.spawn(async move |cx| loop {
                    cx.background_executor().timer(Duration::from_secs(2)).await;
                    st_tray_sync.update(cx, |s, cx| {
                        let status = s.vpn_status_kind();
                        let prof = s
                            .active_profile()
                            .map(|p| p.name.as_str())
                            .unwrap_or("Qzyrium-clash");
                        let locale = cx.locale().to_string();
                        let tooltip = if s.core_status == qzyrium_gpui::CoreState::Running {
                            format!(
                                "Qzyrium-clash — {}\n↓ {}  ↑ {}",
                                prof,
                                format_speed_locale(s.traffic.down, &locale),
                                format_speed_locale(s.traffic.up, &locale)
                            )
                        } else {
                            format!("Qzyrium-clash — {}", prof)
                        };
                        tray_ctrl.sync_state(
                            status,
                            s.tun_enabled,
                            s.sys_proxy_enabled,
                            s.mode.to_vpn_mode(),
                            &tooltip,
                        );
                    });
                })
                .detach();
            }

            cx.new(|cx| Root::new(root_view, window, cx))
        })
        .expect("Failed to open Qzyrium GPUI window");
    });

    // Final safety cleanup if window loop exits cleanly
    tokio_rt.block_on(hooks.stop_core())?;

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
