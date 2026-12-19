use super::ProfilesPageView;
use crate::components::dialog::{
    DialogBtnTone, dialog_action_btn, dialog_cancel_btn, dialog_card, dialog_close_btn,
    dialog_footer, dialog_header, dialog_title_block,
};
use crate::components::form::{accent_chip, field_block, mode_card};
use crate::components::toolbar::segmented_tabs;
use crate::components::{lucide_icon, modal_backdrop};
use crate::i18n::ActiveI18n;
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    div, prelude::FluentBuilder as _, px,
};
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

        modal_backdrop(
            "add-prof-backdrop",
            self.state.read(cx).closing_dialog,
            dialog_card(&p, px(448.0), 12.0, px(24.0), px(16.0))
                .max_h_full()
                .id("add-profile-scroll")
                .overflow_y_scroll()
                .child(dialog_header(
                    dialog_title_block(&p, cx.t("profiles", "addSubscription"), None),
                    dialog_close_btn(&p, "add-prof-x", move |cx| {
                        st_close.update(cx, |s, cx| {
                            s.close_active_modal(cx);
                        });
                    }),
                ))
                // Remote vs Local tabs
                .child(segmented_tabs(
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
                        .into_any_element(),
                    ],
                ))
                .child(field_block(
                    &p,
                    cx.t("profiles", "profileName"),
                    &self.add_name_input,
                ))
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
                                        .child(accent_chip(
                                            &p,
                                            "add-hwid-toggle",
                                            cx.t("profiles", "sendHwid"),
                                            hwid,
                                            cx.listener(|this, _, _, cx| {
                                                this.add_send_hwid = !this.add_send_hwid;
                                                cx.notify();
                                            }),
                                        ))
                                        .child(accent_chip(
                                            &p,
                                            "add-proxy-toggle",
                                            cx.t("profiles", "updateViaProxy"),
                                            via_proxy,
                                            cx.listener(|this, _, _, cx| {
                                                this.add_update_via_proxy =
                                                    !this.add_update_via_proxy;
                                                cx.notify();
                                            }),
                                        )),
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
                            .child(
                                div()
                                    .h(px(220.0))
                                    .child(Editor::new(&self.add_yaml_input).h_full()),
                            ),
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
                .child(dialog_footer(
                    None,
                    [
                        dialog_cancel_btn(
                            &p,
                            "add-prof-cancel",
                            cx.t("profiles", "cancel"),
                            st_cancel,
                        )
                        .into_any_element(),
                        dialog_action_btn(
                            &p,
                            "add-prof-submit",
                            if submitting {
                                cx.t("profiles", "downloading")
                            } else {
                                cx.t("profiles", "saveSubscription")
                            },
                            DialogBtnTone::Primary,
                            cx.listener(|this, _, _, cx| {
                                if this.state.read(cx).profiles_ui.add_submitting {
                                    return;
                                }
                                let name =
                                    this.add_name_input.read(cx).value().trim().to_string();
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
                                    let url =
                                        this.add_url_input.read(cx).value().trim().to_string();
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
                            }),
                        )
                        .when(submitting, |b| b.opacity(0.6))
                        .into_any_element(),
                    ],
                )),
        )
    }
}
