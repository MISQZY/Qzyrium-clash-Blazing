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

pub(super) fn install(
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
        let mut last_settings_ver = state.read(cx).settings_version();
        cx.observe(&state, move |entity, cx| {
            let s = entity.read(cx);
            let cur_ver = s.settings_version();
            if cur_ver == last_settings_ver {
                return;
            }
            last_settings_ver = cur_ver;
            let shortcuts = &s.settings["general"]["shortcuts"];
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
        let mut last_settings_ver = state.read(cx).settings_version();
        cx.observe(&state, move |entity, cx| {
            let s = entity.read(cx);
            let cur_ver = s.settings_version();
            if cur_ver == last_settings_ver {
                return;
            }
            last_settings_ver = cur_ver;
            let shortcuts = &s.settings["general"]["shortcuts"];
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
