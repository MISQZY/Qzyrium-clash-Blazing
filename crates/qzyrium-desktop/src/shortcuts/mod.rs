//! Cross-platform global keyboard shortcuts.
//! - Windows: dedicated Win32 `RegisterHotKey` message queue (no keyboard hook).
//! - macOS & Linux (X11): `global-hotkey` manager kept on the GPUI main thread.

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod unix;
#[cfg(windows)]
mod windows;

use gpui::{App, Entity};
use qzyrium_gpui::{ActiveI18n, AppState, ToastKind, TunnelMode};
use serde_json::{json, Value};

const ACTIONS: [&str; 6] = [
    "showWindow",
    "sysProxy",
    "tun",
    "ruleMode",
    "globalMode",
    "directMode",
];

enum Event {
    Trigger(i32),
    Applied(Value, Result<(), String>),
}

fn toggle_routing_shortcut(
    s: &mut AppState,
    currently_enabled: bool,
    target_mode: &'static str,
    cx: &mut gpui::Context<AppState>,
) -> bool {
    let enable = !currently_enabled;
    let can_transition = !s.busy && (!enable || target_mode != "tun" || s.can_use_tun);
    let was_stopped = s.core_status != qzyrium_gpui::CoreState::Running;
    s.set_connection_routing(if enable { target_mode } else { "off" }, cx);
    enable && was_stopped && can_transition
}

#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
fn tokenize_shortcut(input: &str) -> Option<Vec<&str>> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Support a literal trailing `+` key (e.g. "Ctrl++" or "Ctrl + +") while
    // rejecting dangling separators ("Alt+", "+") or excess pluses ("Ctrl+++").
    let (head, has_trailing_plus) = if let Some(before_plus) = trimmed.strip_suffix('+') {
        let before_trim = before_plus.trim_end();
        let prefix = before_trim.strip_suffix('+')?;
        (prefix.trim_end(), true)
    } else {
        (trimmed, false)
    };

    let mut tokens = Vec::new();
    if !head.is_empty() {
        for part in head.split('+') {
            let t = part.trim();
            if t.is_empty() {
                return None;
            }
            tokens.push(t);
        }
    }
    if has_trailing_plus {
        tokens.push("+");
    }
    if tokens.is_empty() {
        return None;
    }
    Some(tokens)
}

fn spawn_event_dispatcher(
    state: Entity<AppState>,
    ui_cmd_tx: tokio::sync::mpsc::UnboundedSender<crate::UiWindowCmd>,
    mut incoming: tokio::sync::mpsc::UnboundedReceiver<Event>,
    cx: &mut App,
) {
    cx.spawn(async move |cx| {
        let mut applied: Option<Value> = None;
        let mut pending_rollback: Option<Value> = None;
        while let Some(event) = incoming.recv().await {
            let mut deferred_start = false;
            cx.update(|cx| match event {
                Event::Trigger(1) => {
                    let _ = ui_cmd_tx.send(crate::UiWindowCmd::OpenMain(None));
                }
                _ => state.update(cx, |s, cx| match event {
                    Event::Trigger(2) => {
                        deferred_start =
                            toggle_routing_shortcut(s, s.sys_proxy_enabled, "sysproxy", cx);
                    }
                    Event::Trigger(3) => {
                        deferred_start = toggle_routing_shortcut(s, s.tun_enabled, "tun", cx);
                    }
                    Event::Trigger(4) => s.update_mode(TunnelMode::Rule, cx),
                    Event::Trigger(5) => s.update_mode(TunnelMode::Global, cx),
                    Event::Trigger(6) => s.update_mode(TunnelMode::Direct, cx),
                    Event::Trigger(_) => {}
                    Event::Applied(value, result) => {
                        if value != s.settings["general"]["shortcuts"] {
                            return;
                        }
                        let was_rollback = pending_rollback.as_ref() == Some(&value);
                        // Clear pending_rollback whenever the rollback finishes or a new value arrives.
                        pending_rollback = None;
                        match result {
                            Ok(()) => {
                                applied = Some(value);
                            }
                            Err(key) => {
                                if !was_rollback {
                                    if let Some(old) = applied.clone() {
                                        if old != value {
                                            pending_rollback = Some(old.clone());
                                            s.settings_snapshot_gen =
                                                s.settings_snapshot_gen.wrapping_add(1);
                                            s.save_settings_patch(
                                                json!({"general":{"shortcuts":old}}),
                                                cx,
                                            );
                                        }
                                    }
                                }
                                s.push_toast(
                                    cx.t_args(
                                        "networksettings",
                                        "shortcutRegisterFailed",
                                        &[("shortcut", &key)],
                                    ),
                                    ToastKind::Error,
                                    cx,
                                );
                            }
                        }
                    }
                }),
            });
            if deferred_start {
                for _ in 0..40 {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(50))
                        .await;
                    let still_busy = state.read_with(cx, |s, _| s.busy);
                    if !still_busy {
                        break;
                    }
                }
                state.update(cx, |s, cx| {
                    if !s.busy
                        && s.core_status != qzyrium_gpui::CoreState::Running
                        && (s.tun_enabled || s.sys_proxy_enabled)
                    {
                        s.start_kernel(cx);
                    }
                });
            }
        }
    })
    .detach();
}

pub fn install(
    state: Entity<AppState>,
    ui_cmd_tx: tokio::sync::mpsc::UnboundedSender<crate::UiWindowCmd>,
    cx: &mut App,
) {
    #[cfg(windows)]
    windows::install(state, ui_cmd_tx, cx);
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    unix::install(state, ui_cmd_tx, cx);
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    let _ = (state, ui_cmd_tx, cx);
}
