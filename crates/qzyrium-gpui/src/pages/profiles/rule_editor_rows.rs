use super::{DraggedRule, DraggedRulePreview, ProfilesPageView};
use crate::components::form::emoji_select;
use crate::components::{app_tooltip, lucide_icon, render_emoji_text};
use crate::i18n::ActiveI18n;
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    AppContext, Context, DragMoveEvent, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, div, list, prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use gpui_component::button::Button;
use gpui_component::input::Input;
use gpui_component::menu::{DropdownMenu, PopupMenuItem};
use gpui_component::scroll::ScrollableElement as _;
use qzyrium_core::rule_editor::{
    RULE_DEFINITIONS, VisualRuleItem, convert_visual_rule_to_string, supports_no_resolve,
    supports_src,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

impl ProfilesPageView {
    pub(super) fn render_rule_editor_list(
        &self,
        rules: &[VisualRuleItem],
        filtered_indices: Vec<usize>,
        targets: &[String],
        emoji_rc: Rc<HashMap<String, PathBuf>>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let rules_rc = Rc::new(rules.to_vec());
        let idx_rc = Rc::new(filtered_indices);
        let targets_rc = Rc::new(targets.to_vec());
        let st_list = self.state.clone();
        let page_entity = cx.entity().clone();
        let page_weak = page_entity.downgrade();
        let invalid_tip = cx.t("profiles", "ruleValidationError");
        let cancel_lbl = cx.t("profiles", "cancel");
        let save_lbl = cx.t("common", "save");
        let no_resolve_lbl = cx.t("profiles", "noResolve");
        let src_lbl = cx.t("profiles", "src");
        let i18n_snap = cx.i18n().clone();
        let p_r = p.clone();
        let editing_id_snap = self.editing_rule_id.clone();
        let edit_open_t_snap = self.edit_open_t;
        let closing_id_snap = self.closing_edit_rule_id.clone();
        let closing_t_snap = self.closing_edit_t;
        let edit_type_snap = self.edit_rule_type.clone();
        let edit_proxy_snap = self.edit_rule_proxy.clone();
        let edit_nr_snap = self.edit_rule_no_resolve;
        let edit_src_snap = self.edit_rule_src;
        let edit_payload_input = self.edit_rule_payload_input.clone();
        let drag_source_snap = self.rule_drag_source_idx;
        let emoji_list = emoji_rc.clone();

        div()
            .id("re-rules-list-container")
            .relative()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .overflow_hidden()
            .on_drag_move::<DraggedRule>(cx.listener(
                |this, event: &DragMoveEvent<DraggedRule>, _, cx| {
                    let drag_idx = event.drag(cx).index;
                    if this.rule_drag_source_idx != Some(drag_idx) {
                        this.rule_drag_source_idx = Some(drag_idx);
                        cx.notify();
                    }
                    let y = event.event.position.y;
                    let top = event.bounds.top();
                    let bottom = event.bounds.bottom();
                    const EDGE: f32 = 52.0;
                    let speed = if y < top + px(EDGE) {
                        let ratio = ((top + px(EDGE) - y) / px(EDGE)).clamp(0.2, 1.5);
                        -14.0 * ratio
                    } else if y > bottom - px(EDGE) {
                        let ratio = ((y - (bottom - px(EDGE))) / px(EDGE)).clamp(0.2, 1.5);
                        14.0 * ratio
                    } else {
                        0.0
                    };
                    this.rule_drag_scroll_speed = speed;
                    if speed != 0.0 {
                        this.step_rule_drag_scroll(cx);
                        this.ensure_rule_drag_scroll_loop(cx);
                    }
                },
            ))
            .child(
                list(self.rule_list_state.clone(), move |pos, _, _| {
                    let Some(&orig_idx) = idx_rc.get(pos) else {
                        return div().into_any_element();
                    };
                    let Some(r) = rules_rc.get(orig_idx) else {
                        return div().into_any_element();
                    };
                    let p_c = p_r.clone();
                    let is_editing = editing_id_snap.as_deref() == Some(r.id.as_str());
                    let is_closing_edit = !is_editing
                        && closing_id_snap.as_deref() == Some(r.id.as_str());

                    if is_closing_edit {
                        let t = closing_t_snap.clamp(0.0, 1.0);
                        let em_row = emoji_list.clone();
                        return div()
                            .id(("re-row-close", orig_idx))
                            .w_full()
                            .pb(px(5.0))
                            .child(
                                div()
                                    .w_full()
                                    .h(px(36.0 + 74.0 * t))
                                    .overflow_hidden()
                                    .px(px(10.0))
                                    .py(px(6.0 + 4.0 * t))
                                    .rounded(px(8.0))
                                    .border_1()
                                    .border_color(crate::theme::mix_hsla(
                                        p_c.primary,
                                        0.65 * t,
                                        p_c.border,
                                    ))
                                    .bg(crate::theme::mix_hsla(
                                        p_c.primary,
                                        0.06 * t,
                                        p_c.background,
                                    ))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(6.0))
                                    .opacity(0.65 + 0.35 * (1.0 - t))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w(px(0.0))
                                            .flex()
                                            .items_center()
                                            .gap(px(6.0))
                                            .child(
                                                div()
                                                    .flex_shrink_0()
                                                    .px(px(5.0))
                                                    .py(px(1.0))
                                                    .rounded(px(4.0))
                                                    .bg(p_c.muted)
                                                    .text_size(px(10.0))
                                                    .font_family("Consolas")
                                                    .text_color(p_c.foreground)
                                                    .child(r.rule_type.clone()),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w(px(0.0))
                                                    .text_xs()
                                                    .font_family("Consolas")
                                                    .text_color(p_c.foreground)
                                                    .overflow_hidden()
                                                    .whitespace_nowrap()
                                                    .child(if r.payload.is_empty() {
                                                        "—".to_string()
                                                    } else {
                                                        r.payload.clone()
                                                    }),
                                            )
                                            .child(
                                                div()
                                                    .flex_shrink_0()
                                                    .px(px(5.0))
                                                    .py(px(1.0))
                                                    .rounded(px(4.0))
                                                    .bg(p_c.primary.opacity(0.14))
                                                    .text_size(px(10.5))
                                                    .text_color(p_c.primary)
                                                    .child(render_emoji_text(&r.proxy, &em_row, 11.5)),
                                            ),
                                    ),
                            )
                            .into_any_element();
                    }

                    if is_editing {
                        // Inline Row Editor (matches original RuleEditRow.tsx) with smooth open reveal
                        let edit_id = r.id.clone();
                        let edit_type_cur = edit_type_snap.clone();
                        let edit_proxy_cur = edit_proxy_snap.clone();
                        let is_match = edit_type_cur.eq_ignore_ascii_case("MATCH");
                        let show_nr = supports_no_resolve(&edit_type_cur);
                        let show_src = supports_src(&edit_type_cur);
                        let view_t = page_entity.clone();
                        let view_p = page_entity.clone();
                        let view_nr = page_entity.clone();
                        let view_sr = page_entity.clone();
                        let view_cancel = page_entity.clone();
                        let view_save = page_entity.clone();
                        let targets_ed = targets_rc.clone();
                        let edit_type_menu = edit_type_cur.clone();
                        let edit_proxy_menu = edit_proxy_cur.clone();
                        let emoji_ed_menu = emoji_list.clone();
                        let p_save = p_c.clone();
                        let p_can = p_c.clone();
                        let open_t = edit_open_t_snap.clamp(0.0, 1.0);

                        return div()
                            .id(("re-row-edit", orig_idx))
                            .w_full()
                            .pb(px(6.0))
                            .child(
                                div()
                                    .w_full()
                                    .when(open_t < 0.995, |el| {
                                        el.max_h(px(36.0 + 118.0 * open_t))
                                            .overflow_hidden()
                                            .opacity(0.35 + 0.65 * open_t)
                                    })
                                    .p(px(10.0))
                                    .rounded(px(8.0))
                                    .border_2()
                                    .border_color(p_c.primary.opacity(0.65))
                                    .bg(p_c.primary.opacity(0.06))
                                    .flex()
                                    .flex_col()
                                    .gap(px(8.0))
                                    // Row 1: Type + Payload + Proxy Target
                                    .child(
                                        div()
                                            .flex()
                                            .flex_wrap()
                                            .items_center()
                                            .gap(px(6.0))
                                            .child(
                                                Button::new(("re-ed-type", orig_idx))
                                                    .w(px(142.0))
                                                    .flex_shrink_0()
                                                    .h(px(30.0))
                                                    .px(px(8.0))
                                                    .text_xs()
                                                    .font_family("Consolas")
                                                    .outline()
                                                    .dropdown_caret(true)
                                                    .label(edit_type_cur.clone())
                                                    .dropdown_menu(move |mut menu, _, _| {
                                                        menu = menu
                                                            .min_w(px(200.0))
                                                            .max_h(px(240.0))
                                                            .scrollable(true);
                                                        for d in RULE_DEFINITIONS.iter() {
                                                            let v = view_t.clone();
                                                            let name = d.name;
                                                            menu = menu.item(
                                                                PopupMenuItem::new(name)
                                                                    .checked(edit_type_menu.eq_ignore_ascii_case(name))
                                                                    .on_click(move |_, _, cx| {
                                                                        v.update(cx, |this, cx| {
                                                                            this.edit_rule_type = name.to_string();
                                                                            if !supports_no_resolve(name) {
                                                                                this.edit_rule_no_resolve = false;
                                                                            }
                                                                            if !supports_src(name) {
                                                                                this.edit_rule_src = false;
                                                                            }
                                                                            this.splice_rule_row(pos);
                                                                            cx.notify();
                                                                        });
                                                                    }),
                                                            );
                                                        }
                                                        menu
                                                    }),
                                            )
                                            .when(!is_match, |row| {
                                                row.child(
                                                    div()
                                                        .flex_1()
                                                        .min_w(px(130.0))
                                                        .child(
                                                            Input::new(&edit_payload_input)
                                                                .text_xs()
                                                                .py(px(3.0))
                                                                .min_h(px(30.0)),
                                                        ),
                                                )
                                            })
                                            .child(emoji_select(
                                                ("re-ed-target", orig_idx),
                                                edit_proxy_menu,
                                                (*targets_ed).clone(),
                                                emoji_ed_menu,
                                                Some(px(154.0)),
                                                px(30.0),
                                                px(210.0),
                                                move |_, chosen, cx| {
                                                    view_p.update(cx, |this, cx| {
                                                        this.edit_rule_proxy = chosen;
                                                        cx.notify();
                                                    });
                                                },
                                            )),
                                    )
                                    // Row 2: Params switches + Cancel / Save
                                    .child(
                                        div()
                                            .flex()
                                            .flex_wrap()
                                            .items_center()
                                            .justify_between()
                                            .gap(px(8.0))
                                            .pt(px(6.0))
                                            .border_t_1()
                                            .border_color(p_c.border.opacity(0.45))
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_wrap()
                                                    .items_center()
                                                    .gap(px(6.0))
                                                    .when(show_nr, |bar| {
                                                        bar.child(
                                                            div()
                                                                .id(("re-ed-nr", orig_idx))
                                                                .px(px(8.0))
                                                                .py(px(3.0))
                                                                .rounded(px(5.0))
                                                                .bg(if edit_nr_snap { p_c.primary.opacity(0.16) } else { p_c.card })
                                                                .border_1()
                                                                .border_color(if edit_nr_snap { p_c.primary } else { p_c.border })
                                                                .text_size(px(10.5))
                                                                .text_color(if edit_nr_snap { p_c.primary } else { p_c.muted_foreground })
                                                                .cursor_pointer()
                                                                .on_click(move |_, _, cx| {
                                                                    view_nr.update(cx, |this, cx| {
                                                                        this.edit_rule_no_resolve = !this.edit_rule_no_resolve;
                                                                        cx.notify();
                                                                    });
                                                                })
                                                                .child(no_resolve_lbl.clone()),
                                                        )
                                                    })
                                                    .when(show_src, |bar| {
                                                        bar.child(
                                                            div()
                                                                .id(("re-ed-src", orig_idx))
                                                                .px(px(8.0))
                                                                .py(px(3.0))
                                                                .rounded(px(5.0))
                                                                .bg(if edit_src_snap { p_c.primary.opacity(0.16) } else { p_c.card })
                                                                .border_1()
                                                                .border_color(if edit_src_snap { p_c.primary } else { p_c.border })
                                                                .text_size(px(10.5))
                                                                .text_color(if edit_src_snap { p_c.primary } else { p_c.muted_foreground })
                                                                .cursor_pointer()
                                                                .on_click(move |_, _, cx| {
                                                                    view_sr.update(cx, |this, cx| {
                                                                        this.edit_rule_src = !this.edit_rule_src;
                                                                        cx.notify();
                                                                    });
                                                                })
                                                                .child(src_lbl.clone()),
                                                        )
                                                    }),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(6.0))
                                                    .child(
                                                        div()
                                                            .id(("re-ed-cancel", orig_idx))
                                                            .px(px(10.0))
                                                            .py(px(4.0))
                                                            .rounded(px(6.0))
                                                            .bg(p_can.muted)
                                                            .text_xs()
                                                            .text_color(p_can.foreground)
                                                            .cursor_pointer()
                                                            .on_click(move |_, window, cx| {
                                                                view_cancel.update(cx, |this, cx| {
                                                                    this.cancel_inline_rule_edit(pos, window, cx);
                                                                });
                                                            })
                                                            .child(cancel_lbl.clone()),
                                                    )
                                                    .child(
                                                        div()
                                                            .id(("re-ed-save", orig_idx))
                                                            .px(px(12.0))
                                                            .py(px(4.0))
                                                            .rounded(px(6.0))
                                                            .bg(p_save.primary)
                                                            .text_xs()
                                                            .font_medium()
                                                            .text_color(p_save.primary_foreground)
                                                            .cursor_pointer()
                                                            .on_click(move |_, window, cx| {
                                                                let id_c = edit_id.clone();
                                                                view_save.update(cx, |this, cx| {
                                                                    this.apply_inline_rule_edit(&id_c, window, cx);
                                                                });
                                                            })
                                                            .child(save_lbl.clone()),
                                                    ),
                                            ),
                                    ),
                            )
                            .into_any_element();
                    }

                    // Normal Rule Row (click to inline-edit, drag to reorder with clean rounded drop target)
                    let prev_orig_idx = pos.checked_sub(1).and_then(|i| idx_rc.get(i).copied());
                    let next_orig_idx = idx_rc.get(pos + 1).copied();
                    let st_up = st_list.clone();
                    let st_dn = st_list.clone();
                    let st_del = st_list.clone();
                    let st_en = st_list.clone();
                    let st_drop = st_list.clone();
                    let page_ed = page_weak.clone();
                    let page_del = page_weak.clone();
                    let page_drop = page_weak.clone();
                    let rule_id_ed = r.id.clone();
                    let rule_id_del = r.id.clone();
                    let is_del = r.is_deleted;
                    let is_cust = r.is_custom;
                    let is_enabled = r.enabled;
                    let is_drag_source = drag_source_snap == Some(orig_idx);
                    let extra_params = r.additional_params.clone();
                    let val_err = r.validation_error.as_deref().map(|e| {
                        crate::error_i18n::localize_error_message(e, &i18n_snap)
                    });
                    let inv_tip_c = invalid_tip.clone();
                    let full_rule_str = convert_visual_rule_to_string(r);
                    let drag_label = SharedString::from(full_rule_str.clone());
                    let payload_long = r.payload.len() > 26;
                    let payload_tip = SharedString::from(r.payload.clone());
                    let drop_border = p_c.primary;
                    let drop_bg = crate::theme::mix_hsla(p_c.primary, 0.16, p_c.card);
                    let row_hover_border = p_c.primary.opacity(0.45);
                    let row_hover_bg = crate::theme::mix_hsla(p_c.muted, 0.35, p_c.background);

                    div()
                        .id(("re-row", orig_idx))
                        .w_full()
                        .pb(px(5.0))
                        .child(
                            div()
                                .id(("re-card", orig_idx))
                                .w_full()
                                .min_h(px(36.0))
                                .px(px(8.0))
                                .py(px(5.0))
                                .rounded(px(8.0))
                                .bg(if is_del {
                                    p_c.destructive.opacity(0.06)
                                } else if is_cust && val_err.is_none() && is_enabled {
                                    p_c.success.opacity(0.07)
                                } else {
                                    p_c.background
                                })
                                .border_1()
                                .border_color(if is_del {
                                    p_c.destructive.opacity(0.3)
                                } else if is_cust && val_err.is_none() && is_enabled {
                                    p_c.success.opacity(0.3)
                                } else {
                                    p_c.border
                                })
                                .when(is_drag_source, |el| el.opacity(0.35))
                                .when(!is_del, |el| {
                                    el.cursor_pointer()
                                        .hover(move |st| {
                                            st.border_color(row_hover_border).bg(row_hover_bg)
                                        })
                                        .on_click(move |_, window, cx| {
                                            let _ = page_ed.update(cx, |page, cx| {
                                                page.begin_inline_rule_edit(&rule_id_ed, pos, window, cx);
                                            });
                                        })
                                        .on_drag(
                                            DraggedRule {
                                                index: orig_idx,
                                                label: drag_label,
                                            },
                                            |drag, _, _, cx| {
                                                cx.new(|_| DraggedRulePreview(drag.label.clone()))
                                            },
                                        )
                                })
                                .drag_over::<DraggedRule>(move |style, _, _, _| {
                                    style.border_color(drop_border).bg(drop_bg)
                                })
                                .on_drop::<DraggedRule>(move |drag, _, cx| {
                                    let _ = page_drop.update(cx, |page, _| {
                                        page.rule_drag_source_idx = None;
                                        page.rule_drag_scroll_speed = 0.0;
                                    });
                                    let from = drag.index;
                                    let to = orig_idx;
                                    let insert_idx = if from < to { to.saturating_sub(1) } else { to };
                                    if from == insert_idx {
                                        return;
                                    }
                                    st_drop.update(cx, |s, cx| {
                                        let len = s.visual_rules.len();
                                        if from < len && insert_idx < len {
                                            let mut moved = s.visual_rules.remove(from);
                                            moved.is_moved = true;
                                            if moved.source_rule.is_none() {
                                                let match_idx = s
                                                    .visual_rules
                                                    .iter()
                                                    .rposition(|r| r.rule_type.eq_ignore_ascii_case("MATCH"))
                                                    .unwrap_or(s.visual_rules.len());
                                                if insert_idx >= match_idx {
                                                    moved.position = Some("bottom".to_string());
                                                } else {
                                                    moved.position = Some("top".to_string());
                                                }
                                            }
                                            s.visual_rules.insert(insert_idx, moved);
                                            s.sync_rule_editor_dirty();
                                            cx.notify();
                                        }
                                    });
                                })
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .when((!is_enabled || val_err.is_some()) && !is_del, |el| el.opacity(0.55))
                                        .flex()
                                        .items_center()
                                        .gap(px(5.0))
                                        .child(
                                            div()
                                                .flex_shrink_0()
                                                .cursor_grab()
                                                .text_size(px(11.0))
                                                .text_color(p_c.muted_foreground.opacity(0.55))
                                                .child("⋮⋮"),
                                        )
                                        .child(
                                            div()
                                                .flex_shrink_0()
                                                .px(px(5.0))
                                                .py(px(1.0))
                                                .rounded(px(4.0))
                                                .bg(if is_cust && val_err.is_none() && is_enabled {
                                                    p_c.success.opacity(0.16)
                                                } else {
                                                    p_c.muted
                                                })
                                                .text_size(px(10.0))
                                                .font_family("Consolas")
                                                .text_color(if is_cust && val_err.is_none() && is_enabled {
                                                    p_c.success
                                                } else {
                                                    p_c.foreground
                                                })
                                                .child(r.rule_type.clone()),
                                        )
                                        .child(
                                            div()
                                                .id(("re-pl", orig_idx))
                                                .flex_1()
                                                .min_w(px(0.0))
                                                .text_xs()
                                                .font_family("Consolas")
                                                .text_color(if is_del {
                                                    p_c.muted_foreground.opacity(0.5)
                                                } else {
                                                    p_c.foreground
                                                })
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .when(payload_long, |el| el.tooltip(app_tooltip(payload_tip)))
                                                .child(if r.payload.is_empty() {
                                                    "—".to_string()
                                                } else {
                                                    r.payload.clone()
                                                }),
                                        )
                                        .when_some(val_err, |row, err_txt| {
                                            let tip = format!("{inv_tip_c} ({err_txt})");
                                            row.child(
                                                div()
                                                    .id(("re-err", orig_idx))
                                                    .flex_shrink_0()
                                                    .px(px(5.0))
                                                    .py(px(1.0))
                                                    .rounded(px(4.0))
                                                    .bg(p_c.destructive.opacity(0.18))
                                                    .text_size(px(10.0))
                                                    .text_color(p_c.destructive)
                                                    .tooltip(app_tooltip(tip))
                                                    .child("!"),
                                            )
                                        })
                                        .children(extra_params.into_iter().filter(|p| !p.is_empty()).map(|param| {
                                            div()
                                                .flex_shrink_0()
                                                .px(px(4.0))
                                                .py(px(1.0))
                                                .rounded(px(4.0))
                                                .bg(p_c.muted.opacity(0.85))
                                                .text_size(px(9.5))
                                                .font_family("Consolas")
                                                .text_color(p_c.muted_foreground)
                                                .child(param)
                                        }))
                                        .child(
                                            div()
                                                .flex_shrink_0()
                                                .max_w(px(110.0))
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .px(px(5.0))
                                                .py(px(1.0))
                                                .rounded(px(4.0))
                                                .bg(if r.proxy.eq_ignore_ascii_case("DIRECT") {
                                                    p_c.muted
                                                } else if r.proxy.eq_ignore_ascii_case("REJECT")
                                                    || r.proxy.eq_ignore_ascii_case("REJECT-DROP")
                                                {
                                                    p_c.destructive.opacity(0.15)
                                                } else {
                                                    p_c.primary.opacity(0.14)
                                                })
                                                .text_size(px(10.5))
                                                .text_color(if r.proxy.eq_ignore_ascii_case("DIRECT") {
                                                    p_c.muted_foreground
                                                } else if r.proxy.eq_ignore_ascii_case("REJECT")
                                                    || r.proxy.eq_ignore_ascii_case("REJECT-DROP")
                                                {
                                                    p_c.destructive
                                                } else {
                                                    p_c.primary
                                                })
                                                .child(render_emoji_text(&r.proxy, &emoji_list, 11.5)),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .flex()
                                        .items_center()
                                        .gap(px(2.0))
                                        .child({
                                            let p_h = p_c.clone();
                                            div()
                                                .id(("re-tog", orig_idx))
                                                .p(px(4.0))
                                                .rounded(px(4.0))
                                                .cursor_pointer()
                                                .hover(move |st| st.bg(p_h.muted))
                                                .on_click(move |_, _, cx| {
                                                    cx.stop_propagation();
                                                    st_en.update(cx, |s, cx| {
                                                        if let Some(item) = s.visual_rules.get_mut(orig_idx) {
                                                            item.enabled = !item.enabled;
                                                            s.sync_rule_editor_dirty();
                                                            cx.notify();
                                                        }
                                                    });
                                                })
                                                .child(lucide_icon(
                                                    if is_enabled { "eye" } else { "eye-off" },
                                                    px(12.0),
                                                    if is_enabled { p_c.muted_foreground } else { p_c.warning },
                                                ))
                                        })
                                        .when_some(prev_orig_idx, |row, target_idx| {
                                            let p_h = p_c.clone();
                                            row.child(
                                                div()
                                                    .id(("re-up", orig_idx))
                                                    .p(px(4.0))
                                                    .rounded(px(4.0))
                                                    .cursor_pointer()
                                                    .hover(move |st| st.bg(p_h.muted))
                                                    .on_click(move |_, _, cx| {
                                                        cx.stop_propagation();
                                                        st_up.update(cx, |s, cx| {
                                                            if orig_idx < s.visual_rules.len() && target_idx < s.visual_rules.len() {
                                                                s.visual_rules.swap(orig_idx, target_idx);
                                                                s.visual_rules[target_idx].is_moved = true;
                                                                if orig_idx.abs_diff(target_idx) > 1 {
                                                                    s.visual_rules[orig_idx].is_moved = true;
                                                                }
                                                                s.sync_rule_editor_dirty();
                                                                cx.notify();
                                                            }
                                                        });
                                                    })
                                                    .child(lucide_icon("arrow-up", px(12.0), p_c.muted_foreground)),
                                            )
                                        })
                                        .when_some(next_orig_idx, |row, target_idx| {
                                            let p_h = p_c.clone();
                                            row.child(
                                                div()
                                                    .id(("re-dn", orig_idx))
                                                    .p(px(4.0))
                                                    .rounded(px(4.0))
                                                    .cursor_pointer()
                                                    .hover(move |st| st.bg(p_h.muted))
                                                    .on_click(move |_, _, cx| {
                                                        cx.stop_propagation();
                                                        st_dn.update(cx, |s, cx| {
                                                            if orig_idx < s.visual_rules.len() && target_idx < s.visual_rules.len() {
                                                                s.visual_rules.swap(orig_idx, target_idx);
                                                                s.visual_rules[target_idx].is_moved = true;
                                                                if orig_idx.abs_diff(target_idx) > 1 {
                                                                    s.visual_rules[orig_idx].is_moved = true;
                                                                }
                                                                s.sync_rule_editor_dirty();
                                                                cx.notify();
                                                            }
                                                        });
                                                    })
                                                    .child(lucide_icon("arrow-down", px(12.0), p_c.muted_foreground)),
                                            )
                                        })
                                        .child({
                                            let p_h = p_c.clone();
                                            div()
                                                .id(("re-del", orig_idx))
                                                .p(px(4.0))
                                                .rounded(px(4.0))
                                                .cursor_pointer()
                                                .hover(move |st| st.bg(p_h.muted))
                                                .on_click(move |_, window, cx| {
                                                    cx.stop_propagation();
                                                    let mut removed_or_deleted = false;
                                                    st_del.update(cx, |s, cx| {
                                                        if let Some(p_idx) = s.visual_rules.iter().position(|x| x.id == rule_id_del) {
                                                            if s.visual_rules[p_idx].is_custom && s.visual_rules[p_idx].source_rule.is_none() {
                                                                s.visual_rules.remove(p_idx);
                                                                removed_or_deleted = true;
                                                            } else {
                                                                s.visual_rules[p_idx].is_deleted = !s.visual_rules[p_idx].is_deleted;
                                                                removed_or_deleted = s.visual_rules[p_idx].is_deleted;
                                                            }
                                                            s.sync_rule_editor_dirty();
                                                            cx.notify();
                                                        }
                                                    });
                                                    if removed_or_deleted {
                                                        let _ = page_del.update(cx, |page, cx| {
                                                            if page.editing_rule_id.as_deref() == Some(rule_id_del.as_str()) {
                                                                page.cancel_inline_rule_edit(pos, window, cx);
                                                            }
                                                        });
                                                    }
                                                })
                                                .child(lucide_icon(
                                                    if is_del { "undo-2" } else { "trash" },
                                                    px(12.0),
                                                    if is_del { p_c.primary } else { p_c.destructive },
                                                ))
                                        }),
                                ),
                        )
                        .into_any_element()
                })
                .size_full()
                .pr(px(12.0)),
            )
            .vertical_scrollbar(&self.rule_list_state)
    }
}
