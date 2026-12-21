use super::super::{DraggedRule, DraggedRulePreview};
use super::{RuleRowContext, rule_row_action_btn, swap_visual_rules};
use crate::components::{
    BadgeTone, app_tooltip, badge_pill, badge_pill_el, proxy_target_colors, render_emoji_text,
};
use gpui::{
    AnyElement, AppContext, Div, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder as _, px,
};
use qzyrium_core::rule_editor::{VisualRuleItem, convert_visual_rule_to_string};

fn render_normal_row_actions(
    ctx: &RuleRowContext,
    r: &VisualRuleItem,
    pos: usize,
    orig_idx: usize,
) -> Div {
    let p_c = &ctx.palette;
    let prev_orig_idx = pos.checked_sub(1).and_then(|i| ctx.indices.get(i).copied());
    let next_orig_idx = ctx.indices.get(pos + 1).copied();
    let st_up = ctx.state.clone();
    let st_dn = ctx.state.clone();
    let st_del = ctx.state.clone();
    let st_en = ctx.state.clone();
    let page_del = ctx.page_weak.clone();
    let rule_id_del = r.id.clone();
    let is_del = r.is_deleted;
    let is_enabled = r.enabled;

    let tog_tip = if is_enabled {
        ctx.disable_tip.clone()
    } else {
        ctx.enable_tip.clone()
    };
    let up_tip = ctx.move_up_tip.clone();
    let dn_tip = ctx.move_down_tip.clone();
    let del_tip = if is_del {
        ctx.restore_tip.clone()
    } else {
        ctx.delete_tip.clone()
    };

    div()
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(px(2.0))
        .child(
            rule_row_action_btn(
                p_c,
                ("re-tog", orig_idx),
                if is_enabled { "eye" } else { "eye-off" },
                if is_enabled {
                    p_c.muted_foreground
                } else {
                    p_c.warning
                },
                move |_, cx| {
                    st_en.update(cx, |s, cx| {
                        if s.rule_editor_saving {
                            return;
                        }
                        if let Some(item) = s.visual_rules.get_mut(orig_idx) {
                            item.enabled = !item.enabled;
                            s.sync_rule_editor_dirty();
                            cx.notify();
                        }
                    });
                },
            )
            .tooltip(app_tooltip(tog_tip)),
        )
        .when_some(prev_orig_idx, |row, target_idx| {
            row.child(
                rule_row_action_btn(
                    p_c,
                    ("re-up", orig_idx),
                    "arrow-up",
                    p_c.muted_foreground,
                    move |_, cx| {
                        if st_up.read(cx).rule_editor_saving {
                            return;
                        }
                        swap_visual_rules(&st_up, orig_idx, target_idx, cx);
                    },
                )
                .tooltip(app_tooltip(up_tip)),
            )
        })
        .when_some(next_orig_idx, |row, target_idx| {
            row.child(
                rule_row_action_btn(
                    p_c,
                    ("re-dn", orig_idx),
                    "arrow-down",
                    p_c.muted_foreground,
                    move |_, cx| {
                        if st_dn.read(cx).rule_editor_saving {
                            return;
                        }
                        swap_visual_rules(&st_dn, orig_idx, target_idx, cx);
                    },
                )
                .tooltip(app_tooltip(dn_tip)),
            )
        })
        .child(
            rule_row_action_btn(
                p_c,
                ("re-del", orig_idx),
                if is_del { "undo-2" } else { "trash" },
                if is_del {
                    p_c.primary
                } else {
                    p_c.destructive
                },
                move |window, cx| {
                    let mut removed_or_deleted = false;
                    st_del.update(cx, |s, cx| {
                        if s.rule_editor_saving {
                            return;
                        }
                        if let Some(p_idx) = s.visual_rules.iter().position(|x| x.id == rule_id_del)
                        {
                            if s.visual_rules[p_idx].is_custom
                                && s.visual_rules[p_idx].source_rule.is_none()
                            {
                                s.visual_rules.remove(p_idx);
                                removed_or_deleted = true;
                            } else {
                                s.visual_rules[p_idx].is_deleted =
                                    !s.visual_rules[p_idx].is_deleted;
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
                },
            )
            .tooltip(app_tooltip(del_tip)),
        )
}

pub(super) fn render_normal_rule_row(
    ctx: &RuleRowContext,
    r: &VisualRuleItem,
    pos: usize,
    orig_idx: usize,
) -> AnyElement {
    // Normal Rule Row (click to inline-edit, drag to reorder with clean rounded drop target)
    let p_c = &ctx.palette;
    let st_drop = ctx.state.clone();
    let page_ed = ctx.page_weak.clone();
    let page_drop = ctx.page_weak.clone();
    let rule_id_ed = r.id.clone();
    let is_del = r.is_deleted;
    let is_cust = r.is_custom;
    let is_enabled = r.enabled;
    let is_drag_source = ctx.drag_source_idx == Some(orig_idx);
    let extra_params = r.additional_params.clone();
    let val_err = r
        .validation_error
        .as_deref()
        .map(|e| crate::error_i18n::localize_error_message(e, &ctx.i18n));
    let inv_tip_c = ctx.invalid_tip.clone();
    let full_rule_str = convert_visual_rule_to_string(r);
    let drag_label = SharedString::from(full_rule_str);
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
                        .hover(move |st| st.border_color(row_hover_border).bg(row_hover_bg))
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
                            |drag, _, _, cx| cx.new(|_| DraggedRulePreview(drag.label.clone())),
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
                    if from == to {
                        return;
                    }
                    st_drop.update(cx, |s, cx| {
                        if s.rule_editor_saving {
                            return;
                        }
                        let len = s.visual_rules.len();
                        if from < len && to < len {
                            let mut moved = s.visual_rules.remove(from);
                            moved.is_moved = true;
                            if moved.source_rule.is_none() {
                                let match_idx = s
                                    .visual_rules
                                    .iter()
                                    .rposition(|r| r.rule_type.eq_ignore_ascii_case("MATCH"))
                                    .unwrap_or(s.visual_rules.len());
                                if to >= match_idx {
                                    moved.position = Some("bottom".to_string());
                                } else {
                                    moved.position = Some("top".to_string());
                                }
                            }
                            s.visual_rules.insert(to, moved);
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
                        .when((!is_enabled || val_err.is_some()) && !is_del, |el| {
                            el.opacity(0.55)
                        })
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
                        .child({
                            let tone = if is_cust && val_err.is_none() && is_enabled {
                                BadgeTone::Custom(p_c.success.opacity(0.16), p_c.success)
                            } else {
                                BadgeTone::Muted
                            };
                            badge_pill(p_c, r.rule_type.clone(), tone, true).px(px(5.0))
                        })
                        .child(
                            div()
                                .id(("re-pl", orig_idx))
                                .flex_1()
                                .min_w(px(0.0))
                                .text_xs()
                                .font_family(crate::theme::default_mono_font_family())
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
                                badge_pill(
                                    p_c,
                                    "!",
                                    BadgeTone::Custom(
                                        p_c.destructive.opacity(0.18),
                                        p_c.destructive,
                                    ),
                                    false,
                                )
                                .id(("re-err", orig_idx))
                                .px(px(5.0))
                                .tooltip(app_tooltip(tip)),
                            )
                        })
                        .children(
                            extra_params
                                .into_iter()
                                .filter(|p| !p.is_empty())
                                .map(|param| {
                                    badge_pill(
                                        p_c,
                                        param,
                                        BadgeTone::Custom(
                                            p_c.muted.opacity(0.85),
                                            p_c.muted_foreground,
                                        ),
                                        true,
                                    )
                                    .px(px(4.0))
                                    .text_size(px(9.5))
                                }),
                        )
                        .child(
                            badge_pill_el(
                                p_c,
                                render_emoji_text(&r.proxy, &ctx.emoji_paths, 11.5),
                                proxy_target_colors(p_c, &r.proxy).into(),
                                false,
                            )
                            .max_w(px(110.0))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .px(px(5.0))
                            .text_size(px(10.5)),
                        ),
                )
                .child(render_normal_row_actions(ctx, r, pos, orig_idx)),
        )
        .into_any_element()
}
