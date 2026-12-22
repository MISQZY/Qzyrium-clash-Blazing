use super::ProfilesPageView;
use crate::components::dialog::{
    DialogBtnTone, dialog_action_btn_el, dialog_cancel_btn, dialog_card, dialog_close_btn,
    dialog_footer, dialog_header, dialog_title_block,
};
use crate::components::form::{checkbox_chip, disclosure_toggle, field_block, mode_card};
use crate::components::{animate_enter, info_tooltip_icon, modal_backdrop, stable_label};
use crate::components::toolbar::segmented_tabs_full;
use crate::i18n::ActiveI18n;
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, Styled, div,
    prelude::FluentBuilder as _, px,
};
use gpui_component::input::{Editor, Input};
use gpui_component::scroll::ScrollableElement as _;
use qzyrium_core::AddProfileDto;

impl ProfilesPageView {
    pub(super) fn submit_add_profile(&mut self, cx: &mut Context<Self>) {
        if self.state.read(cx).profiles_ui.add_submitting {
            return;
        }
        let name = self.add_name_input.read(cx).value().trim().to_string();
        let dto = if self.add_mode_local {
            let yaml = self.add_yaml_input.read(cx).value().to_string();
            AddProfileDto {
                name: if name.is_empty() { None } else { Some(name) },
                url: None,
                profile_type: "local".into(),
                content: Some(yaml),
                ..Default::default()
            }
        } else {
            let url = self.add_url_input.read(cx).value().trim().to_string();
            if url.is_empty() {
                let err_msg = cx.t("profiles", "subscriptionUrlRequired");
                self.state.update(cx, |s, cx| {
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
                send_hwid: Some(self.add_send_hwid),
                update_via_proxy: Some(self.add_update_via_proxy),
                custom_ua: None,
            }
        };
        self.state.update(cx, |s, cx| s.add_profile(dto, cx));
    }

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

        modal_backdrop(
            "add-prof-backdrop",
            self.state.read(cx).closing_dialog,
            dialog_card(&p, px(480.0), 14.0, px(22.0), px(14.0))
                .id("add-profile-modal")
                .max_h_full()
                .child(dialog_header(
                    dialog_title_block(&p, cx.t("profiles", "addSubscription"), None),
                    dialog_close_btn(&p, "add-prof-x", move |cx| {
                        st_close.update(cx, |s, cx| {
                            s.close_active_modal(cx);
                        });
                    }),
                ))
                // Scrollable body
                .child(
                    div()
                        .id("add-prof-scroll")
                        .flex_1()
                        .min_w(px(0.0))
                        .min_h(px(0.0))
                        .pr(px(if local {
                            crate::components::SCROLLBAR_GUTTER
                        } else {
                            8.0
                        }))
                        .flex()
                        .flex_col()
                        .gap(px(14.0))
                        .overflow_y_scrollbar()
                        // Remote vs Local tabs
                        .child(segmented_tabs_full(
                            &p,
                            [
                                mode_card(
                                    &p,
                                    "add-tab-remote",
                                    None,
                                    cx.t("profiles", "remoteURL"),
                                    !local,
                                    true,
                                    cx.listener(|this, _, _, cx| {
                                        this.add_mode_local = false;
                                        cx.notify();
                                    }),
                                )
                                .flex_1()
                                .justify_center()
                                .py(px(6.0))
                                .into_any_element(),
                                mode_card(
                                    &p,
                                    "add-tab-local",
                                    None,
                                    cx.t("profiles", "localYAML"),
                                    local,
                                    true,
                                    cx.listener(|this, _, _, cx| {
                                        this.add_mode_local = true;
                                        cx.notify();
                                    }),
                                )
                                .flex_1()
                                .justify_center()
                                .py(px(6.0))
                                .into_any_element(),
                            ],
                        ))
                        .child(field_block(
                            &p,
                            cx.t("profiles", "profileName"),
                            &self.add_name_input,
                        ))
                        .when(!local, |col| {
                            let remote_body = div()
                                .flex()
                                .flex_col()
                                .gap(px(14.0))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.0))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(5.0))
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(p.muted_foreground)
                                                        .child(cx.t("profiles", "subscriptionURL")),
                                                )
                                                .child(info_tooltip_icon(
                                                    &p,
                                                    "add-prof-url-hint",
                                                    cx.t("profiles", "clashUrlSupportHint"),
                                                )),
                                        )
                                        .child(Input::new(&self.add_url_input)),
                                )
                                // Collapsible Advanced
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(8.0))
                                        .child(disclosure_toggle(
                                            &p,
                                            "add-adv-toggle",
                                            cx.t("profiles", "advanced"),
                                            adv,
                                            cx.listener(|this, _, _, cx| {
                                                this.add_advanced_open = !this.add_advanced_open;
                                                cx.notify();
                                            }),
                                        ))
                                        .when(adv, |a| {
                                            let chips = div()
                                                .flex()
                                                .flex_wrap()
                                                .items_center()
                                                .gap(px(8.0))
                                                .child(checkbox_chip(
                                                    &p,
                                                    "add-hwid-toggle",
                                                    cx.t("profiles", "sendHwid"),
                                                    hwid,
                                                    cx.listener(|this, _, _, cx| {
                                                        this.add_send_hwid = !this.add_send_hwid;
                                                        cx.notify();
                                                    }),
                                                ))
                                                .child(checkbox_chip(
                                                    &p,
                                                    "add-proxy-toggle",
                                                    cx.t("profiles", "updateViaProxy"),
                                                    via_proxy,
                                                    cx.listener(|this, _, _, cx| {
                                                        this.add_update_via_proxy =
                                                            !this.add_update_via_proxy;
                                                        cx.notify();
                                                    }),
                                                ));
                                            a.child(animate_enter("add-adv-in", -2.0, 120, chips))
                                        }),
                                );
                            col.child(remote_body)
                        })
                        .when(local, |col| {
                            let local_body = div()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(p.muted_foreground)
                                        .child(cx.t("profiles", "yAMLContent")),
                                )
                                .child(
                                    div()
                                        .h(px(220.0))
                                        .child(Editor::new(&self.add_yaml_input).h_full()),
                                );
                            col.child(local_body)
                        })
                        .when_some(err, |col, msg| {
                            col.child(
                                div()
                                    .min_w(px(0.0))
                                    .overflow_hidden()
                                    .px(px(10.0))
                                    .py(px(7.0))
                                    .rounded(px(7.0))
                                    .bg(p.destructive.opacity(0.12))
                                    .text_xs()
                                    .text_color(p.destructive)
                                    .child(msg),
                            )
                        }),
                )
                .child(dialog_footer(
                    Some(
                        dialog_cancel_btn(
                            &p,
                            "add-prof-cancel",
                            cx.t("profiles", "cancel"),
                            st_cancel,
                        )
                        .into_any_element(),
                    ),
                    [dialog_action_btn_el(
                        &p,
                        "add-prof-submit",
                        stable_label(
                            if submitting {
                                cx.t("profiles", "downloading")
                            } else {
                                cx.t("profiles", "saveSubscription")
                            },
                            [
                                cx.t("profiles", "saveSubscription"),
                                cx.t("profiles", "downloading"),
                            ],
                        ),
                        DialogBtnTone::Primary,
                        cx.listener(|this, _, _, cx| {
                            this.submit_add_profile(cx);
                        }),
                    )
                    .when(submitting, |b| b.opacity(0.6))
                    .into_any_element()],
                )),
        )
    }
}
