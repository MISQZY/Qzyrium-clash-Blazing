#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use anyhow::Result;
use qzyrium_core::{MihomoApiClient, ProfileManager, SettingService};
use qzyrium_desktop::{
    background_tasks::spawn_background_streams, ensure_child_job, events::AppEvent,
    ipc_dispatcher::{IpcDispatcher, IpcRequest}, protocol::handle_qzyrium_request,
    MihomoSupervisor,
};
use std::path::PathBuf;
use std::sync::atomic::AtomicU64;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::WindowBuilder;
use tracing::{error, info};
use wry::{WebContext, WebViewBuilder};

#[cfg(windows)]
use wry::WebViewBuilderExtWindows;

fn get_app_data_dir() -> PathBuf {
    #[cfg(windows)]
    if let Ok(roaming) = std::env::var("APPDATA") {
        let p = PathBuf::from(roaming).join("Qzyrium-clash");
        return p;
    }
    dirs_fallback()
}

fn dirs_fallback() -> PathBuf {
    std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("artifacts")
        .join("data")
}

fn locate_sidecar(data_dir: &std::path::Path) -> PathBuf {
    let local = std::env::current_dir()
        .unwrap_or_default()
        .join("resources")
        .join("sidecar")
        .join(if cfg!(windows) { "mihomo.exe" } else { "mihomo" });
    if local.exists() {
        return local;
    }

    let extra = std::env::current_dir()
        .unwrap_or_default()
        .join("extra")
        .join("sidecar")
        .join(if cfg!(windows) { "mihomo.exe" } else { "mihomo" });
    if extra.exists() {
        return extra;
    }

    let installed = data_dir
        .join("cores")
        .join(if cfg!(windows) { "mihomo.exe" } else { "mihomo" });
    if installed.exists() {
        return installed;
    }

    local
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter("info")
        .init();

    if let Err(e) = run_app() {
        error!("Fatal application error: {:?}", e);
        eprintln!("Fatal application error: {:?}", e);
    }
}

fn run_app() -> Result<()> {
    info!("Starting Qzyrium VPN Native Host (Rust + Wry Native Architecture)...");

    // 1. Group processes under AppUserModelID and enforce Windows Job Object
    #[cfg(windows)]
    unsafe {
        use windows::core::w;
        let _ = windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(w!("com.qzyrium.vpn"));
    }

    #[cfg(windows)]
    if let Err(e) = ensure_child_job() {
        error!("Windows Job Object initialization warning: {}", e);
    }

    // 2. Setup Tokio Runtime on dedicated threadpool for async core
    let tokio_rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let _tokio_guard = tokio_rt.enter();

    let data_dir = get_app_data_dir();
    let _ = std::fs::create_dir_all(&data_dir);
    let run_dir = data_dir.join("run");
    let _ = std::fs::create_dir_all(&run_dir);

    let settings = Arc::new(SettingService::new(&data_dir));
    let profiles = Arc::new(ProfileManager::new(&data_dir));

    let (_mixed_port, controller_port, secret) = tokio_rt.block_on(async {
        let s = settings.get_value().await;
        let mp = s["kernel"]["mixedPort"].as_u64().unwrap_or(7895) as u16;
        let cp = s["kernel"]["controllerPort"].as_u64().unwrap_or(9095) as u16;
        let sec = s["kernel"]["controllerSecret"].as_str().map(String::from);
        (mp, cp, sec)
    });

    let sidecar_bin = locate_sidecar(&data_dir);
    let supervisor = Arc::new(MihomoSupervisor::with_binary(sidecar_bin));
    let api_client = Arc::new(MihomoApiClient::new(controller_port, secret));
    let session_start = Arc::new(AtomicU64::new(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64,
    ));

    // 3. Create Tao Event Loop with AppEvent
    let event_loop = EventLoopBuilder::<AppEvent>::with_user_event().build();
    let event_proxy = event_loop.create_proxy();

    let window = WindowBuilder::new()
        .with_title("Qzyrium-clash")
        .with_inner_size(LogicalSize::new(1060.0, 720.0))
        .with_min_inner_size(LogicalSize::new(800.0, 560.0))
        .with_decorations(false)
        .with_resizable(true)
        .build(&event_loop)?;

    // 4. Create IPC Dispatcher
    let dispatcher = Arc::new(IpcDispatcher::new(
        settings.clone(),
        profiles.clone(),
        supervisor.clone(),
        api_client.clone(),
        event_proxy.clone(),
        data_dir.clone(),
        session_start.clone(),
    ));

    // 5. Spawn background tasks (traffic & logs streaming)
    spawn_background_streams(api_client.clone(), event_proxy.clone());

    // 6. Build Wry WebView with dedicated WebContext & browser grouping
    let dispatcher_clone = dispatcher.clone();
    let tokio_handle = tokio_rt.handle().clone();

    let webview_data_dir = data_dir.join("webview_data");
    let mut web_context = WebContext::new(Some(webview_data_dir));

    let mut builder = WebViewBuilder::new_with_web_context(&mut web_context)
        .with_custom_protocol("qzyrium".to_string(), handle_qzyrium_request)
        .with_initialization_script(qzyrium_ui::PRELOAD_SCRIPT);

    #[cfg(windows)]
    {
        builder = builder.with_additional_browser_args(
            "--app-name=Qzyrium-clash --title=Qzyrium-clash --disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection"
        );
    }

    let webview = builder
        .with_ipc_handler(move |req| {
            let body = req.body().to_string();
            let d = dispatcher_clone.clone();
            tokio_handle.spawn(async move {
                match serde_json::from_str::<IpcRequest>(&body) {
                    Ok(parsed) => {
                        d.dispatch(parsed).await;
                    }
                    Err(e) => {
                        error!("Failed to parse IPC message '{}': {}", body, e);
                    }
                }
            });
        })
        .with_url("qzyrium://localhost/index.html")
        .build(&window)?;

    info!("Native Wry WebView initialized successfully.");

    // 7. Run Tao Main Event Loop
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::UserEvent(app_event) => match app_event {
                AppEvent::EvaluateScript(script) => {
                    let _ = webview.evaluate_script(&script);
                }
                AppEvent::DragWindow => {
                    let _ = window.drag_window();
                }
                AppEvent::Minimize => {
                    window.set_minimized(true);
                }
                AppEvent::Maximize => {
                    window.set_maximized(!window.is_maximized());
                }
                AppEvent::Close => {
                    *control_flow = ControlFlow::Exit;
                }
                AppEvent::Quit => {
                    *control_flow = ControlFlow::Exit;
                }
            },
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                *control_flow = ControlFlow::Exit;
            }
            _ => (),
        }
    });
}
