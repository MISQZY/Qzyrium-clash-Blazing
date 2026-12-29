use gpui::{
    point, px, size, AppContext as _, Modifiers, ScrollDelta, ScrollEvent, TestAppContext,
    TouchPhase,
};
use qzyrium_core::{ConnectionItem, MihomoApiClient, ProfileManager, ProxyGroup, SettingService};
use qzyrium_gpui::pages::connections::ConnectionsPageView;
use qzyrium_gpui::pages::settings::SettingsPageView;
use qzyrium_gpui::state::{
    AppState, ConnectionSortMode, CoreServices, CoreState, NavTab, NoopDesktopHooks,
    QuickRuleTarget,
};
use qzyrium_gpui::{init_gpui_headless, CustomThemePack, ThemeModeKind};
use std::sync::Arc;

#[allow(clippy::too_many_arguments)]
fn make_conn(
    id: &str,
    process: &str,
    process_path: &str,
    host: &str,
    network: &str,
    download: u64,
    upload: u64,
    rule: &str,
    chains: &[&str],
) -> ConnectionItem {
    ConnectionItem {
        id: id.to_string(),
        host: host.to_string(),
        network: network.to_string(),
        upload,
        download,
        destination: format!("{host}:443"),
        rule: rule.to_string(),
        chains: chains.iter().map(|s| s.to_string()).collect(),
        rule_payload: "example.com".to_string(),
        start: "2026-12-18T17:30:00Z".to_string(),
        conn_type: "HTTP".to_string(),
        sniff_host: host.to_string(),
        destination_ip: "142.250.74.78".to_string(),
        destination_port: "443".to_string(),
        remote_destination: "142.250.74.78".to_string(),
        destination_ip_asn: "AS15169".to_string(),
        destination_geoip: vec!["US".to_string()],
        source_ip: "127.0.0.1".to_string(),
        source_port: "54321".to_string(),
        inbound_ip: "127.0.0.1".to_string(),
        inbound_port: "7890".to_string(),
        inbound_name: "mixed-in".to_string(),
        inbound_user: String::new(),
        process: process.to_string(),
        process_path: process_path.to_string(),
        dns_mode: "fake-ip".to_string(),
    }
}

fn sample_connections() -> Vec<ConnectionItem> {
    vec![
        make_conn(
            "c1",
            "agy.exe",
            r"C:\Users\Test\AppData\Local\agy\bin\agy.exe",
            "generativelanguage.googleapis.com",
            "tcp",
            162_918,
            1_887_436,
            "RULE-SET(ai)",
            &["🇩🇪 Germany #1", "PROXY"],
        ),
        make_conn(
            "c2",
            "agy.exe",
            r"C:\Users\Test\AppData\Local\agy\bin\agy.exe",
            "very-long-subdomain-name.cloudcode-pa.googleapis.com",
            "tcp",
            52_400,
            12_300,
            "RULE-SET(ai)",
            &["🇳🇱 Netherlands #2", "PROXY"],
        ),
        make_conn(
            "c3",
            "chrome.exe",
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            "www.youtube.com",
            "udp",
            12_450_000,
            450_000,
            "RULE-SET(youtube)",
            &["🇫🇮 Finland #1", "PROXY"],
        ),
        make_conn(
            "c4",
            "chrome.exe",
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            "github.com",
            "tcp",
            320_000,
            95_000,
            "MATCH",
            &["DIRECT"],
        ),
        make_conn(
            "c5",
            "Discord.exe",
            r"C:\Users\Test\AppData\Local\Discord\app-1.0.9168\Discord.exe",
            "gateway.discord.gg",
            "udp",
            215_449,
            62_976,
            "DOMAIN-SUFFIX",
            &["🇩🇪 Germany #1", "PROXY"],
        ),
        make_conn(
            "c6",
            "Telegram.exe",
            r"C:\Users\Test\AppData\Roaming\Telegram Desktop\Telegram.exe",
            "149.154.167.91",
            "tcp",
            980_000,
            140_000,
            "IP-CIDR",
            &["🇳🇱 Netherlands #2", "PROXY"],
        ),
        make_conn(
            "c7",
            "svchost.exe",
            r"C:\Windows\System32\svchost.exe",
            "settings-win.data.microsoft.com",
            "tcp",
            4_096,
            2_048,
            "DIRECT",
            &["DIRECT"],
        ),
    ]
}

