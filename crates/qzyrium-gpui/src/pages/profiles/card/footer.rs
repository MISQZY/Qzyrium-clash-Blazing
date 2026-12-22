use super::super::ProfilesPageView;
use crate::components::toolbar::icon_btn;
use crate::components::{app_tooltip, stable_slot};
use crate::format::format_unix_timestamp;
use crate::i18n::ActiveI18n;
use crate::theme::QzyriumPalette;
use gpui::{
    App, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement,
    Styled, div, prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use qzyrium_core::ProfileItem;

impl ProfilesPageView {
    pub(super) fn render_card_footer(
        &self,
        p: &QzyriumPalette,
        prof: &ProfileItem,
        is_active: bool,
        is_activating: bool,
        is_cards: bool,
        cx: &App,
    ) -> impl IntoElement {
        let p = p.clone();
        let id_sel = prof.id.clone();
        let id_rules = prof.id.clone();
        let st_sel = self.state.clone();
        let st_rules = self.state.clone();
        let select_lbl = if is_activating {
            cx.t("profiles", "activating")
        } else if is_active {
            cx.t("profiles", "active")
        } else {
            cx.t("profiles", "select")
        };

        let upd_secs = if prof.updated_at > 10_000_000_000 {
            prof.updated_at / 1000
        } else {
            prof.updated_at
        };
        let upd_date = format_unix_timestamp(upd_secs);
        let upd_lbl = cx.t_args("profiles", "updated", &[("date", &upd_date)]);

        let active_lbl = cx.t("profiles", "active");
        let select_lbl_txt = cx.t("profiles", "select");
        let activating_lbl = cx.t("profiles", "activating");
        let make_slot = |with_dot: bool, label: String| {
            div()
                .flex()
                .items_center()
                .justify_center()
                .gap(px(7.0))
                .whitespace_nowrap()
                .when(with_dot, |r| {
                    r.child(
                        div()
                            .size(px(7.0))
                            .rounded_full()
                            .bg(p.primary)
                            .flex_shrink_0(),
                    )
                })
                .child(label)
                .into_any_element()
        };
        let slot_active = make_slot(is_active && !is_activating, select_lbl);
        let slot_variants = [
            make_slot(true, active_lbl),
            make_slot(false, select_lbl_txt),
            make_slot(false, activating_lbl),
        ];

        let action_buttons = div()
            .flex()
            .items_center()
            .when(is_cards, |row| row.w_full())
            .gap(px(8.0))
            .child(
                div()
                    .id(SharedString::from(format!("prof-select-{}", id_sel)))
                    .when(is_cards, |b| b.flex_1().h(px(36.0)))
                    .when(!is_cards, |b| b.h(px(28.0)).px(px(12.0)))
                    .rounded(px(10.0))
                    .when(!is_active, |b| b.bg(p.secondary.opacity(0.68)))
                    .when(is_active, |b| b.bg(p.primary.opacity(0.10)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(6.0))
                    .text_xs()
                    .when(is_active, |b| b.font_semibold())
                    .when(!is_active, |b| b.font_medium())
                    .text_color(if is_active { p.primary } else { p.foreground })
                    .cursor_pointer()
                    .when(!is_active, |b| {
                        let p_h = p.clone();
                        let p_a = p.clone();
                        b.hover(move |st| {
                            st.bg(p_h.primary.opacity(0.16))
                                .text_color(p_h.primary)
                        })
                        .active(move |st| {
                            st.bg(p_a.primary.opacity(0.22))
                                .text_color(p_a.primary)
                        })
                    })
                    .on_click(move |_, _, cx| {
                        if !is_active {
                            st_sel.update(cx, |s, cx| s.activate_profile(id_sel.clone(), cx));
                        }
                    })
                    .child(stable_slot(slot_active, slot_variants)),
            )
            .child(
                icon_btn(
                    &p,
                    SharedString::from(format!("prof-edit-rules-{}", id_rules)),
                    "route",
                    if is_cards { 34.0 } else { 28.0 },
                )
                .tooltip(app_tooltip(cx.t("profiles", "editRules")))
                .on_click(move |_, _, cx| {
                    st_rules.update(cx, |s, cx| {
                        s.open_profile_rule_editor(id_rules.clone(), cx);
                    });
                }),
            );

        // Bottom Action Bar: Updated timestamp + Select/Active + icon-only Edit Rules (pinned to bottom in Cards mode)
        if is_cards {
            div()
                .mt_auto()
                .pt(px(12.0))
                .border_t_1()
                .border_color(p.foreground.opacity(0.06))
                .flex_shrink_0()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(10.0))
                        .text_color(p.muted_foreground)
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .child(upd_lbl),
                )
                .child(action_buttons)
                .into_any_element()
        } else {
            div()
                .pt(px(10.0))
                .border_t_1()
                .border_color(p.foreground.opacity(0.06))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .text_size(px(10.0))
                        .text_color(p.muted_foreground)
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .child(upd_lbl),
                )
                .child(action_buttons)
                .into_any_element()
        }
    }
}
