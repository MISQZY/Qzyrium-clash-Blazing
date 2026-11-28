#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use anyhow::Result;
use gpui::{AppContext, Bounds, WindowBounds, WindowOptions, px, size};
use gpui_component::{Root, TitleBar};
use qzyrium_core::{
    ActiveConfigBuilder, LogMessage, MihomoApiClient, ProfileManager, SettingService,
    TrafficSample,
};
use qzyrium_desktop::{
    DesktopSysProxy, MihomoSupervisor, TrayAction, TrayController, ensure_child_job,
};
use qzyrium_gpui::state::BoxFuture;
use qzyrium_gpui::{
    CoreServices, DesktopHooks, QzyriumAssets, QzyriumRootView, init_gpui,
};
use std::path::PathBuf;
use std::sync::Arc;
use tracing::{error, info};

fn get_app_data_dir() -> PathBuf {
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
    let local = std::env::current_dir()
        .unwrap_or_default()
        .join("resources")
        .join("sidecar")
        .join(bin);
    if local.exists() {
        return local;
    }
    let extra = std::env::current_dir()
        .unwrap_or_default()
        .join("extra")
        .join("sidecar")
        .join(bin);
    if extra.exists() {
        return extra;
    }
    data_dir.join("cores").join(bin)
}

struct DesktopBridgeHooks {
    settings: Arc<SettingService>,
    profiles: Arc<ProfileManager>,
    supervisor: Arc<MihomoSupervisor>,
    run_dir: PathBuf,
    config_path: PathBuf,
}

impl DesktopHooks for DesktopBridgeHooks {
    fn start_core(&self) -> BoxFuture<Result<()>> {
        let settings = self.settings.clone();
        let profiles = self.profiles.clone();
        let supervisor = self.supervisor.clone();
        let run_dir = self.run_dir.clone();
        let config_path = self.config_path.clone();
        Box::pin(async move {
            let s = settings.get_value().await;
            let mixed_port = s["kernel"]["mixedPort"].as_u64().unwrap_or(7895) as u16;
            let controller_port = s["kernel"]["controllerPort"].as_u64().unwrap_or(9095) as u16;
            let secret = s["kernel"]["controllerSecret"]
                .as_str()
                .map(String::from);
            let tun_enable = s["kernel"]["tun"]["enable"].as_bool().unwrap_or(false);
            let sys_proxy_enable = s["sysProxy"]["enable"].as_bool().unwrap_or(false);

            let profile_yaml = profiles
                .get_active_profile_content()
                .await
                .unwrap_or_else(|_| "proxies: []\nrules:\n  - MATCH,DIRECT\n".to_string());
            let builder =
                ActiveConfigBuilder::new(mixed_port, controller_port, secret, tun_enable);
            let rendered = builder.render(&profile_yaml)?;
            tokio::fs::create_dir_all(&run_dir).await?;
            tokio::fs::write(&config_path, rendered).await?;

            supervisor.start(&run_dir, &config_path).await?;
            if sys_proxy_enable {
                let _ = DesktopSysProxy::set_proxy(true, "127.0.0.1", mixed_port);
            }
            Ok(())
        })
    }

    fn stop_core(&self) -> BoxFuture<Result<()>> {
        let supervisor = self.supervisor.clone();
        Box::pin(async move {
            let _ = DesktopSysProxy::set_proxy(false, "127.0.0.1", 0);
            supervisor.stop().await
        })
    }

    fn restart_core(&self) -> BoxFuture<Result<()>> {
        let stop = self.stop_core();
        let start = self.start_core();
        Box::pin(async move {
            let _ = stop.await;
            start.await
        })
    }

    fn set_sys_proxy(&self, enabled: bool) -> BoxFuture<Result<()>> {
        let settings = self.settings.clone();
        Box::pin(async move {
            let s = settings.get_value().await;
            let mixed_port = s["kernel"]["mixedPort"].as_u64().unwrap_or(7895) as u16;
            DesktopSysProxy::set_proxy(enabled, "127.0.0.1", mixed_port)
        })
    }

    fn is_core_running(&self) -> BoxFuture<bool> {
        let supervisor = self.supervisor.clone();
        Box::pin(async move { supervisor.is_running().await })
    }
}

