//! Capture the native UI with a temporary, empty data directory and no desktop integration.
use gpui::{px, size, AppContext, Bounds, WindowBounds, WindowOptions};
use gpui_component::{Root, TitleBar};
use qzyrium_core::{MihomoApiClient, ProfileManager, SettingService};
use qzyrium_gpui::{
    init_gpui, AppState, CoreServices, NavTab, NoopDesktopHooks, QzyriumAssets, QzyriumRootView,
};
use std::{path::PathBuf, sync::Arc, time::Duration};

fn main() -> anyhow::Result<()> {
    let output = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .expect("Pass an output directory"),
    );
    std::fs::create_dir_all(&output)?;
    let dir = tempfile::tempdir()?;
    let rt = tokio::runtime::Runtime::new()?;
    let services = Arc::new(CoreServices {
        data_dir: dir.path().to_owned(),
        settings: Arc::new(SettingService::new(dir.path())),
        profiles: Arc::new(ProfileManager::new(dir.path())),
        hooks: Arc::new(NoopDesktopHooks),
        api_client: Arc::new(MihomoApiClient::new(0, None)),
        tokio: rt.handle().clone(),
    });
    let mut settings = rt.block_on(services.settings.get_value());
    let locale = std::env::args().nth(2).unwrap_or_else(|| "ru".into());
    let theme = std::env::args().nth(3).unwrap_or_else(|| "dark".into());
    let width: f32 = std::env::args()
        .nth(4)
        .unwrap_or_else(|| "1040".into())
        .parse()?;
    let height: f32 = std::env::args()
        .nth(5)
        .unwrap_or_else(|| "720".into())
        .parse()?;
    settings["general"]["language"] = locale.clone().into();
    settings["general"]["theme"] = theme.clone().into();
    gpui_platform::application()
        .with_assets(QzyriumAssets)
        .run(move |cx| {
            init_gpui(cx, &locale, &theme, &[]);
            let bounds = Bounds::centered(None, size(px(width), px(height)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    focus: false,
                    ..TitleBar::window_options()
                },
                move |window, cx| {
                    let state = cx.new(|cx| AppState::new(services, cx));
                    state.update(cx, |s, cx| {
                        s.apply_settings_snapshot(&settings, window.appearance(), cx);
                        s.profiles_ui.items.push(qzyrium_core::ProfileItem {
                            id: "snapshot-limit".into(),
                            name: "Atlanta VPN".into(),
                            profile_type: "remote".into(),
                            device_status: Some("limit".into()),
                            support_url: Some("https://example.org/support".into()),
                            ..Default::default()
                        });
                    });
                    let view = cx.new(|cx| QzyriumRootView::from_state(state.clone(), window, cx));
                    window
                        .spawn(cx, async move |cx| {
                            for tab in [
                                NavTab::Dashboard,
                                NavTab::Proxies,
                                NavTab::Profiles,
                                NavTab::Connections,
                                NavTab::Rules,
                                NavTab::Logs,
                                NavTab::Settings,
                                NavTab::SysProxy,
                                NavTab::Tun,
                                NavTab::Mihomo,
                                NavTab::Dns,
                                NavTab::Sniffer,
                                NavTab::Resources,
                            ] {
                                cx.update(|window, cx| {
                                    state.update(cx, |s, cx| {
                                        s.active_tab = tab;
                                        cx.notify();
                                    });
                                    window.refresh();
                                    // Hidden windows may not receive OS paint events between tabs.
                                    window.draw(cx).clear(cx);
                                })
                                .unwrap();
                                cx.background_executor()
                                    .timer(Duration::from_millis(650))
                                    .await;
                                cx.update(|window, cx| {
                                    window.refresh();
                                    window.draw(cx).clear(cx);
                                    window
                                        .render_to_image()
                                        .unwrap()
                                        .save(output.join(format!("{}.png", tab.id())))
                                        .unwrap();
                                })
                                .unwrap();
                            }
                            cx.update(|_, cx| cx.quit()).unwrap();
                        })
                        .detach();
                    cx.new(|cx| Root::new(view, window, cx))
                },
            )
            .unwrap();
        });
    Ok(())
}
