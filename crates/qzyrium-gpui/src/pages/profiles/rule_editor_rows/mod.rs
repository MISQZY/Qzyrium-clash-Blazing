mod edit_row;
mod normal_row;

use super::{DraggedRule, ProfilesPageView};
use crate::components::{
    BadgeTone, badge_pill, badge_pill_el, lucide_icon, proxy_target_colors, render_emoji_text,
};
use crate::i18n::{ActiveI18n, I18n};
use crate::state::AppState;
use crate::theme::{ActiveQzyriumPalette, QzyriumPalette};
use edit_row::render_inline_edit_row;
use gpui::{
    AnyElement, App, Context, Div, DragMoveEvent, Entity, Hsla, InteractiveElement, IntoElement,
    ParentElement, SharedString, Stateful, StatefulInteractiveElement, Styled, WeakEntity, Window,
    div, list, px,
};
use gpui_component::input::InputState;
use gpui_component::scroll::ScrollableElement as _;
use normal_row::render_normal_rule_row;
use qzyrium_core::rule_editor::VisualRuleItem;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

struct RuleRowContext {
    palette: QzyriumPalette,
    rules: Rc<Vec<VisualRuleItem>>,
    indices: Rc<Vec<usize>>,
    targets: Rc<Vec<String>>,
    state: Entity<AppState>,
    page_entity: Entity<ProfilesPageView>,
    page_weak: WeakEntity<ProfilesPageView>,
    invalid_tip: String,
    enable_tip: String,
    disable_tip: String,
    move_up_tip: String,
    move_down_tip: String,
    delete_tip: String,
    restore_tip: String,
    cancel_lbl: String,
    save_lbl: String,
    shortcut_hint: SharedString,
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
    emoji_paths: Arc<HashMap<String, PathBuf>>,
    mono: SharedString,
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
                                .font_family(crate::theme::default_mono_font_family())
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

impl ProfilesPageView {
    pub(super) fn render_rule_editor_list(
        &self,
        rules: &[VisualRuleItem],
        filtered_indices: Vec<usize>,
        targets: &[String],
        emoji_paths: Arc<HashMap<String, PathBuf>>,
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
            enable_tip: cx.t("profiles", "enableRule"),
            disable_tip: cx.t("profiles", "disableRule"),
            move_up_tip: cx.t("profiles", "moveUp"),
            move_down_tip: cx.t("profiles", "moveDown"),
            delete_tip: cx.t("profiles", "delete"),
            restore_tip: cx.t("profiles", "restore"),
            cancel_lbl: cx.t("profiles", "cancel"),
            save_lbl: cx.t("common", "save"),
            shortcut_hint: cx.t("profiles", "inlineEditShortcutsHint").into(),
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
            emoji_paths,
            mono: crate::theme::mono_font(cx),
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
                .pr(px(crate::components::SCROLLBAR_GUTTER)),
            )
            .vertical_scrollbar(&self.rule_list_state)
    }
}