fn main() {
    tracing_subscriber::fmt().with_env_filter("info").init();
    if let Err(e) = run_app() {
        error!("Fatal application error: {:?}", e);
        eprintln!("Fatal application error: {:?}", e);
    }
}

fn run_app() -> Result<()> {
    info!("Starting Qzyrium VPN Native GPUI Host...");

    #[cfg(windows)]
    unsafe {
        use windows::core::w;
        let _ =
            windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(w!("com.qzyrium.vpn"));
    }

    #[cfg(windows)]
    if let Err(e) = ensure_child_job() {
        error!("Windows Job Object initialization warning: {}", e);
    }

    let tokio_rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let tokio_handle = tokio_rt.handle().clone();

    let data_dir = get_app_data_dir();
    let _ = std::fs::create_dir_all(&data_dir);
    let run_dir = data_dir.join("run");
    let _ = std::fs::create_dir_all(&run_dir);
    let config_path = run_dir.join("config.yaml");

    let settings = Arc::new(SettingService::new(&data_dir));
    let profiles = Arc::new(ProfileManager::new(&data_dir));

    let (controller_port, secret, locale, theme_pref) = tokio_rt.block_on(async {
        let s = settings.get_value().await;
        let cp = s["kernel"]["controllerPort"].as_u64().unwrap_or(9095) as u16;
        let sec = s["kernel"]["controllerSecret"].as_str().map(String::from);
        let lang = s["general"]["language"]
            .as_str()
            .unwrap_or("en")
            .to_string();
        let theme = s["general"]["theme"]
            .as_str()
            .unwrap_or("dark")
            .to_string();
        (cp, sec, lang, theme)
    });

    let sidecar_bin = locate_sidecar(&data_dir);
    let supervisor = Arc::new(MihomoSupervisor::with_binary(sidecar_bin));
    let api_client = Arc::new(MihomoApiClient::new(controller_port, secret.clone()));

    let hooks = Arc::new(DesktopBridgeHooks {
        settings: settings.clone(),
        profiles: profiles.clone(),
        supervisor: supervisor.clone(),
        run_dir,
        config_path,
    });

    let services = Arc::new(CoreServices {
        tokio: tokio_handle.clone(),
        data_dir,
        settings,
        profiles,
        api_client,
        hooks,
    });

    let (traffic_tx, mut traffic_rx) = tokio::sync::mpsc::channel::<TrafficSample>(32);
    let (log_tx, mut log_rx) = tokio::sync::mpsc::channel::<LogMessage>(128);
    let (memory_tx, mut memory_rx) = tokio::sync::mpsc::channel::<u64>(16);

    // Background /traffic WebSocket stream
    let secret_t = secret.clone();
    tokio_handle.spawn(async move {
        let mut backoff = std::time::Duration::from_secs(1);
        loop {
            let mut url = format!("ws://127.0.0.1:{}/traffic", controller_port);
            if let Some(ref sec) = secret_t {
                if !sec.is_empty() {
                    url.push_str(&format!("?token={}", urlencoding::encode(sec)));
                }
            }
            if let Ok((mut ws, _)) = tokio_tungstenite::connect_async(&url).await {
                use futures_util::StreamExt;
                backoff = std::time::Duration::from_secs(1);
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
            backoff = (backoff * 2).min(std::time::Duration::from_secs(10));
        }
    });

    // Background /logs WebSocket stream
    let secret_l = secret.clone();
    tokio_handle.spawn(async move {
        let mut backoff = std::time::Duration::from_secs(1);
        loop {
            let mut url = format!("ws://127.0.0.1:{}/logs?level=info", controller_port);
            if let Some(ref sec) = secret_l {
                if !sec.is_empty() {
                    url.push_str(&format!("&token={}", urlencoding::encode(sec)));
                }
            }
            if let Ok((mut ws, _)) = tokio_tungstenite::connect_async(&url).await {
                use futures_util::StreamExt;
                backoff = std::time::Duration::from_secs(1);
                while let Some(Ok(tokio_tungstenite::tungstenite::Message::Text(text))) =
                    ws.next().await
                {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
                        let msg = LogMessage {
                            log_type: v["type"].as_str().unwrap_or("info").to_string(),
                            payload: v["payload"].as_str().unwrap_or("").to_string(),
                            time: chrono::Local::now().format("%H:%M:%S").to_string(),
                        };
                        if log_tx.send(msg).await.is_err() {
                            return;
                        }
                    }
                }
            }
            tokio::time::sleep(backoff).await;
            backoff = (backoff * 2).min(std::time::Duration::from_secs(10));
        }
    });

    // Background /memory WebSocket stream
    let secret_m = secret.clone();
    tokio_handle.spawn(async move {
        let mut backoff = std::time::Duration::from_secs(1);
        loop {
            let mut url = format!("ws://127.0.0.1:{}/memory", controller_port);
            if let Some(ref sec) = secret_m {
                if !sec.is_empty() {
                    url.push_str(&format!("?token={}", urlencoding::encode(sec)));
                }
            }
            if let Ok((mut ws, _)) = tokio_tungstenite::connect_async(&url).await {
                use futures_util::StreamExt;
                backoff = std::time::Duration::from_secs(1);
                while let Some(Ok(tokio_tungstenite::tungstenite::Message::Text(text))) =
                    ws.next().await
                {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
                        if let Some(inuse) = v["inuse"].as_u64() {
                            if memory_tx.send(inuse).await.is_err() {
                                return;
                            }
                        }
                    }
                }
            }
            tokio::time::sleep(backoff).await;
            backoff = (backoff * 2).min(std::time::Duration::from_secs(10));
        }
    });

    let app = gpui_platform::application().with_assets(QzyriumAssets);
    let tray = TrayController::new().ok();
    app.run(move |cx| {
        init_gpui(cx, &locale, &theme_pref, &[]);

        let bounds = Bounds::centered(None, size(px(1160.0), px(760.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(860.0), px(580.0))),
            ..TitleBar::window_options()
        };

        cx.open_window(options, |window, cx| {
            let root_view = cx.new(|cx| QzyriumRootView::new(services.clone(), window, cx));
            let state_entity = root_view.read(cx).state.clone();

            if tray.is_some() {
                window.on_window_should_close(cx, |window, _cx| {
                    window.minimize_window();
                    false
                });
            }

            let st_t = state_entity.clone();
            cx.spawn(async move |cx| {
                while let Some(sample) = traffic_rx.recv().await {
                    let _ = st_t.update(cx, |s, cx| {
                        s.session_upload += sample.up;
                        s.session_download += sample.down;
                        s.traffic = sample;
                        cx.notify();
                    });
                }
            })
            .detach();

            let st_l = state_entity.clone();
            cx.spawn(async move |cx| {
                while let Some(msg) = log_rx.recv().await {
                    let _ = st_l.update(cx, |s, cx| s.push_log(msg, cx));
                }
            })
            .detach();

            let st_m = state_entity.clone();
            cx.spawn(async move |cx| {
                while let Some(inuse) = memory_rx.recv().await {
                    let _ = st_m.update(cx, |s, cx| {
                        s.memory_inuse = inuse;
                        cx.notify();
                    });
                }
            })
            .detach();

            let st_c = state_entity.clone();
            cx.spawn(async move |cx| loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(1500))
                    .await;
                let _ = st_c.update(cx, |s, cx| {
                    if s.core_status == qzyrium_gpui::CoreState::Running {
                        s.fetch_connections(cx);
                    }
                });
            })
            .detach();

            if let Some(tray_ctrl) = tray {
                let st_tray = state_entity;
                let win_handle = window.window_handle();
                cx.spawn(async move |cx| loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(150))
                        .await;
                    while let Some(action) = tray_ctrl.poll_action() {
                        match action {
                            TrayAction::Open => {
                                let _ = win_handle.update(cx, |_, window, _| {
                                    window.activate_window();
                                });
                            }
                            TrayAction::ToggleVpn => {
                                let _ = st_tray.update(cx, |s, cx| s.toggle_kernel(cx));
                            }
                            TrayAction::Quit => {
                                let _ = cx.update(|cx| cx.quit());
                                return;
                            }
                        }
                    }
                })
                .detach();
            }

            cx.new(|cx| Root::new(root_view, window, cx))
        })
        .expect("Failed to open Qzyrium GPUI window");
    });

    Ok(())
}
