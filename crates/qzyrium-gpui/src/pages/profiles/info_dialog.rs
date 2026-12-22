use super::ProfilesPageView;
use crate::components::dialog::{
    DialogBtnTone, dialog_action_btn, dialog_cancel_btn, dialog_card, dialog_close_btn,
    dialog_footer, dialog_header, dialog_title_block,
};
use crate::components::form::{
    accent_chip, checkbox_chip, disclosure_toggle, field_block, parse_u64_field,
};
use crate::components::modal_backdrop;
use crate::i18n::ActiveI18n;
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, SharedString, Styled, Window, div,
    prelude::FluentBuilder as _, px,
};
use gpui_component::scroll::ScrollableElement as _;
use qzyrium_core::ProfileItem;

impl ProfilesPageView {
    pub(super) fn submit_profile_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.state.read(cx).profiles_ui.info_saving {
            return;
        }
        let Some(prof) = self
            .state
            .read(cx)
            .profiles_ui
            .info_dialog_id
            .as_ref()
            .and_then(|id| {
                self.state
                    .read(cx)
                    .profiles_ui
                    .items
                    .iter()
                    .find(|x| &x.id == id)
                    .cloned()
            })
        else {
            return;
        };
        let is_remote = prof.profile_type == "remote";
        let mut updated = prof;
        let n = self.info_name_input.read(cx).value().trim().to_string();
        if !n.is_empty() && n != updated.name {
            updated.name = n;
            updated.name_source = Some("manual".to_string());
        }
        if is_remote {
            let u = self.info_url_input.read(cx).value().trim().to_string();
            if !u.is_empty() {
                updated.url = Some(u);
            }
            let raw_interval = self.info_interval_input.read(cx).value().trim().to_string();
            if raw_interval.is_empty() {
                // Empty means inherit server interval / global default interval
                updated.update_interval = None;
            } else {
                let field_lbl = cx.t("profiles", "updateIntervalMinutes");
                let Some(clamped) = parse_u64_field(
                    &self.info_interval_input,
                    15,
                    43200,
                    &field_lbl,
                    &self.state,
                    cx,
                ) else {
                    return;
                };
                self.info_interval_input
                    .update(cx, |inp, cx| inp.set_value(clamped.to_string(), window, cx));
                updated.update_interval = Some(clamped as u32);
            }
        }
        let ua = self.info_ua_input.read(cx).value().trim().to_string();
        updated.custom_ua = if ua.is_empty() { None } else { Some(ua) };
        updated.auto_update = Some(self.info_auto_update);
        updated.send_hwid = Some(self.info_send_hwid);
        updated.update_via_proxy = Some(self.info_update_via_proxy);
        updated.protocols_hidden = Some(self.info_protocols_hidden);
        self.state.update(cx, |s, cx| s.save_profile_item(updated, cx));
    }

    pub(super) fn render_profile_settings_dialog(
        &mut self,
        prof: ProfileItem,
        _window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let is_remote = prof.profile_type == "remote";
        let auto_upd = self.info_auto_update;
        let send_hwid = self.info_send_hwid;
        let via_proxy = self.info_update_via_proxy;
        let hide_proto = self.info_protocols_hidden;
        let adv = self.info_advanced_open;
        let info_saving = self.state.read(cx).profiles_ui.info_saving;
        let st_close = self.state.clone();
        let st_cancel = self.state.clone();

        let presets: &[(u32, u32)] = &[(1, 60), (6, 360), (12, 720), (24, 1440)];

        let cur_interval = self.info_interval_input.read(cx).value().trim().to_string();

        modal_backdrop(
            "prof-settings-backdrop",
            self.state.read(cx).closing_dialog,
            dialog_card(&p, px(576.0), 12.0, px(22.0), px(12.0))
                .max_h_full()
                .child(dialog_header(
                    dialog_title_block(&p, cx.t("profiles", "profileSettings"), None),
                    dialog_close_btn(&p, "prof-set-x", move |cx| {
                        st_close.update(cx, |s, cx| {
                            s.close_active_modal(cx);
                        });
                    }),
                ))
                .child(
                    div()
                        .id("prof-settings-scroll")
                        .flex_1()
                        .min_w(px(0.0))
                        .min_h(px(0.0))
                        .pr(px(if adv {
                            crate::components::SCROLLBAR_GUTTER
                        } else {
                            8.0
                        }))
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .child(field_block(
                            &p,
                            cx.t("profiles", "displayName"),
                            &self.info_name_input,
                        ))
                        .when(is_remote, |col| {
                            col.child(field_block(
                                &p,
                                cx.t("profiles", "subscriptionURL"),
                                &self.info_url_input,
                            ))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(8.0))
                                    .child(checkbox_chip(
                                        &p,
                                        "info-auto-upd",
                                        cx.t("profiles", "autoUpdate"),
                                        auto_upd,
                                        cx.listener(|this, _, _, cx| {
                                            this.info_auto_update = !this.info_auto_update;
                                            cx.notify();
                                        }),
                                    ))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(4.0))
                                            .children(presets.iter().map(|(hours, mins)| {
                                                let m = *mins;
                                                let lbl = cx.t_args(
                                                    "profiles",
                                                    "updateIntervalPresetHours",
                                                    &[("count", &hours.to_string())],
                                                );
                                                let is_active = cur_interval == m.to_string();
                                                accent_chip(
                                                    &p,
                                                    SharedString::from(format!(
                                                        "info-preset-{}h",
                                                        hours
                                                    )),
                                                    lbl,
                                                    is_active,
                                                    cx.listener(move |this, _, window, cx| {
                                                        this.info_interval_input.update(
                                                            cx,
                                                            |inp, cx| {
                                                                inp.set_value(
                                                                    m.to_string(),
                                                                    window,
                                                                    cx,
                                                                );
                                                            },
                                                        );
                                                        cx.notify();
                                                    }),
                                                )
                                                .px(px(8.0))
                                                .py(px(4.0))
                                                .rounded(px(5.0))
                                                .text_size(px(11.0))
                                            })),
                                    ),
                            )
                            .child(field_block(
                                &p,
                                cx.t("profiles", "updateIntervalMinutes"),
                                &self.info_interval_input,
                            ))
                        })
                        // Advanced toggle
                        .child(disclosure_toggle(
                            &p,
                            "info-adv-toggle",
                            cx.t("profiles", "advanced"),
                            adv,
                            cx.listener(|this, _, _, cx| {
                                this.info_advanced_open = !this.info_advanced_open;
                                cx.notify();
                            }),
                        ))
                        .when(adv, |col| {
                            let adv_body = div()
                                .flex()
                                .flex_col()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .gap(px(8.0))
                                        .when(is_remote, |row| {
                                            row.child(checkbox_chip(
                                                &p,
                                                "info-hwid",
                                                cx.t("profiles", "sendHwid"),
                                                send_hwid,
                                                cx.listener(|this, _, _, cx| {
                                                    this.info_send_hwid = !this.info_send_hwid;
                                                    cx.notify();
                                                }),
                                            ))
                                            .child(checkbox_chip(
                                                &p,
                                                "info-via-proxy",
                                                cx.t("profiles", "updateViaProxy"),
                                                via_proxy,
                                                cx.listener(|this, _, _, cx| {
                                                    this.info_update_via_proxy =
                                                        !this.info_update_via_proxy;
                                                    cx.notify();
                                                }),
                                            ))
                                        })
                                        .child(checkbox_chip(
                                            &p,
                                            "info-hide-proto",
                                            cx.t("profiles", "protocolsHidden"),
                                            hide_proto,
                                            cx.listener(|this, _, _, cx| {
                                                this.info_protocols_hidden =
                                                    !this.info_protocols_hidden;
                                                cx.notify();
                                            }),
                                        )),
                                )
                                .child(field_block(
                                    &p,
                                    cx.t("profiles", "customUA"),
                                    &self.info_ua_input,
                                ));
                            col.child(crate::components::animate_enter(
                                "info-adv-in",
                                -2.0,
                                120,
                                adv_body,
                            ))
                        })
                        .overflow_y_scrollbar(),
                )
                .child(
                    dialog_footer(
                        None,
                        [
                            dialog_cancel_btn(
                                &p,
                                "prof-set-cancel",
                                cx.t("profiles", "cancel"),
                                st_cancel,
                            )
                            .into_any_element(),
                            dialog_action_btn(
                                &p,
                                "prof-set-save",
                                cx.t("profiles", "saveChanges"),
                                DialogBtnTone::Primary,
                                cx.listener(move |this, _, window, cx| {
                                    this.submit_profile_settings(window, cx);
                                }),
                            )
                            .when(info_saving, |b| b.opacity(0.6))
                            .into_any_element(),
                        ],
                    )
                    .pt(px(8.0)),
                ),
        )
    }
}
