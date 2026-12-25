use super::{inline_save_btn, SettingsPageView, SHORTCUT_ACTIONS};
use crate::components::app_tooltip;
use crate::i18n::ActiveI18n;
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    div, prelude::FluentBuilder as _, px, Context, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, SharedString, StatefulInteractiveElement, Styled,
};
use serde_json::json;

impl SettingsPageView {
    // Global Shortcuts Group (all 6 configurable actions with Click-to-Record capture)
    pub(super) fn render_shortcuts_group(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        self.render_group_card(
            "shortcuts",
            cx.t("networksettings", "shortcutsGroup"),
            cx,
            |this, cx| {
                let rec_active = this.recording_shortcut;
                div()
                    .when(rec_active.is_some(), |el| {
                        let mut key_ctx = gpui::KeyContext::default();
                        key_ctx.add("Input");
                        key_ctx.add("ShortcutRecorder");
                        el.key_context(key_ctx).on_mouse_down_out(cx.listener(
                            |this, _ev: &gpui::MouseDownEvent, _, cx| {
                                if this.recording_shortcut.take().is_some() {
                                    cx.notify();
                                }
                            },
                        ))
                    })
                    .track_focus(&this.shortcut_focus)
                    .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                        let Some(target_key) = this.recording_shortcut else {
                            return;
                        };
                        cx.stop_propagation();
                        let k = ev.keystroke.key.as_str();
                        if k.eq_ignore_ascii_case("escape") {
                            this.recording_shortcut = None;
                            cx.notify();
                            return;
                        }
                        if matches!(
                            k.to_ascii_lowercase().as_str(),
                            "control" | "shift" | "alt" | "meta" | "super" | "command"
                        ) {
                            return;
                        }
                        let mut parts: Vec<String> = Vec::new();
                        if ev.keystroke.modifiers.control {
                            parts.push("Ctrl".into());
                        }
                        if ev.keystroke.modifiers.alt {
                            parts.push("Alt".into());
                        }
                        if ev.keystroke.modifiers.shift {
                            parts.push("Shift".into());
                        }
                        if ev.keystroke.modifiers.platform {
                            parts.push("Super".into());
                        }
                        let key_up = if k.len() == 1 {
                            k.to_ascii_uppercase()
                        } else {
                            let mut chars = k.chars();
                            match chars.next() {
                                Some(c) => format!("{}{}", c.to_ascii_uppercase(), chars.as_str()),
                                None => return,
                            }
                        };
                        let is_fn = key_up.starts_with('F')
                            && key_up[1..].parse::<u8>().is_ok_and(|n| (1..=24).contains(&n));
                        if parts.is_empty() && !is_fn {
                            return;
                        }
                        parts.push(key_up);
                        let combo = parts.join("+");
                        if let Some(inp) = this.shortcut_inputs.get(target_key) {
                            inp.update(cx, |i, cx| i.set_value(combo.clone(), window, cx));
                        }
                        this.recording_shortcut = None;
                        cx.notify();
                    }))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_xs()
                            .text_color(p.muted_foreground)
                            .child(if rec_active.is_some() {
                                cx.t("networksettings", "shortcutRecordingHint")
                            } else {
                                cx.t("networksettings", "shortcutSaveHint")
                            }),
                    )
                    .children(SHORTCUT_ACTIONS.iter().filter_map(|(key, i18n_k)| {
                        let inp = this.shortcut_inputs.get(key)?.clone();
                        let inp_clr = inp.clone();
                        let st_clr = this.state.clone();
                        let k_s = (*key).to_string();
                        let key_static = *key;
                        let is_rec = rec_active == Some(key_static);
                        let current_val = inp.read(cx).value().trim().to_string();
                        let action_lbl = cx.t("networksettings", i18n_k);
                        let clear_tip = cx.t_args("networksettings", "shortcutClear", &[("action", &action_lbl)]);
                        let mono = crate::theme::mono_font(cx);
                        Some(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .justify_between()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(140.0))
                                        .text_xs()
                                        .text_color(p.foreground)
                                        .child(action_lbl),
                                )
                                .child(
                                    div()
                                        .min_w(px(0.0))
                                        .max_w_full()
                                        .flex()
                                        .flex_wrap()
                                        .items_center()
                                        .justify_end()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .id(SharedString::from(format!("rec-sc-{}", key_static)))
                                                .flex_shrink_0()
                                                .whitespace_nowrap()
                                                .min_w(px(160.0))
                                                .h(px(30.0))
                                                .px(px(10.0))
                                                .rounded(px(10.0))
                                                .bg(if is_rec { p.primary.opacity(0.16) } else { crate::components::tonal_well_bg(&p) })
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_xs()
                                                .font_family(mono)
                                                .text_color(if is_rec {
                                                    p.primary
                                                } else if current_val.is_empty() {
                                                    p.muted_foreground
                                                } else {
                                                    p.foreground
                                                })
                                                .cursor_pointer()
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    if this.recording_shortcut == Some(key_static) {
                                                        this.recording_shortcut = None;
                                                    } else {
                                                        this.recording_shortcut = Some(key_static);
                                                        window.focus(&this.shortcut_focus, cx);
                                                    }
                                                    cx.notify();
                                                }))
                                                .child(if is_rec {
                                                    cx.t("networksettings", "shortcutListening")
                                                } else if current_val.is_empty() {
                                                    cx.t("networksettings", "shortcutUnassigned")
                                                } else {
                                                    current_val
                                                }),
                                        )
                                        .child(
                                            div()
                                                .id(SharedString::from(format!("clr-sc-{}", *key)))
                                                .flex_shrink_0()
                                                .whitespace_nowrap()
                                                .px(px(8.0))
                                                .py(px(5.0))
                                                .rounded(px(6.0))
                                                .bg(p.muted)
                                                .text_size(px(11.0))
                                                .text_color(p.muted_foreground)
                                                .cursor_pointer()
                                                .tooltip(app_tooltip(clear_tip))
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    if this.recording_shortcut == Some(key_static) {
                                                        this.recording_shortcut = None;
                                                    }
                                                    inp_clr.update(cx, |i, cx| i.set_value("", window, cx));
                                                    let mut map = st_clr.read(cx).settings["general"]["shortcuts"]
                                                        .as_object()
                                                        .cloned()
                                                        .unwrap_or_default();
                                                    map.remove(&k_s);
                                                    st_clr.update(cx, |s, cx| {
                                                        s.save_settings_patch(json!({ "general": { "shortcuts": map } }), cx);
                                                    });
                                                    cx.notify();
                                                }))
                                                .child(cx.t("common", "clear")),
                                        ),
                                ),
                        )
                    }))
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .child(inline_save_btn(
                                &p,
                                "save-shortcuts",
                                cx.t("common", "save"),
                                cx.listener(|this, _, _, cx| {
                                    this.recording_shortcut = None;
                                    let mut map = serde_json::Map::new();
                                    for (k, inp) in &this.shortcut_inputs {
                                        let v = inp.read(cx).value().trim().to_string();
                                        if !v.is_empty() {
                                            map.insert((*k).to_string(), json!(v));
                                        }
                                    }
                                    this.state.update(cx, |s, cx| {
                                        s.save_settings_with_toast(
                                            json!({ "general": { "shortcuts": map } }),
                                            cx,
                                        );
                                    });
                                }),
                            )),
                    )
            },
        )
    }
}
