use super::ProfilesPageView;
use crate::components::dialog::{
    DialogBtnTone, dialog_action_btn, dialog_cancel_btn, dialog_card, dialog_close_btn,
    dialog_footer, dialog_header, dialog_title_block,
};
use crate::components::form::{accent_chip, field_block};
use crate::components::{lucide_icon, modal_backdrop};
use crate::i18n::ActiveI18n;
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder as _, px,
};
use qzyrium_core::ProfileItem;

impl ProfilesPageView {
    pub(super) fn render_profile_settings_dialog(
        &mut self,
        prof: ProfileItem,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let is_remote = prof.profile_type == "remote";
        let auto_upd = self.info_auto_update;
        let send_hwid = self.info_send_hwid;
        let via_proxy = self.info_update_via_proxy;
        let hide_proto = self.info_protocols_hidden;
        let adv = self.info_advanced_open;
        let st_close = self.state.clone();
        let st_cancel = self.state.clone();

        let presets: &[(&str, u32)] = &[
            ("1h", 60),
            ("6h", 360),
            ("12h", 720),
            ("24h", 1440),
        ];

        modal_backdrop(
            "prof-settings-backdrop",
            self.state.read(cx).closing_dialog,
            dialog_card(&p, px(576.0), 12.0, px(22.0), px(12.0))
                .max_h(px(620.0))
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
                        .min_h(px(0.0))
                        .overflow_y_scroll()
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
                                    .child(accent_chip(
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
                                            .children(presets.iter().map(|(lbl, mins)| {
                                                let m = *mins;
                                                div()
                                                    .id(SharedString::from(format!(
                                                        "info-preset-{}",
                                                        *lbl
                                                    )))
                                                    .px(px(8.0))
                                                    .py(px(4.0))
                                                    .rounded(px(5.0))
                                                    .bg(p.muted)
                                                    .text_size(px(11.0))
                                                    .text_color(p.foreground)
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(
                                                        move |this, _, window, cx| {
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
                                                        },
                                                    ))
                                                    .child(*lbl)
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
                        .child(
                            div()
                                .id("info-adv-toggle")
                                .flex()
                                .items_center()
                                .gap(px(5.0))
                                .text_xs()
                                .text_color(p.muted_foreground)
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.info_advanced_open = !this.info_advanced_open;
                                    cx.notify();
                                }))
                                .child(lucide_icon(
                                    if adv { "chevron-down" } else { "chevron-right" },
                                    px(13.0),
                                    p.muted_foreground,
                                ))
                                .child(cx.t("profiles", "advanced")),
                        )
                        .when(adv, |col| {
                            col.child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap(px(8.0))
                                    .when(is_remote, |row| {
                                        row.child(accent_chip(
                                            &p,
                                            "info-hwid",
                                            cx.t("profiles", "sendHwid"),
                                            send_hwid,
                                            cx.listener(|this, _, _, cx| {
                                                this.info_send_hwid = !this.info_send_hwid;
                                                cx.notify();
                                            }),
                                        ))
                                        .child(accent_chip(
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
                                    .child(accent_chip(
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
                            ))
                        }),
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
                                cx.listener(move |this, _, _, cx| {
                                    let mut updated = prof.clone();
                                    let n =
                                        this.info_name_input.read(cx).value().trim().to_string();
                                    if !n.is_empty() {
                                        updated.name = n;
                                    }
                                    if is_remote {
                                        let u = this
                                            .info_url_input
                                            .read(cx)
                                            .value()
                                            .trim()
                                            .to_string();
                                        if !u.is_empty() {
                                            updated.url = Some(u);
                                        }
                                        if let Ok(iv) = this
                                            .info_interval_input
                                            .read(cx)
                                            .value()
                                            .trim()
                                            .parse::<u32>()
                                        {
                                            updated.update_interval = Some(iv.clamp(15, 43200));
                                        }
                                    }
                                    let ua =
                                        this.info_ua_input.read(cx).value().trim().to_string();
                                    updated.custom_ua = if ua.is_empty() { None } else { Some(ua) };
                                    updated.auto_update = Some(this.info_auto_update);
                                    updated.send_hwid = Some(this.info_send_hwid);
                                    updated.update_via_proxy = Some(this.info_update_via_proxy);
                                    updated.protocols_hidden = Some(this.info_protocols_hidden);
                                    this.state.update(cx, |s, cx| s.save_profile_item(updated, cx));
                                }),
                            )
                            .into_any_element(),
                        ],
                    )
                    .pt(px(8.0)),
                ),
        )
    }
}
