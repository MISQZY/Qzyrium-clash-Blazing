//! Interactive sandbox preview of the Qzyrium GPUI interface.
//!
//! Runs with an isolated temporary data directory, `NoopDesktopHooks`, and no single-instance
//! lock, tray, service, Mihomo core, or system-proxy integration — safe to run alongside a
//! live Qzyrium VPN instance.
//!
//! Optional CLI flags:
//! - `--seasonal <id>` (e.g. `new-year`, `valentines`, `spring-blossom`, `summer-solstice`,
//!   `autumn`, `halloween`) to preview a specific seasonal theme regardless of system date.
//! - `--demo-update` to preview the sidebar update indicator state.

use gpui::{px, size, AppContext, Bounds, QuitMode, WindowBounds, WindowOptions};
use gpui_component::{Root, TitleBar};
use qzyrium_core::themes::palette::SemanticPalette;
use qzyrium_core::{
    MihomoApiClient, ProfileManager, SeasonalThemeSpec, SettingService, SEASONAL_THEMES,
};
use qzyrium_gpui::theme::QzyriumPalette;
use qzyrium_gpui::{
    init_gpui_with_seasonal, AppState, CoreServices, NoopDesktopHooks, QzyriumAssets,
    QzyriumRootView,
};
use std::sync::Arc;

fn find_arg_value(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

fn main() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let rt = tokio::runtime::Runtime::new()?;
    let services = Arc::new(CoreServices {
        app_version: format!("{}-sandbox", env!("CARGO_PKG_VERSION")),
        data_dir: dir.path().to_owned(),
        settings: Arc::new(SettingService::new(dir.path())),
        profiles: Arc::new(ProfileManager::new(dir.path())),
        hooks: Arc::new(NoopDesktopHooks),
        api_client: Arc::new(MihomoApiClient::new(0, None)),
        tokio: rt.handle().clone(),
    });

    let args: Vec<String> = std::env::args().skip(1).collect();
    let demo_update = args.iter().any(|a| a == "--demo-update");
    let requested_seasonal = find_arg_value(&args, "--seasonal");
    let mut skip_next = false;
    let mut positional = Vec::new();
    for a in &args {
        if skip_next {
            skip_next = false;
            continue;
        }
        if a == "--seasonal" {
            skip_next = true;
            continue;
        }
        if a.starts_with("--") {
            continue;
        }
        positional.push(a.as_str());
    }
    let locale = positional.first().copied().unwrap_or("ru").to_string();
    let theme = positional.get(1).copied().unwrap_or("dark").to_string();
    let sandbox_dir = dir.path().to_owned();
    let mut settings = rt.block_on(services.settings.get_value());
    settings["general"]["language"] = locale.clone().into();
    settings["general"]["theme"] = theme.clone().into();
    let seasonal = settings["general"]["seasonalThemes"]
        .as_bool()
        .unwrap_or(true);

    let explicit_spec: Option<&'static SeasonalThemeSpec> =
        requested_seasonal.as_deref().and_then(|q| {
            let needle = q.trim().to_ascii_lowercase();
            SEASONAL_THEMES.iter().find(|s| {
                s.id.eq_ignore_ascii_case(&needle)
                    || s.id
                        .strip_prefix("seasonal-")
                        .is_some_and(|short| short.eq_ignore_ascii_case(&needle))
            })
        });

    gpui_platform::application()
        .with_assets(QzyriumAssets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx| {
            init_gpui_with_seasonal(cx, &locale, &theme, &[], seasonal);
            let bounds = Bounds::centered(None, size(px(1160.0), px(760.0)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    focus: true,
                    ..TitleBar::window_options()
                },
                move |window, cx| {
                    let state = cx.new(|cx| AppState::new(services, cx));
                    state.update(cx, |s, cx| {
                        s.apply_settings_snapshot(&settings, window.appearance(), cx);
                        if demo_update {
                            s.app_update_version = Some("0.5.3".into());
                            s.app_update_ready_version = Some("0.5.3".into());
                            s.app_update_ready_path = Some(sandbox_dir.join("demo-update.bin"));
                            s.app_update_ready_exists = true;
                        }
                    });
                    if let Some(spec) = explicit_spec {
                        QzyriumPalette::from(SemanticPalette::from_seasonal(spec)).apply(cx);
                    }
                    let view = cx.new(|cx| QzyriumRootView::from_state(state, window, cx));
                    cx.new(|cx| Root::new(view, window, cx))
                },
            )
            .expect("open sandbox window");
        });

    Ok(())
}
