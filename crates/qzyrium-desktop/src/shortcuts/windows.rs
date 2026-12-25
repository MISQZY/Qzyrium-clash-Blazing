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

pub(super) fn install(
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
                    let Ok(mut value) = rx.try_recv() else {
                        continue;
                    };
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
