use super::ProfilesPageView;
use crate::components::{lucide_icon, modal_backdrop};
use crate::i18n::ActiveI18n;
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    div, prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use gpui_component::input::{Editor, Input};
use qzyrium_core::AddProfileDto;

impl ProfilesPageView {
    pub(super) fn render_add_profile_dialog(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let s = self.state.read(cx);
        let submitting = s.profiles_ui.add_submitting;
        let err = s.profiles_ui.add_error.clone();
        let local = self.add_mode_local;
        let adv = self.add_advanced_open;
        let hwid = self.add_send_hwid;
        let via_proxy = self.add_update_via_proxy;

        let st_close = self.state.clone();
        let st_cancel = self.state.clone();

        modal_backdrop("add-prof-backdrop", self.state.read(cx).closing_dialog,
                div()
                    .w(px(448.0))
                    .max_w_full()
                    .max_h_full()
                    .id("add-profile-scroll").overflow_y_scroll()
                    .p(px(24.0))
                    .rounded(px(12.0))
                    .bg(p.card)
                    .border_1()
                    .border_color(p.border)
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap(px(16.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(p.foreground)
                                    .child(cx.t("profiles", "addSubscription")),
                            )
                            .child(
                                div()
                                    .id("add-prof-x")
                                    .flex_shrink_0()
                                    .p(px(6.0))
                                    .rounded(px(6.0))
                                    .cursor_pointer()
                                    .hover(move |st| st.bg(p.muted))
                                    .on_click(move |_, _, cx| {
                                        st_close.update(cx, |s, cx| {
                                            s.close_active_modal(cx);
                                        });
                                    })
                                    .child(lucide_icon("x", px(16.0), p.muted_foreground)),
                            ),
                    )
                    // Remote vs Local tabs
                    .child(
                        div()
                            .flex()
                            .gap(px(6.0))
                            .p(px(3.0))
                            .rounded(px(8.0))
                            .bg(p.background)
                            .border_1()
                            .border_color(p.border)
                            .child(
                                div()
                                    .id("add-tab-remote")
                                    .flex_1()
                                    .py(px(6.0))
                                    .rounded(px(6.0))
                                    .text_center()
                                    .text_xs()
                                    .cursor_pointer()
                                    .when(!local, |b| b.bg(p.card).font_medium().text_color(p.primary))
                                    .when(local, |b| b.text_color(p.muted_foreground))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.add_mode_local = false;
                                        cx.notify();
                                    }))
                                    .child(cx.t("profiles", "remoteURL")),
                            )
                            .child(
                                div()
                                    .id("add-tab-local")
                                    .flex_1()
                                    .py(px(6.0))
                                    .rounded(px(6.0))
                                    .text_center()
                                    .text_xs()
                                    .cursor_pointer()
                                    .when(local, |b| b.bg(p.card).font_medium().text_color(p.primary))
                                    .when(!local, |b| b.text_color(p.muted_foreground))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.add_mode_local = true;
                                        cx.notify();
                                    }))
                                    .child(cx.t("profiles", "localYAML")),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(p.muted_foreground)
                                    .child(cx.t("profiles", "profileName")),
                            )
                            .child(Input::new(&self.add_name_input)),
                    )
                    .when(!local, |col| {
                        col.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(p.muted_foreground)
                                        .child(cx.t("profiles", "subscriptionURL")),
                                )
                                .child(Input::new(&self.add_url_input))
                                .child(
                                    div()
                                        .text_size(px(10.5))
                                        .text_color(p.muted_foreground)
                                        .child(cx.t("profiles", "clashUrlSupportHint")),
                                ),
                        )
                        // Collapsible Advanced
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .id("add-adv-toggle")
                                        .flex()
                                        .items_center()
                                        .gap(px(5.0))
                                        .text_xs()
                                        .text_color(p.muted_foreground)
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.add_advanced_open = !this.add_advanced_open;
                                            cx.notify();
                                        }))
                                        .child(lucide_icon(
                                            if adv { "chevron-down" } else { "chevron-right" },
                                            px(13.0),
                                            p.muted_foreground,
                                        ))
                                        .child(cx.t("profiles", "advanced")),
                                )
                                .when(adv, |a| {
                                    a.child(
                                        div()
                                            .flex()
                                            .flex_wrap()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .id("add-hwid-toggle")
                                                    .px(px(10.0))
                                                    .py(px(6.0))
                                                    .rounded(px(7.0))
                                                    .bg(if hwid { p.primary.opacity(0.15) } else { p.background })
                                                    .border_1()
                                                    .border_color(if hwid { p.primary } else { p.border })
                                                    .text_xs()
                                                    .text_color(if hwid { p.primary } else { p.foreground })
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.add_send_hwid = !this.add_send_hwid;
                                                        cx.notify();
                                                    }))
                                                    .child(cx.t("profiles", "sendHwid")),
                                            )
                                            .child(
                                                div()
                                                    .id("add-proxy-toggle")
                                                    .px(px(10.0))
                                                    .py(px(6.0))
                                                    .rounded(px(7.0))
                                                    .bg(if via_proxy { p.primary.opacity(0.15) } else { p.background })
                                                    .border_1()
                                                    .border_color(if via_proxy { p.primary } else { p.border })
                                                    .text_xs()
                                                    .text_color(if via_proxy { p.primary } else { p.foreground })
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.add_update_via_proxy = !this.add_update_via_proxy;
                                                        cx.notify();
                                                    }))
                                                    .child(cx.t("profiles", "updateViaProxy")),
                                            ),
                                    )
                                }),
                        )
                    })
                    .when(local, |col| {
                        col.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(p.muted_foreground)
                                        .child(cx.t("profiles", "yAMLContent")),
                                )
                                .child(div().h(px(220.0)).child(Editor::new(&self.add_yaml_input).h_full())),
                        )
                    })
                    .when_some(err, |col, msg| {
                        col.child(
                            div()
                                .px(px(10.0))
                                .py(px(7.0))
                                .rounded(px(7.0))
                                .bg(p.destructive.opacity(0.12))
                                .text_xs()
                                .text_color(p.destructive)
                                .child(msg),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("add-prof-cancel")
                                    .px(px(14.0))
                                    .py(px(7.0))
                                    .rounded(px(8.0))
                                    .bg(p.muted)
                                    .text_xs()
                                    .text_color(p.foreground)
                                    .cursor_pointer()
                                    .on_click(move |_, _, cx| {
                                        st_cancel.update(cx, |s, cx| {
                                            s.close_active_modal(cx);
                                        });
                                    })
                                    .child(cx.t("profiles", "cancel")),
                            )
                            .child(
                                div()
                                    .id("add-prof-submit")
                                    .px(px(16.0))
                                    .py(px(7.0))
                                    .rounded(px(8.0))
                                    .bg(p.primary)
                                    .text_xs()
                                    .font_medium()
                                    .text_color(p.primary_foreground)
                                    .cursor_pointer()
                                    .when(submitting, |b| b.opacity(0.6))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if this.state.read(cx).profiles_ui.add_submitting {
                                            return;
                                        }
                                        let name = this.add_name_input.read(cx).value().trim().to_string();
                                        let dto = if this.add_mode_local {
                                            let yaml = this.add_yaml_input.read(cx).value().to_string();
                                            AddProfileDto {
                                                name: if name.is_empty() { None } else { Some(name) },
                                                url: None,
                                                profile_type: "local".into(),
                                                content: Some(yaml),
                                                ..Default::default()
                                            }
                                        } else {
                                            let url = this.add_url_input.read(cx).value().trim().to_string();
                                            if url.is_empty() {
                                                let err_msg = cx.t("profiles", "subscriptionUrlRequired");
                                                this.state.update(cx, |s, cx| {
                                                    s.profiles_ui.add_error = Some(err_msg);
                                                    cx.notify();
                                                });
                                                return;
                                            }
                                            AddProfileDto {
                                                name: if name.is_empty() { None } else { Some(name) },
                                                url: Some(url),
                                                profile_type: "remote".into(),
                                                content: None,
                                                send_hwid: Some(this.add_send_hwid),
                                                update_via_proxy: Some(this.add_update_via_proxy),
                                                custom_ua: None,
                                            }
                                        };
                                        this.state.update(cx, |s, cx| s.add_profile(dto, cx));
                                    }))
                                    .child(if submitting {
                                        cx.t("profiles", "downloading")
                                    } else {
                                        cx.t("profiles", "saveSubscription")
                                    }),
                            ),
                    ),
            )
    }
}
