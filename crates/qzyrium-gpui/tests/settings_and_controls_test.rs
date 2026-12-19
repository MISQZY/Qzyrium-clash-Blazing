use gpui::{
    AppContext as _, Context, IntoElement, ParentElement, Render, Styled, TestAppContext, Window,
    div, px, size,
};
use qzyrium_core::{MihomoApiClient, ProfileManager, SettingService};
use qzyrium_gpui::components::form::icon_select;
use qzyrium_gpui::pages::settings::SettingsPageView;
use qzyrium_gpui::state::{AppState, CoreServices, CoreState, NavTab, NoopDesktopHooks};
use qzyrium_gpui::theme::ActiveQzyriumPalette;
use qzyrium_gpui::{CustomThemePack, ThemeModeKind, init_gpui_headless};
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

    let view = window
        .root(&mut vcx)
        .expect("settings root view");

    // 1. SysProxy: starts clean; editing host marks dirty; discard clears; PAC edit in manual mode stays clean.
    assert!(!vcx.read(|cx| view.read(cx).is_sysproxy_dirty(cx)));

    vcx.update(|window, cx| {
        let pac = view.read(cx).sp_pac_input().clone();
        pac.update(cx, |i, cx| i.set_value("function FindProxyForURL() {}", window, cx));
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
        vcx.read(|cx| view.read(cx).mixed_port_input().read(cx).value().to_string()),
        "7895"
    );
    assert_eq!(
        vcx.read(|cx| view.read(cx).sub_timeout_input().read(cx).value().to_string()),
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
        div().size_full().p(px(16.0)).bg(p.background).child(icon_select(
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
