use crate::window::UiWindowCmd;

/// Detect a deep-link URL passed as a CLI argument
/// (`clash://`, `clash-meta://`, `clashmeta://`, `mihomo://`, `qzyrium://`).
pub(crate) fn detect_startup_deep_link() -> Option<String> {
    std::env::args().skip(1).find(|a| {
        let l = a.to_ascii_lowercase();
        l.starts_with("clash://")
            || l.starts_with("clash-meta://")
            || l.starts_with("clashmeta://")
            || l.starts_with("mihomo://")
            || l.starts_with("qzyrium://")
    })
}

pub(crate) fn apply_deep_link(
    state: &gpui::Entity<qzyrium_gpui::AppState>,
    deep: &str,
    cx: &mut gpui::App,
) {
    if let Some((url, name)) = qzyrium_core::parse_clash_deep_link(deep) {
        state.update(cx, |s, cx| {
            s.profiles_ui.add_prefill_url = Some(url);
            s.profiles_ui.add_prefill_name = name;
            s.profiles_ui.add_dialog_open = true;
            s.set_tab(qzyrium_gpui::NavTab::Profiles, cx);
            cx.notify();
        });
    }
}

pub(crate) fn apply_deep_link_async(
    state: &gpui::Entity<qzyrium_gpui::AppState>,
    deep: &str,
    cx: &mut gpui::AsyncApp,
) {
    if let Some((url, name)) = qzyrium_core::parse_clash_deep_link(deep) {
        state.update(cx, |s, cx| {
            s.profiles_ui.add_prefill_url = Some(url);
            s.profiles_ui.add_prefill_name = name;
            s.profiles_ui.add_dialog_open = true;
            s.set_tab(qzyrium_gpui::NavTab::Profiles, cx);
            cx.notify();
        });
    }
}

/// Handle IPC focus & deep-link events from secondary launches.
pub(crate) fn spawn_ipc_listener(
    mut ipc_rx: tokio::sync::mpsc::UnboundedReceiver<Option<String>>,
    ui_cmd_tx: tokio::sync::mpsc::UnboundedSender<UiWindowCmd>,
    cx: &mut gpui::App,
) {
    cx.spawn(async move |_cx| {
        while let Some(maybe_url) = ipc_rx.recv().await {
            let _ = ui_cmd_tx.send(UiWindowCmd::OpenMain(maybe_url));
        }
    })
    .detach();
}
