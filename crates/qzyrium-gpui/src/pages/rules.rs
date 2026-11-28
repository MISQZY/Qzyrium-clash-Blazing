//! RulesPage with virtualized rule list, RuleCreatePanel, RuleYamlPanel, and SplitTunnelingDialog.

use crate::components::lucide_icon;
use crate::i18n::ActiveI18n;
use crate::state::AppState;
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder as _, px, uniform_list,
};
use gpui_component::StyledExt;
use gpui_component::input::{Editor, EditorState, Input, InputState};

pub struct RulesPageView {
    pub state: Entity<AppState>,
    pub search_input: Entity<InputState>,
    pub payload_input: Entity<InputState>,
    pub edit_payload_input: Entity<InputState>,
    pub yaml_editor: Entity<EditorState>,
    pub split_process_input: Entity<InputState>,
    last_edit_idx: Option<usize>,
}

impl RulesPageView {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Filter rules..."));
        let payload_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("example.com or 192.168.0.0/16"));
        let edit_payload_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Rule payload..."));
        let yaml_editor = cx.new(|cx| EditorState::new(window, cx).language("yaml"));
        let split_process_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("chrome.exe"));
        Self {
            state,
            search_input,
            payload_input,
            edit_payload_input,
            yaml_editor,
            split_process_input,
            last_edit_idx: None,
        }
    }

    pub fn render_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let query = self.search_input.read(cx).value().to_lowercase();
        let (yaml_mode, split_open, rule_type, rule_target, editing_idx, editing_target, filtered) = {
            let s = self.state.read(cx);
            let f: Vec<_> = s
                .rules
                .iter()
                .filter(|r| {
                    if query.is_empty() {
                        return true;
                    }
                    r.rule_type.to_lowercase().contains(&query)
                        || r.payload.to_lowercase().contains(&query)
                        || r.proxy.to_lowercase().contains(&query)
                })
                .cloned()
                .collect();
            (
                s.rules_ui.yaml_mode,
                s.rules_ui.split_tunneling_open,
                s.rules_ui.new_rule_type.clone(),
                s.rules_ui.new_rule_target.clone(),
                s.rules_ui.editing_rule_idx,
                s.rules_ui.editing_rule_target.clone(),
                f,
            )
        };

        if editing_idx != self.last_edit_idx {
            self.last_edit_idx = editing_idx;
            if let Some(idx) = editing_idx {
                if let Some(rule) = filtered.get(idx) {
                    let payload_val = rule.payload.clone();
                    self.edit_payload_input
                        .update(cx, |i, cx| i.set_value(payload_val, window, cx));
                }
            }
        }

        let total = filtered.len();
        let split_ent = self.state.clone();
        let mode_list_ent = self.state.clone();
        let mode_yaml_ent = self.state.clone();
        let refresh_ent = self.state.clone();
        let type_ent = self.state.clone();
        let target_ent = self.state.clone();
        let add_ent = self.state.clone();
        let payload_inp = self.payload_input.clone();

        let rule_types = [
            "DOMAIN-SUFFIX",
            "DOMAIN",
            "DOMAIN-KEYWORD",
            "IP-CIDR",
            "PROCESS-NAME",
        ];
        let rule_targets = ["DIRECT", "REJECT", "PROXY"];

        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .px(px(24.0))
            .py(px(16.0))
            // Header
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .text_xl()
                                    .font_semibold()
                                    .text_color(p.foreground)
                                    .child(cx.t("common", "rules")),
                            )
                            .child(
                                div()
                                    .px(px(8.0))
                                    .py(px(2.0))
                                    .rounded_full()
                                    .bg(p.muted)
                                    .text_xs()
                                    .text_color(p.muted_foreground)
                                    .child(format!("{}", total)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("rules-split-btn")
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .px(px(10.0))
                                    .py(px(6.0))
                                    .rounded(px(8.0))
                                    .border_1()
                                    .border_color(p.border)
                                    .bg(p.card)
                                    .text_xs()
                                    .text_color(p.foreground)
                                    .cursor_pointer()
                                    .hover(move |st| st.bg(p.muted))
                                    .on_click(move |_, _, cx| {
                                        split_ent.update(cx, |s, cx| {
                                            s.rules_ui.split_tunneling_open = true;
                                            cx.notify();
                                        });
                                    })
                                    .child(lucide_icon("git-branch", px(13.0), p.muted_foreground))
                                    .child(cx.t("rules", "splitTunneling")),
                            )
                            .child(
                                div()
                                    .flex()
                                    .p(px(3.0))
                                    .rounded(px(8.0))
                                    .border_1()
                                    .border_color(p.border)
                                    .bg(p.card)
                                    .gap(px(2.0))
                                    .child(
                                        div()
                                            .id("rules-mode-list")
                                            .px(px(10.0))
                                            .py(px(4.0))
                                            .rounded(px(6.0))
                                            .text_xs()
                                            .cursor_pointer()
                                            .bg(if !yaml_mode {
                                                p.primary.opacity(0.15)
                                            } else {
                                                gpui::transparent_black()
                                            })
                                            .text_color(if !yaml_mode {
                                                p.primary
                                            } else {
                                                p.muted_foreground
                                            })
                                            .on_click(move |_, _, cx| {
                                                mode_list_ent.update(cx, |s, cx| {
                                                    s.rules_ui.yaml_mode = false;
                                                    cx.notify();
                                                });
                                            })
                                            .child("List"),
                                    )
                                    .child(
                                        div()
                                            .id("rules-mode-yaml")
                                            .px(px(10.0))
                                            .py(px(4.0))
                                            .rounded(px(6.0))
                                            .text_xs()
                                            .cursor_pointer()
                                            .bg(if yaml_mode {
                                                p.primary.opacity(0.15)
                                            } else {
                                                gpui::transparent_black()
                                            })
                                            .text_color(if yaml_mode {
                                                p.primary
                                            } else {
                                                p.muted_foreground
                                            })
                                            .on_click(move |_, _, cx| {
                                                mode_yaml_ent.update(cx, |s, cx| {
                                                    s.rules_ui.yaml_mode = true;
                                                    cx.notify();
                                                });
                                            })
                                            .child("YAML"),
                                    ),
                            )
                            .child(
                                div()
                                    .id("rules-refresh")
                                    .p(px(7.0))
                                    .rounded(px(8.0))
                                    .border_1()
                                    .border_color(p.border)
                                    .bg(p.card)
                                    .cursor_pointer()
                                    .hover(move |st| st.bg(p.muted))
                                    .on_click(move |_, _, cx| {
                                        refresh_ent.update(cx, |s, cx| s.fetch_rules(cx));
                                    })
                                    .child(lucide_icon("refresh-cw", px(14.0), p.foreground)),
                            ),
                    ),
            )
            // RuleCreatePanel
            .child(
                div()
                    .p(px(12.0))
                    .rounded(px(12.0))
                    .border_1()
                    .border_color(p.border)
                    .bg(p.card)
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id("rule-type-cycle")
                            .px(px(10.0))
                            .py(px(7.0))
                            .rounded(px(8.0))
                            .border_1()
                            .border_color(p.border)
                            .bg(p.background)
                            .text_xs()
                            .font_medium()
                            .text_color(p.foreground)
                            .cursor_pointer()
                            .on_click(move |_, _, cx| {
                                type_ent.update(cx, |s, cx| {
                                    let idx = rule_types
                                        .iter()
                                        .position(|t| *t == s.rules_ui.new_rule_type)
                                        .unwrap_or(0);
                                    s.rules_ui.new_rule_type =
                                        rule_types[(idx + 1) % rule_types.len()].to_string();
                                    cx.notify();
                                });
                            })
                            .child(rule_type.clone()),
                    )
                    .child(div().flex_1().child(Input::new(&self.payload_input)))
                    .child(
                        div()
                            .id("rule-target-cycle")
                            .px(px(10.0))
                            .py(px(7.0))
                            .rounded(px(8.0))
                            .border_1()
                            .border_color(p.border)
                            .bg(p.background)
                            .text_xs()
                            .font_medium()
                            .text_color(p.primary)
                            .cursor_pointer()
                            .on_click(move |_, _, cx| {
                                target_ent.update(cx, |s, cx| {
                                    let idx = rule_targets
                                        .iter()
                                        .position(|t| *t == s.rules_ui.new_rule_target)
                                        .unwrap_or(0);
                                    s.rules_ui.new_rule_target =
                                        rule_targets[(idx + 1) % rule_targets.len()].to_string();
                                    cx.notify();
                                });
                            })
                            .child(rule_target.clone()),
                    )
                    .child(
                        div()
                            .id("rule-add-btn")
                            .px(px(14.0))
                            .py(px(7.0))
                            .rounded(px(8.0))
                            .bg(p.primary)
                            .text_xs()
                            .font_medium()
                            .text_color(p.primary_foreground)
                            .cursor_pointer()
                            .on_click(move |_, _, cx| {
                                let payload = payload_inp.read(cx).value().trim().to_string();
                                if payload.is_empty() {
                                    return;
                                }
                                add_ent.update(cx, |s, cx| {
                                    let rt = s.rules_ui.new_rule_type.clone();
                                    let tgt = s.rules_ui.new_rule_target.clone();
                                    s.add_rule_and_persist(rt, payload, tgt, cx);
                                });
                            })
                            .child(cx.t("rules", "add")),
                    ),
            )
            // Search or YAML editor
            .when(!yaml_mode, |el| {
                el.child(div().w(px(300.0)).child(Input::new(&self.search_input)))
            })
            .child(if yaml_mode {
                div()
                    .flex_1()
                    .min_h(px(0.0))
                    .child(Editor::new(&self.yaml_editor).h_full())
                    .into_any_element()
            } else if filtered.is_empty() {
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_sm()
                    .text_color(p.muted_foreground)
                    .child(cx.t("rules", "noRules"))
                    .into_any_element()
            } else {
                let rules_state_ent = self.state.clone();
                let edit_inp = self.edit_payload_input.clone();
                let ed_idx = editing_idx;
                let ed_tgt = editing_target.clone();
                div()
                    .flex_1()
                    .min_h(px(0.0))
                    .rounded(px(12.0))
                    .border_1()
                    .border_color(p.border)
                    .bg(p.card)
                    .p(px(8.0))
                    .child({
                        let list_rules = filtered.clone();
                        let list_ent = rules_state_ent.clone();
                        uniform_list("rules-list", total, move |range, _window, _cx| {
                            range
                                .map(|idx| {
                                    let r = &list_rules[idx];
                                    div()
                                        .id(("rule-row", idx))
                                        .px(px(10.0))
                                        .py(px(6.0))
                                        .border_b_1()
                                        .border_color(p.border.opacity(0.5))
                                        .flex()
                                        .items_center()
                                        .gap(px(10.0))
                                        .text_xs()
                                        .child(
                                            div()
                                                .w(px(128.0))
                                                .flex_shrink_0()
                                                .px(px(6.0))
                                                .py(px(2.0))
                                                .rounded(px(4.0))
                                                .bg(p.muted)
                                                .text_size(px(10.0))
                                                .font_semibold()
                                                .text_color(p.muted_foreground)
                                                .child(r.rule_type.clone()),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .text_color(p.foreground)
                                                .child(r.payload.clone()),
                                        )
                                        .child(
                                            div()
                                                .px(px(8.0))
                                                .py(px(2.0))
                                                .rounded(px(6.0))
                                                .bg(p.primary.opacity(0.12))
                                                .text_size(px(11.0))
                                                .font_medium()
                                                .text_color(p.primary)
                                                .child(r.proxy.clone()),
                                        )
                                        .child(
                                            div()
                                                .id(("rule-edit", idx))
                                                .p(px(4.0))
                                                .rounded(px(4.0))
                                                .cursor_pointer()
                                                .hover(move |st| st.bg(p.muted))
                                                .on_click({
                                                    let ed_ent = list_ent.clone();
                                                    let cur_tgt = r.proxy.clone();
                                                    move |_, _, cx| {
                                                        ed_ent.update(cx, |s, cx| {
                                                            s.rules_ui.editing_rule_idx = Some(idx);
                                                            s.rules_ui.editing_rule_target =
                                                                cur_tgt.clone();
                                                            cx.notify();
                                                        });
                                                    }
                                                })
                                                .child(lucide_icon(
                                                    "pencil",
                                                    px(12.0),
                                                    p.muted_foreground,
                                                )),
                                        )
                                        .child(
                                            div()
                                                .id(("rule-del", idx))
                                                .p(px(4.0))
                                                .rounded(px(4.0))
                                                .cursor_pointer()
                                                .hover(move |st| st.bg(p.destructive.opacity(0.15)))
                                                .on_click({
                                                    let del_ent = list_ent.clone();
                                                    move |_, _, cx| {
                                                        del_ent.update(cx, |s, cx| {
                                                            s.delete_rule_and_persist(idx, cx);
                                                        });
                                                    }
                                                })
                                                .child(lucide_icon(
                                                    "trash-2",
                                                    px(12.0),
                                                    p.muted_foreground,
                                                )),
                                        )
                                })
                                .collect()
                        })
                        .size_full()
                    })
                    .when_some(ed_idx, |wrap, idx| {
                        let save_ent = rules_state_ent.clone();
                        let cancel_ent = rules_state_ent.clone();
                        let cyc_ent = rules_state_ent.clone();
                        let rt_orig = filtered
                            .get(idx)
                            .map(|r| r.rule_type.clone())
                            .unwrap_or_else(|| "DOMAIN-SUFFIX".into());
                        let inp_c = edit_inp.clone();
                        let tgt_disp = if ed_tgt.is_empty() {
                            "DIRECT".to_string()
                        } else {
                            ed_tgt.clone()
                        };
                        wrap.child(
                            div()
                                .mt(px(8.0))
                                .p(px(10.0))
                                .rounded(px(10.0))
                                .border_1()
                                .border_color(p.primary.opacity(0.5))
                                .bg(p.card)
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_semibold()
                                        .text_color(p.primary)
                                        .child(format!("Edit #{}: {}", idx + 1, rt_orig)),
                                )
                                .child(div().flex_1().child(Input::new(&edit_inp)))
                                .child(
                                    div()
                                        .id("edit-rule-tgt")
                                        .px(px(10.0))
                                        .py(px(6.0))
                                        .rounded(px(6.0))
                                        .border_1()
                                        .border_color(p.border)
                                        .text_xs()
                                        .cursor_pointer()
                                        .on_click(move |_, _, cx| {
                                            cyc_ent.update(cx, |s, cx| {
                                                let next = match s.rules_ui.editing_rule_target.as_str() {
                                                    "DIRECT" => "REJECT",
                                                    "REJECT" => "PROXY",
                                                    _ => "DIRECT",
                                                };
                                                s.rules_ui.editing_rule_target = next.to_string();
                                                cx.notify();
                                            });
                                        })
                                        .child(tgt_disp.clone()),
                                )
                                .child(
                                    div()
                                        .id("edit-rule-save")
                                        .px(px(12.0))
                                        .py(px(6.0))
                                        .rounded(px(6.0))
                                        .bg(p.primary)
                                        .text_xs()
                                        .text_color(p.primary_foreground)
                                        .cursor_pointer()
                                        .on_click(move |_, _, cx| {
                                            let val = inp_c.read(cx).value().trim().to_string();
                                            if !val.is_empty() {
                                                save_ent.update(cx, |s, cx| {
                                                    let tgt = s.rules_ui.editing_rule_target.clone();
                                                    s.update_rule_and_persist(
                                                        idx,
                                                        rt_orig.clone(),
                                                        val,
                                                        tgt,
                                                        cx,
                                                    );
                                                });
                                            }
                                        })
                                        .child(cx.t("common", "save")),
                                )
                                .child(
                                    div()
                                        .id("edit-rule-cancel")
                                        .px(px(10.0))
                                        .py(px(6.0))
                                        .rounded(px(6.0))
                                        .border_1()
                                        .border_color(p.border)
                                        .text_xs()
                                        .cursor_pointer()
                                        .on_click(move |_, _, cx| {
                                            cancel_ent.update(cx, |s, cx| {
                                                s.rules_ui.editing_rule_idx = None;
                                                cx.notify();
                                            });
                                        })
                                        .child(cx.t("app", "cancel")),
                                ),
                        )
                    })
                    .into_any_element()
            })
            // SplitTunnelingDialog
            .when(split_open, |el| {
                let close_ent = self.state.clone();
                let add_proc_ent = self.state.clone();
                let proc_inp = self.split_process_input.clone();
                el.child(
                    div()
                        .id("split-tunnel-backdrop")
                        .absolute()
                        .inset_0()
                        .bg(gpui::black().opacity(0.55))
                        .flex()
                        .items_center()
                        .justify_center()
                        .on_click(move |_, _, cx| {
                            close_ent.update(cx, |s, cx| {
                                s.rules_ui.split_tunneling_open = false;
                                cx.notify();
                            });
                        })
                        .child(
                            div()
                                .id("split-tunnel-card")
                                .w(px(460.0))
                                .p(px(20.0))
                                .rounded(px(16.0))
                                .bg(p.popover)
                                .border_1()
                                .border_color(p.border)
                                .shadow_lg()
                                .flex()
                                .flex_col()
                                .gap(px(12.0))
                                .on_click(|_, _, cx| cx.stop_propagation())
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .text_base()
                                                .font_semibold()
                                                .text_color(p.foreground)
                                                .child(cx.t("rules", "splitTunneling")),
                                        )
                                        .child(
                                            div()
                                                .id("split-close")
                                                .p(px(4.0))
                                                .rounded(px(6.0))
                                                .cursor_pointer()
                                                .on_click({
                                                    let c = self.state.clone();
                                                    move |_, _, cx| {
                                                        c.update(cx, |s, cx| {
                                                            s.rules_ui.split_tunneling_open = false;
                                                            cx.notify();
                                                        });
                                                    }
                                                })
                                                .child(lucide_icon(
                                                    "x",
                                                    px(16.0),
                                                    p.muted_foreground,
                                                )),
                                        ),
                                )
                                .child(Input::new(&self.split_process_input))
                                .child(
                                    div()
                                        .flex()
                                        .justify_end()
                                        .child(
                                            div()
                                                .id("split-add-proc")
                                                .px(px(14.0))
                                                .py(px(7.0))
                                                .rounded(px(8.0))
                                                .bg(p.primary)
                                                .text_xs()
                                                .font_medium()
                                                .text_color(p.primary_foreground)
                                                .cursor_pointer()
                                                .on_click(move |_, _, cx| {
                                                    let proc_name = proc_inp
                                                        .read(cx)
                                                        .value()
                                                        .trim()
                                                        .to_string();
                                                    if proc_name.is_empty() {
                                                        return;
                                                    }
                                                    add_proc_ent.update(cx, |s, cx| {
                                                        s.rules.insert(
                                                            0,
                                                            qzyrium_core::RuleItem {
                                                                rule_type: "PROCESS-NAME".into(),
                                                                payload: proc_name,
                                                                proxy: "DIRECT".into(),
                                                            },
                                                        );
                                                        s.rules_ui.split_tunneling_open = false;
                                                        cx.notify();
                                                    });
                                                })
                                                .child(cx.t("rules", "add")),
                                        ),
                                ),
                        ),
                )
            })
    }
}
