use super::ProfilesPageView;
use crate::components::dialog::{
    dialog_action_btn, dialog_card, dialog_close_btn, dialog_footer, dialog_header, DialogBtnTone,
};
use crate::components::form::mode_card;
use crate::components::toolbar::segmented_tabs;
use crate::components::{badge_pill, lucide_icon, modal_backdrop, BadgeTone};
use crate::i18n::ActiveI18n;
use crate::state::ToastKind;
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    div, prelude::FluentBuilder as _, px, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window,
};
use gpui_component::input::{Editor, Input};
use gpui_component::StyledExt;
use qzyrium_core::rule_editor::{
    convert_visual_rule_to_string, parse_yaml_to_visual_rules, serialize_rules_to_yaml,
};

impl ProfilesPageView {
    /// Two-pane Visual (all 33 Mihomo rule types) + YAML per-profile non-destructive Rule Editor Dialog.
    pub(super) fn render_profile_rule_editor_dialog(
        &mut self,
        profile_name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let content_size = crate::components::content_viewport_size(self.state.read(cx), window);
        let is_narrow = content_size.width < px(820.0);
        let left_panel_w = if content_size.width < px(1040.0) {
            px(268.0)
        } else {
            px(304.0)
        };
        let dialog_pad = if is_narrow { px(12.0) } else { px(18.0) };

        let s = self.state.read(cx);
        let rules = s.visual_rules.clone();
        let rules_version = s.visual_rules_version;
        let targets = s.rule_editor_targets.clone();
        let emoji_paths = s.emoji_paths.clone();
        let rule_editor_error = s.rule_editor_error.clone();
        let discard_confirm = self.rule_discard_confirm;
        let yaml_mode = self.rule_yaml_mode;
        let search_q = self
            .rule_search_input
            .read(cx)
            .value()
            .trim()
            .to_lowercase();

        let (filtered_indices, custom_count, deleted_count) = match self.rule_filter_cache.as_ref()
        {
            Some((v, q, idx, cc, dc)) if *v == rules_version && q == &search_q => {
                (idx.clone(), *cc, *dc)
            }
            _ => {
                let mut custom_count = 0usize;
                let mut deleted_count = 0usize;
                let mut indices = Vec::with_capacity(rules.len());
                for (orig_idx, r) in rules.iter().enumerate() {
                    if r.is_deleted {
                        deleted_count += 1;
                    } else if r.is_custom {
                        custom_count += 1;
                    }
                    if search_q.is_empty()
                        || crate::format::contains_ci(&convert_visual_rule_to_string(r), &search_q)
                    {
                        indices.push(orig_idx);
                    }
                }
                let rc = std::rc::Rc::new(indices);
                self.rule_filter_cache = Some((
                    rules_version,
                    search_q.clone(),
                    rc.clone(),
                    custom_count,
                    deleted_count,
                ));
                (rc, custom_count, deleted_count)
            }
        };
        let list_len = filtered_indices.len();
        let new_list_key = (list_len, search_q.clone());
        if self.rule_list_key.as_ref() != Some(&new_list_key) {
            let search_changed = self
                .rule_list_key
                .as_ref()
                .is_none_or(|(_, prev_q)| prev_q != &search_q);
            if search_changed {
                self.rule_list_state.reset(list_len);
            } else {
                let old_count = self.rule_list_state.item_count();
                self.rule_list_state.splice(0..old_count, list_len);
            }
            self.rule_list_key = Some(new_list_key);
        }

        let st_err_clear = self.state.clone();
        let st_save = self.state.clone();
        let view_close = cx.entity().clone();

        modal_backdrop(
            "prof-rule-ed-backdrop",
            self.state.read(cx).closing_dialog,
            dialog_card(&p, px(1152.0), 12.0, dialog_pad, px(10.0))
                .w_full()
                .max_w(px(1152.0))
                .h_full()
                .max_h(px(900.0))
                // Header + Visual / YAML mode switcher (wraps cleanly on narrow screens)
                .child(
                    dialog_header(
                        div()
                            .min_w(px(160.0))
                            .overflow_hidden()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .truncate()
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(p.foreground)
                                    .child(crate::components::flag_text(&format!(
                                        "{} — {}",
                                        cx.t("profiles", "editRules"),
                                        profile_name
                                    ))),
                            )
                            .when(custom_count > 0, |r| {
                                r.child(
                                    badge_pill(
                                        &p,
                                        format!("+{custom_count}"),
                                        BadgeTone::Success,
                                        true,
                                    )
                                    .rounded(px(5.0))
                                    .text_size(px(10.5)),
                                )
                            })
                            .when(deleted_count > 0, |r| {
                                r.child(
                                    badge_pill(
                                        &p,
                                        format!("-{deleted_count}"),
                                        BadgeTone::Destructive,
                                        true,
                                    )
                                    .rounded(px(5.0))
                                    .text_size(px(10.5)),
                                )
                            }),
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(segmented_tabs(
                                &p,
                                [
                                    mode_card(
                                        &p,
                                        "re-mode-visual",
                                        None,
                                        cx.t("profiles", "visualMode"),
                                        !yaml_mode,
                                        true,
                                        cx.listener(|this, _, _, cx| {
                                            if this.state.read(cx).rule_editor_saving {
                                                return;
                                            }
                                            if this.rule_yaml_mode {
                                                let yaml = this
                                                    .rule_yaml_input
                                                    .read(cx)
                                                    .value()
                                                    .to_string();
                                                if yaml == this.rule_yaml_snapshot {
                                                    this.rule_yaml_mode = false;
                                                    cx.notify();
                                                    return;
                                                }
                                                let base =
                                                    this.state.read(cx).visual_base_rules.clone();
                                                match parse_yaml_to_visual_rules(&yaml, &base) {
                                                    Ok(parsed) => {
                                                        this.state.update(cx, |s, cx| {
                                                            s.visual_rules =
                                                                std::sync::Arc::new(parsed);
                                                            s.sync_rule_editor_dirty();
                                                            cx.notify();
                                                        });
                                                        this.editing_rule_id = None;
                                                        this.closing_edit_rule_id = None;
                                                        this.edit_anim_gen =
                                                            this.edit_anim_gen.wrapping_add(1);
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
                                        }),
                                    )
                                    .into_any_element(),
                                    mode_card(
                                        &p,
                                        "re-mode-yaml",
                                        None,
                                        cx.t("profiles", "yamlMode"),
                                        yaml_mode,
                                        true,
                                        cx.listener(|this, _, window, cx| {
                                            if this.state.read(cx).rule_editor_saving {
                                                return;
                                            }
                                            if !this.rule_yaml_mode {
                                                if !this.commit_inline_edit_if_changed(window, cx) {
                                                    return;
                                                }
                                                let yaml = serialize_rules_to_yaml(
                                                    &this.state.read(cx).visual_rules,
                                                );
                                                this.rule_yaml_input.update(cx, |inp, cx| {
                                                    inp.set_value(yaml, window, cx);
                                                });
                                                this.rule_yaml_snapshot = this
                                                    .rule_yaml_input
                                                    .read(cx)
                                                    .value()
                                                    .to_string();
                                                this.editing_rule_id = None;
                                                this.closing_edit_rule_id = None;
                                                this.edit_anim_gen =
                                                    this.edit_anim_gen.wrapping_add(1);
                                                this.rule_yaml_mode = true;
                                                cx.notify();
                                            }
                                        }),
                                    )
                                    .into_any_element(),
                                ],
                            ))
                            .child(dialog_close_btn(&p, "re-close-x", move |cx| {
                                view_close.update(cx, |this, cx| {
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
                                });
                            })),
                    )
                    .flex_wrap(),
                )
                .when_some(rule_editor_error, |dlg, err_msg| {
                    dlg.child(
                        div()
                            .flex_shrink_0()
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
                        .min_w(px(0.0))
                        .min_h(px(0.0))
                        .flex()
                        .when(yaml_mode, |body| {
                            body.child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .min_h(px(0.0))
                                    .h_full()
                                    .child(Editor::new(&self.rule_yaml_input).h_full()),
                            )
                        })
                        .when(!yaml_mode, |body| {
                            body.when(is_narrow, |b| b.flex_col().gap(px(8.0)))
                                .when(!is_narrow, |b| b.flex_row().gap(px(14.0)))
                                // Create Rule Panel (left column on wide screens, collapsible bar on narrow screens)
                                .child(self.render_rule_editor_create_panel(
                                    &p,
                                    is_narrow,
                                    left_panel_w,
                                    &targets,
                                    emoji_paths.clone(),
                                    cx,
                                ))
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
                                                .cleanable(true)
                                                .prefix(
                                                    div().flex().items_center().pr(px(2.0)).child(
                                                        lucide_icon(
                                                            "search",
                                                            px(13.0),
                                                            p.muted_foreground.opacity(0.8),
                                                        ),
                                                    ),
                                                )
                                                .text_xs()
                                                .py(px(4.0))
                                                .min_h(px(32.0))
                                                .flex_shrink_0(),
                                        )
                                        .child(self.render_rule_editor_list(
                                            rules.clone(),
                                            filtered_indices,
                                            targets.clone(),
                                            emoji_paths.clone(),
                                            cx,
                                        )),
                                )
                        }),
                )
                // Footer (wraps cleanly on narrow screens)
                .child({
                    let mut footer_right: Vec<gpui::AnyElement> = Vec::new();
                    if discard_confirm {
                        footer_right.extend(
                            crate::components::dialog::discard_confirm_footer_controls(
                                &p,
                                "re-keep-editing",
                                "re-confirm-discard",
                                cx.t("profiles", "discardUnsavedChanges"),
                                cx.t("profiles", "keepEditing"),
                                cx.t("profiles", "discard"),
                                cx.listener(|this, _, _, cx| {
                                    this.rule_discard_confirm = false;
                                    cx.notify();
                                }),
                                cx.listener(|this, _, _, cx| {
                                    this.rule_discard_confirm = false;
                                    this.state.update(cx, |s, cx| {
                                        s.close_active_modal(cx);
                                    });
                                }),
                            ),
                        );
                    } else {
                        footer_right.push(
                            dialog_action_btn(
                                &p,
                                "re-cancel",
                                cx.t("profiles", "cancel"),
                                DialogBtnTone::Secondary,
                                cx.listener(move |this, _, _, cx| {
                                    if this.is_rule_editor_dirty(cx) {
                                        this.rule_discard_confirm = true;
                                        cx.notify();
                                    } else {
                                        this.state.update(cx, |s, cx| {
                                            s.close_active_modal(cx);
                                        });
                                    }
                                }),
                            )
                            .into_any_element(),
                        );
                    }
                    let is_saving = self.state.read(cx).rule_editor_saving;
                    footer_right.push(
                        dialog_action_btn(
                            &p,
                            "re-save",
                            cx.t("profiles", "saveAndApply"),
                            DialogBtnTone::Primary,
                            cx.listener(move |this, _, window, cx| {
                                if this.state.read(cx).rule_editor_saving {
                                    return;
                                }
                                this.rule_discard_confirm = false;
                                let has_error_or_quarantine = {
                                    let s = this.state.read(cx);
                                    s.rule_editor_error.is_some()
                                        || s.visual_rules
                                            .iter()
                                            .any(|r| r.validation_error.is_some())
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
                                                s.visual_rules = std::sync::Arc::new(parsed);
                                                s.visual_rules_version =
                                                    s.visual_rules_version.wrapping_add(1);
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
                                    // Commit any open inline edit before saving so changes aren't silently dropped
                                    if let Some(edit_id) = this.editing_rule_id.clone() {
                                        if !this.apply_inline_rule_edit(&edit_id, window, cx) {
                                            return;
                                        }
                                    }
                                    st_save.update(cx, |s, cx| s.save_profile_visual_rules(cx));
                                }
                            }),
                        )
                        .when(is_saving, |b| b.opacity(0.6))
                        .into_any_element(),
                    );
                    dialog_footer(
                        Some(
                            div()
                                .text_xs()
                                .text_color(p.muted_foreground)
                                .child({
                                    let count = rules.iter().filter(|r| !r.is_deleted).count();
                                    let noun = if cx.locale().starts_with("ru") {
                                        let mod100 = count % 100;
                                        let mod10 = count % 10;
                                        if mod10 == 1 && mod100 != 11 {
                                            "правило"
                                        } else if (2..=4).contains(&mod10)
                                            && !(12..=14).contains(&mod100)
                                        {
                                            "правила"
                                        } else {
                                            "правил"
                                        }
                                    } else if count == 1 {
                                        "rule"
                                    } else {
                                        "rules"
                                    };
                                    format!("{count} {noun}")
                                })
                                .into_any_element(),
                        ),
                        footer_right,
                    )
                    .flex_wrap()
                    .pt(px(8.0))
                    .border_t_1()
                    .border_color(p.border)
                }),
        )
    }
}
