//! Cross-platform global keyboard shortcuts.
//! - Windows: dedicated Win32 `RegisterHotKey` message queue (no keyboard hook).
//! - macOS & Linux (X11): `global-hotkey` manager kept on the GPUI main thread.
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

#[cfg(windows)]
mod win_backend {
    use super::{spawn_event_dispatcher, tokenize_shortcut, Event, ACTIONS};
    use gpui::{App, Entity};
    use qzyrium_gpui::AppState;
    use serde_json::Value;
    use std::sync::mpsc;
    use windows::Win32::{
        Foundation::{LPARAM, WPARAM},
        System::Threading::GetCurrentThreadId,
        UI::{
            Input::KeyboardAndMouse::{
                RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL,
                MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
            },
            WindowsAndMessaging::{
                GetMessageW, PeekMessageW, PostThreadMessageW, MSG, PM_NOREMOVE, WM_APP, WM_HOTKEY,
                WM_QUIT,
            },
        },
    };

    fn parse(input: &str) -> Option<(u32, u32)> {
        let mut mods = 0;
        let mut key = None;
        for word in tokenize_shortcut(input)? {
            let w = word.to_ascii_lowercase();
            let flag = match w.as_str() {
                "ctrl" | "control" | "cmdorctrl" | "commandorcontrol" | "cmdorcontrol"
                | "commandorctrl" => MOD_CONTROL.0,
                "alt" | "option" => MOD_ALT.0,
                "shift" => MOD_SHIFT.0,
                "win" | "super" | "meta" | "cmd" | "command" => MOD_WIN.0,
                _ => {
                    if key.is_some() {
                        return None;
                    }
                    key = Some(match w.as_str() {
                        "space" => 32,
                        "enter" | "return" => 13,
                        "tab" => 9,
                        "backspace" => 8,
                        "delete" => 46,
                        "esc" | "escape" => 27,
                        "home" => 36,
                        "end" => 35,
                        "pageup" => 33,
                        "pagedown" => 34,
                        "insert" => 45,
                        "left" => 37,
                        "up" => 38,
                        "right" => 39,
                        "down" => 40,
                        "-" | "minus" => 0xBD,
                        "=" | "+" | "equal" | "plus" => 0xBB,
                        "[" | "bracketleft" => 0xDB,
                        "]" | "bracketright" => 0xDD,
                        "\\" | "backslash" => 0xDC,
                        ";" | "semicolon" => 0xBA,
                        "'" | "quote" => 0xDE,
                        "," | "comma" => 0xBC,
                        "." | "period" => 0xBE,
                        "/" | "slash" => 0xBF,
                        "`" | "backquote" => 0xC0,
                        x if x.len() == 1 && x.as_bytes()[0].is_ascii_alphanumeric() => {
                            x.as_bytes()[0].to_ascii_uppercase() as u32
                        }
                        x => {
                            111 + x
                                .strip_prefix('f')?
                                .parse::<u32>()
                                .ok()
                                .filter(|n| (1..=24).contains(n))?
                        }
                    });
                    continue;
                }
            };
            if mods & flag != 0 {
                return None;
            }
            mods |= flag;
        }
        let key = key?;
        if mods & (MOD_ALT.0 | MOD_CONTROL.0 | MOD_WIN.0) == 0 && !(112..=135).contains(&key) {
            return None;
        }
        Some((mods, key))
    }

    type Bindings = Vec<(i32, u32, u32)>;

    fn bindings(value: &Value) -> Result<Bindings, String> {
        let mut result = Vec::new();
        for (index, action) in ACTIONS.iter().enumerate() {
            let input = value[*action].as_str().unwrap_or("").trim();
            if input.is_empty() {
                continue;
            }
            let (mods, key) = parse(input).ok_or_else(|| input.to_owned())?;
            if result.iter().any(|&(_, m, k)| (m, k) == (mods, key)) {
                return Err(input.to_owned());
            }
            result.push((index as i32 + 1, mods, key));
        }
        Ok(result)
    }

