use crate::bootstrap;
use crate::hooks::DesktopBridgeHooks;
use crate::ipc;
use crate::logging::{self, LogRuntimeConfig};
use crate::monitors;
use crate::paths::{get_app_data_dir, locate_sidecar_for_channel};
use crate::shortcuts;
use crate::tray_bridge;
#[cfg(windows)]
use crate::win_sys;
use crate::window::{self, UiWindowCmd};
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
    init_gpui_headless_with_seasonal, init_gpui_with_seasonal, CoreServices, CustomThemePack,
    QzyriumAssets,
};
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tokio::sync::Mutex;
#[cfg(windows)]
use tracing::error;
use tracing::{info, warn};

fn install_app_quit_cleanup(
    cx: &mut gpui::App,
    hooks: Arc<DesktopBridgeHooks>,
    file_logger: Arc<FileLogger>,
    tokio_handle: tokio::runtime::Handle,
    cleanup_done: Arc<std::sync::atomic::AtomicBool>,
) {
    // On macOS, `[NSApplication terminate:]` exits without returning from `app.run()`.
    // Run bounded synchronous proxy/core cleanup + log flush inside `on_app_quit` (guarded
    // by `cleanup_done` so Windows/Linux post-`app.run()` cleanup never runs twice).
    cx.on_app_quit(move |_cx| {
        if !cleanup_done.swap(true, std::sync::atomic::Ordering::SeqCst) {
            stop_single_instance_ipc_server();
            let res = tokio_handle.block_on(async {
                tokio::time::timeout(Duration::from_secs(5), hooks.shutdown_and_restore_proxy())
                    .await
            });
            match res {
                Ok(Ok(())) => {}
                Ok(Err(e)) => warn!("Cleanup on app quit reported error: {e}"),
                Err(_) => warn!("Cleanup on app quit timed out after 5s"),
            }
            file_logger.flush();
        }
        async {}
    })
    .detach();
}

struct RuntimeGateHandles {
    log_cfg: Arc<RwLock<LogRuntimeConfig>>,
    log_cfg_init: LogRuntimeConfig,
    popup_visible: Arc<std::sync::atomic::AtomicBool>,
    traffic_active_tx: tokio::sync::watch::Sender<bool>,
    service_logs_active_tx: tokio::sync::watch::Sender<bool>,
    has_tray: bool,
}

