use gpui::AssetSource;
use qzyrium_gpui::{
    NavTab, QzyriumAssets,
    components::{cubic_bezier, ease_ui, sidebar::tab_icon_name},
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
fn navigation_and_refresh_icons_use_electron_stroke_width() {
    let names = [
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
    for name in names
        .into_iter()
        .map(tab_icon_name)
        .chain(["refresh-cw", "loader-circle"])
    {
        let path = format!("icons/{name}.svg");
        let bytes = QzyriumAssets.load(&path).unwrap().unwrap();
        let svg = std::str::from_utf8(&bytes).unwrap();
        assert!(svg.contains(r#"stroke-width="1.5""#), "{path}");
    }
}
