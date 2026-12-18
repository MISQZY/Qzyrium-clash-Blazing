use super::ProfilesPageView;
use crate::components::form::emoji_select;
use crate::components::{lucide_icon, modal_backdrop};
use crate::i18n::ActiveI18n;
use crate::state::{AppState, ToastKind};
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    App, Context, Focusable, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use gpui_component::button::Button;
use gpui_component::input::{Editor, Input};
use gpui_component::menu::{DropdownMenu, PopupMenuItem};
use qzyrium_core::rule_editor::{
    RULE_DEFINITIONS, VisualRuleItem, convert_visual_rule_to_string, parse_yaml_to_visual_rules,
    serialize_rules_to_yaml, supports_no_resolve, supports_src, validate_rule_payload,
    validate_rule_proxy,
};
use std::rc::Rc;

impl ProfilesPageView {
    /// Two-pane Visual (all 33 Mihomo rule types) + YAML per-profile non-destructive Rule Editor Dialog.
    pub(super) fn render_profile_rule_editor_dialog(
        &mut self,
        profile_name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let vw = window.viewport_size().width;
        let vh = window.viewport_size().height;
        let is_narrow = vw < px(860.0);
        let left_panel_w = if vw < px(1040.0) { px(264.0) } else { px(304.0) };
        let dialog_pad = if is_narrow { px(12.0) } else { px(18.0) };

        let s = self.state.read(cx);
        let rules = s.visual_rules.clone();
        let targets = s.rule_editor_targets.clone();
        let emoji_rc = Rc::new(s.emoji_paths.clone());
        let rule_editor_error = s.rule_editor_error.clone();
        let discard_confirm = self.rule_discard_confirm;
        let yaml_mode = self.rule_yaml_mode;
        let cur_type_idx = self.rule_type_idx % RULE_DEFINITIONS.len();
        let def = RULE_DEFINITIONS[cur_type_idx];
        let selected_target = targets
            .get(self.rule_target_idx % targets.len().max(1))
            .cloned()
            .unwrap_or_else(|| "DIRECT".to_string());
        let search_q = self.rule_search_input.read(cx).value().trim().to_ascii_lowercase();
        let custom_count = rules.iter().filter(|r| r.is_custom && !r.is_deleted).count();
        let deleted_count = rules.iter().filter(|r| r.is_deleted).count();

        let filtered_indices: Vec<usize> = rules
            .iter()
            .enumerate()
            .filter_map(|(orig_idx, r)| {
                if search_q.is_empty()
                    || convert_visual_rule_to_string(r)
                        .to_ascii_lowercase()
                        .contains(&search_q)
                {
                    Some(orig_idx)
                } else {
                    None
                }
            })
            .collect();
        let list_len = filtered_indices.len();
        let new_list_key = (list_len, search_q.clone());
        if self.rule_list_key.as_ref() != Some(&new_list_key) {
            self.rule_list_state.reset(list_len);
            self.rule_list_key = Some(new_list_key);
        }

        let st_err_clear = self.state.clone();
        let st_save = self.state.clone();
        let view_type = cx.entity().clone();
        let view_target = cx.entity().clone();
        let create_expanded = !is_narrow || self.rule_create_expanded_narrow;

        modal_backdrop("prof-rule-ed-backdrop", self.state.read(cx).closing_dialog,
                div()
                    .w((vw - px(16.0)).max(px(280.0)).min(px(1152.0)))
                    .max_w_full()
                    .h((vh - px(16.0)).max(px(300.0)).min(vh * 0.94))
                    .max_h_full()
                    .overflow_hidden()
                    .p(dialog_pad)
                    .rounded(px(12.0))
                    .bg(p.card)
                    .border_1()
                    .border_color(p.border)
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    // Header + Visual / YAML mode switcher (wraps cleanly on narrow screens)
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(160.0))
                                    .overflow_hidden()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w(px(0.0))
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_sm()
                                            .font_semibold()
                                            .text_color(p.foreground)
                                            .child(crate::components::flag_text(&format!("{} — {}", cx.t("profiles", "editRules"), profile_name))),
                                    )
                                    .when(custom_count > 0, |r| {
                                        r.child(
                                            div()
                                                .flex_shrink_0()
                                                .px(px(6.0))
                                                .py(px(1.0))
                                                .rounded(px(5.0))
                                                .bg(p.success.opacity(0.15))
                                                .text_size(px(10.5))
                                                .font_family("Consolas")
                                                .text_color(p.success)
                                                .child(format!("+{}", custom_count)),
                                        )
                                    })
                                    .when(deleted_count > 0, |r| {
                                        r.child(
                                            div()
                                                .flex_shrink_0()
                                                .px(px(6.0))
                                                .py(px(1.0))
                                                .rounded(px(5.0))
                                                .bg(p.destructive.opacity(0.15))
                                                .text_size(px(10.5))
                                                .font_family("Consolas")
                                                .text_color(p.destructive)
                                                .child(format!("-{}", deleted_count)),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .flex()
                                            .p(px(2.0))
                                            .rounded(px(7.0))
                                            .bg(p.background)
                                            .border_1()
                                            .border_color(p.border)
                                            .child(
                                                div()
                                                    .id("re-mode-visual")
                                                    .px(px(8.0))
                                                    .py(px(4.0))
                                                    .rounded(px(5.0))
                                                    .text_xs()
                                                    .whitespace_nowrap()
                                                    .cursor_pointer()
                                                    .when(!yaml_mode, |b| b.bg(p.card).font_medium().text_color(p.primary))
                                                    .when(yaml_mode, |b| b.text_color(p.muted_foreground))
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        if this.rule_yaml_mode {
                                                            let yaml = this.rule_yaml_input.read(cx).value().to_string();
                                                            if yaml == this.rule_yaml_snapshot {
                                                                this.rule_yaml_mode = false;
                                                                cx.notify();
                                                                return;
                                                            }
                                                            let base = this.state.read(cx).visual_base_rules.clone();
                                                            match parse_yaml_to_visual_rules(&yaml, &base) {
                                                                Ok(parsed) => {
                                                                    this.state.update(cx, |s, cx| {
                                                                        s.visual_rules = parsed;
                                                                        s.sync_rule_editor_dirty();
                                                                        cx.notify();
                                                                    });
                                                                    this.editing_rule_id = None;
                                                                    this.closing_edit_rule_id = None;
                                                                    this.edit_anim_gen = this.edit_anim_gen.wrapping_add(1);
                                                                    this.rule_list_key = None;
                                                                    this.rule_yaml_mode = false;
                                                                }
                                                                Err(e) => {
                                                                    this.state.update(cx, |s, cx| {
                                                                        s.push_toast(e, ToastKind::Error, cx);
                                                                    });
                                                                }
                                                            }
                                                            cx.notify();
                                                        }
                                                    }))
                                                    .child(cx.t("profiles", "visualMode")),
                                            )
                                            .child(
                                                div()
                                                    .id("re-mode-yaml")
                                                    .px(px(8.0))
                                                    .py(px(4.0))
                                                    .rounded(px(5.0))
                                                    .text_xs()
                                                    .whitespace_nowrap()
                                                    .cursor_pointer()
                                                    .when(yaml_mode, |b| b.bg(p.card).font_medium().text_color(p.primary))
                                                    .when(!yaml_mode, |b| b.text_color(p.muted_foreground))
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        if !this.rule_yaml_mode {
                                                            let yaml = serialize_rules_to_yaml(&this.state.read(cx).visual_rules);
                                                            this.rule_yaml_input.update(cx, |inp, cx| {
                                                                inp.set_value(yaml, window, cx);
                                                            });
                                                            this.rule_yaml_snapshot = this.rule_yaml_input.read(cx).value().to_string();
                                                            this.editing_rule_id = None;
                                                            this.closing_edit_rule_id = None;
                                                            this.edit_anim_gen = this.edit_anim_gen.wrapping_add(1);
                                                            this.rule_yaml_mode = true;
                                                            cx.notify();
                                                        }
                                                    }))
                                                    .child(cx.t("profiles", "yamlMode")),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .id("re-close-x")
                                            .p(px(6.0))
                                            .rounded(px(6.0))
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                let dirty = this.is_rule_editor_dirty(cx);
                                                if dirty && !this.rule_discard_confirm {
                                                    this.rule_discard_confirm = true;
                                                    cx.notify();
                                                } else {
                                                    this.rule_discard_confirm = false;
                                                    this.state.update(cx, |s, cx| {
                                                        s.close_active_modal(cx);
                                                    });
                                                }
                                            }))
                                            .child(lucide_icon("x", px(16.0), p.muted_foreground)),
                                    ),
                            ),
                    )
                    .when_some(rule_editor_error, |dlg, err_msg| {
                        dlg.child(
                            div()
                                .px(px(12.0))
                                .py(px(8.0))
                                .rounded(px(8.0))
                                .bg(p.destructive.opacity(0.1))
                                .border_1()
                                .border_color(p.destructive.opacity(0.35))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .text_xs()
                                        .text_color(p.destructive)
                                        .child(err_msg),
                                )
                                .child(
                                    div()
                                        .id("re-err-dismiss")
                                        .p(px(4.0))
                                        .rounded(px(4.0))
                                        .cursor_pointer()
                                        .on_click(move |_, _, cx| {
                                            st_err_clear.update(cx, |s, cx| {
                                                s.rule_editor_error = None;
                                                cx.notify();
                                            });
                                        })
                                        .child(lucide_icon("x", px(13.0), p.destructive)),
                                ),
                        )
                    })
                    // Main body: Responsive Visual (two-pane wide / stacked narrow) OR YAML Editor
                    .child(
                        div()
                            .flex_1()
                            .min_h(px(0.0))
                            .flex()
                            .when(yaml_mode, |body| {
                                body.child(div().flex_1().h_full().child(Editor::new(&self.rule_yaml_input).h_full()))
                            })
                            .when(!yaml_mode, |body| {
                                let targets_menu = targets.clone();
                                let selected_target_menu = selected_target.clone();
                                let p_h1 = p.clone();
                                let p_h2 = p.clone();
                                let p_tog = p.clone();
                                body
                                    .when(is_narrow, |b| b.flex_col().gap(px(8.0)))
                                    .when(!is_narrow, |b| b.flex_row().gap(px(14.0)))
                                    // Create Rule Panel (left column on wide screens, collapsible bar on narrow screens)
                                    .child(
                                        div()
                                            .id("re-left-create-panel")
                                            .when(!is_narrow, |el| el.w(left_panel_w).flex_shrink_0().self_start().p(px(14.0)))
                                            .when(is_narrow, |el| el.w_full().flex_shrink_0().p(px(10.0)))
                                            .rounded(px(10.0))
                                            .bg(p.background)
                                            .border_1()
                                            .border_color(p.border)
                                            .flex()
                                            .flex_col()
                                            .gap(px(10.0))
                                            .when(is_narrow, |col| {
                                                col.child(
                                                    div()
                                                        .id("re-toggle-create-narrow")
                                                        .flex()
                                                        .items_center()
                                                        .justify_between()
                                                        .cursor_pointer()
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.rule_create_expanded_narrow = !this.rule_create_expanded_narrow;
                                                            cx.notify();
                                                        }))
                                                        .child(
                                                            div()
                                                                .flex()
                                                                .items_center()
                                                                .gap(px(6.0))
                                                                .text_xs()
                                                                .font_medium()
                                                                .text_color(p_tog.foreground)
                                                                .child(lucide_icon("plus", px(13.0), p_tog.primary))
                                                                .child(cx.t("profiles", "addRule")),
                                                        )
                                                        .child(lucide_icon(
                                                            if create_expanded { "chevron-up" } else { "chevron-down" },
                                                            px(14.0),
                                                            p_tog.muted_foreground,
                                                        )),
                                                )
                                            })
                                            .when(create_expanded, |col| {
                                                col
                                                    // Rule Type selector (all 33 types)
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .flex_col()
                                                            .gap(px(4.0))
                                                            .child(
                                                                div()
                                                                    .text_xs()
                                                                    .text_color(p.muted_foreground)
                                                                    .child(cx.t("profiles", "ruleType")),
                                                            )
                                                            .child(
                                                                Button::new("re-type-select")
                                                                    .w_full()
                                                                    .h(px(32.0))
                                                                    .px(px(10.0))
                                                                    .text_xs()
                                                                    .font_family("Consolas")
                                                                    .outline()
                                                                    .dropdown_caret(true)
                                                                    .label(def.name)
                                                                    .dropdown_menu(move |mut menu, _, _| {
                                                                        menu = menu
                                                                            .min_w(px(220.0))
                                                                            .max_h(px(260.0))
                                                                            .scrollable(true);
                                                                        for (i, d) in RULE_DEFINITIONS.iter().enumerate() {
                                                                            let view_c = view_type.clone();
                                                                            menu = menu.item(
                                                                                PopupMenuItem::new(d.name)
                                                                                    .checked(i == cur_type_idx)
                                                                                    .on_click(move |_, _, cx| {
                                                                                        view_c.update(cx, |this, cx| {
                                                                                            this.rule_type_idx = i;
                                                                                            if !supports_no_resolve(d.name) {
                                                                                                this.rule_no_resolve = false;
                                                                                            }
                                                                                            if !supports_src(d.name) {
                                                                                                this.rule_src = false;
                                                                                            }
                                                                                            cx.notify();
                                                                                        });
                                                                                    }),
                                                                            );
                                                                        }
                                                                        menu
                                                                    }),
                                                            ),
                                                    )
                                                    // Payload input
                                                    .when(def.name != "MATCH", |col| {
                                                        col.child(
                                                            div()
                                                                .flex()
                                                                .flex_col()
                                                                .gap(px(4.0))
                                                                .child(
                                                                    div()
                                                                        .text_xs()
                                                                        .text_color(p.muted_foreground)
                                                                        .child(format!("{} ({})", cx.t("profiles", "payload"), def.example)),
                                                                )
                                                                .child(
                                                                    Input::new(&self.rule_payload_input)
                                                                        .text_xs()
                                                                        .py(px(4.0))
                                                                        .min_h(px(32.0))
                                                                        .flex_shrink_0(),
                                                                ),
                                                        )
                                                    })
                                                    // Target selector dropdown (real proxy groups + builtins, with SVG flags)
                                                    .child({
                                                        let emoji_menu = emoji_rc.clone();
                                                        div()
                                                            .flex()
                                                            .flex_col()
                                                            .gap(px(4.0))
                                                            .child(
                                                                div()
                                                                    .text_xs()
                                                                    .text_color(p.muted_foreground)
                                                                    .child(cx.t("profiles", "proxyTarget")),
                                                            )
                                                            .child(emoji_select(
                                                                "re-target-select",
                                                                selected_target_menu,
                                                                targets_menu,
                                                                emoji_menu,
                                                                None,
                                                                px(32.0),
                                                                px(220.0),
                                                                move |i, _, cx| {
                                                                    view_target.update(cx, |this, cx| {
                                                                        this.rule_target_idx = i;
                                                                        cx.notify();
                                                                    });
                                                                },
                                                            ))
                                                    })
                                                    // no-resolve / src switches
                                                    .when(supports_no_resolve(def.name) || supports_src(def.name), |col| {
                                                        let nr = self.rule_no_resolve;
                                                        let sr = self.rule_src;
                                                        col.child(
                                                            div()
                                                                .flex()
                                                                .flex_wrap()
                                                                .gap(px(6.0))
                                                                .when(supports_no_resolve(def.name), |r| {
                                                                    r.child(
                                                                        div()
                                                                            .id("re-no-resolve")
                                                                            .px(px(9.0))
                                                                            .py(px(4.0))
                                                                            .rounded(px(6.0))
                                                                            .bg(if nr { p.primary.opacity(0.15) } else { p.card })
                                                                            .border_1()
                                                                            .border_color(if nr { p.primary } else { p.border })
                                                                            .text_size(px(11.0))
                                                                            .text_color(if nr { p.primary } else { p.muted_foreground })
                                                                            .cursor_pointer()
                                                                            .on_click(cx.listener(|this, _, _, cx| {
                                                                                this.rule_no_resolve = !this.rule_no_resolve;
                                                                                cx.notify();
                                                                            }))
                                                                            .child(cx.t("profiles", "noResolve")),
                                                                    )
                                                                })
                                                                .when(supports_src(def.name), |r| {
                                                                    r.child(
                                                                        div()
                                                                            .id("re-src")
                                                                            .px(px(9.0))
                                                                            .py(px(4.0))
                                                                            .rounded(px(6.0))
                                                                            .bg(if sr { p.primary.opacity(0.15) } else { p.card })
                                                                            .border_1()
                                                                            .border_color(if sr { p.primary } else { p.border })
                                                                            .text_size(px(11.0))
                                                                            .text_color(if sr { p.primary } else { p.muted_foreground })
                                                                            .cursor_pointer()
                                                                            .on_click(cx.listener(|this, _, _, cx| {
                                                                                this.rule_src = !this.rule_src;
                                                                                cx.notify();
                                                                            }))
                                                                            .child(cx.t("profiles", "src")),
                                                                    )
                                                                }),
                                                        )
                                                    })
                                                    // Prepend & Append buttons
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .gap(px(8.0))
                                                            .pt(px(8.0))
                                                            .border_t_1()
                                                            .border_color(p.border.opacity(0.6))
                                                            .child(
                                                                div()
                                                                    .id("re-add-prepend")
                                                                    .flex_1()
                                                                    .h(px(32.0))
                                                                    .rounded(px(7.0))
                                                                    .bg(p.primary)
                                                                    .hover(move |st| st.bg(p_h1.primary.opacity(0.88)))
                                                                    .flex()
                                                                    .items_center()
                                                                    .justify_center()
                                                                    .text_xs()
                                                                    .font_medium()
                                                                    .text_color(p.primary_foreground)
                                                                    .cursor_pointer()
                                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                                        this.insert_new_visual_rule("top", window, cx);
                                                                    }))
                                                                    .child(cx.t("profiles", "addRulePrepend")),
                                                            )
                                                            .child(
                                                                div()
                                                                    .id("re-add-append")
                                                                    .flex_1()
                                                                    .h(px(32.0))
                                                                    .rounded(px(7.0))
                                                                    .bg(p.muted)
                                                                    .border_1()
                                                                    .border_color(p.border)
                                                                    .hover(move |st| st.bg(crate::theme::mix_hsla(p_h2.foreground, 0.08, p_h2.muted)))
                                                                    .flex()
                                                                    .items_center()
                                                                    .justify_center()
                                                                    .text_xs()
                                                                    .font_medium()
                                                                    .text_color(p.foreground)
                                                                    .cursor_pointer()
                                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                                        this.insert_new_visual_rule("bottom", window, cx);
                                                                    }))
                                                                    .child(cx.t("profiles", "addRuleAppend")),
                                                            ),
                                                    )
                                            }),
                                    )
                                    // Rule List Panel (full width on narrow screens, flex_1 on wide screens)
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w(px(0.0))
                                            .min_h(px(0.0))
                                            .flex()
                                            .flex_col()
                                            .gap(px(8.0))
                                            .child(
                                                Input::new(&self.rule_search_input)
                                                    .text_xs()
                                                    .py(px(4.0))
                                                    .min_h(px(32.0))
                                                    .flex_shrink_0(),
                                            )
                                            .child(self.render_rule_editor_list(
                                                &rules,
                                                filtered_indices,
                                                &targets,
                                                emoji_rc.clone(),
                                                cx,
                                            )),
                                    )
                            }),
                    )
                    // Footer (wraps cleanly on narrow screens)
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .pt(px(8.0))
                            .border_t_1()
                            .border_color(p.border)
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(p.muted_foreground)
                                    .child(format!(
                                        "{} {}",
                                        rules.iter().filter(|r| !r.is_deleted).count(),
                                        cx.t("common", "rules").to_lowercase()
                                    )),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(8.0))
                                    .when(discard_confirm, |bar| {
                                        bar.child(
                                            div()
                                                .text_xs()
                                                .font_medium()
                                                .text_color(p.warning)
                                                .child(cx.t("profiles", "discardUnsavedChanges")),
                                        )
                                        .child(
                                            div()
                                                .id("re-keep-editing")
                                                .px(px(12.0))
                                                .py(px(7.0))
                                                .rounded(px(8.0))
                                                .bg(p.muted)
                                                .text_xs()
                                                .text_color(p.foreground)
                                                .cursor_pointer()
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.rule_discard_confirm = false;
                                                    cx.notify();
                                                }))
                                                .child(cx.t("profiles", "keepEditing")),
                                        )
                                        .child(
                                            div()
                                                .id("re-confirm-discard")
                                                .px(px(12.0))
                                                .py(px(7.0))
                                                .rounded(px(8.0))
                                                .bg(p.destructive)
                                                .text_xs()
                                                .font_medium()
                                                .text_color(p.destructive_foreground)
                                                .cursor_pointer()
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.rule_discard_confirm = false;
                                                    this.state.update(cx, |s, cx| {
                                                        s.close_active_modal(cx);
                                                    });
                                                }))
                                                .child(cx.t("profiles", "discard")),
                                        )
                                    })
                                    .when(!discard_confirm, |bar| {
                                        bar.child(
                                            div()
                                                .id("re-cancel")
                                                .px(px(14.0))
                                                .py(px(7.0))
                                                .rounded(px(8.0))
                                                .bg(p.muted)
                                                .text_xs()
                                                .text_color(p.foreground)
                                                .cursor_pointer()
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    if this.is_rule_editor_dirty(cx) {
                                                        this.rule_discard_confirm = true;
                                                        cx.notify();
                                                    } else {
                                                        this.state.update(cx, |s, cx| {
                                                            s.close_active_modal(cx);
                                                        });
                                                    }
                                                }))
                                                .child(cx.t("profiles", "cancel")),
                                        )
                                    })
                                    .child(
                                        div()
                                            .id("re-save")
                                            .px(px(16.0))
                                            .py(px(7.0))
                                            .rounded(px(8.0))
                                            .bg(p.primary)
                                            .text_xs()
                                            .font_medium()
                                            .text_color(p.primary_foreground)
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.rule_discard_confirm = false;
                                                let has_error_or_quarantine = {
                                                    let s = this.state.read(cx);
                                                    s.rule_editor_error.is_some()
                                                        || s.visual_rules.iter().any(|r| r.validation_error.is_some())
                                                };
                                                if !this.is_rule_editor_dirty(cx) && !has_error_or_quarantine {
                                                    st_save.update(cx, |s, cx| s.close_active_modal(cx));
                                                    return;
                                                }
                                                if this.rule_yaml_mode {
                                                    let yaml = this.rule_yaml_input.read(cx).value().to_string();
                                                    if yaml == this.rule_yaml_snapshot {
                                                        st_save.update(cx, |s, cx| s.save_profile_visual_rules(cx));
                                                        return;
                                                    }
                                                    let base = this.state.read(cx).visual_base_rules.clone();
                                                    match parse_yaml_to_visual_rules(&yaml, &base) {
                                                        Ok(parsed) => {
                                                            st_save.update(cx, |s, cx| {
                                                                s.visual_rules = parsed;
                                                                s.save_profile_visual_rules(cx);
                                                            });
                                                        }
                                                        Err(e) => {
                                                            st_save.update(cx, |s, cx| {
                                                                s.push_toast(e, ToastKind::Error, cx);
                                                            });
                                                        }
                                                    }
                                                } else {
                                                    st_save.update(cx, |s, cx| s.save_profile_visual_rules(cx));
                                                }
                                            }))
                                            .child(cx.t("profiles", "saveAndApply")),
                                    ),
                            ),
                    ),
            )
    }

    pub(super) fn splice_rule_row(&mut self, pos: usize) {
        if pos < self.rule_list_state.item_count() {
            self.rule_list_state.splice(pos..pos + 1, 1);
        }
    }

    pub(super) fn step_rule_drag_scroll(&mut self, cx: &mut Context<Self>) -> bool {
        if !cx.has_active_drag() || self.rule_drag_scroll_speed.abs() < 0.1 {
            self.rule_drag_scroll_speed = 0.0;
            self.rule_drag_source_idx = None;
            return false;
        }
        let cur = -self.rule_list_state.scroll_px_offset_for_scrollbar().y;
        let max = self.rule_list_state.max_offset_for_scrollbar().y;
        let delta = px(self.rule_drag_scroll_speed);
        let clamped = if delta > px(0.0) {
            delta.min((max - cur).max(px(0.0)))
        } else {
            delta.max(-cur.max(px(0.0)))
        };
        if clamped != px(0.0) {
            self.rule_list_state.scroll_by(clamped);
            cx.notify();
        }
        true
    }

    pub(super) fn ensure_rule_drag_scroll_loop(&mut self, cx: &mut Context<Self>) {
        if self.rule_drag_scroll_running {
            return;
        }
        self.rule_drag_scroll_running = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(16))
                    .await;
                let keep_going = this
                    .update(cx, |page, cx| {
                        let cont = page.step_rule_drag_scroll(cx);
                        if !cont {
                            page.rule_drag_scroll_running = false;
                        }
                        cont
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        })
        .detach();
    }

    fn insert_new_visual_rule(&mut self, position: &str, window: &mut Window, cx: &mut Context<Self>) {
        let def = RULE_DEFINITIONS[self.rule_type_idx % RULE_DEFINITIONS.len()];
        let payload = if def.name == "MATCH" {
            String::new()
        } else {
            self.rule_payload_input.read(cx).value().trim().to_string()
        };
        if let Err(err) = validate_rule_payload(def.name, &payload) {
            self.state.update(cx, |s, cx| s.push_toast(err, ToastKind::Error, cx));
            return;
        }
        let targets = self.state.read(cx).rule_editor_targets.clone();
        let proxy = targets
            .get(self.rule_target_idx % targets.len().max(1))
            .cloned()
            .unwrap_or_else(|| "DIRECT".to_string());
        if let Err(err) = validate_rule_proxy(&proxy) {
            self.state.update(cx, |s, cx| s.push_toast(err, ToastKind::Error, cx));
            return;
        }
        let mut additional_params = Vec::new();
        if self.rule_no_resolve && supports_no_resolve(def.name) {
            additional_params.push("no-resolve".to_string());
        }
        if self.rule_src && supports_src(def.name) {
            additional_params.push("src".to_string());
        }
        let item = VisualRuleItem {
            id: uuid::Uuid::new_v4().to_string(),
            rule_type: def.name.to_string(),
            payload,
            proxy,
            additional_params,
            position: Some(position.to_string()),
            is_custom: true,
            is_deleted: false,
            offset: Some(0),
            source_rule: None,
            source_occurrence: None,
            is_moved: false,
            enabled: true,
            validation_error: None,
        };
        self.state.update(cx, |s, cx| {
            if position == "top" {
                s.visual_rules.insert(0, item);
            } else {
                let match_idx = s
                    .visual_rules
                    .iter()
                    .rposition(|r| r.rule_type.eq_ignore_ascii_case("MATCH"))
                    .unwrap_or(s.visual_rules.len());
                s.visual_rules.insert(match_idx, item);
            }
            s.sync_rule_editor_dirty();
            cx.notify();
        });
        self.rule_payload_input.update(cx, |inp, cx| inp.set_value("", window, cx));
    }

    pub(super) fn is_rule_editor_dirty(&self, cx: &App) -> bool {
        let s = self.state.read(cx);
        if AppState::visual_rules_fingerprint(&s.visual_rules) != s.visual_rules_initial_fingerprint
        {
            return true;
        }
        if self.rule_yaml_mode {
            let cur_yaml = self.rule_yaml_input.read(cx).value();
            if cur_yaml.as_str() != self.rule_yaml_snapshot.as_str() {
                return true;
            }
        }
        if let Some(ref edit_id) = self.editing_rule_id {
            if let Some(r) = s.visual_rules.iter().find(|item| &item.id == edit_id) {
                let is_match = self.edit_rule_type.eq_ignore_ascii_case("MATCH");
                let cur_payload = if is_match {
                    String::new()
                } else {
                    self.edit_rule_payload_input.read(cx).value().trim().to_string()
                };
                let orig_no_resolve = r
                    .additional_params
                    .iter()
                    .any(|p| p.eq_ignore_ascii_case("no-resolve"))
                    && supports_no_resolve(&r.rule_type);
                let orig_src = r
                    .additional_params
                    .iter()
                    .any(|p| p.eq_ignore_ascii_case("src"))
                    && supports_src(&r.rule_type);
                let cur_no_resolve =
                    self.edit_rule_no_resolve && supports_no_resolve(&self.edit_rule_type);
                let cur_src = self.edit_rule_src && supports_src(&self.edit_rule_type);
                if !r.rule_type.eq_ignore_ascii_case(self.edit_rule_type.trim())
                    || r.payload.trim() != cur_payload
                    || r.proxy.trim() != self.edit_rule_proxy.trim()
                    || orig_no_resolve != cur_no_resolve
                    || orig_src != cur_src
                {
                    return true;
                }
            }
        }
        false
    }

    fn find_filtered_rule_pos(&self, rule_id: &str, cx: &App) -> Option<usize> {
        let search_q = self.rule_search_input.read(cx).value().trim().to_ascii_lowercase();
        self.state
            .read(cx)
            .visual_rules
            .iter()
            .filter(|item| {
                search_q.is_empty()
                    || convert_visual_rule_to_string(item)
                        .to_ascii_lowercase()
                        .contains(&search_q)
            })
            .position(|item| item.id == rule_id)
    }

    fn animate_inline_rule_transition(
        &mut self,
        opening_id: Option<String>,
        closing_id: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.edit_anim_gen = self.edit_anim_gen.wrapping_add(1);
        let gen = self.edit_anim_gen;

        if crate::components::reduced_motion() {
            self.edit_open_t = 1.0;
            self.closing_edit_rule_id = None;
            self.closing_edit_t = 0.0;
            if let Some(ref id) = opening_id {
                if let Some(p) = self.find_filtered_rule_pos(id, cx) {
                    self.splice_rule_row(p);
                }
            }
            if let Some(ref id) = closing_id {
                if let Some(p) = self.find_filtered_rule_pos(id, cx) {
                    self.splice_rule_row(p);
                }
            }
            cx.notify();
            return;
        }

        if opening_id.is_some() {
            self.edit_open_t = 0.0;
        } else {
            self.edit_open_t = 1.0;
        }
        if let Some(ref cid) = closing_id {
            self.closing_edit_rule_id = Some(cid.clone());
            self.closing_edit_t = 1.0;
        } else {
            self.closing_edit_rule_id = None;
            self.closing_edit_t = 0.0;
        }

        if let Some(ref id) = opening_id {
            if let Some(p) = self.find_filtered_rule_pos(id, cx) {
                self.splice_rule_row(p);
            }
        }
        if let Some(ref id) = closing_id {
            if let Some(p) = self.find_filtered_rule_pos(id, cx) {
                self.splice_rule_row(p);
            }
        }
        cx.notify();

        const STEPS: u32 = 12;
        cx.spawn(async move |this, cx| {
            for step in 1..=STEPS {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(14))
                    .await;
                let linear = step as f32 / STEPS as f32;
                let eased = 1.0 - (1.0 - linear).powi(3);
                let finished = step == STEPS;
                let keep = this
                    .update(cx, |page, cx| {
                        if page.edit_anim_gen != gen {
                            return false;
                        }
                        if let Some(ref oid) = opening_id {
                            page.edit_open_t = if finished { 1.0 } else { eased };
                            if let Some(p) = page.find_filtered_rule_pos(oid, cx) {
                                page.splice_rule_row(p);
                            }
                        }
                        if let Some(ref cid) = closing_id {
                            if finished {
                                page.closing_edit_rule_id = None;
                                page.closing_edit_t = 0.0;
                            } else {
                                page.closing_edit_t = (1.0 - eased).max(0.0);
                            }
                            if let Some(p) = page.find_filtered_rule_pos(cid, cx) {
                                page.splice_rule_row(p);
                            }
                        }
                        cx.notify();
                        !finished
                    })
                    .unwrap_or(false);
                if !keep {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn begin_inline_rule_edit(
        &mut self,
        rule_id: &str,
        list_pos: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(r) = self
            .state
            .read(cx)
            .visual_rules
            .iter()
            .find(|r| r.id == rule_id)
            .cloned()
        else {
            return;
        };
        let prev_id = self
            .editing_rule_id
            .clone()
            .filter(|id| id.as_str() != rule_id);
        // Preserve existing rule proxy target even if it comes from a proxy-provider or external group
        self.state.update(cx, |s, _| {
            if !r.proxy.trim().is_empty() && !s.rule_editor_targets.iter().any(|t| t == &r.proxy) {
                s.rule_editor_targets.push(r.proxy.clone());
            }
        });
        self.edit_rule_type = r.rule_type.clone();
        self.edit_rule_proxy = r.proxy.clone();
        self.edit_rule_no_resolve = r.additional_params.iter().any(|p| p.eq_ignore_ascii_case("no-resolve"));
        self.edit_rule_src = r.additional_params.iter().any(|p| p.eq_ignore_ascii_case("src"));
        let is_match = r.rule_type.eq_ignore_ascii_case("MATCH");
        self.edit_rule_payload_input.update(cx, |inp, cx| inp.set_value(r.payload, window, cx));
        let opened_id = r.id.clone();
        self.editing_rule_id = Some(opened_id.clone());
        self.animate_inline_rule_transition(Some(opened_id), prev_id, cx);
        self.rule_list_state.scroll_to_reveal_item(list_pos);
        if !is_match {
            let handle = self.edit_rule_payload_input.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
        }
    }

    pub(super) fn cancel_inline_rule_edit(&mut self, list_pos: usize, window: &mut Window, cx: &mut Context<Self>) {
        let closing_id = self.editing_rule_id.take();
        self.edit_rule_no_resolve = false;
        self.edit_rule_src = false;
        self.edit_rule_payload_input.update(cx, |inp, cx| inp.set_value("", window, cx));
        if closing_id.is_some() {
            self.animate_inline_rule_transition(None, closing_id, cx);
        } else {
            self.splice_rule_row(list_pos);
            cx.notify();
        }
    }

    pub(super) fn apply_inline_rule_edit(&mut self, rule_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let rule_type_name = self.edit_rule_type.trim().to_string();
        let is_known_type = RULE_DEFINITIONS
            .iter()
            .any(|d| d.name.eq_ignore_ascii_case(&rule_type_name));
        let is_match = rule_type_name.eq_ignore_ascii_case("MATCH");
        let payload = if is_match {
            String::new()
        } else {
            self.edit_rule_payload_input.read(cx).value().trim().to_string()
        };
        if is_known_type {
            if let Err(err) = validate_rule_payload(&rule_type_name, &payload) {
                self.state.update(cx, |s, cx| s.push_toast(err, ToastKind::Error, cx));
                return;
            }
        }
        let proxy = self.edit_rule_proxy.trim().to_string();
        if let Err(err) = validate_rule_proxy(&proxy) {
            self.state.update(cx, |s, cx| s.push_toast(err, ToastKind::Error, cx));
            return;
        }
        let mut additional_params = Vec::new();
        if self.edit_rule_no_resolve && supports_no_resolve(&rule_type_name) {
            additional_params.push("no-resolve".to_string());
        }
        if self.edit_rule_src && supports_src(&rule_type_name) {
            additional_params.push("src".to_string());
        }

        self.state.update(cx, |s, cx| {
            if let Some(item) = s.visual_rules.iter_mut().find(|r| r.id == rule_id) {
                let orig_no_resolve = item
                    .additional_params
                    .iter()
                    .any(|p| p.eq_ignore_ascii_case("no-resolve"))
                    && supports_no_resolve(&item.rule_type);
                let orig_src = item
                    .additional_params
                    .iter()
                    .any(|p| p.eq_ignore_ascii_case("src"))
                    && supports_src(&item.rule_type);
                let new_no_resolve = self.edit_rule_no_resolve && supports_no_resolve(&rule_type_name);
                let new_src = self.edit_rule_src && supports_src(&rule_type_name);
                let changed = !item.rule_type.eq_ignore_ascii_case(&rule_type_name)
                    || item.payload.trim() != payload
                    || item.proxy.trim() != proxy
                    || orig_no_resolve != new_no_resolve
                    || orig_src != new_src
                    || item.is_deleted
                    || !item.enabled;
                if changed {
                    let mut preserved_extra: Vec<String> = item
                        .additional_params
                        .iter()
                        .filter(|p| {
                            !p.eq_ignore_ascii_case("no-resolve") && !p.eq_ignore_ascii_case("src")
                        })
                        .cloned()
                        .collect();
                    let mut merged_params = additional_params;
                    merged_params.append(&mut preserved_extra);
                    item.rule_type = rule_type_name.clone();
                    item.payload = payload;
                    item.proxy = proxy;
                    item.additional_params = merged_params;
                    if item.source_rule.is_none() {
                        item.is_custom = true;
                    }
                    item.is_deleted = false;
                    item.enabled = true;
                    item.validation_error = None;
                    s.sync_rule_editor_dirty();
                    cx.notify();
                }
            }
        });
        let closing_id = self.editing_rule_id.take();
        self.edit_rule_no_resolve = false;
        self.edit_rule_src = false;
        self.edit_rule_payload_input.update(cx, |inp, cx| inp.set_value("", window, cx));
        self.animate_inline_rule_transition(None, closing_id.or_else(|| Some(rule_id.to_string())), cx);
    }
}