fn sample_proxy_groups() -> Vec<ProxyGroup> {
    (1..=14)
        .map(|i| ProxyGroup {
            name: format!("Proxy Group #{i}"),
            group_type: "Selector".to_string(),
            now: format!("Node #{i}"),
            all: vec![format!("Node #{i}"), "DIRECT".to_string()],
            hidden: false,
            icon: None,
            fixed: None,
        })
        .collect()
}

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
    let data_dir = std::env::temp_dir().join(format!("qzyrium-sandbox-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&data_dir).expect("create sandbox dir");

    let services = Arc::new(CoreServices {
        app_version: "0.2.3-sandbox".to_string(),
        tokio: rt.handle().clone(),
        data_dir: data_dir.clone(),
        settings: Arc::new(SettingService::new(&data_dir)),
        profiles: Arc::new(ProfileManager::new(&data_dir)),
        api_client: Arc::new(MihomoApiClient::new(0, None)),
        hooks: Arc::new(NoopDesktopHooks),
    });
    (rt, data_dir, services)
}

fn sweep_mouse_vertical(
    cx: &mut gpui::VisualTestContext,
    xs: &[f32],
    y_start: f32,
    y_end: f32,
    y_step: f32,
) {
    let mut y = y_start;
    while y <= y_end {
        for &x in xs {
            cx.simulate_mouse_move(point(px(x), px(y)), None, Modifiers::none());
            cx.run_until_parked();
        }
        y += y_step;
    }
    // Move mouse away to exercise hover-exit transitions too.
    cx.simulate_mouse_move(point(px(10.0), px(10.0)), None, Modifiers::none());
    cx.run_until_parked();
}

#[gpui::test]
fn connections_full_sandbox_interaction_no_crash(cx: &mut TestAppContext) {
    let (_rt, sandbox_dir, services) = create_sandbox_services();

    cx.update(|app| {
        init_gpui_headless(app, "ru", "dark", &[]);
    });

    let state_holder: Arc<std::sync::Mutex<Option<gpui::Entity<AppState>>>> =
        Arc::new(std::sync::Mutex::new(None));
    let state_holder_init = state_holder.clone();

    let window = cx.add_window(move |window, cx| {
        let state = cx.new(|cx| {
            let mut s = AppState::new(services.clone(), cx);
            s.connections_ui.items = Arc::new(sample_connections());
            s.proxies_ui.groups = Arc::new(sample_proxy_groups());
            s
        });
        *state_holder_init.lock().unwrap() = Some(state.clone());
        ConnectionsPageView::new(state, window, cx)
    });

    let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
    vcx.simulate_resize(size(px(1200.0), px(800.0)));
    vcx.run_until_parked();

    let state = state_holder
        .lock()
        .unwrap()
        .clone()
        .expect("state initialized");

    // 1. Level-1 Process Group Cards: rapid hover sweep across cards, traffic, '+' and 'x' areas.
    // This specifically stress-tests the hover-action show/hide cycle that previously panicked
    // with `must call prepaint before paint`.
    sweep_mouse_vertical(
        &mut vcx,
        &[300.0, 980.0, 1080.0, 1110.0, 1140.0],
        170.0,
        560.0,
        28.0,
    );

    // 1b. Find the first process card row by hovering & scanning across the right-side action
    //     area, resetting selected_process if a probe click hits the card body outside '+'.
    let mut opened_qr = false;
    let mut card_y = 0.0_f32;
    'proc_qr_scan: for y in (130..=260).step_by(12) {
        vcx.simulate_mouse_move(point(px(500.0), px(y as f32)), None, Modifiers::none());
        vcx.run_until_parked();
        for _ in 0..20 {
            vcx.background_executor
                .advance_clock(std::time::Duration::from_millis(16));
            let _ = vcx.refresh();
            vcx.run_until_parked();
        }
        for x in (1050..=1160).step_by(8) {
            vcx.simulate_mouse_move(point(px(x as f32), px(y as f32)), None, Modifiers::none());
            vcx.run_until_parked();
            vcx.simulate_click(point(px(x as f32), px(y as f32)), Modifiers::none());
            vcx.run_until_parked();
            let has_qr = vcx.read(|cx| state.read(cx).connections_ui.quick_rule_target.is_some());
            let drilled = vcx.read(|cx| state.read(cx).connections_ui.selected_process.is_some());
            if has_qr {
                assert!(
                    !drilled,
                    "Clicking '+' on a process card must NOT also drill into the process"
                );
                eprintln!("[sandbox] Process card '+' clicked cleanly at ({x}, {y})");
                card_y = y as f32;
                opened_qr = true;
                break 'proc_qr_scan;
            }
            if drilled {
                // Probe hit the card body instead of '+'; return to Level 1 and keep scanning.
                vcx.update(|_, cx| {
                    state.update(cx, |s, cx| {
                        s.connections_ui.selected_process = None;
                        cx.notify();
                    });
                });
                vcx.run_until_parked();
                vcx.simulate_mouse_move(point(px(500.0), px(y as f32)), None, Modifiers::none());
                vcx.run_until_parked();
                for _ in 0..20 {
                    vcx.background_executor
                        .advance_clock(std::time::Duration::from_millis(16));
                    let _ = vcx.refresh();
                    vcx.run_until_parked();
                }
            }
        }
    }
    assert!(
        opened_qr,
        "Expected clicking '+' on hovered process card to open Quick Rule modal"
    );
    vcx.update(|_, cx| {
        state.update(cx, |s, cx| {
            s.connections_ui.quick_rule_target = None;
            cx.notify();
        });
    });
    vcx.run_until_parked();

    // 1c. Click the body of that process card to drill down into it.
    vcx.simulate_click(point(px(300.0), px(card_y)), Modifiers::none());
    vcx.run_until_parked();
    let drilled_proc = vcx.read(|cx| state.read(cx).connections_ui.selected_process.clone());
    assert!(
        drilled_proc.is_some(),
        "Clicking process group card should drill down into the process"
    );
    eprintln!("[sandbox] Drilled into process: {:?}", drilled_proc);
    vcx.update(|_, cx| {
        state.update(cx, |s, cx| {
            s.connections_ui.selected_process = None;
            cx.notify();
        });
    });
    vcx.run_until_parked();

    // 2. Simulate live Mihomo WebSocket connection updates arriving WHILE a row is hovered.
    vcx.simulate_mouse_move(point(px(500.0), px(220.0)), None, Modifiers::none());
    vcx.run_until_parked();
    vcx.update(|_, cx| {
        state.update(cx, |s, cx| {
            let items = Arc::make_mut(&mut s.connections_ui.items);
            items[0].download += 4096;
            items.push(make_conn(
                "c8",
                "node.exe",
                r"C:\Program Files\nodejs\node.exe",
                "registry.npmjs.org",
                "tcp",
                88_000,
                14_000,
                "DIRECT",
                &["DIRECT"],
            ));
            cx.notify();
        });
    });
    vcx.run_until_parked();

    // Hover right over the newly revealed action buttons & sweep away.
    for x in [1040.0, 1070.0, 1100.0, 1125.0, 1150.0] {
        vcx.simulate_mouse_move(point(px(x), px(220.0)), None, Modifiers::none());
        vcx.run_until_parked();
    }

    // 3. Level-2 Process Drilldown (agy.exe with long path): test normal AND narrow viewports.
    vcx.update(|_, cx| {
        state.update(cx, |s, cx| {
            s.connections_ui.selected_process = Some("agy.exe".to_string());
            cx.notify();
        });
    });
    vcx.run_until_parked();

    for (w, h) in [
        (1200.0, 800.0),
        (860.0, 700.0),
        (740.0, 680.0),
        (1440.0, 900.0),
    ] {
        vcx.simulate_resize(size(px(w), px(h)));
        vcx.run_until_parked();
        // Hover hero path (triggers tooltip probe) and all connection rows inside the process.
        sweep_mouse_vertical(
            &mut vcx,
            &[220.0, w - 160.0, w - 110.0, w - 70.0],
            180.0,
            420.0,
            32.0,
        );
    }

    // 3b. At 860px width, verify the Level-2 Hero "Создать правило" button is strictly inside
    //     the card and clickable (previously pushed off-screen by long process path).
    vcx.simulate_resize(size(px(860.0), px(700.0)));
    vcx.run_until_parked();
    let mut hero_rule_clicked = false;
    'hero_scan: for y in (120..=260).step_by(12) {
        for x in (480..=780).step_by(20) {
            vcx.simulate_click(point(px(x as f32), px(y as f32)), Modifiers::none());
            vcx.run_until_parked();
            if vcx.read(|cx| state.read(cx).connections_ui.quick_rule_target.is_some()) {
                eprintln!(
                    "[sandbox] Hero 'Create Rule' clicked cleanly at ({x}, {y}) on 860px viewport"
                );
                hero_rule_clicked = true;
                break 'hero_scan;
            }
            // If probe hit close button and left process view, re-enter agy.exe.
            if vcx.read(|cx| state.read(cx).connections_ui.selected_process.is_none()) {
                vcx.update(|_, cx| {
                    state.update(cx, |s, cx| {
                        s.connections_ui.selected_process = Some("agy.exe".to_string());
                        cx.notify();
                    });
                });
                vcx.run_until_parked();
            }
        }
    }
    assert!(
        hero_rule_clicked,
        "Hero 'Create Rule' button must remain inside bounds and clickable at 860px width"
    );
    vcx.update(|_, cx| {
        state.update(cx, |s, cx| {
            s.connections_ui.quick_rule_target = None;
            cx.notify();
        });
    });
    vcx.run_until_parked();

    // 3c. Inside the process view, hover the first individual connection row and click its '+' button.
    vcx.simulate_resize(size(px(1200.0), px(800.0)));
    vcx.run_until_parked();
    let mut conn_qr_clicked = false;
    'conn_scan: for y in (210..=360).step_by(14) {
        vcx.simulate_mouse_move(point(px(400.0), px(y as f32)), None, Modifiers::none());
        vcx.run_until_parked();
        for _ in 0..20 {
            vcx.background_executor
                .advance_clock(std::time::Duration::from_millis(16));
            let _ = vcx.refresh();
            vcx.run_until_parked();
        }
        for x in (1050..=1160).step_by(8) {
            vcx.simulate_mouse_move(point(px(x as f32), px(y as f32)), None, Modifiers::none());
            vcx.run_until_parked();
            vcx.simulate_click(point(px(x as f32), px(y as f32)), Modifiers::none());
            vcx.run_until_parked();
            let has_qr = vcx.read(|cx| state.read(cx).connections_ui.quick_rule_target.is_some());
            let opened_details = vcx.read(|cx| state.read(cx).connections_ui.selected_id.is_some());
            if has_qr {
                assert!(
                    !opened_details,
                    "Clicking '+' on a connection row must NOT also open details modal"
                );
                eprintln!("[sandbox] Connection row '+' clicked cleanly at ({x}, {y})");
                conn_qr_clicked = true;
                break 'conn_scan;
            }
            if opened_details {
                vcx.update(|_, cx| {
                    state.update(cx, |s, cx| {
                        s.connections_ui.selected_id = None;
                        s.connections_ui.selected_snapshot = None;
                        cx.notify();
                    });
                });
                vcx.run_until_parked();
                vcx.simulate_mouse_move(point(px(400.0), px(y as f32)), None, Modifiers::none());
                vcx.run_until_parked();
                for _ in 0..20 {
                    vcx.background_executor
                        .advance_clock(std::time::Duration::from_millis(16));
                    let _ = vcx.refresh();
                    vcx.run_until_parked();
                }
            }
        }
    }
    assert!(
        conn_qr_clicked,
        "Expected clicking '+' on hovered connection row to open Quick Rule modal"
    );
    vcx.update(|_, cx| {
        state.update(cx, |s, cx| {
            s.connections_ui.quick_rule_target = None;
            cx.notify();
        });
    });
    vcx.run_until_parked();

    // 4. Open Connection Details modal & scroll inside it.
    vcx.update(|_, cx| {
        state.update(cx, |s, cx| {
            let snap = s.connections_ui.items[0].clone();
            s.connections_ui.selected_id = Some(snap.id.clone());
            s.connections_ui.selected_snapshot = Some(snap);
            cx.notify();
        });
    });
    vcx.run_until_parked();
    vcx.simulate_event(ScrollEvent {
        position: point(px(600.0), px(420.0)),
        delta: ScrollDelta::Pixels(point(px(0.0), px(-120.0))),
        modifiers: Modifiers::none(),
        touch_phase: TouchPhase::Moved,
        ..Default::default()
    });
    vcx.run_until_parked();

    // Close details modal.
    vcx.update(|_, cx| {
        state.update(cx, |s, cx| {
            s.connections_ui.selected_id = None;
            s.connections_ui.selected_snapshot = None;
            cx.notify();
        });
    });
    vcx.run_until_parked();

    // 5. Open Quick Rule modal with 14+ proxy groups & scroll the nested proxy target picker.
    vcx.update(|_, cx| {
        state.update(cx, |s, cx| {
            s.connections_ui.quick_rule_target = Some(QuickRuleTarget {
                host: "generativelanguage.googleapis.com".to_string(),
                process: "agy.exe".to_string(),
                process_path: r"C:\Users\Test\AppData\Local\agy\bin\agy.exe".to_string(),
                dest_ip: "142.250.74.78".to_string(),
            });
            cx.notify();
        });
    });
    vcx.run_until_parked();
    vcx.simulate_event(ScrollEvent {
        position: point(px(600.0), px(450.0)),
        delta: ScrollDelta::Pixels(point(px(0.0), px(-100.0))),
        modifiers: Modifiers::none(),
        touch_phase: TouchPhase::Moved,
        ..Default::default()
    });
    vcx.run_until_parked();
    vcx.update(|_, cx| {
        state.update(cx, |s, cx| {
            s.connections_ui.quick_rule_target = None;
            cx.notify();
        });
    });
    vcx.run_until_parked();

    // 6. Switch to Flat View ("Все соединения"), test filters, sort modes, pause, search, and rapid hover.
    vcx.update(|_, cx| {
        state.update(cx, |s, cx| {
            s.connections_ui.selected_process = None;
            s.connections_ui.group_by_process = false;
            cx.notify();
        });
    });
    vcx.run_until_parked();
    sweep_mouse_vertical(
        &mut vcx,
        &[260.0, 1280.0, 1340.0, 1370.0],
        170.0,
        620.0,
        26.0,
    );

    for proto in ["tcp", "udp", "all"] {
        for sort in [
            ConnectionSortMode::Traffic,
            ConnectionSortMode::Time,
            ConnectionSortMode::Process,
        ] {
            vcx.update(|_, cx| {
                state.update(cx, |s, cx| {
                    s.connections_ui.protocol_filter = proto.to_string();
                    s.connections_ui.sort_mode = sort;
                    s.connections_ui.paused = !s.connections_ui.paused;
                    cx.notify();
                });
            });
            vcx.run_until_parked();
            vcx.simulate_mouse_move(point(px(400.0), px(210.0)), None, Modifiers::none());
            vcx.run_until_parked();
        }
    }

    // 7. Click & scroll virtualized list, then clear all connections (empty state).
    vcx.simulate_event(ScrollEvent {
        position: point(px(500.0), px(300.0)),
        delta: ScrollDelta::Pixels(point(px(0.0), px(-180.0))),
        modifiers: Modifiers::none(),
        touch_phase: TouchPhase::Moved,
        ..Default::default()
    });
    vcx.run_until_parked();

    vcx.update(|_, cx| {
        state.update(cx, |s, cx| {
            s.connections_ui.items = Arc::new(Vec::new());
            cx.notify();
        });
    });
    vcx.run_until_parked();

    let _ = std::fs::remove_dir_all(&sandbox_dir);
}

