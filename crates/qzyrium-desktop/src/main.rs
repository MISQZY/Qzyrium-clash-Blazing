#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod hooks;
mod ipc;
mod logging;
mod monitors;
mod paths;
#[cfg(windows)]
mod shortcuts;
mod tray_popup;
#[cfg(windows)]
mod win_sys;
mod window;

pub(crate) use window::UiWindowCmd;

use crate::hooks::DesktopBridgeHooks;
use crate::logging::LogRuntimeConfig;
use crate::paths::{get_app_data_dir, locate_sidecar_for_channel};
use anyhow::Result;
use gpui::{AppContext, QuitMode, WindowingRequest};
use qzyrium_core::{
    LogMessage, MihomoApiClient, ProfileManager, SettingService, ThemeStore, TrafficSample, VpnMode,
};
#[cfg(windows)]
use qzyrium_desktop::ensure_child_job;
use qzyrium_desktop::{
    elevation::{
        acquire_startup_lock, ensure_elevation_task, notify_running_instance, register_uri_schemes,
        spawn_single_instance_ipc_server,
    },
    DesktopSysProxy, FileLogger, MihomoSupervisor, TrayAction, TrayController,
};
use qzyrium_gpui::format::format_speed_locale;
use qzyrium_gpui::i18n::ActiveI18n;
use qzyrium_gpui::{
    init_gpui, init_gpui_headless, CoreServices, CustomThemePack, DesktopHooks, QzyriumAssets,
    TunnelMode,
};
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tokio::sync::Mutex;
use tracing::{error, info, warn};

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
        let resources = exe.parent().unwrap().join("resources");
        let core = if cfg!(windows) {
            "sidecar/mihomo.exe"
        } else {
            "sidecar/mihomo"
        };
        for file in [
            core,
            "files/country.mmdb",
            "files/geoip.dat",
            "files/geosite.dat",
        ] {
            if !resources
                .join(file)
                .metadata()
                .is_ok_and(|m| m.is_file() && m.len() > 0)
            {
                eprintln!("Missing resource: {file}");
                std::process::exit(1);
            }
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
        tokio_handle.spawn(async move {
            let _guard = startup_guard;
            let running = tokio::task::spawn_blocking(qzyrium_service::installer::is_service_running)
                .await
                .unwrap_or(false);
            if running {
                let _ = tokio::time::timeout(Duration::from_secs(5), async {
                    if qzyrium_service::client::status()
                        .await
                        .is_ok_and(|st| st.core_running)
                    {
                        warn!("Stopping orphaned Qzyrium TUN Service core from previous session");
                        let _ = qzyrium_service::client::stop_core().await;
                    }
                })
                .await;
            }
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

    logging::spawn_log_pipelines(
        &tokio_handle,
        &supervisor,
        &api_client,
        &using_service,
        core_epoch_rx.clone(),
        &file_logger,
        &log_cfg,
        &log_tx,
    );
    monitors::spawn_traffic_ws(&tokio_handle, &api_client, core_epoch_rx, traffic_tx);

    // The Linux tray backend needs a GTK event loop which GPUI does not provide.
    let tray = if cfg!(windows) {
        TrayController::new(&locale).ok()
    } else {
        None
    };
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
            ipc::apply_deep_link(&state_entity, &deep, cx);
        }

        let (ui_cmd_tx, ui_cmd_rx) = tokio::sync::mpsc::unbounded_channel::<UiWindowCmd>();
        #[cfg(windows)]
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
            shutdown_flag_main,
            ui_cmd_tx.clone(),
            ui_cmd_rx,
            main_window_alive.clone(),
            initial_main_window,
            cx,
        );

        monitors::spawn_ui_monitors(
            &state_entity,
            &tokio_handle,
            monitor,
            traffic_rx,
            log_rx,
            core_only_rx,
            &ui_cmd_tx,
            &main_window_alive,
            cx,
        );

        ipc::spawn_ipc_listener(ipc_rx, ui_cmd_tx.clone(), cx);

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
                            cx.update(|cx| window::quit_all_windows(None, cx));
                            return;
                        }
                    }
                }
            })
            .detach();

            // State-diffed tray icon/radio/tooltip/submenus sync every 2s
            cx.spawn(async move |cx| {
                let mut last_proxies_ver: u64 = u64::MAX;
                let mut last_profile_sig: (usize, Option<String>, TunnelMode) =
                    (usize::MAX, None, TunnelMode::Rule);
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

                        let prof_sig = (
                            s.profiles_ui.items.len(),
                            s.profiles_ui.active_id.clone(),
                            s.mode,
                        );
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
                            let primary_group =
                                tray_popup::primary_selector_group(&s.proxies_ui.groups, s.mode)
                                    .map(|g| {
                                        let nodes: Vec<(String, bool)> =
                                            g.all.iter().map(|n| (n.clone(), n == &g.now)).collect();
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
