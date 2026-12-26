use gpui::{
    div, point, px, size, AppContext as _, Context, Entity, IntoElement, Modifiers, ParentElement,
    Render, ScrollDelta, ScrollEvent, Styled, TestAppContext, TouchPhase, Window,
};
use qzyrium_core::{
    GlobeLocations, GlobePoint, GlobeRoute, MihomoApiClient, ProfileItem, ProfileManager,
    SettingService, SubscriptionUserinfo,
};
use qzyrium_gpui::pages::profile_config::ProfileConfigPageView;
use qzyrium_gpui::pages::profiles::ProfilesPageView;
use qzyrium_gpui::pages::settings::SettingsPageView;
use qzyrium_gpui::state::{AppState, CoreServices, CoreState, NavTab, NoopDesktopHooks};
use qzyrium_gpui::theme::ActiveQzyriumPalette;
use qzyrium_gpui::{init_gpui_headless, init_gpui_headless_with_seasonal, QzyriumRootView};
use std::sync::Arc;

fn create_sandbox_services() -> (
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
        "qzyrium_gpui_scroll_popover_test_{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&sandbox_dir).expect("sandbox dir");
    let services = Arc::new(CoreServices {
        app_version: "0.5.2-sandbox".to_string(),
        tokio: rt.handle().clone(),
        data_dir: sandbox_dir.clone(),
        settings: Arc::new(SettingService::new(&sandbox_dir)),
        profiles: Arc::new(ProfileManager::new(&sandbox_dir)),
        api_client: Arc::new(MihomoApiClient::new(0, None)),
        hooks: Arc::new(NoopDesktopHooks),
    });
    (rt, sandbox_dir, services)
}

fn sample_profiles() -> Vec<ProfileItem> {
    (1..=4)
        .map(|i| ProfileItem {
            id: format!("prof-{i}"),
            name: format!("Atlanta VPN #{i}"),
            profile_type: "remote".to_string(),
            url: Some(format!("https://example.org/sub/{i}")),
            announce: Some(format!("Announcement #{i}: Welcome to the service! ").repeat(6)),
            device_status: Some("limit".into()),
            support_url: Some("https://example.org/support".into()),
            extra: Some(SubscriptionUserinfo {
                upload: Some(1024 * 1024 * 200),
                download: Some(1024 * 1024 * 1024 * 4),
                total: Some(1024 * 1024 * 1024 * 50),
                expire: Some(1_900_000_000),
            }),
            ..Default::default()
        })
        .collect()
}

struct DashboardHarness {
    state: Entity<AppState>,
    globe: Entity<qzyrium_gpui::components::globe::GlobeView>,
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
fn profiles_three_dots_menu_opens_and_clicks_in_list_and_cards_modes(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (_rt, sandbox_dir, services) = create_sandbox_services();
    cx.update(|app| {
        init_gpui_headless(app, "ru", "dark", &[]);
    });

    for mode in ["list", "cards"] {
        let state = cx.new(|cx| {
            let mut s = AppState::new(services.clone(), cx);
            s.settings = qzyrium_core::settings::default_app_config_json();
            s.profiles_ui.items = sample_profiles();
            s.profiles_ui.active_id = Some("prof-1".into());
            s.profiles_ui.view_mode = mode.into();
            s
        });
        let state_for_win = state.clone();
        let window =
            cx.add_window(move |window, cx| ProfilesPageView::new(state_for_win, window, cx));
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.simulate_resize(size(px(960.0), px(720.0)));
        vcx.run_until_parked();

        // Scan right-to-left over the first card header's right edge so we hit `⋮` first
        // (before the refresh button to its left).
        let xs: Vec<i32> = if mode == "list" {
            (870..=940).rev().step_by(6).collect()
        } else {
            (310..=375).rev().step_by(6).collect()
        };
        let mut dots_pos = None;
        'scan: for y in (90..=160).step_by(6) {
            for &x in &xs {
                vcx.simulate_click(point(px(x as f32), px(y as f32)), Modifiers::none());
                vcx.run_until_parked();
                vcx.executor()
                    .advance_clock(std::time::Duration::from_millis(140));
                vcx.run_until_parked();
                // Click the first popover item ("Настройки профиля") below and left of `⋮`.
                vcx.simulate_click(
                    point(px(x as f32 - 80.0), px(y as f32 + 44.0)),
                    Modifiers::none(),
                );
                vcx.run_until_parked();
                if vcx.read(|cx| {
                    state.read(cx).profiles_ui.info_dialog_id.as_deref() == Some("prof-1")
                }) {
                    dots_pos = Some((x as f32, y as f32));
                    break 'scan;
                }
            }
        }
        let (dx, dy) = dots_pos.unwrap_or_else(|| {
            panic!("Profile three-dots menu must open and allow clicking items in '{mode}' mode")
        });

        // Close info dialog, then verify clicking `⋮` twice toggles the menu closed so a
        // subsequent click in the menu area does NOT re-open Profile Settings.
        vcx.update(|_, cx| {
            state.update(cx, |s, cx| {
                s.profiles_ui.info_dialog_id = None;
                cx.notify();
            });
        });
        vcx.run_until_parked();

        vcx.simulate_click(point(px(dx), px(dy)), Modifiers::none());
        vcx.run_until_parked();
        vcx.simulate_click(point(px(dx), px(dy)), Modifiers::none());
        vcx.run_until_parked();
        vcx.simulate_click(point(px(dx - 80.0), px(dy + 44.0)), Modifiers::none());
        vcx.run_until_parked();
        assert!(
            vcx.read(|cx| state.read(cx).profiles_ui.info_dialog_id.is_none()),
            "Clicking three-dots button a second time must close the menu in '{mode}' mode"
        );
    }

