use gpui::{
    div, px, size, AppContext as _, Context, IntoElement, ParentElement, Render, Styled,
    TestAppContext, Window,
};
use qzyrium_core::{MihomoApiClient, ProfileManager, SettingService};
use qzyrium_gpui::components::form::icon_select;
use qzyrium_gpui::pages::settings::SettingsPageView;
use qzyrium_gpui::state::{AppState, CoreServices, CoreState, NavTab, NoopDesktopHooks};
use qzyrium_gpui::theme::ActiveQzyriumPalette;
use qzyrium_gpui::{init_gpui_headless, CustomThemePack, ThemeModeKind};
use std::sync::Arc;

fn create_test_services() -> (
    tokio::runtime::Runtime,
    std::path::PathBuf,
    Arc<CoreServices>,
) {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("tokio runtime");
    let sandbox_dir = std::env::temp_dir().join(format!(
        "qzyrium_gpui_settings_test_{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&sandbox_dir).expect("sandbox dir");
    let services = Arc::new(CoreServices {
        app_version: "1.0.0-test".to_string(),
        tokio: rt.handle().clone(),
        data_dir: sandbox_dir.clone(),
        settings: Arc::new(SettingService::new(&sandbox_dir)),
        profiles: Arc::new(ProfileManager::new(&sandbox_dir)),
        api_client: Arc::new(MihomoApiClient::new(0, None)),
        hooks: Arc::new(NoopDesktopHooks),
    });
    (rt, sandbox_dir, services)
}

#[gpui::test]
fn settings_dirty_detection_and_discard_sysproxy_tun_mihomo(cx: &mut TestAppContext) {
    let (_rt, sandbox_dir, services) = create_test_services();
    cx.update(|app| {
        init_gpui_headless(app, "en", "dark", &[]);
    });

    let state = cx.new(|cx| {
        let mut s = AppState::new(services.clone(), cx);
        s.core_status = CoreState::Stopped;
        s.active_tab = NavTab::SysProxy;
        s
    });
    let state_for_win = state.clone();
    let window = cx.add_window(move |window, cx| SettingsPageView::new(state_for_win, window, cx));
    let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
    vcx.simulate_resize(size(px(1100.0), px(760.0)));
    vcx.run_until_parked();

    let view = window.root(&mut vcx).expect("settings root view");

    // 1. SysProxy: starts clean; editing host marks dirty; discard clears; PAC edit in manual mode stays clean.
    assert!(!vcx.read(|cx| view.read(cx).is_sysproxy_dirty(cx)));

    vcx.update(|window, cx| {
        let pac = view.read(cx).sp_pac_input().clone();
        pac.update(cx, |i, cx| {
            i.set_value("function FindProxyForURL() {}", window, cx)
        });
    });
    vcx.run_until_parked();
    // Hidden PAC field must NOT mark manual SysProxy mode dirty.
    assert!(!vcx.read(|cx| view.read(cx).is_sysproxy_dirty(cx)));

    // Switching to PAC mode makes that PAC edit dirty.
    vcx.update(|_, cx| {
        state.update(cx, |s, cx| {
            s.settings["sysProxy"]["mode"] = serde_json::json!("pac");
            cx.notify();
        });
    });
    vcx.run_until_parked();
    assert!(vcx.read(|cx| view.read(cx).is_sysproxy_dirty(cx)));

    // Discard restores clean state.
    vcx.update(|window, cx| {
        view.update(cx, |v, cx| v.discard_unsaved(window, cx));
    });
    vcx.run_until_parked();
    assert!(!vcx.read(|cx| view.read(cx).is_sysproxy_dirty(cx)));

    // Editing SysProxy host marks dirty, discard clears back to default.
    vcx.update(|window, cx| {
        let host = view.read(cx).sp_host_input().clone();
        host.update(cx, |i, cx| i.set_value("127.0.0.2", window, cx));
    });
    vcx.run_until_parked();
    assert!(vcx.read(|cx| view.read(cx).is_sysproxy_dirty(cx)));

    vcx.update(|window, cx| {
        view.update(cx, |v, cx| v.discard_unsaved(window, cx));
    });
    vcx.run_until_parked();
    assert!(!vcx.read(|cx| view.read(cx).is_sysproxy_dirty(cx)));
    assert_eq!(
        vcx.read(|cx| view.read(cx).sp_host_input().read(cx).value().to_string()),
        "127.0.0.1"
    );

    // 2. TUN: switch tab, edit MTU -> dirty, discard -> clean.
    vcx.update(|_, cx| {
        state.update(cx, |s, cx| {
            s.active_tab = NavTab::Tun;
            cx.notify();
        });
    });
    vcx.run_until_parked();
    assert!(!vcx.read(|cx| view.read(cx).is_tun_dirty(cx)));

    vcx.update(|window, cx| {
        let mtu = view.read(cx).tun_mtu_input().clone();
        mtu.update(cx, |i, cx| i.set_value("1500", window, cx));
    });
    vcx.run_until_parked();
    assert!(vcx.read(|cx| view.read(cx).is_tun_dirty(cx)));

    vcx.update(|window, cx| {
        view.update(cx, |v, cx| v.discard_unsaved(window, cx));
    });
    vcx.run_until_parked();
    assert!(!vcx.read(|cx| view.read(cx).is_tun_dirty(cx)));
    assert_eq!(
        vcx.read(|cx| view.read(cx).tun_mtu_input().read(cx).value().to_string()),
        "9000"
    );

    // 3. Mihomo: switch tab, edit mixed_port & sub_timeout -> dirty, discard -> clean.
    vcx.update(|_, cx| {
        state.update(cx, |s, cx| {
            s.active_tab = NavTab::Mihomo;
            cx.notify();
        });
    });
    vcx.run_until_parked();
    assert!(!vcx.read(|cx| view.read(cx).is_mihomo_dirty(cx)));

    vcx.update(|window, cx| {
        let mp = view.read(cx).mixed_port_input().clone();
        let to = view.read(cx).sub_timeout_input().clone();
        mp.update(cx, |i, cx| i.set_value("8895", window, cx));
        to.update(cx, |i, cx| i.set_value("120", window, cx));
    });
    vcx.run_until_parked();
    assert!(vcx.read(|cx| view.read(cx).is_mihomo_dirty(cx)));

    vcx.update(|window, cx| {
        view.update(cx, |v, cx| v.discard_unsaved(window, cx));
    });
    vcx.run_until_parked();
    assert!(!vcx.read(|cx| view.read(cx).is_mihomo_dirty(cx)));
    assert_eq!(
        vcx.read(|cx| view
            .read(cx)
            .mixed_port_input()
            .read(cx)
            .value()
            .to_string()),
        "7895"
    );
    assert_eq!(
        vcx.read(|cx| view
            .read(cx)
            .sub_timeout_input()
            .read(cx)
            .value()
            .to_string()),
        "60"
    );

    let _ = std::fs::remove_dir_all(&sandbox_dir);
}

struct IconSelectHarness {
    selected: String,
    items: Vec<(String, String, Option<&'static str>)>,
}

impl Render for IconSelectHarness {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let view = cx.entity().clone();
        div()
            .size_full()
            .p(px(16.0))
            .bg(p.background)
            .child(icon_select(
                &p,
                "test-icon-select",
                self.selected.clone(),
                self.items.clone(),
                move |next, cx| {
                    view.update(cx, |this, cx| {
                        this.selected = next;
                        cx.notify();
                    });
                },
            ))
    }
}

#[gpui::test]
fn icon_select_renders_builtin_custom_themes_and_unknown_fallback(cx: &mut TestAppContext) {
    let custom_themes = vec![
        CustomThemePack {
            id: "midnight-blue".to_string(),
            name: "Midnight Blue".to_string(),
            mode: ThemeModeKind::Dark,
            colors: Default::default(),
        },
        CustomThemePack {
            id: "warm-paper".to_string(),
            name: "Warm Paper".to_string(),
            mode: ThemeModeKind::Light,
            colors: Default::default(),
        },
    ];

    let items = vec![
        ("dark".to_string(), "Dark".to_string(), Some("moon")),
        ("light".to_string(), "Light".to_string(), Some("sun")),
        ("system".to_string(), "System".to_string(), Some("monitor")),
        (
            "midnight-blue".to_string(),
            "Midnight Blue".to_string(),
            Some("moon"),
        ),
        (
            "warm-paper".to_string(),
            "Warm Paper".to_string(),
            Some("sun"),
        ),
    ];

    // Exercise built-in dark, built-in light, custom dark, custom light, and unknown selection fallback.
    for (active_theme, selected_val) in [
        ("dark", "dark"),
        ("light", "light"),
        ("midnight-blue", "midnight-blue"),
        ("warm-paper", "warm-paper"),
        ("dark", "deleted-custom-theme-id"),
        ("light", "unknown-selection"),
    ] {
        let themes_clone = custom_themes.clone();
        cx.update(|app| {
            init_gpui_headless(app, "en", active_theme, &themes_clone);
        });
        let items_clone = items.clone();
        let selected_owned = selected_val.to_string();
        let window = cx.add_window(move |_window, _cx| IconSelectHarness {
            selected: selected_owned,
            items: items_clone,
        });
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.simulate_resize(size(px(400.0), px(240.0)));
        vcx.run_until_parked();
        let root = window.root(&mut vcx).expect("harness root");
        assert_eq!(vcx.read(|cx| root.read(cx).selected.clone()), selected_val);
    }
}

#[gpui::test]
fn sysproxy_tun_warning_modal_flow(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (_rt, sandbox_dir, services) = create_test_services();
    cx.update(|app| {
        init_gpui_headless(app, "ru", "dark", &[]);
    });

    let state = cx.new(|cx| {
        let mut s = AppState::new(services.clone(), cx);
        s.core_status = CoreState::Stopped;
        s.tun_enabled = false;
        s.sys_proxy_enabled = true;
        s.settings = qzyrium_core::settings::default_app_config_json();
        s.profiles_ui.items.push(qzyrium_core::ProfileItem {
            id: "prof-1".to_string(),
            name: "Test Profile".to_string(),
            profile_type: "local".to_string(),
            ..Default::default()
        });
        s.profiles_ui.active_id = Some("prof-1".to_string());
        s
    });

    let wait_until = |cx: &mut TestAppContext, pred: &dyn Fn(&AppState) -> bool| {
        for _ in 0..600 {
            cx.run_until_parked();
            if cx.read(|app| pred(state.read(app))) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("timed out waiting for AppState condition");
    };

    // 1. Starting in sysproxy mode with active profile opens the warning modal.
    cx.update(|app| {
        state.update(app, |s, cx| s.request_toggle_kernel(cx));
    });
    assert!(cx.read(|app| state.read(app).sysproxy_tun_warning_open));
    assert_eq!(
        cx.read(|app| state.read(app).core_status),
        CoreState::Stopped
    );

    // 2. Continuing with "Don't show again" checked persists hideSysProxyTunWarning and starts core.
    cx.update(|app| {
        state.update(app, |s, cx| {
            s.sysproxy_tun_warning_dont_show = true;
            s.continue_sysproxy_start(cx);
        });
    });
    wait_until(cx, &|s| !s.busy && s.core_status == CoreState::Running);
    assert!(!cx.read(|app| state.read(app).sysproxy_tun_warning_open));
    assert_eq!(
        cx.read(|app| state.read(app).settings["general"]["hideSysProxyTunWarning"].as_bool()),
        Some(true)
    );
    let persisted = _rt.block_on(services.settings.get_value());
    assert_eq!(
        persisted["general"]["hideSysProxyTunWarning"].as_bool(),
        Some(true)
    );

    // 3. Stop core, then starting again skips the modal because hideSysProxyTunWarning is true.
    cx.update(|app| {
        state.update(app, |s, cx| s.toggle_kernel(cx));
    });
    wait_until(cx, &|s| !s.busy && s.core_status == CoreState::Stopped);

    cx.update(|app| {
        state.update(app, |s, cx| s.request_toggle_kernel(cx));
    });
    assert!(!cx.read(|app| state.read(app).sysproxy_tun_warning_open));
    wait_until(cx, &|s| !s.busy && s.core_status == CoreState::Running);

    // 4. Stop core, re-enable warning, verify TUN mode skips the modal.
    cx.update(|app| {
        state.update(app, |s, cx| s.toggle_kernel(cx));
    });
    wait_until(cx, &|s| !s.busy && s.core_status == CoreState::Stopped);

    cx.update(|app| {
        state.update(app, |s, cx| {
            s.settings["general"]["hideSysProxyTunWarning"] = serde_json::json!(false);
            s.tun_enabled = true;
            s.sys_proxy_enabled = false;
            s.can_use_tun = true;
            s.request_toggle_kernel(cx);
        });
    });
    assert!(!cx.read(|app| state.read(app).sysproxy_tun_warning_open));
    wait_until(cx, &|s| !s.busy && s.core_status == CoreState::Running);

    // 5. Stop core, reset to sysproxy mode, and verify switch_to_tun_and_start enables TUN and starts.
    cx.update(|app| {
        state.update(app, |s, cx| s.toggle_kernel(cx));
    });
    wait_until(cx, &|s| !s.busy && s.core_status == CoreState::Stopped);

    cx.update(|app| {
        state.update(app, |s, cx| {
            s.tun_enabled = false;
            s.sys_proxy_enabled = true;
            s.can_use_tun = true;
            s.sysproxy_tun_warning_open = true;
            s.switch_to_tun_and_start(cx);
        });
    });
    wait_until(cx, &|s| !s.busy && s.core_status == CoreState::Running);
    assert!(cx.read(|app| {
        let s = state.read(app);
        !s.sysproxy_tun_warning_open && s.tun_enabled && !s.sys_proxy_enabled
    }));

    let _ = std::fs::remove_dir_all(&sandbox_dir);
}

#[gpui::test]
fn background_source_detection(cx: &mut TestAppContext) {
    let (_rt, sandbox_dir, services) = create_test_services();
    cx.update(|app| {
        init_gpui_headless(app, "en", "dark", &[]);
    });

    let state = cx.new(|cx| AppState::new(services.clone(), cx));
    assert!(!cx.read(|app| state.read(app).has_any_background_source()));

    // Custom background path enables controls.
    cx.update(|app| {
        state.update(app, |s, _| {
            s.custom_background_path = Some(sandbox_dir.join("bg.png"));
        });
    });
    assert!(cx.read(|app| state.read(app).has_any_background_source()));

    // Clearing custom background disables again when profile has no background.
    cx.update(|app| {
        state.update(app, |s, _| {
            s.custom_background_path = None;
            s.profiles_ui.items.push(qzyrium_core::ProfileItem {
                id: "prof-bg".to_string(),
                name: "BG".to_string(),
                profile_type: "remote".to_string(),
                background: Some("   ".to_string()),
                ..Default::default()
            });
            s.profiles_ui.active_id = Some("prof-bg".to_string());
        });
    });
    assert!(!cx.read(|app| state.read(app).has_any_background_source()));

    // Active profile with non-empty background URL enables controls.
    cx.update(|app| {
        state.update(app, |s, _| {
            s.profiles_ui.items[0].background = Some("https://example.com/bg.png".to_string());
        });
    });
    assert!(cx.read(|app| state.read(app).has_any_background_source()));

    let _ = std::fs::remove_dir_all(&sandbox_dir);
}

#[gpui::test]
fn sidebar_collapsed_state_persists_across_restart(cx: &mut TestAppContext) {
    let (rt, sandbox_dir, services) = create_test_services();
    let appearance = cx.update(|app| {
        init_gpui_headless(app, "en", "dark", &[]);
        app.window_appearance()
    });

    let initial_settings = rt.block_on(services.settings.get_value());
    let state = cx.new(|cx| AppState::new(services.clone(), cx));
    cx.update(|app| {
        state.update(app, |s, cx| {
            s.apply_settings_snapshot(&initial_settings, appearance, cx);
            assert!(s.sidebar_open);
            s.toggle_sidebar(cx);
            assert!(!s.sidebar_open);
            assert_eq!(
                s.settings["general"]["sidebarCollapsed"].as_bool(),
                Some(true)
            );
        });
    });

    // Wait for queued settings write to hit disk, then reload from a fresh SettingService.
    rt.block_on(async {
        for _ in 0..150 {
            let v = services.settings.get_value().await;
            if v["general"]["sidebarCollapsed"].as_bool() == Some(true) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    });

    let reloaded_service = SettingService::new(&sandbox_dir);
    let reloaded_settings = rt.block_on(reloaded_service.get_value());
    assert_eq!(
        reloaded_settings["general"]["sidebarCollapsed"].as_bool(),
        Some(true)
    );

    let state2 = cx.new(|cx| AppState::new(services.clone(), cx));
    cx.update(|app| {
        state2.update(app, |s, cx| {
            s.apply_settings_snapshot(&reloaded_settings, appearance, cx);
            assert!(!s.sidebar_open);
            s.toggle_sidebar(cx);
            assert!(s.sidebar_open);
            assert_eq!(
                s.settings["general"]["sidebarCollapsed"].as_bool(),
                Some(false)
            );
        });
    });

    let _ = std::fs::remove_dir_all(&sandbox_dir);
}

#[gpui::test]
fn traffic_chart_history_respects_lite_low_memory_and_suspend(cx: &mut TestAppContext) {
    let (rt, sandbox_dir, services) = create_test_services();
    let appearance = cx.update(|app| {
        init_gpui_headless(app, "ru", "dark", &[]);
        app.window_appearance()
    });

    let initial_settings = rt.block_on(services.settings.get_value());
    let state = cx.new(|cx| AppState::new(services.clone(), cx));
    cx.update(|app| {
        state.update(app, |s, cx| {
            s.apply_settings_snapshot(&initial_settings, appearance, cx);
            assert!(s.traffic_chart_allowed());
            assert!(s.traffic_history.is_empty());

            s.core_status = CoreState::Running;
            let cap = qzyrium_gpui::state::TRAFFIC_HISTORY_CAPACITY;
            for i in 1..=(cap as u64 + 10) {
                s.push_traffic_sample(
                    qzyrium_core::TrafficSample {
                        down: i * 100,
                        up: i * 10,
                    },
                    cx,
                );
            }
            assert_eq!(s.traffic_history.len(), cap);
            assert_eq!(s.traffic_history.front().unwrap().down, 11 * 100);
            assert_eq!(
                s.traffic_history.back().unwrap().down,
                (cap as u64 + 10) * 100
            );

            // Suspending view to tray clears retained history.
            s.set_view_suspended(true, cx);
            assert!(s.traffic_history.is_empty());
            s.push_traffic_sample(qzyrium_core::TrafficSample { down: 500, up: 50 }, cx);
            assert!(s.traffic_history.is_empty());
            s.set_view_suspended(false, cx);

            // Lite mode disables chart and skips/clears history.
            s.push_traffic_sample(
                qzyrium_core::TrafficSample {
                    down: 1024,
                    up: 256,
                },
                cx,
            );
            assert_eq!(s.traffic_history.len(), 1);
            s.lite_dashboard = true;
            assert!(!s.traffic_chart_allowed());
            s.push_traffic_sample(
                qzyrium_core::TrafficSample {
                    down: 2048,
                    up: 512,
                },
                cx,
            );
            assert!(s.traffic_history.is_empty());

            // Low memory mode also disables chart and skips/clears history.
            s.lite_dashboard = false;
            s.push_traffic_sample(
                qzyrium_core::TrafficSample {
                    down: 1024,
                    up: 256,
                },
                cx,
            );
            assert_eq!(s.traffic_history.len(), 1);
            s.settings["general"]["lowMemoryMode"] = serde_json::json!(true);
            assert!(!s.traffic_chart_allowed());
            s.push_traffic_sample(
                qzyrium_core::TrafficSample {
                    down: 4096,
                    up: 512,
                },
                cx,
            );
            assert!(s.traffic_history.is_empty());
        });
    });

    let _ = std::fs::remove_dir_all(&sandbox_dir);
}

struct DashboardHarness {
    state: gpui::Entity<AppState>,
    globe: gpui::Entity<qzyrium_gpui::components::globe::GlobeView>,
}

impl Render for DashboardHarness {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        div()
            .size_full()
            .bg(p.background)
            .child(qzyrium_gpui::pages::dashboard::render_dashboard(
                self.state.clone(),
                self.globe.clone(),
                window,
                cx,
            ))
    }
}

#[gpui::test]
fn dashboard_traffic_chart_renders_across_modes(cx: &mut TestAppContext) {
    let (_rt, sandbox_dir, services) = create_test_services();
    cx.update(|app| {
        init_gpui_headless(app, "ru", "dark", &[]);
    });

    let state = cx.new(|cx| {
        let mut s = AppState::new(services.clone(), cx);
        s.settings = qzyrium_core::settings::default_app_config_json();
        s.core_status = CoreState::Running;
        s
    });
    let state_for_win = state.clone();
    let window = cx.add_window(move |window, cx| {
        let globe = cx.new(|cx| {
            qzyrium_gpui::components::globe::GlobeView::new(state_for_win.clone(), window, cx)
        });
        DashboardHarness {
            state: state_for_win,
            globe,
        }
    });
    let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
    vcx.simulate_resize(size(px(1100.0), px(760.0)));
    vcx.run_until_parked();

    // On-demand tooltip view renders cleanly while idle (empty history).
    let state_for_tip = state.clone();
    let tip_window = cx.add_window(move |_window, cx| {
        qzyrium_gpui::pages::dashboard::TrafficChartTooltipView::new(state_for_tip, cx)
    });
    let mut tip_vcx = gpui::VisualTestContext::from_window(tip_window.into(), cx);
    tip_vcx.simulate_resize(size(px(320.0), px(220.0)));
    tip_vcx.run_until_parked();

    // Push live samples while dashboard and tooltip view are mounted.
    tip_vcx.update(|_, cx| {
        state.update(cx, |s, cx| {
            for i in 1..=20u64 {
                s.push_traffic_sample(
                    qzyrium_core::TrafficSample {
                        down: i * 1024 * 64,
                        up: i * 1024 * 16,
                    },
                    cx,
                );
            }
        });
    });
    tip_vcx.run_until_parked();

    // Lite dashboard mode.
    vcx.update(|_, cx| {
        state.update(cx, |s, cx| {
            s.lite_dashboard = true;
            cx.notify();
        });
    });
    vcx.run_until_parked();

    // Globe twinkle toggle off/on while connected and disconnected.
    vcx.update(|_, cx| {
        state.update(cx, |s, cx| {
            s.lite_dashboard = false;
            s.globe_twinkle = false;
            cx.notify();
        });
    });
    vcx.run_until_parked();

    vcx.update(|_, cx| {
        state.update(cx, |s, cx| {
            s.globe_twinkle = true;
            cx.notify();
        });
    });
    vcx.run_until_parked();

    // Low memory mode.
    vcx.update(|_, cx| {
        state.update(cx, |s, cx| {
            s.lite_dashboard = false;
            s.settings["general"]["lowMemoryMode"] = serde_json::json!(true);
            cx.notify();
        });
    });
    vcx.run_until_parked();

    // Disconnected state disables tooltip trigger and renders empty tooltip guard cleanly.
    vcx.update(|_, cx| {
        state.update(cx, |s, cx| {
            s.core_status = CoreState::Stopped;
            cx.notify();
        });
    });
    vcx.run_until_parked();
    tip_vcx.run_until_parked();

    // Minimum window size (840x620) with subscription usage bar and support button.
    vcx.update(|_, cx| {
        state.update(cx, |s, cx| {
            s.core_status = CoreState::Running;
            s.settings["general"]["lowMemoryMode"] = serde_json::json!(false);
            s.lite_dashboard = false;
            s.profiles_ui.items.push(qzyrium_core::ProfileItem {
                id: "prof-full".to_string(),
                name: "Full Profile".to_string(),
                profile_type: "remote".to_string(),
                extra: Some(qzyrium_core::SubscriptionUserinfo {
                    upload: Some(1024 * 1024 * 500),
                    download: Some(1024 * 1024 * 1024 * 3),
                    total: Some(1024 * 1024 * 1024 * 100),
                    expire: None,
                }),
                support_url: Some("https://example.com/support".to_string()),
                ..Default::default()
            });
            s.profiles_ui.active_id = Some("prof-full".to_string());
            cx.notify();
        });
    });
    vcx.simulate_resize(size(px(840.0), px(620.0)));
    vcx.run_until_parked();

    let _ = std::fs::remove_dir_all(&sandbox_dir);
}

#[gpui::test]
fn modal_outside_click_dismisses_and_inside_click_stays_open(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (_rt, sandbox_dir, services) = create_test_services();
    cx.update(|app| {
        init_gpui_headless(app, "ru", "dark", &[]);
    });

    let state = cx.new(|cx| {
        let mut s = AppState::new(services.clone(), cx);
        s.settings = qzyrium_core::settings::default_app_config_json();
        s.whats_new_open = true;
        s
    });

    let state_for_win = state.clone();
    let window = cx.add_window(move |window, cx| {
        qzyrium_gpui::QzyriumRootView::from_state(state_for_win, window, cx)
    });
    let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
    vcx.simulate_resize(size(px(900.0), px(700.0)));
    vcx.run_until_parked();

    // Clicking inside the centered modal card must keep it open (even after DIALOG_DURATION).
    vcx.simulate_mouse_down(
        gpui::point(px(450.0), px(350.0)),
        gpui::MouseButton::Left,
        gpui::Modifiers::default(),
    );
    vcx.executor()
        .advance_clock(std::time::Duration::from_millis(250));
    vcx.run_until_parked();
    assert!(
        vcx.read(|cx| state.read(cx).whats_new_open),
        "inside click must keep modal open"
    );

    // Clicking outside the modal card (below the 37px titlebar) must dismiss it.
    vcx.simulate_mouse_down(
        gpui::point(px(24.0), px(60.0)),
        gpui::MouseButton::Left,
        gpui::Modifiers::default(),
    );
    vcx.executor()
        .advance_clock(std::time::Duration::from_millis(250));
    vcx.run_until_parked();
    assert!(
        vcx.read(|cx| !state.read(cx).whats_new_open),
        "outside click must dismiss modal"
    );

    // Page modal with sidebar modal_guard must also dismiss on outside click.
    vcx.update(|_window, cx| {
        state.update(cx, |s, cx| {
            s.config_preview_open = true;
            cx.notify();
        });
    });
    vcx.run_until_parked();
    vcx.simulate_mouse_down(
        gpui::point(px(24.0), px(200.0)),
        gpui::MouseButton::Left,
        gpui::Modifiers::default(),
    );
    vcx.executor()
        .advance_clock(std::time::Duration::from_millis(250));
    vcx.run_until_parked();
    assert!(
        vcx.read(|cx| !state.read(cx).config_preview_open),
        "clicking sidebar modal_guard must dismiss page modal"
    );

    let _ = std::fs::remove_dir_all(&sandbox_dir);
}

#[gpui::test]
fn modal_outside_click_dismisses_inside_root_wrapper_after_focus_loss(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (_rt, sandbox_dir, services) = create_test_services();
    cx.update(|app| {
        init_gpui_headless(app, "ru", "dark", &[]);
    });

    let state = cx.new(|cx| {
        let mut s = AppState::new(services.clone(), cx);
        s.settings = qzyrium_core::settings::default_app_config_json();
        s.whats_new_open = true;
        s
    });

    let state_for_win = state.clone();
    let window = cx.add_window(move |window, cx| {
        let view =
            cx.new(|cx| qzyrium_gpui::QzyriumRootView::from_state(state_for_win, window, cx));
        gpui_component::Root::new(view, window, cx)
    });
    let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
    vcx.simulate_resize(size(px(900.0), px(700.0)));
    vcx.run_until_parked();

    // Simulate focus loss / unmounted focused input leaving Root without a focused child.
    vcx.update(|window, cx| {
        window.blur(cx);
        let _ = window.focused(cx);
    });
    vcx.run_until_parked();

    vcx.simulate_mouse_down(
        gpui::point(px(24.0), px(60.0)),
        gpui::MouseButton::Left,
        gpui::Modifiers::default(),
    );
    vcx.executor()
        .advance_clock(std::time::Duration::from_millis(250));
    vcx.run_until_parked();
    assert!(
        vcx.read(|cx| !state.read(cx).whats_new_open),
        "outside click must dismiss modal even inside gpui_component::Root after focus loss"
    );

    let _ = std::fs::remove_dir_all(&sandbox_dir);
}

#[gpui::test]
fn seasonal_theme_priority_and_toggle_in_sandbox(cx: &mut TestAppContext) {
    let (_rt, sandbox_dir, services) = create_test_services();
    cx.update(|app| {
        qzyrium_gpui::init_gpui_headless_with_seasonal(app, "ru", "light", &[], true);
    });

    let state = cx.new(|cx| {
        let mut s = AppState::new(services.clone(), cx);
        s.settings = qzyrium_core::settings::default_app_config_json();
        s.settings["general"]["theme"] = serde_json::json!("light");
        s.active_tab = NavTab::Settings;
        s
    });

    let state_for_win = state.clone();
    let window = cx.add_window(move |window, cx| {
        let view =
            cx.new(|cx| qzyrium_gpui::QzyriumRootView::from_state(state_for_win, window, cx));
        gpui_component::Root::new(view, window, cx)
    });
    let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
    vcx.simulate_resize(size(px(1100.0), px(760.0)));

    // Apply default settings (seasonalThemes = true, theme = "light")
    vcx.update(|window, cx| {
        let snap = state.read(cx).settings.clone();
        assert_eq!(snap["general"]["seasonalThemes"], serde_json::json!(true));
        state.update(cx, |s, cx| {
            s.apply_settings_snapshot(&snap, window.appearance(), cx);
        });
    });
    vcx.run_until_parked();

    let active_today = qzyrium_core::active_seasonal_theme_today();
    if let Some(spec) = active_today {
        vcx.read(|cx| {
            let p = cx.palette();
            assert_eq!(p.id, spec.id);
            assert_eq!(p.seasonal_effect, spec.effect);
        });
    }

    // Disabling seasonalThemes must immediately restore the user's selected Light theme and clear snow effect.
    vcx.update(|window, cx| {
        let mut snap = state.read(cx).settings.clone();
        snap["general"]["seasonalThemes"] = serde_json::json!(false);
        state.update(cx, |s, cx| {
            s.apply_settings_snapshot(&snap, window.appearance(), cx);
        });
    });
    vcx.run_until_parked();

    vcx.read(|cx| {
        let p = cx.palette();
        assert_eq!(p.id, "light");
        assert_eq!(p.mode, ThemeModeKind::Light);
        assert_eq!(p.seasonal_effect, None);
    });

    // Deterministic date verification for Dec 1..Jan 31 regardless of host clock
    let dec1 = qzyrium_gpui::theme::QzyriumPalette::resolve_with_seasonal_on(
        "light",
        gpui::WindowAppearance::Light,
        &[],
        true,
        qzyrium_core::MonthDay::new(12, 1),
    );
    assert_eq!(dec1.id, qzyrium_core::NEW_YEAR_THEME_ID);
    assert_eq!(
        dec1.seasonal_effect,
        Some(qzyrium_core::SeasonalEffect::Snow)
    );

    let jan31 = qzyrium_gpui::theme::QzyriumPalette::resolve_with_seasonal_on(
        "light",
        gpui::WindowAppearance::Light,
        &[],
        true,
        qzyrium_core::MonthDay::new(1, 31),
    );
    assert_eq!(jan31.id, qzyrium_core::NEW_YEAR_THEME_ID);
    assert_eq!(
        jan31.seasonal_effect,
        Some(qzyrium_core::SeasonalEffect::Snow)
    );

    let feb1 = qzyrium_gpui::theme::QzyriumPalette::resolve_with_seasonal_on(
        "light",
        gpui::WindowAppearance::Light,
        &[],
        true,
        qzyrium_core::MonthDay::new(2, 1),
    );
    assert_eq!(feb1.id, "light");
    assert_eq!(feb1.seasonal_effect, None);

    let _ = std::fs::remove_dir_all(&sandbox_dir);
}
