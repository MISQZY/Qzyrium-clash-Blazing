#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod hooks;
mod ipc;
mod logging;
mod monitors;
mod paths;
mod shortcuts;
mod tray_bridge;
mod tray_popup;
#[cfg(windows)]
mod win_sys;
mod window;
mod ws_client;

pub(crate) use window::UiWindowCmd;

use crate::hooks::DesktopBridgeHooks;
use crate::logging::LogRuntimeConfig;
use crate::paths::{get_app_data_dir, locate_sidecar_for_channel};
use anyhow::Result;
use gpui::{AppContext, QuitMode, WindowingRequest};
use qzyrium_core::{
    LogMessage, MihomoApiClient, ProfileManager, SettingService, ThemeStore, TrafficSample,
};
#[cfg(windows)]
use qzyrium_desktop::ensure_child_job;
use qzyrium_desktop::{
    elevation::{
        acquire_startup_lock, ensure_elevation_task, notify_running_instance, register_uri_schemes,
        spawn_single_instance_ipc_server, stop_single_instance_ipc_server,
    },
    DesktopSysProxy, FileLogger, MihomoSupervisor, TrayController,
};
use qzyrium_gpui::{
    init_gpui, init_gpui_headless, CoreServices, CustomThemePack, QzyriumAssets,
};
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tokio::sync::Mutex;
use tracing::{error, info, warn};

fn main() {
    qzyrium_service::security::harden_dll_search_order();
    #[cfg(windows)]
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--proxy-watchdog")) {
        let pid = std::env::args_os()
            .nth(2)
            .and_then(|s| s.to_str().and_then(|s| s.parse::<u32>().ok()))
            .unwrap_or(0);
        let data_dir = std::env::args_os()
            .nth(3)
            .map(std::path::PathBuf::from)
            .unwrap_or_else(get_app_data_dir);
        if pid != 0 {
            win_sys::run_proxy_watchdog(pid, data_dir);
        }
        return;
    }
    // Packaging smoke test. Never touch the live profile, proxy or single-instance lock.
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--check-bundle")) {
        let exe = std::env::current_exe().expect("executable path");
        let exe_dir = exe.parent().unwrap();
        let required: Vec<String> =
            std::iter::once(qzyrium_core::process::SIDECAR_REL_PATH.to_string())
                .chain(
                    qzyrium_core::geo::GEO_FILES
                        .iter()
                        .map(|f| format!("resources/files/{f}")),
                )
                .chain(
                    cfg!(windows)
                        .then(|| "qzyrium-service.exe".to_string()),
                )
                .collect();
        for file in required {
            if !exe_dir
                .join(&file)
                .metadata()
                .is_ok_and(|m| m.is_file() && m.len() > 0)
            {
                eprintln!("Missing resource: {file}");
                std::process::exit(1);
            }
        }
        return;
    }
    #[cfg(windows)]
    if let Some(upd) =
        qzyrium_desktop::portable_update::parse_apply_portable_update_args(std::env::args_os())
    {
        if let Err(e) =
            qzyrium_desktop::portable_update::run_portable_update(upd, &get_app_data_dir())
        {
            eprintln!("Portable self-update failed: {e:?}");
            std::process::exit(1);
        }
        return;
    }
    #[cfg(target_os = "linux")]
    if let Some(upd) =
        qzyrium_desktop::portable_update::parse_apply_appimage_update_args(std::env::args_os())
    {
        if let Err(e) =
            qzyrium_desktop::portable_update::run_appimage_update(upd, &get_app_data_dir())
        {
            eprintln!("AppImage self-update failed: {e:?}");
            std::process::exit(1);
        }
        return;
    }
    logging::init_tracing();
    logging::install_panic_hook();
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

#[cfg(target_os = "linux")]
fn probe_dbus_name_has_owner(cmd: &str, args: &[&str], timeout: Duration) -> Option<bool> {
    use std::io::Read;
    use std::process::{Command, Stdio};

    let mut child = Command::new(cmd)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = std::time::Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return Some(false);
                }
                let mut stdout = String::new();
                if let Some(mut pipe) = child.stdout.take() {
                    let _ = pipe.read_to_string(&mut stdout);
                }
                let has_owner = stdout
                    .split(|c: char| !c.is_ascii_alphanumeric())
                    .any(|tok| tok == "true");
                return Some(has_owner);
            }
            Ok(None) => {
                if std::time::Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Some(false);
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return Some(false);
            }
        }
    }
}