    fn release(keys: &Bindings) {
        for &(id, _, _) in keys {
            // Registered on this worker's own message queue.
            unsafe {
                let _ = UnregisterHotKey(None, id);
            }
        }
    }

    fn register(keys: &Bindings) -> Result<(), i32> {
        for (i, &(id, mods, key)) in keys.iter().enumerate() {
            if unsafe { RegisterHotKey(None, id, HOT_KEY_MODIFIERS(mods | MOD_NOREPEAT.0), key) }
                .is_err()
            {
                release(&keys[..i].to_vec());
                return Err(id);
            }
        }
        Ok(())
    }

    struct Worker {
        thread: u32,
        commands: mpsc::Sender<Value>,
    }

    impl Drop for Worker {
        fn drop(&mut self) {
            unsafe {
                let _ = PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }

    impl Worker {
        fn send(&self, value: Value) {
            if self.commands.send(value).is_ok() {
                unsafe {
                    let _ = PostThreadMessageW(self.thread, WM_APP, WPARAM(0), LPARAM(0));
                }
            }
        }
    }

    pub fn install(
        state: Entity<AppState>,
        ui_cmd_tx: tokio::sync::mpsc::UnboundedSender<crate::UiWindowCmd>,
        cx: &mut App,
    ) {
        let (commands, rx) = mpsc::channel::<Value>();
        let (events, incoming) = tokio::sync::mpsc::unbounded_channel();
        let (ready, id) = mpsc::channel();
        std::thread::spawn(move || {
            let mut msg = MSG::default();
            // Peek once before publishing the thread ID so PostThreadMessage can find the queue.
            unsafe {
                let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
                if ready.send(GetCurrentThreadId()).is_err() {
                    return;
                }
            }
            let mut current = Vec::new();
            while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
                match msg.message {
                    WM_APP => {
                        let Ok(mut value) = rx.try_recv() else { continue };
                        // Drain to the latest pending settings value so a dropped PostThreadMessageW
                        // can never leave the worker one update behind.
                        while let Ok(newer) = rx.try_recv() {
                            value = newer;
                        }
                        let result = bindings(&value).and_then(|next| {
                            release(&current);
                            if let Err(failed) = register(&next) {
                                if register(&current).is_err() {
                                    current.clear();
                                }
                                let label = value[ACTIONS[(failed - 1) as usize]]
                                    .as_str()
                                    .unwrap_or("")
                                    .to_string();
                                return Err(label);
                            }
                            current = next;
                            Ok(())
                        });
                        if events.send(Event::Applied(value, result)).is_err() {
                            break;
                        }
                    }
                    WM_HOTKEY if events.send(Event::Trigger(msg.wParam.0 as i32)).is_err() => break,
                    _ => {}
                }
            }
            release(&current);
        });
        let Ok(thread) = id.recv() else { return };
        let worker = Worker { thread, commands };
        // Apply initial shortcut bindings immediately (including in --silent headless startups)
        let initial = state.read(cx).settings["general"]["shortcuts"].clone();
        let mut last = if initial.is_object() {
            worker.send(initial.clone());
            initial
        } else {
            Value::Null
        };
        cx.observe(&state, move |entity, cx| {
            let shortcuts = &entity.read(cx).settings["general"]["shortcuts"];
            if shortcuts.is_object() && shortcuts != &last {
                last = shortcuts.clone();
                worker.send(last.clone());
            }
        })
        .detach();
        spawn_event_dispatcher(state, ui_cmd_tx, incoming, cx);
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use serde_json::json;

        #[test]
        fn shortcut_aliases_and_limits() {
            assert_eq!(parse("Ctrl + Alt + Q"), parse("option+CmdOrCtrl+q"));
            assert_eq!(parse("CmdOrControl+Q"), parse("CommandOrCtrl+Q"));
            assert_eq!(parse("Ctrl++"), parse("Ctrl+Plus"));
            assert_eq!(parse("Ctrl + +"), parse("Ctrl+="));
            assert_eq!(parse("Q+Ctrl"), parse("Ctrl+Q"));
            assert!(parse("F24").is_some());
            for v in [
                "F25",
                "X",
                "Shift+X",
                "Alt+",
                "+",
                "Ctrl+++",
                "Win+Ctrl+Ctrl+Q",
                "Ctrl+Q+W",
            ] {
                assert!(parse(v).is_none(), "should reject {v}");
            }
            assert!(bindings(&json!({"tun":"ctrl+Q","sysProxy":"Control+q"})).is_err());
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod unix_backend {
    use super::{spawn_event_dispatcher, tokenize_shortcut, Event, ACTIONS};
    use global_hotkey::hotkey::{Code, HotKey, Modifiers};
    use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
    use gpui::{App, Entity};
    use qzyrium_gpui::AppState;
    use serde_json::Value;
    use std::collections::HashMap;
    use std::sync::{Arc, RwLock};
    use tracing::warn;

    fn is_function_key(code: Code) -> bool {
        matches!(
            code,
            Code::F1
                | Code::F2
                | Code::F3
                | Code::F4
                | Code::F5
                | Code::F6
                | Code::F7
                | Code::F8
                | Code::F9
                | Code::F10
                | Code::F11
                | Code::F12
                | Code::F13
                | Code::F14
                | Code::F15
                | Code::F16
                | Code::F17
                | Code::F18
                | Code::F19
                | Code::F20
                | Code::F21
                | Code::F22
                | Code::F23
                | Code::F24
        )
    }

    fn parse_unix_hotkey(input: &str) -> Option<HotKey> {
        let mut seen_mods = Modifiers::empty();
        let mut mods_out: Vec<&'static str> = Vec::new();
        let mut main_key: Option<String> = None;
        for token in tokenize_shortcut(input)? {
            let lower = token.to_ascii_lowercase();
            let maybe_mod = match lower.as_str() {
                "ctrl" | "control" => Some((Modifiers::CONTROL, "Control")),
                "alt" | "option" => Some((Modifiers::ALT, "Alt")),
                "shift" => Some((Modifiers::SHIFT, "Shift")),
                "win" | "super" | "meta" | "cmd" | "command" => Some((Modifiers::META, "Super")),
                "cmdorctrl" | "commandorcontrol" | "cmdorcontrol" | "commandorctrl" => {
                    #[cfg(target_os = "macos")]
                    {
                        Some((Modifiers::META, "Super"))
                    }
                    #[cfg(not(target_os = "macos"))]
                    {
                        Some((Modifiers::CONTROL, "Control"))
                    }
                }
                _ => None,
            };
            if let Some((flag, canon)) = maybe_mod {
                if seen_mods.contains(flag) {
                    return None;
                }
                seen_mods |= flag;
                mods_out.push(canon);
            } else {
                if main_key.is_some() {
                    return None;
                }
                let canon_key = match lower.as_str() {
                    "return" => "Enter",
                    "esc" => "Escape",
                    "plus" | "+" | "=" | "equal" => "Equal",
                    _ => token,
                };
                main_key = Some(canon_key.to_string());
            }
        }
        let key_token = main_key?;
        let mut normalized: Vec<String> = mods_out.into_iter().map(String::from).collect();
        normalized.push(key_token);
        let hk: HotKey = normalized.join("+").parse().ok()?;
        let has_primary_mod = hk
            .mods
            .intersects(Modifiers::ALT | Modifiers::CONTROL | Modifiers::META);
        if !has_primary_mod && !is_function_key(hk.key) {
            return None;
        }
        Some(hk)
    }

    fn unix_bindings(value: &Value) -> Result<Vec<(i32, HotKey)>, String> {
        let mut result = Vec::new();
        for (index, action) in ACTIONS.iter().enumerate() {
            let input = value[*action].as_str().unwrap_or("").trim();
            if input.is_empty() {
                continue;
            }
            let hk = parse_unix_hotkey(input).ok_or_else(|| input.to_owned())?;
            if result.iter().any(|&(_, existing)| existing == hk) {
                return Err(input.to_owned());
            }
            result.push((index as i32 + 1, hk));
        }
        Ok(result)
    }

    fn unregister_all(manager: &GlobalHotKeyManager, keys: &[(i32, HotKey)]) {
        for &(_, hk) in keys {
            let _ = manager.unregister(hk);
        }
    }

    fn register_all(manager: &GlobalHotKeyManager, keys: &[(i32, HotKey)]) -> Result<(), i32> {
        for (i, &(action_id, hk)) in keys.iter().enumerate() {
            if manager.register(hk).is_err() {
                unregister_all(manager, &keys[..i]);
                return Err(action_id);
            }
        }
        Ok(())
    }

    fn apply_bindings(
        manager: &GlobalHotKeyManager,
        current: &mut Vec<(i32, HotKey)>,
        id_map: &RwLock<HashMap<u32, i32>>,
        value: &Value,
    ) -> Result<(), String> {
        let next = unix_bindings(value)?;
        unregister_all(manager, current);
        if let Err(failed) = register_all(manager, &next) {
            if register_all(manager, current).is_err() {
                current.clear();
                if let Ok(mut map) = id_map.write() {
                    map.clear();
                }
            }
            let label = value[ACTIONS[(failed - 1) as usize]]
                .as_str()
                .unwrap_or("")
                .to_string();
            return Err(label);
        }
        *current = next;
        if let Ok(mut map) = id_map.write() {
            map.clear();
            for &(action_id, hk) in current.iter() {
                map.insert(hk.id(), action_id);
            }
        }
        Ok(())
    }

    pub fn install(
        state: Entity<AppState>,
        ui_cmd_tx: tokio::sync::mpsc::UnboundedSender<crate::UiWindowCmd>,
        cx: &mut App,
    ) {
        // On Linux, `global-hotkey` only supports X11; in a pure Wayland session without
        // XWayland (`DISPLAY` unset/empty), skip installing rather than faking `Ok(())`.
        #[cfg(target_os = "linux")]
        if std::env::var_os("DISPLAY")
            .filter(|v| !v.is_empty())
            .is_none()
        {
            warn!("Global shortcuts disabled on pure Wayland session (DISPLAY is unset)");
            return;
        }

        let id_map: Arc<RwLock<HashMap<u32, i32>>> = Arc::new(RwLock::new(HashMap::new()));
        let (events, incoming) = tokio::sync::mpsc::unbounded_channel();

        // macOS requires GlobalHotKeyManager on the main thread (AppKit/Carbon);
        // Linux X11 runs `apply_bindings` on a dedicated worker thread so XGrabKey/XUngrabKey
        // round-trips never block the GPUI UI thread.
        #[cfg(target_os = "macos")]
        {
            let manager = match GlobalHotKeyManager::new() {
                Ok(m) => m,
                Err(e) => {
                    warn!("Global shortcuts unavailable on this session: {e}");
                    return;
                }
            };
            let mut current = Vec::new();
            let initial = state.read(cx).settings["general"]["shortcuts"].clone();
            let mut last = if initial.is_object() {
                let res = apply_bindings(&manager, &mut current, &id_map, &initial);
                let _ = events.send(Event::Applied(initial.clone(), res));
                initial
            } else {
                Value::Null
            };

            let events_obs = events.clone();
            let map_obs = id_map.clone();
            cx.observe(&state, move |entity, cx| {
                let shortcuts = &entity.read(cx).settings["general"]["shortcuts"];
                if shortcuts.is_object() && shortcuts != &last {
                    last = shortcuts.clone();
                    let res = apply_bindings(&manager, &mut current, &map_obs, &last);
                    let _ = events_obs.send(Event::Applied(last.clone(), res));
                }
            })
            .detach();
        }

        #[cfg(target_os = "linux")]
        {
            let (cmd_tx, cmd_rx) = std::sync::mpsc::channel::<Value>();
            let events_worker = events.clone();
            let map_worker = id_map.clone();
            std::thread::spawn(move || {
                let manager = match GlobalHotKeyManager::new() {
                    Ok(m) => m,
                    Err(e) => {
                        warn!("Global shortcuts unavailable on this X11 session: {e}");
                        return;
                    }
                };
                let mut current = Vec::new();
                while let Ok(mut value) = cmd_rx.recv() {
                    while let Ok(newer) = cmd_rx.try_recv() {
                        value = newer;
                    }
                    let res = apply_bindings(&manager, &mut current, &map_worker, &value);
                    if events_worker.send(Event::Applied(value, res)).is_err() {
                        break;
                    }
                }
                unregister_all(&manager, &current);
            });

            let initial = state.read(cx).settings["general"]["shortcuts"].clone();
            let mut last = if initial.is_object() {
                let _ = cmd_tx.send(initial.clone());
                initial
            } else {
                Value::Null
            };
            cx.observe(&state, move |entity, cx| {
                let shortcuts = &entity.read(cx).settings["general"]["shortcuts"];
                if shortcuts.is_object() && shortcuts != &last {
                    last = shortcuts.clone();
                    let _ = cmd_tx.send(last.clone());
                }
            })
            .detach();
        }

        let tx_ev = events;
        let map_ev = id_map;
        std::thread::spawn(move || {
            let receiver = GlobalHotKeyEvent::receiver();
            while let Ok(ev) = receiver.recv() {
                if ev.state != HotKeyState::Pressed {
                    continue;
                }
                let action_id = map_ev.read().ok().and_then(|m| m.get(&ev.id).copied());
                if let Some(id) = action_id {
                    if tx_ev.send(Event::Trigger(id)).is_err() {
                        break;
                    }
                }
            }
        });

        spawn_event_dispatcher(state, ui_cmd_tx, incoming, cx);
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use serde_json::json;

        #[test]
        fn unix_shortcut_parsing_and_limits() {
            assert_eq!(
                parse_unix_hotkey("Ctrl + Alt + Q"),
                parse_unix_hotkey("option+Control+q")
            );
            assert_eq!(parse_unix_hotkey("Q+Ctrl"), parse_unix_hotkey("Ctrl+Q"));
            assert_eq!(
                parse_unix_hotkey("Ctrl++"),
                parse_unix_hotkey("Ctrl+Plus")
            );
            assert_eq!(parse_unix_hotkey("Ctrl + +"), parse_unix_hotkey("Ctrl+="));
            assert_eq!(
                parse_unix_hotkey("CmdOrControl+Q"),
                parse_unix_hotkey("CommandOrCtrl+Q")
            );
            assert!(parse_unix_hotkey("Win + Shift + T").is_some());
            assert!(parse_unix_hotkey("F12").is_some());
            for bad in [
                "X",
                "Shift+X",
                "Alt+",
                "+",
                "Ctrl+++",
                "Win+Ctrl+Ctrl+Q",
                "Ctrl+Q+W",
            ] {
                assert!(parse_unix_hotkey(bad).is_none(), "should reject {bad}");
            }
            assert!(unix_bindings(&json!({"tun":"ctrl+Q","sysProxy":"Control+q"})).is_err());
        }
    }
}

pub fn install(
    state: Entity<AppState>,
    ui_cmd_tx: tokio::sync::mpsc::UnboundedSender<crate::UiWindowCmd>,
    cx: &mut App,
) {
    #[cfg(windows)]
    win_backend::install(state, ui_cmd_tx, cx);
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    unix_backend::install(state, ui_cmd_tx, cx);
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    let _ = (state, ui_cmd_tx, cx);
}