#[gpui::test]
fn settings_custom_lists_nested_scroll_no_crash(cx: &mut TestAppContext) {
    let (_rt, sandbox_dir, services) = create_sandbox_services();

    let custom_themes: Vec<CustomThemePack> = (1..=20)
        .map(|i| CustomThemePack {
            id: format!("theme-{i}"),
            name: format!("Test Theme {i}"),
            mode: if i % 2 == 0 {
                ThemeModeKind::Light
            } else {
                ThemeModeKind::Dark
            },
            colors: Default::default(),
        })
        .collect();

    cx.update(|app| {
        init_gpui_headless(app, "ru", "dark", &custom_themes);
    });

    let themes_clone = custom_themes.clone();
    let window = cx.add_window(move |window, cx| {
        let state = cx.new(|cx| {
            let mut s = AppState::new(services.clone(), cx);
            s.custom_themes = themes_clone.clone();
            s
        });
        SettingsPageView::new(state, window, cx)
    });

    let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
    vcx.simulate_resize(size(px(1200.0), px(820.0)));
    vcx.run_until_parked();

    // Scroll down settings hub and exercise hover/scroll wheel across the viewport.
    for step in 0..8 {
        vcx.simulate_event(ScrollEvent {
            position: point(px(600.0), px(420.0)),
            delta: ScrollDelta::Pixels(point(px(0.0), px(-160.0))),
            modifiers: Modifiers::none(),
            touch_phase: TouchPhase::Moved,
            ..Default::default()
        });
        vcx.simulate_mouse_move(
            point(px(500.0), px(200.0 + (step as f32) * 50.0)),
            None,
            Modifiers::none(),
        );
        vcx.run_until_parked();
    }

    let _ = std::fs::remove_dir_all(&sandbox_dir);
}

