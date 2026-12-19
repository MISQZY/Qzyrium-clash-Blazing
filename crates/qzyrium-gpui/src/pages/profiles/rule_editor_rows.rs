use super::{DraggedRule, DraggedRulePreview, ProfilesPageView};
use crate::components::form::{SelectConfig, accent_chip, emoji_select, plain_select};
use crate::components::{
    BadgeTone, app_tooltip, badge_pill, badge_pill_el, lucide_icon, proxy_target_colors,
    render_emoji_text,
};
use crate::i18n::{ActiveI18n, I18n};
use crate::state::AppState;
use crate::theme::{ActiveQzyriumPalette, QzyriumPalette};
use gpui::{
    AnyElement, App, AppContext, Context, Div, DragMoveEvent, Entity, Hsla, InteractiveElement,
    IntoElement, ParentElement, SharedString, Stateful, StatefulInteractiveElement, Styled,
    WeakEntity, Window, div, list, prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use gpui_component::input::{Input, InputState};
use gpui_component::scroll::ScrollableElement as _;
use qzyrium_core::rule_editor::{
    RULE_DEFINITIONS, VisualRuleItem, convert_visual_rule_to_string, supports_no_resolve,
    supports_src,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

struct RuleRowContext {
    palette: QzyriumPalette,
    rules: Rc<Vec<VisualRuleItem>>,
    indices: Rc<Vec<usize>>,
    targets: Rc<Vec<String>>,
    state: Entity<AppState>,
    page_entity: Entity<ProfilesPageView>,
    page_weak: WeakEntity<ProfilesPageView>,
    invalid_tip: String,
    cancel_lbl: String,
    save_lbl: String,
    no_resolve_lbl: String,
    src_lbl: String,
    i18n: I18n,
    editing_id: Option<String>,
    edit_open_t: f32,
    closing_id: Option<String>,
    closing_t: f32,
    edit_type: String,
    edit_proxy: String,
    edit_no_resolve: bool,
    edit_src: bool,
    edit_payload_input: Entity<InputState>,
    drag_source_idx: Option<usize>,
    emoji_paths: Rc<HashMap<String, PathBuf>>,
}

fn rule_row_action_btn(
    p: &QzyriumPalette,
    id: (&'static str, usize),
    icon: &str,
    color: Hsla,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let hover_bg = p.muted;
    div()
        .id(id)
        .p(px(4.0))
        .rounded(px(4.0))
        .cursor_pointer()
        .hover(move |st| st.bg(hover_bg))
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            on_click(window, cx);
        })
        .child(lucide_icon(icon, px(12.0), color))
}

fn swap_visual_rules(state: &Entity<AppState>, from: usize, to: usize, cx: &mut App) {
    state.update(cx, |s, cx| {
        if from < s.visual_rules.len() && to < s.visual_rules.len() {
            s.visual_rules.swap(from, to);
            s.visual_rules[to].is_moved = true;
            if from.abs_diff(to) > 1 {
                s.visual_rules[from].is_moved = true;
            }
            s.sync_rule_editor_dirty();
            cx.notify();
        }
    });
}

fn render_closing_rule_row(
    ctx: &RuleRowContext,
    r: &VisualRuleItem,
    orig_idx: usize,
) -> AnyElement {
    let p_c = &ctx.palette;
    let t = ctx.closing_t.clamp(0.0, 1.0);
    div()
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
                            badge_pill(p_c, r.rule_type.clone(), BadgeTone::Muted, true)
                                .px(px(5.0)),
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
                            badge_pill_el(
                                p_c,
                                render_emoji_text(&r.proxy, &ctx.emoji_paths, 11.5),
                                proxy_target_colors(p_c, &r.proxy).into(),
                                false,
                            )
                            .px(px(5.0))
                            .text_size(px(10.5)),
                        ),
                ),
        )
        .into_any_element()
}