    let _ = std::fs::remove_dir_all(&sandbox_dir);
}

#[gpui::test]
fn subpages_do_not_share_scroll_handles_and_dashboard_scrollables_render(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (_rt, sandbox_dir, services) = create_sandbox_services();
    cx.update(|app| {
        init_gpui_headless(app, "ru", "dark", &[]);
    });

    // 1. Settings subpages (Mihomo -> SysProxy -> Tun): scrolling Mihomo must not hide SysProxy header.
    {
        let state = cx.new(|cx| {
            let mut s = AppState::new(services.clone(), cx);
            s.settings = qzyrium_core::settings::default_app_config_json();
            s.active_tab = NavTab::Mihomo;
            s
        });
        let st2 = state.clone();
        let window = cx.add_window(move |window, cx| SettingsPageView::new(st2, window, cx));
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.simulate_resize(size(px(960.0), px(460.0)));
        vcx.run_until_parked();
        for _ in 0..8 {
            vcx.simulate_event(ScrollEvent {
                position: point(px(480.0), px(280.0)),
                delta: ScrollDelta::Pixels(point(px(0.0), px(-200.0))),
                modifiers: Modifiers::none(),
                touch_phase: TouchPhase::Moved,
                ..Default::default()
            });
            vcx.run_until_parked();
        }
        vcx.update(|_, cx| {
            state.update(cx, |s, cx| {
                s.active_tab = NavTab::SysProxy;
                cx.notify();
            });
        });
        vcx.run_until_parked();
        let mut back_clicked = false;
        'back_scan: for y in (20..=70).step_by(8) {
            for x in (760..=940).step_by(12) {
                vcx.simulate_click(point(px(x as f32), px(y as f32)), Modifiers::none());
                vcx.run_until_parked();
                if vcx.read(|cx| state.read(cx).active_tab == NavTab::Settings) {
                    back_clicked = true;
                    break 'back_scan;
                }
            }
        }
        assert!(
            back_clicked,
            "SysProxy top Back button must remain visible at top after scrolling Mihomo"
        );
    }

    // 2. ProfileConfig subpages (Dns -> Sniffer -> Resources): scrolling DNS must not scroll Sniffer.
    {
        let state = cx.new(|cx| {
            let mut s = AppState::new(services.clone(), cx);
            s.settings = qzyrium_core::settings::default_app_config_json();
            s.settings["dns"]["override"] = serde_json::json!(true);
            s.active_tab = NavTab::Dns;
            s
        });
        let st2 = state.clone();
        let window = cx.add_window(move |window, cx| ProfileConfigPageView::new(st2, window, cx));
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.simulate_resize(size(px(960.0), px(460.0)));
        vcx.run_until_parked();
        for _ in 0..8 {
            vcx.simulate_event(ScrollEvent {
                position: point(px(480.0), px(280.0)),
                delta: ScrollDelta::Pixels(point(px(0.0), px(-200.0))),
                modifiers: Modifiers::none(),
                touch_phase: TouchPhase::Moved,
                ..Default::default()
            });
            vcx.run_until_parked();
        }
        vcx.update(|_, cx| {
            state.update(cx, |s, cx| {
                s.active_tab = NavTab::Sniffer;
                cx.notify();
            });
        });
        vcx.run_until_parked();
        let mut back_clicked = false;
        'pc_scan: for y in (20..=70).step_by(8) {
            for x in (760..=940).step_by(12) {
                vcx.simulate_click(point(px(x as f32), px(y as f32)), Modifiers::none());
                vcx.run_until_parked();
                if vcx.read(|cx| state.read(cx).active_tab == NavTab::Settings) {
                    back_clicked = true;
                    break 'pc_scan;
                }
            }
        }
        assert!(
            back_clicked,
            "Sniffer top Back button must remain visible at top after scrolling DNS"
        );
    }

    // 3. Dashboard announce box & control panel scroll cleanly across Globe & Lite modes and compact viewports.
    {
        let state = cx.new(|cx| {
            let mut s = AppState::new(services.clone(), cx);
            s.settings = qzyrium_core::settings::default_app_config_json();
            s.core_status = CoreState::Running;
            s.profiles_ui.items = vec![ProfileItem {
                id: "p1".into(),
                name: "Test Profile".into(),
                profile_type: "remote".into(),
                announce: Some("Important notice line. ".repeat(18)),
                support_url: Some("https://example.org/support".into()),
                extra: Some(SubscriptionUserinfo {
                    upload: Some(1024 * 1024 * 100),
                    download: Some(1024 * 1024 * 1024 * 2),
                    total: Some(1024 * 1024 * 1024 * 50),
                    expire: Some(1_900_000_000),
                }),
                ..Default::default()
            }];
            s.profiles_ui.active_id = Some("p1".into());
            let origin = GlobePoint {
                lat: 55.75,
                lon: 37.62,
                label: "Moscow".into(),
                country_code: Some("RU".into()),
                ..Default::default()
            };
            s.globe_locations = Arc::new(GlobeLocations {
                origin: Some(origin.clone()),
                routes: vec![GlobeRoute {
                    id: "r1".into(),
                    name: "EU-1".into(),
                    from: origin,
                    to: GlobePoint {
                        lat: 52.52,
                        lon: 13.41,
                        country_code: Some("DE".into()),
                        ..Default::default()
                    },
                    ..Default::default()
                }],
                ..Default::default()
            });
            s
        });
        let st2 = state.clone();
        let window = cx.add_window(move |window, cx| {
            let globe = cx
                .new(|cx| qzyrium_gpui::components::globe::GlobeView::new(st2.clone(), window, cx));
            DashboardHarness { state: st2, globe }
        });
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        for (lite, w, h) in [
            (false, 1160.0, 760.0),
            (false, 840.0, 560.0),
            (true, 900.0, 620.0),
        ] {
            vcx.update(|_, cx| {
                state.update(cx, |s, cx| {
                    s.lite_dashboard = lite;
                    cx.notify();
                });
            });
            vcx.simulate_resize(size(px(w), px(h)));
            vcx.run_until_parked();
            vcx.simulate_event(ScrollEvent {
                position: point(px(w - 140.0), px(h * 0.5)),
                delta: ScrollDelta::Pixels(point(px(0.0), px(-120.0))),
                modifiers: Modifiers::none(),
                touch_phase: TouchPhase::Moved,
                ..Default::default()
            });
            vcx.run_until_parked();
        }
    }

    let _ = std::fs::remove_dir_all(&sandbox_dir);
}