#[gpui::test]
fn settings_subpages_and_dialogs_sandbox_no_crash(cx: &mut TestAppContext) {
    let (_rt, sandbox_dir, services) = create_sandbox_services();

    let custom_themes: Vec<CustomThemePack> = (1..=12)
        .map(|i| CustomThemePack {
            id: format!("theme-{i}"),
            name: format!("Theme Pack {i}"),
            mode: if i % 2 == 0 {
                ThemeModeKind::Light
            } else {
                ThemeModeKind::Dark
            },
            colors: Default::default(),
        })
        .collect();

    cx.update(|app| {
        init_gpui_headless(app, "ru", "theme-1", &custom_themes);
    });

    let themes_clone = custom_themes.clone();
    let state = cx.new(|cx| {
        let mut s = AppState::new(services.clone(), cx);
        s.custom_themes = themes_clone.clone();
        s.core_status = CoreState::Running;
        s.core_version = "Mihomo Meta v1.19.33 windows amd64".to_string();
        s
    });
    let state_for_win = state.clone();
    let window = cx.add_window(move |window, cx| SettingsPageView::new(state_for_win, window, cx));

    let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
    vcx.simulate_resize(size(px(1200.0), px(820.0)));
    vcx.run_until_parked();

    // 1. Exercise Mihomo subpage across every core channel & installed/missing states on desktop + narrow viewport.
    for (ch, ver) in [
        ("stable", "Mihomo Meta v1.19.33 windows amd64"),
        ("alpha", "not installed"),
        ("prizrak", "not installed"),
        ("custom", "not installed"),
        ("local", "Mihomo Custom Local"),
    ] {
        vcx.update(|_, cx| {
            state.update(cx, |s, cx| {
                s.active_tab = NavTab::Mihomo;
                s.settings["kernel"]["channel"] = serde_json::json!(ch);
                s.core_version = ver.to_string();
                cx.notify();
            });
        });
        vcx.run_until_parked();
        vcx.simulate_mouse_move(point(px(600.0), px(220.0)), None, Modifiers::none());
        vcx.run_until_parked();
    }

    // Narrow 840x620 layout stress + scroll on Mihomo subpage.
    vcx.simulate_resize(size(px(840.0), px(620.0)));
    vcx.run_until_parked();
    for step in 0..5 {
        vcx.simulate_event(ScrollEvent {
            position: point(px(420.0), px(310.0)),
            delta: ScrollDelta::Pixels(point(px(0.0), px(-150.0))),
            modifiers: Modifiers::none(),
            touch_phase: TouchPhase::Moved,
            ..Default::default()
        });
        vcx.simulate_mouse_move(
            point(px(420.0), px(150.0 + (step as f32) * 60.0)),
            None,
            Modifiers::none(),
        );
        vcx.run_until_parked();
    }

    // 2. Open ConfigPreviewDialog: YAML -> Diff (Side-by-side) -> Diff (Unified) -> Close.
    vcx.simulate_resize(size(px(1200.0), px(820.0)));
    vcx.update(|_, cx| {
        state.update(cx, |s, cx| {
            s.config_preview_raw =
                "mixed-port: 7890\nmode: rule\nrules:\n  - MATCH,DIRECT\n".into();
            s.config_preview_yaml =
                "mixed-port: 7895\nmode: rule\nlog-level: info\nrules:\n  - MATCH,DIRECT\n".into();
            s.config_preview_diff = false;
            s.config_preview_side_by_side = true;
            s.config_preview_open = true;
            cx.notify();
        });
    });
    vcx.run_until_parked();

    for (diff, sbs) in [(true, true), (true, false), (false, true)] {
        vcx.update(|_, cx| {
            state.update(cx, |s, cx| {
                s.config_preview_diff = diff;
                s.config_preview_side_by_side = sbs;
                cx.notify();
            });
        });
        vcx.run_until_parked();
    }
    vcx.update(|_, cx| {
        state.update(cx, |s, cx| {
            s.config_preview_open = false;
            cx.notify();
        });
    });
    vcx.run_until_parked();

    // 3. Exercise TUN & SysProxy subpages with mutual-exclusion warning banners and PAC mode.
    vcx.update(|_, cx| {
        state.update(cx, |s, cx| {
            s.active_tab = NavTab::Tun;
            s.can_use_tun = false;
            s.sys_proxy_enabled = true;
            cx.notify();
        });
    });
    vcx.run_until_parked();

    vcx.update(|_, cx| {
        state.update(cx, |s, cx| {
            s.active_tab = NavTab::SysProxy;
            s.sys_proxy_enabled = false;
            s.tun_enabled = true;
            s.settings["sysProxy"]["mode"] = serde_json::json!("pac");
            cx.notify();
        });
    });
    vcx.run_until_parked();

    let _ = std::fs::remove_dir_all(&sandbox_dir);
}