fn render_inline_edit_row(
    ctx: &RuleRowContext,
    r: &VisualRuleItem,
    pos: usize,
    orig_idx: usize,
) -> AnyElement {
    // Inline Row Editor (matches original RuleEditRow.tsx) with smooth open reveal
    let p_c = &ctx.palette;
    let edit_id = r.id.clone();
    let edit_type_cur = ctx.edit_type.clone();
    let edit_proxy_cur = ctx.edit_proxy.clone();
    let is_match = edit_type_cur.eq_ignore_ascii_case("MATCH");
    let show_nr = supports_no_resolve(&edit_type_cur);
    let show_src = supports_src(&edit_type_cur);
    let view_t = ctx.page_entity.clone();
    let view_p = ctx.page_entity.clone();
    let view_nr = ctx.page_entity.clone();
    let view_sr = ctx.page_entity.clone();
    let view_cancel = ctx.page_entity.clone();
    let view_save = ctx.page_entity.clone();
    let open_t = ctx.edit_open_t.clamp(0.0, 1.0);
    let mut edit_type_items: Vec<(String, String)> = RULE_DEFINITIONS
        .iter()
        .map(|d| (d.name.to_string(), d.name.to_string()))
        .collect();
    let edit_type_upper = edit_type_cur.to_ascii_uppercase();
    if !edit_type_items.iter().any(|(v, _)| v == &edit_type_upper) {
        edit_type_items.insert(0, (edit_type_upper.clone(), edit_type_cur));
    }

    div()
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
                        .child(plain_select(
                            ("re-ed-type", orig_idx),
                            edit_type_upper,
                            edit_type_items,
                            SelectConfig {
                                width: Some(px(142.0)),
                                height: px(30.0),
                                menu_min_w: px(200.0),
                                menu_max_h: px(240.0),
                                ..Default::default()
                            },
                            move |name, cx| {
                                view_t.update(cx, |this, cx| {
                                    if !supports_no_resolve(&name) {
                                        this.edit_rule_no_resolve = false;
                                    }
                                    if !supports_src(&name) {
                                        this.edit_rule_src = false;
                                    }
                                    this.edit_rule_type = name;
                                    this.splice_rule_row(pos);
                                    cx.notify();
                                });
                            },
                        ))
                        .when(!is_match, |row| {
                            row.child(
                                div().flex_1().min_w(px(130.0)).child(
                                    Input::new(&ctx.edit_payload_input)
                                        .text_xs()
                                        .py(px(3.0))
                                        .min_h(px(30.0)),
                                ),
                            )
                        })
                        .child(emoji_select(
                            ("re-ed-target", orig_idx),
                            edit_proxy_cur,
                            (*ctx.targets).clone(),
                            ctx.emoji_paths.clone(),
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
                                        accent_chip(
                                            p_c,
                                            ("re-ed-nr", orig_idx),
                                            ctx.no_resolve_lbl.clone(),
                                            ctx.edit_no_resolve,
                                            move |_, _, cx| {
                                                view_nr.update(cx, |this, cx| {
                                                    this.edit_rule_no_resolve =
                                                        !this.edit_rule_no_resolve;
                                                    cx.notify();
                                                });
                                            },
                                        )
                                        .px(px(8.0))
                                        .py(px(3.0))
                                        .rounded(px(5.0))
                                        .text_size(px(10.5))
                                        .font_normal()
                                        .when(!ctx.edit_no_resolve, |el| el.bg(p_c.card)),
                                    )
                                })
                                .when(show_src, |bar| {
                                    bar.child(
                                        accent_chip(
                                            p_c,
                                            ("re-ed-src", orig_idx),
                                            ctx.src_lbl.clone(),
                                            ctx.edit_src,
                                            move |_, _, cx| {
                                                view_sr.update(cx, |this, cx| {
                                                    this.edit_rule_src = !this.edit_rule_src;
                                                    cx.notify();
                                                });
                                            },
                                        )
                                        .px(px(8.0))
                                        .py(px(3.0))
                                        .rounded(px(5.0))
                                        .text_size(px(10.5))
                                        .font_normal()
                                        .when(!ctx.edit_src, |el| el.bg(p_c.card)),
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
                                        .bg(p_c.muted)
                                        .text_xs()
                                        .text_color(p_c.foreground)
                                        .cursor_pointer()
                                        .on_click(move |_, window, cx| {
                                            view_cancel.update(cx, |this, cx| {
                                                this.cancel_inline_rule_edit(pos, window, cx);
                                            });
                                        })
                                        .child(ctx.cancel_lbl.clone()),
                                )
                                .child(
                                    div()
                                        .id(("re-ed-save", orig_idx))
                                        .px(px(12.0))
                                        .py(px(4.0))
                                        .rounded(px(6.0))
                                        .bg(p_c.primary)
                                        .text_xs()
                                        .font_medium()
                                        .text_color(p_c.primary_foreground)
                                        .cursor_pointer()
                                        .on_click(move |_, window, cx| {
                                            let id_c = edit_id.clone();
                                            view_save.update(cx, |this, cx| {
                                                this.apply_inline_rule_edit(&id_c, window, cx);
                                            });
                                        })
                                        .child(ctx.save_lbl.clone()),
                                ),
                        ),
                ),
        )
        .into_any_element()
}

