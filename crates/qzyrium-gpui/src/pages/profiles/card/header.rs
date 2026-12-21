use super::super::ProfilesPageView;
use crate::components::form::popover_menu_item;
use crate::components::toolbar::icon_btn;
use crate::components::{app_tooltip, lucide_icon, render_emoji_text, spinning_icon};
use crate::i18n::ActiveI18n;
use crate::theme::QzyriumPalette;
use gpui::{
    AnimationExt as _, Context, Div, InteractiveElement, IntoElement, ObjectFit, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, StyledImage, deferred, div, img,
    prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use qzyrium_core::ProfileItem;

impl ProfilesPageView {
    pub(super) fn render_card_header(
        &self,
        p: &QzyriumPalette,
        prof: &ProfileItem,
        is_updating: bool,
        animate: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let p = p.clone();
        let is_remote = prof.profile_type == "remote";
        let logo_path = prof
            .logo
            .as_deref()
            .and_then(|u| self.state.read(cx).profiles_ui.logo_paths.get(u).cloned());
        let emoji_paths = self.state.read(cx).emoji_paths.clone();
        let subtitle_label = if is_remote {
            cx.t("profiles", "remoteSubscription")
        } else {
            cx.t("profiles", "localYAML")
        };
        let menu_open = self.open_menu_id.as_deref() == Some(prof.id.as_str());
        let pid_ann = prof.id.clone();
        let pid_menu = prof.id.clone();
        let id_upd = prof.id.clone();
        let st_upd = self.state.clone();

        // Top Row: Icon + Name + Host + Clean Refresh & `...` Overflow Menu
        div()
            .flex()
            .items_start()
            .justify_between()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .min_w(px(0.0))
                    .flex_1()
                    .child(
                        div()
                            .size(px(40.0))
                            .rounded(px(10.0))
                            .overflow_hidden()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(if let Some(lp) = logo_path {
                                img(lp)
                                    .size(px(40.0))
                                    .rounded(px(10.0))
                                    .object_fit(ObjectFit::Contain)
                                    .into_any_element()
                            } else {
                                lucide_icon(
                                    if is_remote { "globe" } else { "file-code" },
                                    px(32.0),
                                    if is_remote { p.primary } else { p.warning },
                                )
                                .into_any_element()
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(p.foreground)
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .child(render_emoji_text(&prof.name, &emoji_paths, 14.0)),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(p.muted_foreground)
                                    .child(subtitle_label),
                            ),
                    ),
            )
            // Top-right 28x28 outline utility buttons: Announce + Refresh + Vertical Overflow Menu (exact Electron)
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .when(prof.announce.is_some(), |bar| {
                        let ann_tip = prof.announce.clone().unwrap_or_default();
                        bar.child(
                            div()
                                .id(SharedString::from(format!("prof-ann-{}", pid_ann)))
                                .size(px(28.0))
                                .rounded(px(7.0))
                                .bg(crate::theme::mix_hsla(p.primary, 0.16, p.card))
                                .border_1()
                                .border_color(p.primary.opacity(0.35))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .tooltip(app_tooltip(ann_tip))
                                .hover(move |st| {
                                    st.bg(crate::theme::mix_hsla(p.primary, 0.26, p.card))
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if this.open_announce_id.as_deref() == Some(pid_ann.as_str()) {
                                        this.open_announce_id = None;
                                    } else {
                                        this.open_announce_id = Some(pid_ann.clone());
                                    }
                                    cx.notify();
                                }))
                                .child(lucide_icon("megaphone", px(13.0), p.primary)),
                        )
                    })
                    .when(is_remote, |bar| {
                        let is_just_updated = self
                            .state
                            .read(cx)
                            .profiles_ui
                            .recently_updated_ids
                            .contains_key(&prof.id);
                        let p_act = p.clone();
                        bar.child(
                            div()
                                .id(SharedString::from(format!("prof-refresh-{}", id_upd)))
                                .size(px(28.0))
                                .rounded(px(7.0))
                                .bg(if is_just_updated && !is_updating {
                                    crate::theme::mix_hsla(p.success, 0.14, p.card)
                                } else {
                                    p.card.opacity(0.88)
                                })
                                .border_1()
                                .border_color(if is_just_updated && !is_updating {
                                    p.success.opacity(0.45)
                                } else {
                                    p.border
                                })
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .tooltip(app_tooltip(cx.t("profiles", "updateSubscription")))
                                .hover(move |st| st.bg(p.muted))
                                .active(move |st| {
                                    st.bg(crate::theme::mix_hsla(
                                        p_act.muted,
                                        0.85,
                                        p_act.background,
                                    ))
                                })
                                .when(!is_updating, |button| {
                                    button.on_click(move |_, _, cx| {
                                        st_upd.update(cx, |s, cx| {
                                            s.update_profile(id_upd.clone(), cx)
                                        });
                                    })
                                })
                                .child(if is_just_updated && !is_updating {
                                    lucide_icon("check", px(14.0), p.success).into_any_element()
                                } else {
                                    spinning_icon(
                                        SharedString::from(format!("refresh-spin-{}", prof.id)),
                                        "refresh-cw",
                                        is_updating,
                                        px(14.0),
                                        p.muted_foreground,
                                        animate,
                                    )
                                }),
                        )
                    })
                    .child(
                        icon_btn(
                            &p,
                            SharedString::from(format!("prof-more-{}", pid_menu)),
                            "ellipsis-vertical",
                            28.0,
                        )
                        .tooltip(app_tooltip(cx.t("profiles", "moreActions")))
                        .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if this.open_menu_id.as_deref() == Some(pid_menu.as_str()) {
                                this.open_menu_id = None;
                            } else {
                                this.open_menu_id = Some(pid_menu.clone());
                            }
                            cx.notify();
                        })),
                    )
                    // Overflow Menu Popover (deferred so it always paints above sibling cards & never clips)
                    .when(menu_open, |bar| {
                        bar.child(self.render_overflow_menu(&p, prof, cx))
                    }),
            )
    }

    fn render_overflow_menu(
        &self,
        p: &QzyriumPalette,
        prof: &ProfileItem,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let pid = prof.id.clone();
        let disp_mode = prof
            .display_mode
            .clone()
            .unwrap_or_else(|| "full".to_string());
        let dm = disp_mode.clone();
        let prof_for_mode = prof.clone();
        let st_info = self.state.clone();
        let st_file = self.state.clone();
        let st_diff = self.state.clone();
        let st_mode = self.state.clone();
        let st_copy_url = self.state.clone();
        let st_del = self.state.clone();
        let id_info = pid.clone();
        let id_file = pid.clone();
        let id_diff = pid.clone();
        let id_del = pid.clone();
        let copy_url_opt = (prof.profile_type == "remote")
            .then(|| prof.url.clone())
            .flatten()
            .filter(|u| !u.trim().is_empty());

        let menu = div()
            .id(SharedString::from(format!("prof-menu-{}", pid)))
            .absolute()
            .top(px(34.0))
            .right_0()
            .min_w(px(236.0))
            .p(px(5.0))
            .rounded(px(9.0))
            .bg(p.popover)
            .border_1()
            .border_color(p.border)
            .shadow_lg()
            .occlude()
            .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .flex()
            .flex_col()
            .gap(px(2.0))
            .child(popover_menu_item(
                p,
                SharedString::from(format!("prof-settings-{}", id_info)),
                "sliders-horizontal",
                cx.t("profiles", "profileSettings"),
                false,
                cx.listener(move |this, _, _, cx| {
                    this.open_menu_id = None;
                    st_info.update(cx, |s, cx| {
                        s.profiles_ui.info_dialog_id = Some(id_info.clone());
                        cx.notify();
                    });
                }),
            ))
            .when_some(copy_url_opt, |m, sub_url| {
                let copy_pid = pid.clone();
                let qr_pid = pid.clone();
                m.child(popover_menu_item(
                    p,
                    SharedString::from(format!("prof-copy-url-{}", copy_pid)),
                    "copy",
                    cx.t("profiles", "copySubscriptionUrl"),
                    false,
                    cx.listener(move |this, _, _, cx| {
                        this.open_menu_id = None;
                        let copied_lbl = cx.t("connections", "copied");
                        crate::components::copy_with_toast(
                            &st_copy_url,
                            sub_url.clone(),
                            copied_lbl,
                            cx,
                        );
                    }),
                ))
                .child(popover_menu_item(
                    p,
                    SharedString::from(format!("prof-qr-{}", qr_pid)),
                    "qr-code",
                    cx.t("profiles", "showQrCode"),
                    false,
                    cx.listener(move |this, _, _, cx| {
                        this.open_menu_id = None;
                        this.qr_as_deeplink = false;
                        this.state.update(cx, |s, cx| {
                            s.closing_dialog = None;
                            s.profiles_ui.qr_dialog_id = Some(qr_pid.clone());
                            cx.notify();
                        });
                    }),
                ))
            })
            .child(popover_menu_item(
                p,
                SharedString::from(format!("prof-file-{}", id_file)),
                "file-code",
                cx.t("profiles", "editProfileFile"),
                false,
                cx.listener(move |this, _, _, cx| {
                    this.open_menu_id = None;
                    st_file.update(cx, |s, cx| s.open_profile_editor(id_file.clone(), cx));
                }),
            ))
            .child(popover_menu_item(
                p,
                SharedString::from(format!("prof-diff-{}", id_diff)),
                "git-compare",
                cx.t("networksettings", "configPreviewDiff"),
                false,
                cx.listener(move |this, _, _, cx| {
                    this.open_menu_id = None;
                    st_diff.update(cx, |s, cx| s.open_profile_diff(id_diff.clone(), cx));
                }),
            ))
            .child(popover_menu_item(
                p,
                SharedString::from(format!("prof-toggle-mode-{}", pid)),
                "layout-grid",
                if disp_mode == "single" {
                    cx.t("profiles", "switchToFullMode")
                } else {
                    cx.t("profiles", "switchToSingleMode")
                },
                false,
                cx.listener(move |this, _, _, cx| {
                    this.open_menu_id = None;
                    let mut next = prof_for_mode.clone();
                    next.display_mode = Some(if dm == "single" {
                        "full".into()
                    } else {
                        "single".into()
                    });
                    st_mode.update(cx, |s, cx| s.save_profile_item(next, cx));
                }),
            ))
            .child(div().h(px(1.0)).my(px(2.0)).bg(p.border))
            .child(popover_menu_item(
                p,
                SharedString::from(format!("prof-del-{}", id_del)),
                "trash",
                cx.t("profiles", "delete"),
                true,
                cx.listener(move |this, _, _, cx| {
                    this.open_menu_id = None;
                    st_del.update(cx, |s, cx| {
                        s.profiles_ui.delete_confirm_id = Some(id_del.clone());
                        cx.notify();
                    });
                }),
            ));
        let menu_el = if crate::components::reduced_motion() {
            menu.into_any_element()
        } else {
            menu.with_animation(
                SharedString::from(format!("prof-menu-in-{}", pid)),
                gpui::Animation::new(std::time::Duration::from_millis(110))
                    .with_easing(crate::components::ease_ui),
                |el, t| el.top(px(34.0 - 5.0 * (1.0 - t))),
            )
            .into_any_element()
        };

        deferred(menu_el).with_priority(20)
    }
}
