//! Create-rule left panel form for the Profile Rule Editor Dialog.

use super::ProfilesPageView;
use crate::components::form::{compact_checkbox_chip, emoji_select, plain_select, SelectConfig};
use crate::components::lucide_icon;
use crate::i18n::ActiveI18n;
use crate::theme::QzyriumPalette;
use gpui::{
    div, prelude::FluentBuilder as _, px, Context, InteractiveElement, IntoElement, ParentElement,
    Pixels, StatefulInteractiveElement, Styled,
};
use gpui_component::input::Input;
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::StyledExt;
use qzyrium_core::rule_editor::{supports_no_resolve, supports_src, RULE_DEFINITIONS};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

impl ProfilesPageView {
    pub(super) fn render_rule_editor_create_panel(
        &self,
        p: &QzyriumPalette,
        is_narrow: bool,
        left_panel_w: Pixels,
        targets: &[String],
        emoji_paths: Arc<HashMap<String, PathBuf>>,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let p = p.clone();
        let cur_type_idx = self.rule_type_idx % RULE_DEFINITIONS.len();
        let def = RULE_DEFINITIONS[cur_type_idx];
        let selected_target = targets
            .get(self.rule_target_idx % targets.len().max(1))
            .cloned()
            .unwrap_or_else(|| "DIRECT".to_string());
        let create_expanded = !is_narrow || self.rule_create_expanded_narrow;
        let rule_type_items: Vec<(usize, String)> = RULE_DEFINITIONS
            .iter()
            .enumerate()
            .map(|(i, d)| (i, d.name.to_string()))
            .collect();
        let view_type = cx.entity().clone();
        let view_target = cx.entity().clone();
        let targets_menu = targets.to_vec();
        let selected_target_menu = selected_target;
        let p_h1 = p.clone();
        let p_h2 = p.clone();
        let p_tog = p.clone();

        div()
            .id("re-left-create-panel")
            .when(!is_narrow, |el| {
                el.w(left_panel_w)
                    .max_h_full()
                    .flex_shrink_0()
                    .self_start()
                    .p(px(14.0))
            })
            .when(is_narrow, |el| {
                el.w_full().max_h(px(280.0)).flex_shrink_0().p(px(10.0))
            })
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
                            if create_expanded {
                                "chevron-up"
                            } else {
                                "chevron-down"
                            },
                            px(14.0),
                            p_tog.muted_foreground,
                        )),
                )
            })
            .when(create_expanded, |col| {
                col.child(
                    div()
                        .id("re-create-form-scroll")
                        .w_full()
                        .pr(px(crate::components::SCROLLBAR_GUTTER))
                        .when(is_narrow, |d| d.max_h(px(226.0)))
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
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
                                .child(plain_select(
                                    "re-type-select",
                                    cur_type_idx,
                                    rule_type_items,
                                    SelectConfig {
                                        menu_min_w: px(220.0),
                                        menu_max_h: px(260.0),
                                        ..Default::default()
                                    },
                                    move |i, cx| {
                                        let d = RULE_DEFINITIONS[i];
                                        view_type.update(cx, |this, cx| {
                                            this.rule_type_idx = i;
                                            if !supports_no_resolve(d.name) {
                                                this.rule_no_resolve = false;
                                            }
                                            if !supports_src(d.name) {
                                                this.rule_src = false;
                                            }
                                            cx.notify();
                                        });
                                    },
                                )),
                        )
                        // Payload input
                        .when(def.name != "MATCH", |col| {
                            col.child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.0))
                                    .child(div().text_xs().text_color(p.muted_foreground).child(
                                        format!(
                                            "{} ({})",
                                            cx.t("profiles", "payload"),
                                            def.example
                                        ),
                                    ))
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
                            let emoji_menu = emoji_paths.clone();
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
                                    SelectConfig {
                                        height: px(32.0),
                                        menu_min_w: px(220.0),
                                        menu_max_h: px(260.0),
                                        ..Default::default()
                                    },
                                    move |i, _, cx| {
                                        view_target.update(cx, |this, cx| {
                                            this.rule_target_idx = i;
                                            cx.notify();
                                        });
                                    },
                                ))
                        })
                        // no-resolve / src switches
                        .when(
                            supports_no_resolve(def.name) || supports_src(def.name),
                            |col| {
                                let nr = self.rule_no_resolve;
                                let sr = self.rule_src;
                                col.child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .gap(px(6.0))
                                        .when(supports_no_resolve(def.name), |r| {
                                            r.child(
                                                compact_checkbox_chip(
                                                    &p,
                                                    "re-no-resolve",
                                                    cx.t("profiles", "noResolve"),
                                                    nr,
                                                    cx.listener(|this, _, _, cx| {
                                                        this.rule_no_resolve =
                                                            !this.rule_no_resolve;
                                                        cx.notify();
                                                    }),
                                                )
                                                .when(!nr, |el| el.bg(p.card)),
                                            )
                                        })
                                        .when(supports_src(def.name), |r| {
                                            r.child(
                                                compact_checkbox_chip(
                                                    &p,
                                                    "re-src",
                                                    cx.t("profiles", "src"),
                                                    sr,
                                                    cx.listener(|this, _, _, cx| {
                                                        this.rule_src = !this.rule_src;
                                                        cx.notify();
                                                    }),
                                                )
                                                .when(!sr, |el| el.bg(p.card)),
                                            )
                                        }),
                                )
                            },
                        )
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
                                        .min_w(px(0.0))
                                        .px(px(8.0))
                                        .h(px(32.0))
                                        .rounded(px(7.0))
                                        .bg(p.primary)
                                        .hover(move |st| st.bg(p_h1.primary.opacity(0.88)))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .whitespace_nowrap()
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
                                        .min_w(px(0.0))
                                        .px(px(8.0))
                                        .h(px(32.0))
                                        .rounded(px(7.0))
                                        .bg(p.muted)
                                        .border_1()
                                        .border_color(p.border)
                                        .hover(move |st| {
                                            st.bg(crate::theme::mix_hsla(
                                                p_h2.foreground,
                                                0.08,
                                                p_h2.muted,
                                            ))
                                        })
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .whitespace_nowrap()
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
                        .overflow_y_scrollbar(),
                )
            })
    }
}
