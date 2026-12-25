use super::super::ProfilesPageView;
use crate::components::toolbar::icon_btn;
use crate::components::{app_tooltip, stable_slot};
use crate::format::format_unix_timestamp;
use crate::i18n::ActiveI18n;
use crate::theme::QzyriumPalette;
use gpui::{
    div, prelude::FluentBuilder as _, px, App, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled,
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

        let is_remote = prof.profile_type == "remote";
        let subtitle_label = if is_remote {
            cx.t("profiles", "remoteSubscription")
        } else {
            cx.t("profiles", "localYAML")
        };
        let upd_secs = if prof.updated_at > 10_000_000_000 {
            prof.updated_at / 1000
        } else {
            prof.updated_at
        };
        let upd_date = format_unix_timestamp(upd_secs);
        let subtitle_text = format!("{subtitle_label} · {upd_date}");

        let select_btn = (!is_active || is_activating).then(|| {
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
                .px(px(14.0))
                .rounded_full()
                .bg(bg)
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .font_medium()
                .text_color(p.foreground)
                .when(is_activating, |b| b.opacity(0.6))
                .when(!is_activating, |b| {
                    b.cursor_pointer()
                        .hover(move |st| st.bg(hover_bg).text_color(hover_fg))
                        .active(move |st| st.bg(active_bg).text_color(hover_fg))
                })
                .on_click(move |_, _, cx| {
                    if !is_active && !is_activating {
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
        });

        div()
            .when(is_cards, |d| d.mt_auto())
            .pt(px(10.0))
            .min_h(px(30.0))
            .border_t_1()
            .border_color(crate::components::divider_color(p))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .child(
                div()
                    .id(SharedString::from(format!("prof-subtitle-{}", prof.id)))
                    .flex_1()
                    .min_w(px(0.0))
                    .text_size(px(11.0))
                    .text_color(p.muted_foreground)
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .truncate()
                    .tooltip(app_tooltip(subtitle_text.clone()))
                    .child(subtitle_text),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .when_some(select_btn, |actions, btn| actions.child(btn))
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
                    ),
            )
    }
}