#[gpui::test]
fn two_profile_list_second_card_menu_opens_upward_at_min_height(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (_rt, sandbox_dir, services) = create_sandbox_services();
    cx.update(|app| {
        init_gpui_headless(app, "ru", "dark", &[]);
    });

    let state = cx.new(|cx| {
        let mut s = AppState::new(services.clone(), cx);
        s.settings = qzyrium_core::settings::default_app_config_json();
        s.profiles_ui.items = sample_profiles().into_iter().take(2).collect();
        s.profiles_ui.active_id = Some("prof-1".into());
        s.active_tab = NavTab::Profiles;
        s.profiles_ui.view_mode = "list".into();
        s
    });
    let st_win = state.clone();
    let window = cx.add_window(move |window, cx| QzyriumRootView::from_state(st_win, window, cx));
    let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
    vcx.simulate_resize(size(px(840.0), px(620.0)));
    vcx.run_until_parked();

    // Locate prof-2's `⋮` button in the lower half of the 840x620 viewport and verify
    // the menu opens UPWARD so the bottom item ("Удалить") is clickable inside the viewport.
    let mut del_clicked = false;
    'scan: for y in (360..=560).step_by(8) {
        for x in (740..=824).rev().step_by(6) {
            vcx.simulate_click(point(px(x as f32), px(y as f32)), Modifiers::none());
            vcx.run_until_parked();
            vcx.executor()
                .advance_clock(std::time::Duration::from_millis(140));
            vcx.run_until_parked();
            // "Удалить" is the bottom item of the upward-opening menu (11..41px above the button's top edge).
            vcx.simulate_click(
                point(px(x as f32 - 80.0), px(y as f32 - 24.0)),
                Modifiers::none(),
            );
            vcx.run_until_parked();
            if vcx.read(|cx| {
                state.read(cx).profiles_ui.delete_confirm_id.as_deref() == Some("prof-2")
            }) {
                del_clicked = true;
                break 'scan;
            }
            vcx.update(|_, cx| {
                state.update(cx, |s, cx| {
                    s.profiles_ui.info_dialog_id = None;
                    s.profiles_ui.qr_dialog_id = None;
                    s.profiles_ui.editor_dialog_id = None;
                    s.profiles_ui.diff_dialog_id = None;
                    cx.notify();
                });
            });
            vcx.run_until_parked();
        }
    }
    assert!(
        del_clicked,
        "Second profile's overflow menu in a 2-profile list must open upward at 840x620 so 'Удалить' is reachable"
    );

    let _ = std::fs::remove_dir_all(&sandbox_dir);
}