/// Probe the Linux session D-Bus for an active `org.kde.StatusNotifierWatcher` before
/// enabling close-to-tray, so desktops without AppIndicator support (e.g. stock GNOME)
/// never trap the user in an unreachable headless windowless state.
#[cfg(target_os = "linux")]
fn linux_sni_watcher_available() -> bool {
    let has_session_bus = std::env::var_os("DBUS_SESSION_BUS_ADDRESS")
        .is_some_and(|v| !v.is_empty())
        || std::env::var_os("XDG_RUNTIME_DIR")
            .map(|d| std::path::PathBuf::from(d).join("bus"))
            .is_some_and(|p| p.exists());
    if !has_session_bus {
        return false;
    }

    let timeout = Duration::from_millis(800);
    if let Some(has_owner) = probe_dbus_name_has_owner(
        "dbus-send",
        &[
            "--session",
            "--print-reply=literal",
            "--reply-timeout=800",
            "--dest=org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus.NameHasOwner",
            "string:org.kde.StatusNotifierWatcher",
        ],
        timeout,
    ) {
        return has_owner;
    }
    if let Some(has_owner) = probe_dbus_name_has_owner(
        "gdbus",
        &[
            "call",
            "--session",
            "--timeout",
            "1",
            "--dest",
            "org.freedesktop.DBus",
            "--object-path",
            "/org/freedesktop/DBus",
            "--method",
            "org.freedesktop.DBus.NameHasOwner",
            "org.kde.StatusNotifierWatcher",
        ],
        timeout,
    ) {
        return has_owner;
    }
    if let Some(has_owner) = probe_dbus_name_has_owner(
        "busctl",
        &[
            "--user",
            "--timeout=1",
            "call",
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "NameHasOwner",
            "s",
            "org.kde.StatusNotifierWatcher",
        ],
        timeout,
    ) {
        return has_owner;
    }
    false
}

