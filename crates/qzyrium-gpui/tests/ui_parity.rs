use gpui::AssetSource;
use qzyrium_gpui::{
    components::{cubic_bezier, ease_ui, sidebar::tab_icon_name},
    NavTab, QzyriumAssets,
};

#[test]
fn css_easing_uses_time_as_x_coordinate() {
    assert_eq!(ease_ui(-1.), 0.);
    assert_eq!(ease_ui(2.), 1.);
    for i in 0..=100 {
        let t = i as f32 / 100.;
        assert!((cubic_bezier(t, 0., 0., 1., 1.) - t).abs() < 0.0001);
        assert!(ease_ui(t) <= ease_ui(t + 0.01));
    }
    // At parameter u = 0.5, the control points of --ease-ui give this exact pair.
    assert!((ease_ui(0.3425) - 0.875).abs() < 0.0001);
}

#[test]
fn navigation_and_action_icons_match_android_icon_set() {
    let tabs = [
        NavTab::Dashboard,
        NavTab::Proxies,
        NavTab::Profiles,
        NavTab::Connections,
        NavTab::Rules,
        NavTab::Logs,
        NavTab::SysProxy,
        NavTab::Tun,
        NavTab::Dns,
        NavTab::Sniffer,
        NavTab::Resources,
        NavTab::Mihomo,
        NavTab::Settings,
    ];
    for name in tabs.into_iter().map(tab_icon_name) {
        let path = format!("icons/{name}.svg");
        let bytes = QzyriumAssets.load(&path).unwrap().unwrap();
        let svg = std::str::from_utf8(&bytes).unwrap();
        assert!(svg.contains(r#"stroke-width="1.8""#), "{path}");
    }
    for name in [
        "refresh-cw",
        "zap",
        "search",
        "globe",
        "trash",
        "x",
        "check",
        "plus",
    ] {
        let path = format!("icons/{name}.svg");
        let bytes = QzyriumAssets.load(&path).unwrap().unwrap();
        let svg = std::str::from_utf8(&bytes).unwrap();
        assert!(svg.contains(r#"fill="currentColor""#), "{path}");
    }
    let loader = QzyriumAssets
        .load("icons/loader-circle.svg")
        .unwrap()
        .unwrap();
    let loader_svg = std::str::from_utf8(&loader).unwrap();
    assert!(loader_svg.contains(r#"stroke-linecap="round""#));
}