#[gpui::test]
fn seasonal_greeting_yields_to_clipboard_and_dismisses_cleanly(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (_rt, sandbox_dir, services) = create_sandbox_services();
    cx.update(|app| {
        init_gpui_headless_with_seasonal(app, "ru", "dark", &[], true);
    });

    let state = cx.new(|cx| {
        let mut s = AppState::new(services.clone(), cx);
        s.settings = qzyrium_core::settings::default_app_config_json();
        s.active_tab = NavTab::Profiles;
        s.profiles_ui.items = sample_profiles().into_iter().take(1).collect();
        s
    });
    let st_win = state.clone();
    let window = cx.add_window(move |window, cx| QzyriumRootView::from_state(st_win, window, cx));
    let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
    vcx.simulate_resize(size(px(1160.0), px(760.0)));
    vcx.run_until_parked();
    vcx.executor()
        .advance_clock(std::time::Duration::from_millis(250));
    vcx.run_until_parked();

    // When SmartClipboardBanner is active, seasonal greeting hides so they never overlap;
    // clicking the dismiss X area must not record a seasonal greeting dismissal.
    vcx.update(|_, cx| {
        state.update(cx, |s, cx| {
            s.clipboard_url = Some("https://example.org/sub/abc".into());
            cx.notify();
        });
    });
    vcx.run_until_parked();
    vcx.simulate_click(point(px(1126.0), px(684.0)), Modifiers::none());
    vcx.run_until_parked();
    assert!(
        vcx.read(|cx| state.read(cx).dismissed_seasonal_greetings.is_empty()),
        "Seasonal greeting must yield while SmartClipboardBanner is visible"
    );

    // Clear clipboard banner, then click the seasonal greeting's dismiss X button.
    vcx.update(|_, cx| {
        state.update(cx, |s, cx| {
            s.clipboard_url = None;
            cx.notify();
        });
    });
    vcx.run_until_parked();
    vcx.executor()
        .advance_clock(std::time::Duration::from_millis(250));
    vcx.run_until_parked();

    let mut dismissed = false;
    'x_scan: for y in (655..=705).step_by(6) {
        for x in (1105..=1142).step_by(6) {
            vcx.simulate_click(point(px(x as f32), px(y as f32)), Modifiers::none());
            vcx.run_until_parked();
            if vcx.read(|cx| !state.read(cx).dismissed_seasonal_greetings.is_empty()) {
                dismissed = true;
                break 'x_scan;
            }
        }
    }
    assert!(
        dismissed,
        "Seasonal greeting dismiss X button must remain clickable with occlude() and mouse-down stop_propagation()"
    );

    let _ = std::fs::remove_dir_all(&sandbox_dir);
}
