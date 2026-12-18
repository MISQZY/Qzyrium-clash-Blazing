use super::ProfilesPageView;
use crate::components::{lucide_icon, modal_backdrop};
use crate::i18n::ActiveI18n;
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use gpui_component::input::Input;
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

        modal_backdrop("prof-settings-backdrop", self.state.read(cx).closing_dialog,
                div()
                    .w(px(576.0))
                    .max_w_full()
                    .max_h(px(620.0))
                    .overflow_hidden()
                    .p(px(22.0))
                    .rounded(px(12.0))
                    .bg(p.card)
                    .border_1()
                    .border_color(p.border)
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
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
                                    .child(cx.t("profiles", "profileSettings")),
                            )
                            .child(
                                div()
                                    .id("prof-set-x")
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
                    .child(
                        div()
                            .id("prof-settings-scroll")
                            .flex_1()
                            .min_h(px(0.0))
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(p.muted_foreground)
                                            .child(cx.t("profiles", "displayName")),
                                    )
                                    .child(Input::new(&self.info_name_input)),
                            )
                            .when(is_remote, |col| {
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
                                        .child(Input::new(&self.info_url_input)),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .id("info-auto-upd")
                                                .px(px(10.0))
                                                .py(px(6.0))
                                                .rounded(px(7.0))
                                                .bg(if auto_upd { p.primary.opacity(0.15) } else { p.background })
                                                .border_1()
                                                .border_color(if auto_upd { p.primary } else { p.border })
                                                .text_xs()
                                                .whitespace_nowrap()
                                                .text_color(if auto_upd { p.primary } else { p.foreground })
                                                .cursor_pointer()
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.info_auto_update = !this.info_auto_update;
                                                    cx.notify();
                                                }))
                                                .child(cx.t("profiles", "autoUpdate")),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(4.0))
                                                .children(presets.iter().map(|(lbl, mins)| {
                                                    let m = *mins;
                                                    div()
                                                        .id(SharedString::from(format!("info-preset-{}", *lbl)))
                                                        .px(px(8.0))
                                                        .py(px(4.0))
                                                        .rounded(px(5.0))
                                                        .bg(p.muted)
                                                        .text_size(px(11.0))
                                                        .text_color(p.foreground)
                                                        .cursor_pointer()
                                                        .on_click(cx.listener(move |this, _, window, cx| {
                                                            this.info_interval_input.update(cx, |inp, cx| {
                                                                inp.set_value(m.to_string(), window, cx);
                                                            });
                                                        }))
                                                        .child(*lbl)
                                                })),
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
                                                .child(cx.t("profiles", "updateIntervalMinutes")),
                                        )
                                        .child(Input::new(&self.info_interval_input)),
                                )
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
                                            row.child(
                                                div()
                                                    .id("info-hwid")
                                                    .px(px(10.0))
                                                    .py(px(5.0))
                                                    .rounded(px(6.0))
                                                    .bg(if send_hwid { p.primary.opacity(0.15) } else { p.background })
                                                    .border_1()
                                                    .border_color(if send_hwid { p.primary } else { p.border })
                                                    .text_xs()
                                                    .text_color(if send_hwid { p.primary } else { p.foreground })
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.info_send_hwid = !this.info_send_hwid;
                                                        cx.notify();
                                                    }))
                                                    .child(cx.t("profiles", "sendHwid")),
                                            )
                                            .child(
                                                div()
                                                    .id("info-via-proxy")
                                                    .px(px(10.0))
                                                    .py(px(5.0))
                                                    .rounded(px(6.0))
                                                    .bg(if via_proxy { p.primary.opacity(0.15) } else { p.background })
                                                    .border_1()
                                                    .border_color(if via_proxy { p.primary } else { p.border })
                                                    .text_xs()
                                                    .text_color(if via_proxy { p.primary } else { p.foreground })
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.info_update_via_proxy = !this.info_update_via_proxy;
                                                        cx.notify();
                                                    }))
                                                    .child(cx.t("profiles", "updateViaProxy")),
                                            )
                                        })
                                        .child(
                                            div()
                                                .id("info-hide-proto")
                                                .px(px(10.0))
                                                .py(px(5.0))
                                                .rounded(px(6.0))
                                                .bg(if hide_proto { p.primary.opacity(0.15) } else { p.background })
                                                .border_1()
                                                .border_color(if hide_proto { p.primary } else { p.border })
                                                .text_xs()
                                                .text_color(if hide_proto { p.primary } else { p.foreground })
                                                .cursor_pointer()
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.info_protocols_hidden = !this.info_protocols_hidden;
                                                    cx.notify();
                                                }))
                                                .child(cx.t("profiles", "protocolsHidden")),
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
                                                .child(cx.t("profiles", "customUA")),
                                        )
                                        .child(Input::new(&self.info_ua_input)),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(8.0))
                            .pt(px(8.0))
                            .child(
                                div()
                                    .id("prof-set-cancel")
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
                                    .id("prof-set-save")
                                    .px(px(16.0))
                                    .py(px(7.0))
                                    .rounded(px(8.0))
                                    .bg(p.primary)
                                    .text_xs()
                                    .font_medium()
                                    .text_color(p.primary_foreground)
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let mut updated = prof.clone();
                                        let n = this.info_name_input.read(cx).value().trim().to_string();
                                        if !n.is_empty() {
                                            updated.name = n;
                                        }
                                        if is_remote {
                                            let u = this.info_url_input.read(cx).value().trim().to_string();
                                            if !u.is_empty() {
                                                updated.url = Some(u);
                                            }
                                            if let Ok(iv) = this.info_interval_input.read(cx).value().trim().parse::<u32>() {
                                                updated.update_interval = Some(iv.clamp(15, 43200));
                                            }
                                        }
                                        let ua = this.info_ua_input.read(cx).value().trim().to_string();
                                        updated.custom_ua = if ua.is_empty() { None } else { Some(ua) };
                                        updated.auto_update = Some(this.info_auto_update);
                                        updated.send_hwid = Some(this.info_send_hwid);
                                        updated.update_via_proxy = Some(this.info_update_via_proxy);
                                        updated.protocols_hidden = Some(this.info_protocols_hidden);
                                        this.state.update(cx, |s, cx| s.save_profile_item(updated, cx));
                                    }))
                                    .child(cx.t("profiles", "saveChanges")),
                            ),
                    ),
            )
    }
}