fn run_app() -> Result<()> {
    info!(
        "Starting Qzyrium VPN Native GPUI Host v{}...",
        env!("CARGO_PKG_VERSION")
    );

    let startup_deep_link = ipc::detect_startup_deep_link();

    let _single_instance = match acquire_startup_lock() {
        Some(guard) => guard,
        None => {
            warn!(
                "Another instance of Qzyrium VPN is already running; forwarding focus/deep-link."
            );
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

    let ipc_rx = spawn_single_instance_ipc_server();

    #[cfg(windows)]
    win_sys::set_app_user_model_id();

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
    #[cfg(unix)]
    {
        let sig_dir = data_dir.clone();
        tokio_handle.spawn(async move {
            use tokio::signal::unix::{signal, SignalKind};
            let mut sigterm = signal(SignalKind::terminate()).ok();
            let mut sigint = signal(SignalKind::interrupt()).ok();
            tokio::select! {
                _ = async {
                    if let Some(ref mut s) = sigterm {
                        let _ = s.recv().await;
                    } else {
                        std::future::pending::<()>().await;
                    }
                } => {}
                _ = async {
                    if let Some(ref mut s) = sigint {
                        let _ = s.recv().await;
                    } else {
                        std::future::pending::<()>().await;
                    }
                } => {}
            }
            let _ = qzyrium_desktop::DesktopSysProxy::restore_if_owned_by(
                std::process::id(),
                Some(&sig_dir),
            );
            std::process::exit(0);
        });
    }
    {
        let cleanup_dir = data_dir.clone();
        let startup_time = std::time::SystemTime::now();
        let mut skip_paths = Vec::new();
        let current_exe = std::env::current_exe().ok();
        if let Some(ref cur) = current_exe {
            skip_paths.push(cur.clone());
        }
        let raw_args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
        let portable_exe = raw_args
            .iter()
            .position(|a| a == "--portable-exe")
            .and_then(|pos| raw_args.get(pos + 1))
            .map(std::path::PathBuf::from);
        if let Some(ref p) = portable_exe {
            skip_paths.push(p.clone());
        }
        #[cfg(target_os = "linux")]
        let appimage_path = std::env::var_os("APPIMAGE")
            .map(std::path::PathBuf::from)
            .filter(|p| !p.as_os_str().is_empty());
        #[cfg(target_os = "linux")]
        if let Some(ref p) = appimage_path {
            skip_paths.push(p.clone());
        }
        tokio_handle.spawn(async move {
            tokio::time::sleep(Duration::from_secs(4)).await;
            let _ = tokio::task::spawn_blocking(move || {
                qzyrium_desktop::portable_update::cleanup_stale_update_installers(
                    &cleanup_dir,
                    &skip_paths,
                    startup_time,
                );
                if let Some(ref p) = portable_exe {
                    qzyrium_desktop::portable_update::cleanup_portable_update_artifacts(p);
                }
                #[cfg(windows)]
                if let Some(ref cur) = current_exe {
                    if portable_exe.as_ref() != Some(cur) {
                        qzyrium_desktop::portable_update::cleanup_portable_update_artifacts(cur);
                    }
                }
                #[cfg(not(windows))]
                let _ = current_exe;
                #[cfg(target_os = "linux")]
                if let Some(ref p) = appimage_path {
                    qzyrium_desktop::portable_update::cleanup_portable_update_artifacts(p);
                }
            })
            .await;
        });
    }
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

    let (
        startup_settings,
        controller_port,
        secret,
        locale,
        theme_pref,
        silent_setting,
        tray_hover_window_init,
        core_channel,
        log_cfg_init,
    ) = tokio_rt.block_on(async {
        let s = settings.get_value().await;
        let cp = s["kernel"]["controllerPort"]
            .as_u64()
            .unwrap_or(u64::from(qzyrium_core::settings::DEFAULT_CONTROLLER_PORT))
            as u16;
        let sec = s["kernel"]["controllerSecret"].as_str().map(String::from);
        let lang = s["general"]["language"]
            .as_str()
            .unwrap_or("ru")
            .to_string();
        let theme = s["general"]["theme"].as_str().unwrap_or("dark").to_string();
        let silent = s["general"]["silentStart"].as_bool().unwrap_or(false);
        let hover_window = cfg!(windows)
            && s["general"]["trayHoverMode"]
                .as_str()
                .unwrap_or("window")
                == "window";
        let channel = s["kernel"]["channel"]
            .as_str()
            .unwrap_or("stable")
            .to_string();
        let cfg = LogRuntimeConfig::from_settings(&s);
        (s, cp, sec, lang, theme, silent, hover_window, channel, cfg)
    });
    let log_cfg = Arc::new(RwLock::new(log_cfg_init));

    let startup_themes: Vec<CustomThemePack> = ThemeStore::new(&data_dir)
        .load_all()
        .into_iter()
        .map(CustomThemePack::from)
        .collect();

    let sidecar_bin = locate_sidecar_for_channel(&data_dir, &core_channel);
    let active_binary_path = Arc::new(RwLock::new(sidecar_bin.clone()));
    let supervisor = Arc::new(MihomoSupervisor::with_binary(sidecar_bin));
    let api_client = Arc::new(MihomoApiClient::new(controller_port, secret));
    let pac_server = Arc::new(Mutex::new(None));
    let (core_only_tx, core_only_rx) = tokio::sync::mpsc::unbounded_channel::<()>();
    let (core_epoch_tx, core_epoch_rx) =
        tokio::sync::watch::channel::<Option<hooks::CoreEpoch>>(None);
    let using_service = Arc::new(std::sync::atomic::AtomicBool::new(false));

    let hooks = Arc::new(DesktopBridgeHooks {
        operation: Arc::new(Mutex::new(())),
        shutting_down: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        using_service: using_service.clone(),
        core_epoch_counter: Arc::new(std::sync::atomic::AtomicU64::new(0)),
        core_epoch_tx,
        active_binary_path,
        data_dir: data_dir.clone(),
        settings: settings.clone(),
        profiles: profiles.clone(),
        supervisor: supervisor.clone(),
        api_client: api_client.clone(),
        pac_server,
        run_dir,
        config_path,
        core_only_tx,
    });

    // Stop any orphaned Qzyrium TUN Service core asynchronously without blocking UI startup,
    // holding `hooks.operation` so autoConnect serializes cleanly behind this cleanup.
    #[cfg(windows)]
    if let Ok(startup_guard) = hooks.operation.clone().try_lock_owned() {
        let hooks_cleanup = hooks.clone();
        tokio_handle.spawn(async move {
            let _guard = startup_guard;
            let _ = tokio::time::timeout(
                Duration::from_secs(5),
                hooks_cleanup.stop_service_core_if_running(false),
            )
            .await;
        });
    }

    let services = Arc::new(CoreServices {
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        tokio: tokio_handle.clone(),
        data_dir: data_dir.clone(),
        settings,
        profiles,
        api_client: api_client.clone(),
        hooks: hooks.clone(),
    });

    let (traffic_tx, traffic_rx) = tokio::sync::mpsc::channel::<TrafficSample>(32);
    let (log_tx, log_rx) = tokio::sync::mpsc::channel::<LogMessage>(512);

    // Windows (Win32) and Linux (pure-Rust ksni StatusNotifierItem over D-Bus) can initialize
    // before `app.run`. macOS AppKit `NSStatusItem` must be created on the main thread inside
    // `app.run` after `NSApplication` is initialized.
    let pre_run_tray = if cfg!(target_os = "macos") {
        None
    } else {
        #[cfg(target_os = "linux")]
        let can_init_tray = if linux_sni_watcher_available() {
            true
        } else {
            info!(
                "Linux StatusNotifierWatcher unavailable on D-Bus; disabling close-to-tray"
            );
            false
        };
        #[cfg(not(target_os = "linux"))]
        let can_init_tray = true;

        if can_init_tray {
            match TrayController::new(&locale) {
                Ok(t) => Some(t),
                Err(e) => {
                    warn!("System tray unavailable: {e}");
                    None
                }
            }
        } else {
            None
        }
    };
    let has_tray_pre = pre_run_tray.is_some();
    let monitor = hooks.clone();
    let hidden = start_hidden(
        has_tray_pre,
        startup_deep_link.is_some(),
        std::env::args().skip(1),
    ) || (has_tray_pre && startup_deep_link.is_none() && silent_setting);

    let popup_visible = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let initial_traffic_active = !hidden || (!tray_hover_window_init && has_tray_pre);
    let (traffic_active_tx, traffic_active_rx) =
        tokio::sync::watch::channel::<bool>(initial_traffic_active);
    let initial_service_logs_active = !hidden || log_cfg_init.conn_enabled;
    let (service_logs_active_tx, service_logs_active_rx) =
        tokio::sync::watch::channel::<bool>(initial_service_logs_active);

    logging::spawn_log_pipelines(
        &tokio_handle,
        &supervisor,
        &api_client,
        &using_service,
        core_epoch_rx.clone(),
        service_logs_active_rx,
        &file_logger,
        &log_cfg,
        &log_tx,
    );
    monitors::spawn_traffic_ws(
        &tokio_handle,
        &api_client,
        core_epoch_rx.clone(),
        traffic_active_rx,
        traffic_tx,
    );

    let (ui_cmd_tx, ui_cmd_rx) = tokio::sync::mpsc::unbounded_channel::<UiWindowCmd>();

    let mut app = gpui_platform::application()
        .with_assets(QzyriumAssets)
        .with_quit_mode(if has_tray_pre || cfg!(target_os = "macos") {
            QuitMode::Explicit
        } else {
            QuitMode::LastWindowClosed
        });
    if hidden {
        app = app.with_windowing(WindowingRequest::Headless);
    }

    #[cfg(target_os = "macos")]
    {
        let reopen_tx = ui_cmd_tx.clone();
        app.on_reopen(move |_cx| {
            let _ = reopen_tx.send(UiWindowCmd::OpenMain(None));
        });
    }

    let cleanup_done = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let hooks_for_quit = hooks.clone();
    let file_logger_for_quit = file_logger.clone();
    let tokio_handle_for_quit = tokio_handle.clone();
    let cleanup_done_for_quit = cleanup_done.clone();

    app.run(move |cx| {
        // On macOS, `[NSApplication terminate:]` exits without returning from `app.run()`.
        // Run bounded synchronous proxy/core cleanup + log flush inside `on_app_quit` (guarded
        // by `cleanup_done` so Windows/Linux post-`app.run()` cleanup never runs twice).
        cx.on_app_quit(move |_cx| {
            if !cleanup_done_for_quit.swap(true, std::sync::atomic::Ordering::SeqCst) {
                let res = tokio_handle_for_quit.block_on(async {
                    tokio::time::timeout(
                        Duration::from_secs(5),
                        hooks_for_quit.shutdown_and_restore_proxy(),
                    )
                    .await
                });
                match res {
                    Ok(Ok(())) => {}
                    Ok(Err(e)) => warn!("Cleanup on app quit reported error: {e}"),
                    Err(_) => warn!("Cleanup on app quit timed out after 5s"),
                }
                file_logger_for_quit.flush();
            }
            async {}
        })
        .detach();

        if hidden {
            init_gpui_headless(cx, &locale, &theme_pref, &startup_themes);
        } else {
            init_gpui(cx, &locale, &theme_pref, &startup_themes);
        }

        let tray = pre_run_tray.or_else(|| {
            if cfg!(target_os = "macos") {
                match TrayController::new(&locale) {
                    Ok(t) => Some(t),
                    Err(e) => {
                        warn!("macOS menu bar tray unavailable: {e}");
                        None
                    }
                }
            } else {
                None
            }
        });
        let has_tray = tray.is_some();

        let state_entity = cx.new(|cx| qzyrium_gpui::AppState::new(services.clone(), cx));
        if hidden {
            state_entity.update(cx, |s, cx| s.set_view_suspended(true, cx));
        }
        let startup_appearance = cx.window_appearance();
        state_entity.update(cx, |s, cx| {
            s.apply_settings_snapshot(&startup_settings, startup_appearance, cx);
            s.load_initial_with_appearance(startup_appearance, cx);
            if !hidden {
                s.check_clipboard(cx);
            }
        });

        // Keep FileLogger runtime config + WebSocket idle gates synchronized with AppState
        {
            let cfg_obs = log_cfg.clone();
            let mut last_settings_ver = state_entity.read(cx).settings_version();
            let mut last_log_cfg = log_cfg_init;
            let popup_vis_obs = popup_visible.clone();
            let traffic_tx_obs = traffic_active_tx.clone();
            let svc_logs_tx_obs = service_logs_active_tx.clone();
            cx.observe(&state_entity, move |entity, cx| {
                let s = entity.read(cx);
                let cur_ver = s.settings_version();
                if cur_ver != last_settings_ver {
                    last_settings_ver = cur_ver;
                    let next_cfg = LogRuntimeConfig::from_settings(&s.settings);
                    if next_cfg != last_log_cfg {
                        last_log_cfg = next_cfg;
                        if let Ok(mut guard) = cfg_obs.write() {
                            *guard = next_cfg;
                        }
                    }
                }
                let traffic_needed = monitors::compute_traffic_needed(
                    s,
                    popup_vis_obs.load(std::sync::atomic::Ordering::SeqCst),
                    has_tray,
                );
                traffic_tx_obs.send_if_modified(|cur| {
                    if *cur != traffic_needed {
                        *cur = traffic_needed;
                        true
                    } else {
                        false
                    }
                });
                let svc_logs_needed = !s.view_suspended || last_log_cfg.conn_enabled;
                svc_logs_tx_obs.send_if_modified(|cur| {
                    if *cur != svc_logs_needed {
                        *cur = svc_logs_needed;
                        true
                    } else {
                        false
                    }
                });
            })
            .detach();
        }

        // Handle startup clash:// deep link if launched via URI scheme
        if let Some(deep) = startup_deep_link {
            ipc::apply_deep_link(&state_entity, &deep, cx);
        }

        shortcuts::install(state_entity.clone(), ui_cmd_tx.clone(), cx);
        let main_window_alive = Arc::new(std::sync::atomic::AtomicBool::new(!hidden));
        let shutdown_flag_main = monitor.shutting_down.clone();
        let initial_main_window = if hidden {
            None
        } else {
            Some(
                window::open_main_window(
                    &state_entity,
                    has_tray,
                    &shutdown_flag_main,
                    &ui_cmd_tx,
                    cx,
                )
                .expect("Failed to open Qzyrium GPUI window"),
            )
        };

        // Trim initial startup working set once silent headless launch settles
        #[cfg(windows)]
        if hidden {
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(600))
                    .await;
                win_sys::trim_working_set();
            })
            .detach();
        }

        window::spawn_window_coordinator(
            state_entity.clone(),
            has_tray,
            shutdown_flag_main.clone(),
            ui_cmd_tx.clone(),
            ui_cmd_rx,
            main_window_alive.clone(),
            popup_visible,
            traffic_active_tx,
            initial_main_window,
            cx,
        );

        monitors::spawn_ui_monitors(
            &state_entity,
            &tokio_handle,
            monitor,
            core_epoch_rx,
            traffic_rx,
            log_rx,
            core_only_rx,
            &ui_cmd_tx,
            &main_window_alive,
            cx,
        );

        ipc::spawn_ipc_listener(ipc_rx, ui_cmd_tx.clone(), cx);

        // Reactive System Tray (0 idle wakeups when stopped or in Windows hover-window mode!)
        if let Some(tray_ctrl) = tray {
            tray_bridge::spawn_tray_bridge(
                tray_ctrl,
                state_entity,
                &tokio_handle,
                shutdown_flag_main,
                ui_cmd_tx,
                cx,
            );
        }
    });

    // Release the single-instance IPC pipe BEFORE `_single_instance` is dropped and before
    // `wait_for_portable_child()` blocks, so an elevated replacement can bind immediately.
    stop_single_instance_ipc_server();

    // Final safety cleanup if window loop exits cleanly without firing `on_app_quit`.
    let stop_res = if !cleanup_done.swap(true, std::sync::atomic::Ordering::SeqCst) {
        tokio_rt.block_on(hooks.shutdown_and_restore_proxy())
    } else {
        Ok(())
    };
    tokio_rt.shutdown_timeout(Duration::from_secs(2));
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
