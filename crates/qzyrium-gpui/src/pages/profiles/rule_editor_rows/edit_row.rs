use super::RuleRowContext;
use crate::components::app_tooltip;
use crate::components::form::{compact_checkbox_chip, emoji_select, plain_select, SelectConfig};
use gpui::{
    div, prelude::FluentBuilder as _, px, AnyElement, InteractiveElement, IntoElement,
    ParentElement, StatefulInteractiveElement, Styled,
};
use gpui_component::input::Input;
use gpui_component::StyledExt;
use qzyrium_core::rule_editor::{
    supports_no_resolve, supports_src, VisualRuleItem, RULE_DEFINITIONS,
};

pub(super) fn render_inline_edit_row(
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
                        .opacity(0.85 + 0.15 * open_t)
                })
                .p(px(8.0))
                .rounded(px(8.0))
                .border_1()
                .border_color(p_c.primary.opacity(0.55))
                .bg(crate::theme::mix_hsla(p_c.primary, 0.06, p_c.card))
                .flex()
                .flex_col()
                .gap(px(6.0))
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
                                width: Some(px(148.0)),
                                height: px(32.0),
                                menu_min_w: px(200.0),
                                menu_max_h: px(240.0),
                                font_family: Some(ctx.mono.clone()),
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
                                        .focus_bordered(false)
                                        .text_xs()
                                        .font_family(ctx.mono.clone())
                                        .py(px(4.0))
                                        .min_h(px(32.0)),
                                ),
                            )
                        })
                        .child(emoji_select(
                            ("re-ed-target", orig_idx),
                            edit_proxy_cur,
                            (*ctx.targets).clone(),
                            ctx.emoji_paths.clone(),
                            SelectConfig {
                                width: Some(px(136.0)),
                                height: px(32.0),
                                menu_min_w: px(210.0),
                                menu_max_h: px(260.0),
                                font_family: Some(ctx.mono.clone()),
                                ..Default::default()
                            },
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
                        .when(show_nr || show_src, |row| {
                            row.pt(px(6.0))
                                .border_t_1()
                                .border_color(p_c.border.opacity(0.45))
                        })
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(px(6.0))
                                .when(show_nr, |bar| {
                                    bar.child(
                                        compact_checkbox_chip(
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
                                        .when(!ctx.edit_no_resolve, |el| el.bg(p_c.card)),
                                    )
                                })
                                .when(show_src, |bar| {
                                    bar.child(
                                        compact_checkbox_chip(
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
                                        .when(!ctx.edit_src, |el| el.bg(p_c.card)),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .justify_end()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .id(("re-ed-kbd-hint", orig_idx))
                                        .flex()
                                        .items_center()
                                        .gap(px(4.0))
                                        .mr(px(4.0))
                                        .tooltip(app_tooltip(ctx.shortcut_hint.clone()))
                                        .child(
                                            div()
                                                .px(px(5.0))
                                                .py(px(1.5))
                                                .rounded(px(4.0))
                                                .bg(p_c.muted.opacity(0.55))
                                                .border_1()
                                                .border_color(p_c.border.opacity(0.6))
                                                .text_size(px(10.0))
                                                .font_family(ctx.mono.clone())
                                                .text_color(p_c.muted_foreground)
                                                .child("Enter"),
                                        )
                                        .child(
                                            div()
                                                .px(px(5.0))
                                                .py(px(1.5))
                                                .rounded(px(4.0))
                                                .bg(p_c.muted.opacity(0.55))
                                                .border_1()
                                                .border_color(p_c.border.opacity(0.6))
                                                .text_size(px(10.0))
                                                .font_family(ctx.mono.clone())
                                                .text_color(p_c.muted_foreground)
                                                .child("Esc"),
                                        ),
                                )
                                .child({
                                    let cancel_hover_bg = p_c.muted;
                                    let cancel_active_bg =
                                        crate::theme::mix_hsla(p_c.muted, 0.85, p_c.background);
                                    div()
                                        .id(("re-ed-cancel", orig_idx))
                                        .flex_shrink_0()
                                        .whitespace_nowrap()
                                        .h(px(26.0))
                                        .px(px(10.0))
                                        .rounded(px(6.0))
                                        .bg(p_c.card)
                                        .border_1()
                                        .border_color(p_c.border)
                                        .flex()
                                        .items_center()
                                        .text_xs()
                                        .font_normal()
                                        .text_color(p_c.foreground)
                                        .cursor_pointer()
                                        .hover(move |st| st.bg(cancel_hover_bg))
                                        .active(move |st| st.bg(cancel_active_bg))
                                        .on_click(move |_, window, cx| {
                                            view_cancel.update(cx, |this, cx| {
                                                this.cancel_inline_rule_edit(pos, window, cx);
                                            });
                                        })
                                        .child(ctx.cancel_lbl.clone())
                                })
                                .child({
                                    let save_hover_bg = p_c.primary.opacity(0.88);
                                    let save_active_bg = p_c.primary.opacity(0.78);
                                    div()
                                        .id(("re-ed-save", orig_idx))
                                        .flex_shrink_0()
                                        .whitespace_nowrap()
                                        .h(px(26.0))
                                        .px(px(12.0))
                                        .rounded(px(6.0))
                                        .bg(p_c.primary)
                                        .flex()
                                        .items_center()
                                        .text_xs()
                                        .font_medium()
                                        .text_color(p_c.primary_foreground)
                                        .cursor_pointer()
                                        .hover(move |st| st.bg(save_hover_bg))
                                        .active(move |st| st.bg(save_active_bg))
                                        .on_click(move |_, window, cx| {
                                            let id_c = edit_id.clone();
                                            view_save.update(cx, |this, cx| {
                                                this.apply_inline_rule_edit(&id_c, window, cx);
                                            });
                                        })
                                        .child(ctx.save_lbl.clone())
                                }),
                        ),
                ),
        )
        .into_any_element()
}
