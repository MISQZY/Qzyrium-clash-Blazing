use super::super::ProfilesPageView;
use crate::components::toolbar::icon_btn;
use crate::components::{app_tooltip, stable_slot};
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
        let id_sel = prof.id.clone();
        let id_rules = prof.id.clone();
        let st_sel = self.state.clone();
        let st_rules = self.state.clone();

        let status_or_action = if is_active && !is_activating {
            div()
                .id(SharedString::from(format!("prof-select-{}", id_sel)))
                .flex()
                .items_center()
                .gap(px(7.0))
                .text_xs()
                .font_semibold()
                .text_color(p.primary)
                .child(
                    div()
                        .size(px(7.0))
                        .rounded_full()
                        .bg(p.primary)
                        .flex_shrink_0(),
                )
                .child(cx.t("profiles", "active"))
                .into_any_element()
        } else {
            let select_lbl_txt = cx.t("profiles", "select");
            let activating_lbl = cx.t("profiles", "activating");
            let current_lbl = if is_activating {
                activating_lbl.clone()
            } else {
                select_lbl_txt.clone()
            };
            let bg = crate::components::tonal_control_bg(p);
            let hover_bg = p.primary.opacity(0.16);
            let hover_fg = p.primary;
            let active_bg = p.primary.opacity(0.24);
            div()
                .id(SharedString::from(format!("prof-select-{}", id_sel)))
                .h(px(30.0))
                .px(px(16.0))
                .rounded_full()
                .bg(bg)
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .font_medium()
                .text_color(p.foreground)
                .cursor_pointer()
                .hover(move |st| st.bg(hover_bg).text_color(hover_fg))
                .active(move |st| st.bg(active_bg).text_color(hover_fg))
                .on_click(move |_, _, cx| {
                    if !is_active {
                        st_sel.update(cx, |s, cx| s.activate_profile(id_sel.clone(), cx));
                    }
                })
                .child(stable_slot(
                    current_lbl.into_any_element(),
                    [
                        select_lbl_txt.into_any_element(),
                        activating_lbl.into_any_element(),
                    ],
                ))
                .into_any_element()
        };

        div()
            .when(is_cards, |d| d.mt_auto())
            .pt(px(10.0))
            .border_t_1()
            .border_color(crate::components::divider_color(p))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .child(status_or_action)
            .child(
                icon_btn(
                    p,
                    SharedString::from(format!("prof-edit-rules-{}", id_rules)),
                    "route",
                    30.0,
                )
                .tooltip(app_tooltip(cx.t("profiles", "editRules")))
                .on_click(move |_, _, cx| {
                    st_rules.update(cx, |s, cx| {
                        s.open_profile_rule_editor(id_rules.clone(), cx);
                    });
                }),
            )
    }
}
