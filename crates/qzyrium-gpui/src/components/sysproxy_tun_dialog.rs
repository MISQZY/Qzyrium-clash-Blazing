//! Modal dialog warning when starting VPN in System Proxy mode instead of TUN mode.

use crate::components::dialog::{
    DialogBtnTone, dialog_action_btn, dialog_card, dialog_close_btn, dialog_footer, dialog_header,
};
use crate::components::form::checkbox_toggle;
use crate::components::{lucide_icon, modal_backdrop};
use crate::i18n::ActiveI18n;
use crate::state::AppState;
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    AnyElement, App, Entity, InteractiveElement, IntoElement, ParentElement, Styled, Window, div,
    px,
};
use gpui_component::StyledExt as _;

pub fn render_sysproxy_tun_warning_dialog(
    state_entity: Entity<AppState>,
    _window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (open, dont_show, is_elevated, can_use_tun, closing_dialog) = {
        let s = state_entity.read(cx);
        (
            s.sysproxy_tun_warning_open,
            s.sysproxy_tun_warning_dont_show,
            s.is_elevated,
            s.can_use_tun,
            s.closing_dialog,
        )
    };
    if !open {
        return div().into_any_element();
    }

    let p = cx.palette().clone();
    let needs_windows_admin = cfg!(windows) && !is_elevated;
    let title = cx.t("app", "sysProxyTunWarningTitle");
    let body = if needs_windows_admin {
        cx.t("app", "sysProxyTunWarningBodyAdmin")
    } else {
        cx.t("app", "sysProxyTunWarningBodyElevated")
    };
    let dont_show_label = cx.t("app", "dontShowAgain");

    let st_close = state_entity.clone();
    let st_toggle = state_entity.clone();
    let st_continue = state_entity.clone();

    let (footer_left, footer_right): (Option<AnyElement>, Vec<AnyElement>) = if needs_windows_admin
    {
        let st_admin = state_entity.clone();
        (
            Some(
                dialog_action_btn(
                    &p,
                    "sysproxy-tun-continue",
                    cx.t("app", "continueWithSysProxy"),
                    DialogBtnTone::Secondary,
                    move |_, _, cx| {
                        st_continue.update(cx, |s, cx| s.continue_sysproxy_start(cx));
                    },
                )
                .into_any_element(),
            ),
            vec![
                dialog_action_btn(
                    &p,
                    "sysproxy-tun-admin-restart",
                    cx.t("common", "restartAsAdministrator"),
                    DialogBtnTone::Primary,
                    move |_, _, cx| {
                        st_admin.update(cx, |s, cx| s.restart_as_admin_from_sysproxy_warning(cx));
                    },
                )
                .into_any_element(),
            ],
        )
    } else if is_elevated || can_use_tun {
        let st_switch = state_entity.clone();
        (
            Some(
                dialog_action_btn(
                    &p,
                    "sysproxy-tun-continue",
                    cx.t("app", "continueWithSysProxy"),
                    DialogBtnTone::Secondary,
                    move |_, _, cx| {
                        st_continue.update(cx, |s, cx| s.continue_sysproxy_start(cx));
                    },
                )
                .into_any_element(),
            ),
            vec![
                dialog_action_btn(
                    &p,
                    "sysproxy-tun-switch",
                    cx.t("app", "switchToTunAndConnect"),
                    DialogBtnTone::Primary,
                    move |_, _, cx| {
                        st_switch.update(cx, |s, cx| s.switch_to_tun_and_start(cx));
                    },
                )
                .into_any_element(),
            ],
        )
    } else {
        (
            None,
            vec![
                dialog_action_btn(
                    &p,
                    "sysproxy-tun-continue",
                    cx.t("app", "continueWithSysProxy"),
                    DialogBtnTone::Primary,
                    move |_, _, cx| {
                        st_continue.update(cx, |s, cx| s.continue_sysproxy_start(cx));
                    },
                )
                .into_any_element(),
            ],
        )
    };

    modal_backdrop(
        "sysproxy-tun-warning-backdrop",
        closing_dialog,
        dialog_card(&p, px(560.0), 14.0, px(22.0), px(14.0))
            .id("sysproxy-tun-warning-modal")
            .child(dialog_header(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(lucide_icon("triangle-alert", px(18.0), p.warning))
                    .child(
                        div()
                            .text_base()
                            .font_semibold()
                            .text_color(p.foreground)
                            .child(title),
                    ),
                dialog_close_btn(&p, "sysproxy-tun-x", move |cx| {
                    st_close.update(cx, |s, cx| s.close_active_modal(cx));
                }),
            ))
            .child(
                div()
                    .text_xs()
                    .line_height(px(18.0))
                    .text_color(p.muted_foreground)
                    .child(body),
            )
            .child(
                div().flex().items_center().pt(px(2.0)).child(checkbox_toggle(
                    &p,
                    "sysproxy-tun-dont-show",
                    dont_show,
                    dont_show_label,
                    move |cx| {
                        st_toggle.update(cx, |s, cx| {
                            s.sysproxy_tun_warning_dont_show = !s.sysproxy_tun_warning_dont_show;
                            cx.notify();
                        });
                    },
                )),
            )
            .child(
                dialog_footer(footer_left, footer_right)
                    .pt(px(12.0))
                    .border_t_1()
                    .border_color(p.border.opacity(0.45)),
            ),
    )
    .into_any_element()
}
