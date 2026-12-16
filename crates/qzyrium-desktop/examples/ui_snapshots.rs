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
        app_version: env!("CARGO_PKG_VERSION").to_string(),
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
    let notes = if std::env::args().any(|arg| arg == "--whats-new") {
        let releases = rt.block_on(qzyrium_core::updater::fetch_whats_new_releases(
            qzyrium_core::AppReleaseTarget::Desktop,
            env!("CARGO_PKG_VERSION"),
        ))?;
        for release in &releases {
            println!(
                "v{}: {} notes, first {:?}, last {:?}",
                release.version,
                release.notes.len(),
                release.notes.first(),
                release.notes.last()
            );
        }
        Some(releases)
    } else {
        None
    };
    let capture_shutdown = std::env::args().any(|arg| arg == "--shutdown");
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
                    focus: capture_shutdown,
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
                            if notes.is_some() {
                                cx.background_executor().timer(Duration::from_secs(3)).await;
                            }
                            let tabs = [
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
                            ];
                            if std::env::args().any(|arg| arg == "--memory") {
                                for tab in tabs.into_iter().cycle().take(3 * tabs.len() + 1) {
                                    cx.update(|_, cx| {
                                        state.update(cx, |s, cx| s.set_tab(tab, cx));
                                    })
                                    .unwrap();
                                    println!("{}", tab.id());
                                    cx.background_executor()
                                        .timer(Duration::from_millis(850))
                                        .await;
                                }
                                cx.update(|_, cx| cx.quit()).unwrap();
                                return;
                            }
                            for tab in tabs {
                                if notes.is_some() {
                                    break;
                                }
                                cx.update(|window, cx| {
                                    state.update(cx, |s, cx| {
                                        s.active_tab = tab;
                                        #[cfg(windows)]
                                        if tab == NavTab::Connections {
                                            s.connections_ui.items =
                                                Arc::new(vec![qzyrium_core::ConnectionItem {
                                                    id: "snapshot-process".into(),
                                                    process: "explorer.exe".into(),
                                                    process_path: PathBuf::from(
                                                        std::env::var_os("SystemRoot").unwrap(),
                                                    )
                                                    .join("explorer.exe")
                                                    .to_string_lossy()
                                                    .into_owned(),
                                                    network: "tcp".into(),
                                                    host: "example.org".into(),
                                                    ..Default::default()
                                                }]);
                                        }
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
                                    if tab == NavTab::Settings {
                                        window.dispatch_event(
                                            gpui::PlatformInput::Scroll(gpui::ScrollEvent {
                                                position: gpui::point(
                                                    px(width * 0.6),
                                                    px(height * 0.5),
                                                ),
                                                delta: gpui::ScrollDelta::Pixels(gpui::point(
                                                    px(0.),
                                                    px(-10000.),
                                                )),
                                                ..Default::default()
                                            }),
                                            cx,
                                        );
                                        window.draw(cx).clear(cx);
                                        window
                                            .render_to_image()
                                            .unwrap()
                                            .save(output.join("settings-bottom.png"))
                                            .unwrap();
                                    }
                                })
                                .unwrap();
                                if tab == NavTab::Dashboard {
                                    use qzyrium_core::{GlobeLocations, GlobePoint, GlobeRoute};
                                    use qzyrium_gpui::CoreState;
                                    let origin = GlobePoint {
                                        lat: 55.75,
                                        lon: 37.62,
                                        label: "Vidnoye, Russian Federation".into(),
                                        country_code: Some("RU".into()),
                                        ..Default::default()
                                    };
                                    let route = GlobeRoute {
                                        id: "demo".into(),
                                        name:
                                            "\u{1f1e9}\u{1f1ea} EU-2 | by \u{1f1f7}\u{1f1fa} RU-1"
                                                .into(),
                                        from: origin.clone(),
                                        to: GlobePoint {
                                            lat: 52.52,
                                            lon: 13.41,
                                            country_code: Some("DE".into()),
                                            ..Default::default()
                                        },
                                        ..Default::default()
                                    };
                                    let previous = cx
                                        .update(|_, cx| {
                                            state.update(cx, |s, cx| {
                                                let previous =
                                                    (s.core_status, s.globe_locations.clone());
                                                s.core_status = CoreState::Running;
                                                s.traffic_accounting.vpn_down = 1048576;
                                                s.connections_ui.download_total = 2097152;
                                                s.globe_locations = Arc::new(GlobeLocations {
                                                    origin: Some(origin),
                                                    routes: vec![route],
                                                    ..Default::default()
                                                });
                                                s.globe_version += 1;
                                                cx.notify();
                                                previous
                                            })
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
                                            .save(output.join("globe-route.png"))
                                            .unwrap();
                                    })
                                    .unwrap();
                                    if width == 1040. && height == 720. {
                                        for (x, y, filename) in [
                                            (810., 622., "traffic-tooltip.png"),
                                            (465., 680., "route-tooltip.png"),
                                            (930., 569., "traffic-help.png"),
                                        ] {
                                            for (x, y) in [(380., 115.), (x - 1., y), (x, y)] {
                                                cx.update(|window, cx| {
                                                    window.dispatch_event(
                                                        gpui::PlatformInput::MouseMove(
                                                            gpui::MouseMoveEvent {
                                                                position: gpui::point(px(x), px(y)),
                                                                pressed_button: None,
                                                                modifiers: Default::default(),
                                                            },
                                                        ),
                                                        cx,
                                                    );
                                                    window.draw(cx).clear(cx);
                                                })
                                                .unwrap();
                                                cx.background_executor()
                                                    .timer(Duration::from_millis(130))
                                                    .await;
                                            }
                                            cx.background_executor()
                                                .timer(Duration::from_millis(1000))
                                                .await;
                                            cx.update(|window, cx| {
                                                window.refresh();
                                                window.draw(cx).clear(cx);
                                                window
                                                    .render_to_image()
                                                    .unwrap()
                                                    .save(output.join(filename))
                                                    .unwrap();
                                            })
                                            .unwrap();
                                        }
                                    }
                                    cx.update(|_, cx| {
                                        state.update(cx, |s, cx| {
                                            s.traffic_accounting.reset();
                                            s.connections_ui.download_total = 0;
                                            (s.core_status, s.globe_locations) = previous;
                                            s.globe_version += 1;
                                            cx.notify();
                                        });
                                    })
                                    .unwrap();
                                    if capture_shutdown {
                                        for (delay, filename) in
                                            [(1200, "shutdown.png"), (1500, "stopped.png")]
                                        {
                                            cx.background_executor()
                                                .timer(Duration::from_millis(delay))
                                                .await;
                                            cx.update(|window, cx| {
                                                window.refresh();
                                                window.draw(cx).clear(cx);
                                                let frame = window.render_to_image().unwrap();
                                                image::imageops::thumbnail(&frame, 832, 576)
                                                    .save(output.join(filename))
                                                    .unwrap();
                                            })
                                            .unwrap();
                                        }
                                    }
                                }
                            }
                            if let Some(releases) = notes {
                                cx.update(|_, cx| {
                                    state.update(cx, |s, cx| {
                                        s.whats_new_releases = releases;
                                        s.whats_new_open = true;
                                        cx.notify();
                                    });
                                })
                                .unwrap();
                                cx.background_executor()
                                    .timer(Duration::from_millis(3000))
                                    .await;
                                cx.update(|window, cx| {
                                    window.refresh();
                                    window.draw(cx).clear(cx);
                                    let frame = window.render_to_image().unwrap();
                                    image::imageops::thumbnail(&frame, 1040, 720)
                                        .save(output.join("whats-new.png"))
                                        .unwrap();
                                })
                                .unwrap();
                                cx.update(|_, cx| {
                                    state.update(cx, |s, cx| {
                                        s.whats_new_open = false;
                                        cx.notify();
                                    });
                                })
                                .unwrap();
                                cx.background_executor().timer(Duration::from_secs(3)).await;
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