fn render_normal_rule_row(
    ctx: &RuleRowContext,
    r: &VisualRuleItem,
    pos: usize,
    orig_idx: usize,
) -> AnyElement {
    // Normal Rule Row (click to inline-edit, drag to reorder with clean rounded drop target)
    let p_c = &ctx.palette;
    let prev_orig_idx = pos.checked_sub(1).and_then(|i| ctx.indices.get(i).copied());
    let next_orig_idx = ctx.indices.get(pos + 1).copied();
    let st_up = ctx.state.clone();
    let st_dn = ctx.state.clone();
    let st_del = ctx.state.clone();
    let st_en = ctx.state.clone();
    let st_drop = ctx.state.clone();
    let page_ed = ctx.page_weak.clone();
    let page_del = ctx.page_weak.clone();
    let page_drop = ctx.page_weak.clone();
    let rule_id_ed = r.id.clone();
    let rule_id_del = r.id.clone();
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
                .child(
                    div()
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .gap(px(2.0))
                        .child(rule_row_action_btn(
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
                                    if let Some(item) = s.visual_rules.get_mut(orig_idx) {
                                        item.enabled = !item.enabled;
                                        s.sync_rule_editor_dirty();
                                        cx.notify();
                                    }
                                });
                            },
                        ))
                        .when_some(prev_orig_idx, |row, target_idx| {
                            row.child(rule_row_action_btn(
                                p_c,
                                ("re-up", orig_idx),
                                "arrow-up",
                                p_c.muted_foreground,
                                move |_, cx| {
                                    swap_visual_rules(&st_up, orig_idx, target_idx, cx);
                                },
                            ))
                        })
                        .when_some(next_orig_idx, |row, target_idx| {
                            row.child(rule_row_action_btn(
                                p_c,
                                ("re-dn", orig_idx),
                                "arrow-down",
                                p_c.muted_foreground,
                                move |_, cx| {
                                    swap_visual_rules(&st_dn, orig_idx, target_idx, cx);
                                },
                            ))
                        })
                        .child(rule_row_action_btn(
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
                                    if let Some(p_idx) =
                                        s.visual_rules.iter().position(|x| x.id == rule_id_del)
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
                                        if page.editing_rule_id.as_deref()
                                            == Some(rule_id_del.as_str())
                                        {
                                            page.cancel_inline_rule_edit(pos, window, cx);
                                        }
                                    });
                                }
                            },
                        )),
                ),
        )
        .into_any_element()
}

impl ProfilesPageView {
    pub(super) fn render_rule_editor_list(
        &self,
        rules: &[VisualRuleItem],
        filtered_indices: Vec<usize>,
        targets: &[String],
        emoji_rc: Rc<HashMap<String, PathBuf>>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let page_entity = cx.entity().clone();
        let row_ctx = RuleRowContext {
            palette: cx.palette().clone(),
            rules: Rc::new(rules.to_vec()),
            indices: Rc::new(filtered_indices),
            targets: Rc::new(targets.to_vec()),
            state: self.state.clone(),
            page_weak: page_entity.downgrade(),
            page_entity,
            invalid_tip: cx.t("profiles", "ruleValidationError"),
            cancel_lbl: cx.t("profiles", "cancel"),
            save_lbl: cx.t("common", "save"),
            no_resolve_lbl: cx.t("profiles", "noResolve"),
            src_lbl: cx.t("profiles", "src"),
            i18n: cx.i18n().clone(),
            editing_id: self.editing_rule_id.clone(),
            edit_open_t: self.edit_open_t,
            closing_id: self.closing_edit_rule_id.clone(),
            closing_t: self.closing_edit_t,
            edit_type: self.edit_rule_type.clone(),
            edit_proxy: self.edit_rule_proxy.clone(),
            edit_no_resolve: self.edit_rule_no_resolve,
            edit_src: self.edit_rule_src,
            edit_payload_input: self.edit_rule_payload_input.clone(),
            drag_source_idx: self.rule_drag_source_idx,
            emoji_paths: emoji_rc,
        };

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
                    let Some(&orig_idx) = row_ctx.indices.get(pos) else {
                        return div().into_any_element();
                    };
                    let Some(r) = row_ctx.rules.get(orig_idx) else {
                        return div().into_any_element();
                    };
                    let is_editing = row_ctx.editing_id.as_deref() == Some(r.id.as_str());
                    let is_closing_edit =
                        !is_editing && row_ctx.closing_id.as_deref() == Some(r.id.as_str());

                    if is_closing_edit {
                        render_closing_rule_row(&row_ctx, r, orig_idx)
                    } else if is_editing {
                        render_inline_edit_row(&row_ctx, r, pos, orig_idx)
                    } else {
                        render_normal_rule_row(&row_ctx, r, pos, orig_idx)
                    }
                })
                .size_full()
                .pr(px(12.0)),
            )
            .vertical_scrollbar(&self.rule_list_state)
    }
}