fn observe_state_for_runtime_gates(
    state_entity: &gpui::Entity<qzyrium_gpui::AppState>,
    gates: RuntimeGateHandles,
    cx: &mut gpui::App,
) {
    let RuntimeGateHandles {
        log_cfg,
        log_cfg_init,
        popup_visible,
        traffic_active_tx,
        service_logs_active_tx,
        has_tray,
    } = gates;
    let mut last_settings_ver = state_entity.read(cx).settings_version();
    let mut last_log_cfg = log_cfg_init;
    cx.observe(state_entity, move |entity, cx| {
        let s = entity.read(cx);
        let cur_ver = s.settings_version();
        if cur_ver != last_settings_ver {
            last_settings_ver = cur_ver;
            let next_cfg = LogRuntimeConfig::from_settings(&s.settings);
            if next_cfg != last_log_cfg {
                last_log_cfg = next_cfg;
                if let Ok(mut guard) = log_cfg.write() {
                    *guard = next_cfg;
                }
            }
        }
        let traffic_needed = monitors::compute_traffic_needed(
            s,
            popup_visible.load(std::sync::atomic::Ordering::SeqCst),
            has_tray,
        );
        traffic_active_tx.send_if_modified(|cur| {
            if *cur != traffic_needed {
                *cur = traffic_needed;
                true
            } else {
                false
            }
        });
        let svc_logs_needed = !s.is_view_inactive() || last_log_cfg.conn_enabled;
        service_logs_active_tx.send_if_modified(|cur| {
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

pub(crate) fn run_app() -> Result<()> {
    info!(
        "Starting Qzyrium VPN Native GPUI Host v{}...",
        env!("CARGO_PKG_VERSION")
    );

    let startup_deep_link = ipc::detect_startup_deep_link();

    let _single_instance = match acquire_startup_lock() {
        Some(guard) => guard,
        None => {
            let silent_launch = std::env::args()
                .skip(1)
                .any(|a| a == "--silent" || a == "-s");
            if silent_launch && startup_deep_link.is_none() {
                info!("Another instance is already running; skipping wake because --silent was passed.");
                return Ok(());
            }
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
    bootstrap::spawn_update_artifact_cleanup(&tokio_handle, &data_dir);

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
        seasonal_themes,
        silent_setting,
        tray_hover_window_init,
        core_channel,
        log_cfg_init,
    ) = tokio_rt.block_on(async {
        let s = settings.get_value().await;
        let cp = s["kernel"]["controllerPort"]
            .as_u64()
            .and_then(|p| u16::try_from(p).ok())
            .filter(|&p| p > 0)
            .unwrap_or(qzyrium_core::settings::DEFAULT_CONTROLLER_PORT);
        let sec = s["kernel"]["controllerSecret"].as_str().map(String::from);
        let lang = s["general"]["language"]
            .as_str()
            .unwrap_or("ru")
            .to_string();
        let theme = s["general"]["theme"].as_str().unwrap_or("dark").to_string();
        let seasonal = s["general"]["seasonalThemes"].as_bool().unwrap_or(true);
        let silent = s["general"]["silentStart"].as_bool().unwrap_or(false);
        let hover_window =
            cfg!(windows) && s["general"]["trayHoverMode"].as_str().unwrap_or("window") == "window";
        let channel = s["kernel"]["channel"]
            .as_str()
            .unwrap_or("stable")
            .to_string();
        let cfg = LogRuntimeConfig::from_settings(&s);
        (
            s,
            cp,
            sec,
            lang,
            theme,
            seasonal,
            silent,
            hover_window,
            channel,
            cfg,
        )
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
        tokio::sync::watch::channel::<Option<crate::hooks::CoreEpoch>>(None);
    let using_service = Arc::new(std::sync::atomic::AtomicBool::new(false));

    let hooks = Arc::new(DesktopBridgeHooks {
        operation: Arc::new(Mutex::new(())),
        shutting_down: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        using_service: using_service.clone(),
        core_epoch_counter: Arc::new(std::sync::atomic::AtomicU64::new(0)),
        core_epoch_tx,
        direct_probe_endpoint: Arc::new(RwLock::new(None)),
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

    #[cfg(unix)]
    bootstrap::spawn_unix_signal_handler(&tokio_handle, hooks.clone(), file_logger.clone());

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

    let pre_run_tray = bootstrap::init_pre_run_tray(&locale);
    let has_tray_pre = pre_run_tray.is_some();
    let tray_expected = has_tray_pre || cfg!(target_os = "macos");
    let monitor = hooks.clone();
    let interactive_relaunch = bootstrap::is_interactive_relaunch(std::env::args().skip(1));
    let hidden = bootstrap::start_hidden(
        tray_expected,
        startup_deep_link.is_some(),
        std::env::args().skip(1),
    ) || (tray_expected
        && startup_deep_link.is_none()
        && !interactive_relaunch
        && silent_setting);

    let popup_visible = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let initial_traffic_active = !hidden || (!tray_hover_window_init && tray_expected);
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
        install_app_quit_cleanup(
            cx,
            hooks_for_quit,
            file_logger_for_quit,
            tokio_handle_for_quit,
            cleanup_done_for_quit,
        );

        if hidden {
            init_gpui_headless_with_seasonal(
                cx,
                &locale,
                &theme_pref,
                &startup_themes,
                seasonal_themes,
            );
        } else {
            init_gpui_with_seasonal(cx, &locale, &theme_pref, &startup_themes, seasonal_themes);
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

        observe_state_for_runtime_gates(
            &state_entity,
            RuntimeGateHandles {
                log_cfg,
                log_cfg_init,
                popup_visible: popup_visible.clone(),
                traffic_active_tx: traffic_active_tx.clone(),
                service_logs_active_tx,
                has_tray,
            },
            cx,
        );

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
            match window::open_main_window(
                &state_entity,
                has_tray,
                &shutdown_flag_main,
                &ui_cmd_tx,
                cx,
            ) {
                Some(win) => Some(win),
                None => {
                    tracing::error!("Failed to open Qzyrium GPUI window; exiting cleanly");
                    cx.quit();
                    return;
                }
            }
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
            tokio_handle.clone(),
            shutdown_flag_main.clone(),
            ui_cmd_tx.clone(),
            ui_cmd_rx,
            main_window_alive.clone(),
            popup_visible,
            traffic_active_tx,
            initial_main_window,
            cx,
        );

        // On macOS, if launched silently before NSStatusItem existed and TrayController::new
        // failed, immediately transition out of Headless and open the main window so the user
        // is never stranded with neither a window nor a menu bar icon.
        #[cfg(target_os = "macos")]
        if hidden && !has_tray {
            let _ = ui_cmd_tx.send(UiWindowCmd::OpenMain(None));
        }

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
        match tokio_rt.block_on(tokio::time::timeout(
            Duration::from_secs(5),
            hooks.shutdown_and_restore_proxy(),
        )) {
            Ok(res) => res,
            Err(_) => {
                warn!("Final cleanup after app exit timed out after 5s");
                Ok(())
            }
        }
    } else {
        Ok(())
    };
    tokio_rt.shutdown_timeout(Duration::from_secs(2));
    file_logger.flush();
    stop_res?;

    Ok(())
}
