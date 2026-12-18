use super::ProfilesPageView;
use crate::components::{app_tooltip, lucide_icon, render_emoji_text};
use crate::format::{format_bytes_locale, format_unix_date, format_unix_timestamp};
use crate::i18n::ActiveI18n;
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    Animation, AnimationExt, Context, InteractiveElement, IntoElement, ObjectFit, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, StyledImage, deferred, div, img,
    prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use qzyrium_core::converter::compute_subscription_health;
use qzyrium_core::{ProfileItem, QuotaHealth};

impl ProfilesPageView {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_profile_card(
        &self,
        prof: &ProfileItem,
        is_active: bool,
        is_activating: bool,
        is_updating: bool,
        is_cards: bool,
        compact: bool,
        animate: bool,
        runtime_delta: u64,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let pid = prof.id.clone();
        let is_remote = prof.profile_type == "remote";
        let logo_path = prof
            .logo
            .as_deref()
            .and_then(|u| self.state.read(cx).profiles_ui.logo_paths.get(u).cloned());
        let emoji_paths = self.state.read(cx).emoji_paths.clone();
        let health = prof
            .extra
            .as_ref()
            .map(|e| compute_subscription_health(e, runtime_delta));
        let subtitle_label = if is_remote {
            cx.t("profiles", "remoteSubscription")
        } else {
            cx.t("profiles", "localYAML")
        };

        let st_sel = self.state.clone();
        let st_upd = self.state.clone();
        let st_rules = self.state.clone();
        let st_file = self.state.clone();
        let st_info = self.state.clone();
        let st_diff = self.state.clone();
        let st_mode = self.state.clone();
        let st_del = self.state.clone();
        let st_sup = self.state.clone();

        let id_sel = pid.clone();
        let id_upd = pid.clone();
        let id_rules = pid.clone();
        let id_file = pid.clone();
        let id_info = pid.clone();
        let id_diff = pid.clone();
        let id_del = pid.clone();
        let prof_for_mode = prof.clone();

        let select_lbl = if is_activating {
            cx.t("profiles", "activating")
        } else if is_active {
            cx.t("profiles", "active")
        } else {
            cx.t("profiles", "select")
        };
        let disp_mode = prof
            .display_mode
            .clone()
            .unwrap_or_else(|| "full".to_string());

        let menu_open = self.open_menu_id.as_deref() == Some(pid.as_str());
        let announce_open = self.open_announce_id.as_deref() == Some(pid.as_str());
        let pid_menu = pid.clone();
        let pid_ann = pid.clone();

        div()
            .id(SharedString::from(format!("profile-card-{}", pid.clone())))
            .relative()
            .when(is_cards, |c| {
                c.w(px(if compact { 320.0 } else { 352.0 })).h_full().flex_shrink_0().justify_between()
            })
            .when(!is_cards, |c| c.w_full())
            .p(px(if compact { 16.0 } else { 20.0 }))
            .rounded(px(12.0))
            .bg(p.card)
            .border_1()
            .border_color(if is_activating { p.primary.opacity(0.5) } else if is_active { p.primary } else { p.border })
            .when(!is_active && !is_activating, |card| {
                card.hover(move |st| {
                    st.bg(crate::theme::mix_hsla(p.muted, 0.35, p.card))
                        .border_color(p.primary.opacity(0.5))
                })
            })
            .when(is_activating && animate, |card| {
                let primary = p.primary;
                card.child(
                    div().absolute().inset_0().rounded(px(12.0)).border_1()
                        .border_color(primary.opacity(0.65))
                        .with_animation(
                            "profile-switching",
                            Animation::new(std::time::Duration::from_millis(1600)).repeat(),
                            |el, t| {
                                let phase = 1.0 - (2.0 * t - 1.0).abs();
                                el.opacity(0.25 + 0.70 * crate::components::cubic_bezier(phase, 0.42, 0.0, 0.58, 1.0))
                            },
                        ),
                )
            })
            .flex()
            .flex_col()
            .gap(px(if is_cards { 14.0 } else { 16.0 }))
            // Top Row: Icon + Name + Host + Clean Refresh & `...` Overflow Menu
            .child(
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
                                            px(26.0),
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
                                        .id(SharedString::from(format!("prof-ann-{}", pid_ann.clone())))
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
                                bar.child(
                                    div()
                                        .id(SharedString::from(format!("prof-refresh-{}", id_upd.clone())))
                                        .size(px(28.0))
                                        .rounded(px(7.0))
                                        .bg(p.card.opacity(0.88))
                                        .border_1()
                                        .border_color(p.border)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .tooltip(app_tooltip(cx.t("profiles", "updateSubscription")))
                                        .hover(move |st| st.bg(p.muted))
                                        .when(!is_updating, |button| button.on_click(move |_, _, cx| {
                                            st_upd.update(cx, |s, cx| s.update_profile(id_upd.clone(), cx));
                                        }))
                                        .child(if is_updating && animate {
                                            crate::components::rotating_icon("refresh-spin", "refresh-cw", px(14.0), p.muted_foreground).into_any_element()
                                        } else {
                                            lucide_icon("refresh-cw", px(14.0), p.muted_foreground).into_any_element()
                                        }),
                                )
                            })
                            .child(
                                div()
                                    .id(SharedString::from(format!("prof-more-{}", pid_menu.clone())))
                                    .size(px(28.0))
                                    .rounded(px(7.0))
                                    .bg(p.card.opacity(0.88))
                                    .border_1()
                                    .border_color(p.border)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .tooltip(app_tooltip(cx.t("profiles", "moreActions")))
                                    .hover(move |st| st.bg(p.muted))
                                    .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if this.open_menu_id.as_deref() == Some(pid_menu.as_str()) {
                                            this.open_menu_id = None;
                                        } else {
                                            this.open_menu_id = Some(pid_menu.clone());
                                        }
                                        cx.notify();
                                    }))
                                    .child(lucide_icon("ellipsis-vertical", px(14.0), p.muted_foreground)),
                            )
                            // Overflow Menu Popover (deferred so it always paints above sibling cards & never clips)
                            .when(menu_open, |bar| {
                                let dm = disp_mode.clone();
                                bar.child(
                                    deferred(
                                        div()
                                            .id(SharedString::from(format!("prof-menu-{}", pid.clone())))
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
                                            .child(
                                                div()
                                                    .id(SharedString::from(format!("prof-settings-{}", id_info.clone())))
                                                    .px(px(10.0))
                                                    .py(px(7.0))
                                                    .rounded(px(6.0))
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(8.0))
                                                    .text_xs()
                                                    .whitespace_nowrap()
                                                    .text_color(p.popover_foreground)
                                                    .cursor_pointer()
                                                    .hover(move |st| st.bg(p.muted))
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.open_menu_id = None;
                                                        st_info.update(cx, |s, cx| {
                                                            s.profiles_ui.info_dialog_id = Some(id_info.clone());
                                                            cx.notify();
                                                        });
                                                    }))
                                                    .child(lucide_icon("sliders-horizontal", px(13.0), p.muted_foreground))
                                                    .child(cx.t("profiles", "profileSettings")),
                                            )
                                            .child(
                                                div()
                                                    .id(SharedString::from(format!("prof-file-{}", id_file.clone())))
                                                    .px(px(10.0))
                                                    .py(px(7.0))
                                                    .rounded(px(6.0))
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(8.0))
                                                    .text_xs()
                                                    .whitespace_nowrap()
                                                    .text_color(p.popover_foreground)
                                                    .cursor_pointer()
                                                    .hover(move |st| st.bg(p.muted))
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.open_menu_id = None;
                                                        st_file.update(cx, |s, cx| s.open_profile_editor(id_file.clone(), cx));
                                                    }))
                                                    .child(lucide_icon("file-code", px(13.0), p.muted_foreground))
                                                    .child(cx.t("profiles", "editProfileFile")),
                                            )
                                            .child(
                                                div()
                                                    .id(SharedString::from(format!("prof-diff-{}", id_diff.clone())))
                                                    .px(px(10.0))
                                                    .py(px(7.0))
                                                    .rounded(px(6.0))
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(8.0))
                                                    .text_xs()
                                                    .whitespace_nowrap()
                                                    .text_color(p.popover_foreground)
                                                    .cursor_pointer()
                                                    .hover(move |st| st.bg(p.muted))
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.open_menu_id = None;
                                                        st_diff.update(cx, |s, cx| s.open_profile_diff(id_diff.clone(), cx));
                                                    }))
                                                    .child(lucide_icon("git-compare", px(13.0), p.muted_foreground))
                                                    .child(cx.t("networksettings", "configPreviewDiff")),
                                            )
                                            .child(
                                                div()
                                                    .id(SharedString::from(format!("prof-toggle-mode-{}", pid.clone())))
                                                    .px(px(10.0))
                                                    .py(px(7.0))
                                                    .rounded(px(6.0))
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(8.0))
                                                    .text_xs()
                                                    .whitespace_nowrap()
                                                    .text_color(p.popover_foreground)
                                                    .cursor_pointer()
                                                    .hover(move |st| st.bg(p.muted))
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.open_menu_id = None;
                                                        let mut next = prof_for_mode.clone();
                                                        next.display_mode = Some(if dm == "single" {
                                                            "full".into()
                                                        } else {
                                                            "single".into()
                                                        });
                                                        st_mode.update(cx, |s, cx| s.save_profile_item(next, cx));
                                                    }))
                                                    .child(lucide_icon("layout-grid", px(13.0), p.muted_foreground))
                                                    .child(if disp_mode == "single" {
                                                        cx.t("profiles", "switchToFullMode")
                                                    } else {
                                                        cx.t("profiles", "switchToSingleMode")
                                                    }),
                                            )
                                            .child(div().h(px(1.0)).my(px(2.0)).bg(p.border))
                                            .child(
                                                div()
                                                    .id(SharedString::from(format!("prof-del-{}", id_del.clone())))
                                                    .px(px(10.0))
                                                    .py(px(7.0))
                                                    .rounded(px(6.0))
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(8.0))
                                                    .text_xs()
                                                    .whitespace_nowrap()
                                                    .text_color(p.destructive)
                                                    .cursor_pointer()
                                                    .hover(move |st| {
                                            st.bg(crate::theme::mix_hsla(
                                                p.destructive,
                                                0.22,
                                                p.card,
                                            ))
                                        })
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.open_menu_id = None;
                                                        st_del.update(cx, |s, cx| {
                                                            s.profiles_ui.delete_confirm_id = Some(id_del.clone());
                                                            cx.notify();
                                                        });
                                                    }))
                                                    .child(lucide_icon("trash", px(13.0), p.destructive))
                                                    .child(cx.t("profiles", "delete")),
                                            ),
                                    )
                                    .with_priority(20),
                                )
                            }),
                    ),
            )
            // Middle Body: Scrollable stacked compact SubscriptionInfo + 2x2 metadata in Cards mode, or 3-col SubscriptionInfo in List mode
            .child({
                let info = prof.extra.as_ref();
                let total_opt = info.and_then(|e| e.total);
                let expire_opt = info.and_then(|e| e.expire);
                let dl_opt = info.and_then(|e| e.download);
                let ul_opt = info.and_then(|e| e.upload);
                let no_expiration = expire_opt == Some(0);

                let locale = cx.locale().to_string();
                let rem_str = match (total_opt, &health) {
                    (Some(0), _) => cx.t("profiles", "unlimitedTraffic"),
                    (Some(_), Some(h)) if h.total > 0 => format_bytes_locale(h.remaining, &locale),
                    _ => cx.t("profiles", "notProvided"),
                };
                let is_quota_zero = health
                    .as_ref()
                    .map(|h| h.total > 0 && h.remaining == 0)
                    .unwrap_or(false);
                let days_str = if no_expiration {
                    cx.t("profiles", "noExpiration")
                } else if let Some(h) = &health {
                    if h.is_expired {
                        cx.t("profiles", "expired")
                    } else if let Some(days) = h.days_remaining {
                        cx.t_args("profiles", "daysValue", &[("count", &days.to_string())])
                    } else {
                        cx.t("profiles", "notProvided")
                    }
                } else {
                    cx.t("profiles", "notProvided")
                };
                let exp_date = if no_expiration {
                    cx.t("profiles", "noExpiration")
                } else if let Some(exp) = expire_opt.filter(|&v| v > 0) {
                    format_unix_date(exp)
                } else {
                    cx.t("profiles", "notProvided")
                };

                let is_expired = health.as_ref().map(|h| h.is_expired).unwrap_or(false);
                let is_expiring_soon = health.as_ref().map(|h| h.is_expiring_soon).unwrap_or(false);
                let bar_data = health.as_ref().filter(|h| h.total > 0).map(|h| {
                    let bar_color = match h.quota_state {
                        Some(QuotaHealth::Exhausted) => p.destructive,
                        Some(QuotaHealth::Near) => p.warning,
                        _ => p.primary,
                    };
                    (h.percent, bar_color)
                });

                let device_banner = prof.device_status.clone().map(|ds| {
                    let msg = if ds == "limit" {
                        cx.t("profiles", "deviceLimitNotice")
                    } else {
                        cx.t("profiles", "hwidRequiredNotice")
                    };
                    let sup_url = prof.support_url.clone().filter(|url| url.starts_with("https://"));
                    let pid_sup = pid.clone();
                    div()
                        .w_full()
                        .min_w(px(0.0))
                        .flex_shrink_0()
                        .p(px(if is_cards { 10.0 } else { 12.0 }))
                        .rounded(px(8.0))
                        .bg(p.warning.opacity(0.05))
                        .border_1()
                        .border_color(p.warning.opacity(0.25))
                        .flex()
                        .flex_col()
                        .items_start()
                        .gap(px(4.0))
                        .text_size(px(if is_cards { 11.0 } else { 12.0 }))
                        .line_height(px(17.0))
                        .text_color(p.warning)
                        .child(div().w_full().whitespace_normal().child(msg))
                        .when_some(sup_url, |r, url| {
                            r.child(
                                div()
                                    .id(SharedString::from(format!("prof-sup-link-{}", pid_sup)))
                                    .max_w_full()
                                    .whitespace_normal()
                                    .underline()
                                    .cursor_pointer()
                                    .on_click(move |_, _, cx| {
                                        let _ = st_sup
                                            .read(cx)
                                            .services
                                            .hooks
                                            .open_external_url(url.clone());
                                    })
                                    .child(cx.t("profiles", "providerSupport")),
                            )
                        })
                });

                let announce_banner = if announce_open {
                    prof.announce.clone().map(|ann| {
                        div()
                            .px(px(10.0))
                            .py(px(7.0))
                            .rounded(px(8.0))
                            .bg(p.primary.opacity(0.08))
                            .border_1()
                            .border_color(p.primary.opacity(0.28))
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .text_size(px(11.0))
                            .text_color(p.foreground)
                            .child(lucide_icon("megaphone", px(12.0), p.primary))
                            .child(ann)
                    })
                } else {
                    None
                };

                if is_cards {
                    let interval_val = prof
                        .update_interval
                        .or(prof.server_interval)
                        .unwrap_or(1440);
                    let auto_upd_val = if is_remote {
                        if prof.auto_update.unwrap_or(true) {
                            cx.t_args("profiles", "minutesShort", &[("count", &interval_val.to_string())])
                        } else {
                            cx.t("profiles", "autoUpdateDisabled")
                        }
                    } else {
                        cx.t("profiles", "localYAML")
                    };
                    let custom_rules_val = if !prof.custom_rules.is_empty() {
                        prof.custom_rules.len().to_string()
                    } else {
                        cx.t("profiles", "noCustomRules")
                    };

                    div()
                        .id(SharedString::from(format!("prof-card-body-{}", pid.clone())))
                        .flex_1()
                        .min_h(px(0.0))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .child(if is_remote {
                            // Exact Electron compact SubscriptionInfo
                            div()
                                .p(px(14.0))
                                .rounded(px(12.0))
                                .bg(p.background.opacity(0.28))
                                .border_1()
                                .border_color(p.border.opacity(0.6))
                                .flex()
                                .flex_col()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(6.0))
                                                .text_size(px(11.0))
                                                .text_color(p.muted_foreground)
                                                .child(lucide_icon("gauge", px(14.0), p.primary))
                                                .child(cx.t("profiles", "trafficRemaining")),
                                        )
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_bold()
                                                .whitespace_nowrap()
                                                .text_color(if is_quota_zero {
                                                    p.warning
                                                } else {
                                                    p.foreground
                                                })
                                                .child(rem_str),
                                        ),
                                )
                                .when_some(bar_data, |c, (pct, bar_color)| {
                                    c.child(
                                        div()
                                            .w_full()
                                            .h(px(6.0))
                                            .rounded_full()
                                            .bg(p.muted)
                                            .overflow_hidden()
                                            .child(
                                                div()
                                                    .h_full()
                                                    .w(gpui::relative(
                                                        (pct as f32 / 100.0).clamp(0.0, 1.0),
                                                    ))
                                                    .rounded_full()
                                                    .bg(bar_color),
                                            ),
                                    )
                                })
                                .child(
                                    div()
                                        .pt(px(10.0))
                                        .border_t_1()
                                        .border_color(p.border.opacity(0.45))
                                        .flex()
                                        .flex_col()
                                        .gap(px(10.0))
                                        .child(
                                            div()
                                                .flex()
                                                .gap(px(10.0))
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w(px(0.0))
                                                        .flex()
                                                        .flex_col()
                                                        .gap(px(3.0))
                                                        .child(
                                                            div()
                                                                .flex()
                                                                .items_center()
                                                                .gap(px(4.0))
                                                                .text_size(px(10.0))
                                                                .text_color(p.muted_foreground)
                                                                .child(lucide_icon(
                                                                    "clock-3",
                                                                    px(11.0),
                                                                    p.muted_foreground,
                                                                ))
                                                                .child(cx.t("profiles", "daysRemaining")),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .font_medium()
                                                                .text_color(
                                                                    if is_expired || is_expiring_soon {
                                                                        p.warning
                                                                    } else {
                                                                        p.foreground
                                                                    },
                                                                )
                                                                .child(days_str),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w(px(0.0))
                                                        .flex()
                                                        .flex_col()
                                                        .gap(px(3.0))
                                                        .child(
                                                            div()
                                                                .flex()
                                                                .items_center()
                                                                .gap(px(4.0))
                                                                .text_size(px(10.0))
                                                                .text_color(p.muted_foreground)
                                                                .child(lucide_icon(
                                                                    "calendar-days",
                                                                    px(11.0),
                                                                    p.muted_foreground,
                                                                ))
                                                                .child(cx.t("profiles", "expiresOn")),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .font_medium()
                                                                .text_color(if is_expired {
                                                                    p.warning
                                                                } else {
                                                                    p.foreground
                                                                })
                                                                .child(exp_date),
                                                        ),
                                                ),
                                        )
                                        .when(dl_opt.is_some() || ul_opt.is_some(), |grid| {
                                            grid.child(
                                                div()
                                                    .flex()
                                                    .gap(px(10.0))
                                                    .when_some(dl_opt, |row, dl| {
                                                        row.child(
                                                            div()
                                                                .flex_1()
                                                                .min_w(px(0.0))
                                                                .flex()
                                                                .flex_col()
                                                                .gap(px(3.0))
                                                                .child(
                                                                    div()
                                                                        .flex()
                                                                        .items_center()
                                                                        .gap(px(4.0))
                                                                        .text_size(px(10.0))
                                                                        .text_color(p.muted_foreground)
                                                                        .child(lucide_icon(
                                                                            "arrow-down",
                                                                            px(11.0),
                                                                            p.muted_foreground,
                                                                        ))
                                                                        .child(cx.t("profiles", "trafficDownload")),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .text_xs()
                                                                        .font_medium()
                                                                        .text_color(p.foreground)
                                                                        .child(format_bytes_locale(dl, &locale)),
                                                                ),
                                                        )
                                                    })
                                                    .when_some(ul_opt, |row, ul| {
                                                        row.child(
                                                            div()
                                                                .flex_1()
                                                                .min_w(px(0.0))
                                                                .flex()
                                                                .flex_col()
                                                                .gap(px(3.0))
                                                                .child(
                                                                    div()
                                                                        .flex()
                                                                        .items_center()
                                                                        .gap(px(4.0))
                                                                        .text_size(px(10.0))
                                                                        .text_color(p.muted_foreground)
                                                                        .child(lucide_icon(
                                                                            "arrow-up",
                                                                            px(11.0),
                                                                            p.muted_foreground,
                                                                        ))
                                                                        .child(cx.t("profiles", "trafficUpload")),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .text_xs()
                                                                        .font_medium()
                                                                        .text_color(p.foreground)
                                                                        .child(format_bytes_locale(ul, &locale)),
                                                                ),
                                                        )
                                                    }),
                                            )
                                        }),
                                )
                                .into_any_element()
                        } else {
                            // Local YAML card block (exact Electron ProfileCard.tsx)
                            div()
                                .p(px(14.0))
                                .rounded(px(12.0))
                                .bg(p.background.opacity(0.28))
                                .border_1()
                                .border_color(p.border.opacity(0.6))
                                .flex()
                                .flex_col()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(10.0))
                                        .child(
                                            div()
                                                .size(px(32.0))
                                                .rounded(px(8.0))
                                                .bg(p.warning.opacity(0.15))
                                                .border_1()
                                                .border_color(p.warning.opacity(0.3))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .child(lucide_icon("file-code", px(15.0), p.warning)),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w(px(0.0))
                                                .flex()
                                                .flex_col()
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_semibold()
                                                        .text_color(p.foreground)
                                                        .child(cx.t("profiles", "localYAML")),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(11.0))
                                                        .text_color(p.muted_foreground)
                                                        .child(cx.t("profiles", "localYAMLConfigDesc")),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .pt(px(6.0))
                                        .border_t_1()
                                        .border_color(p.border.opacity(0.45))
                                        .text_size(px(11.0))
                                        .text_color(p.muted_foreground)
                                        .child(cx.t("profiles", "yamlProfileHint")),
                                )
                                .into_any_element()
                        })
                        .when_some(device_banner, |body, el| body.child(el))
                        .when_some(announce_banner, |body, el| body.child(el))
                        // Exact Electron 2x2 metadata card
                        .child(
                            div()
                                .p(px(12.0))
                                .rounded(px(12.0))
                                .bg(p.background.opacity(0.28))
                                .border_1()
                                .border_color(p.border.opacity(0.6))
                                .flex()
                                .flex_col()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(10.0))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w(px(0.0))
                                                .flex()
                                                .flex_col()
                                                .gap(px(2.0))
                                                .child(
                                                    div()
                                                        .text_size(px(10.0))
                                                        .text_color(p.muted_foreground)
                                                        .child(cx.t("profiles", "autoUpdate")),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_medium()
                                                        .text_color(p.foreground)
                                                        .overflow_hidden()
                                                        .whitespace_nowrap()
                                                        .child(auto_upd_val),
                                                ),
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
                                                        .text_size(px(10.0))
                                                        .text_color(p.muted_foreground)
                                                        .child(cx.t("profiles", "displayMode")),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_medium()
                                                        .text_color(p.foreground)
                                                        .overflow_hidden()
                                                        .whitespace_nowrap()
                                                        .child(if disp_mode == "single" {
                                                            cx.t("profiles", "displayModeSingle")
                                                        } else {
                                                            cx.t("profiles", "displayModeFull")
                                                        }),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(10.0))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w(px(0.0))
                                                .flex()
                                                .flex_col()
                                                .gap(px(2.0))
                                                .child(
                                                    div()
                                                        .text_size(px(10.0))
                                                        .text_color(p.muted_foreground)
                                                        .child(cx.t("profiles", "customRulesTab")),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_medium()
                                                        .text_color(p.foreground)
                                                        .overflow_hidden()
                                                        .whitespace_nowrap()
                                                        .child(custom_rules_val),
                                                ),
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
                                                        .text_size(px(10.0))
                                                        .text_color(p.muted_foreground)
                                                        .child(cx.t("profiles", "updateViaProxy")),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_medium()
                                                        .text_color(p.foreground)
                                                        .overflow_hidden()
                                                        .whitespace_nowrap()
                                                        .child(if prof.update_via_proxy.unwrap_or(false) {
                                                            cx.t("profiles", "enabledShort")
                                                        } else {
                                                            cx.t("profiles", "disabledShort")
                                                        }),
                                                ),
                                        ),
                                ),
                        )
                        .into_any_element()
                } else {
                    // List mode: 3-column SubscriptionInfo + device/announce banners
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .when_some(device_banner, |col, el| col.child(el))
                        .when_some(announce_banner, |col, el| col.child(el))
                        .when(is_remote, |col| {
                            col.child(
                                div()
                                    .p(px(12.0))
                                    .rounded(px(10.0))
                                    .bg(p.muted.opacity(0.30))
                                    .border_1()
                                    .border_color(p.border)
                                    .flex()
                                    .flex_col()
                                    .gap(px(10.0))
                                    .child(
                                        div()
                                            .flex()
                                            .items_start()
                                            .gap(px(12.0))
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w(px(0.0))
                                                    .flex()
                                                    .items_start()
                                                    .gap(px(8.0))
                                                    .child(
                                                        div().mt(px(2.0)).child(lucide_icon(
                                                            "gauge",
                                                            px(13.0),
                                                            p.muted_foreground,
                                                        )),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .flex_col()
                                                            .gap(px(3.0))
                                                            .child(
                                                                div()
                                                                    .text_size(px(10.0))
                                                                    .text_color(p.muted_foreground)
                                                                    .child(cx.t("profiles", "trafficRemaining")),
                                                            )
                                                            .child(
                                                                div()
                                                                    .text_xs()
                                                                    .font_medium()
                                                                    .text_color(if is_quota_zero {
                                                                        p.warning
                                                                    } else {
                                                                        p.foreground
                                                                    })
                                                                    .child(rem_str),
                                                            ),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w(px(0.0))
                                                    .flex()
                                                    .items_start()
                                                    .gap(px(8.0))
                                                    .child(
                                                        div().mt(px(2.0)).child(lucide_icon(
                                                            "clock-3",
                                                            px(13.0),
                                                            p.muted_foreground,
                                                        )),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .flex_col()
                                                            .gap(px(3.0))
                                                            .child(
                                                                div()
                                                                    .text_size(px(10.0))
                                                                    .text_color(p.muted_foreground)
                                                                    .child(cx.t("profiles", "daysRemaining")),
                                                            )
                                                            .child(
                                                                div()
                                                                    .text_xs()
                                                                    .font_medium()
                                                                    .text_color(
                                                                        if is_expired || is_expiring_soon {
                                                                            p.warning
                                                                        } else {
                                                                            p.foreground
                                                                        },
                                                                    )
                                                                    .child(days_str),
                                                            ),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w(px(0.0))
                                                    .flex()
                                                    .items_start()
                                                    .gap(px(8.0))
                                                    .child(
                                                        div().mt(px(2.0)).child(lucide_icon(
                                                            "calendar-days",
                                                            px(13.0),
                                                            p.muted_foreground,
                                                        )),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .flex_col()
                                                            .gap(px(3.0))
                                                            .child(
                                                                div()
                                                                    .text_size(px(10.0))
                                                                    .text_color(p.muted_foreground)
                                                                    .child(cx.t("profiles", "expiresOn")),
                                                            )
                                                            .child(
                                                                div()
                                                                    .text_xs()
                                                                    .font_medium()
                                                                    .text_color(if is_expired {
                                                                        p.warning
                                                                    } else {
                                                                        p.foreground
                                                                    })
                                                                    .child(exp_date),
                                                            ),
                                                    ),
                                            ),
                                    )
                                    .when_some(bar_data, |c, (pct, bar_color)| {
                                        c.child(
                                            div()
                                                .w_full()
                                                .h(px(6.0))
                                                .rounded_full()
                                                .bg(p.muted)
                                                .overflow_hidden()
                                                .child(
                                                    div()
                                                        .h_full()
                                                        .w(gpui::relative(
                                                            (pct as f32 / 100.0).clamp(0.0, 1.0),
                                                        ))
                                                        .rounded_full()
                                                        .bg(bar_color),
                                                ),
                                        )
                                    }),
                            )
                        })
                        .into_any_element()
                }
            })
            // Bottom Action Bar: Updated timestamp + Select/Active + icon-only Edit Rules (pinned to bottom in Cards mode)
            .child({
                let upd_secs = if prof.updated_at > 10_000_000_000 {
                    prof.updated_at / 1000
                } else {
                    prof.updated_at
                };
                let upd_date = format_unix_timestamp(upd_secs);
                let upd_lbl = cx.t_args("profiles", "updated", &[("date", &upd_date)]);

                let action_buttons = div()
                    .flex()
                    .items_center()
                    .when(is_cards, |row| row.w_full())
                    .gap(px(8.0))
                    .child(
                        div()
                            .id(SharedString::from(format!("prof-select-{}", id_sel.clone())))
                            .when(is_cards, |b| b.flex_1().h(px(36.0)))
                            .when(!is_cards, |b| b.h(px(28.0)).px(px(12.0)))
                            .rounded(px(7.0))
                            .bg(if is_active {
                                p.primary.opacity(0.15)
                            } else {
                                p.card.opacity(0.6)
                            })
                            .border_1()
                            .border_color(if is_active {
                                p.primary.opacity(0.35)
                            } else {
                                p.border
                            })
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(6.0))
                            .text_xs()
                            .font_medium()
                            .text_color(if is_active { p.primary } else { p.foreground })
                            .cursor_pointer()
                            .when(!is_active, |b| {
                                b.hover(move |st| {
                                    st.border_color(p.primary.opacity(0.65))
                                        .bg(crate::theme::mix_hsla(p.primary, 0.14, p.card))
                                        .text_color(p.primary)
                                })
                            })
                            .on_click(move |_, _, cx| {
                                if !is_active {
                                    st_sel.update(cx, |s, cx| s.activate_profile(id_sel.clone(), cx));
                                }
                            })
                            .when(is_active && !is_activating, |b| {
                                b.child(lucide_icon("check", px(14.0), p.primary))
                            })
                            .child(select_lbl),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("prof-edit-rules-{}", id_rules.clone())))
                            .size(if is_cards { px(36.0) } else { px(28.0) })
                            .flex_shrink_0()
                            .rounded(px(7.0))
                            .bg(p.card.opacity(0.88))
                            .border_1()
                            .border_color(p.border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .tooltip(app_tooltip(cx.t("profiles", "editRules")))
                            .hover(move |st| st.bg(p.muted))
                            .on_click(move |_, _, cx| {
                                st_rules.update(cx, |s, cx| {
                                    s.open_profile_rule_editor(id_rules.clone(), cx);
                                });
                            })
                            .child(lucide_icon("route", px(14.0), p.muted_foreground)),
                    );

                if is_cards {
                    div()
                        .mt_auto()
                        .pt(px(12.0))
                        .border_t_1()
                        .border_color(p.border.opacity(0.6))
                        .flex_shrink_0()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(10.0))
                                .text_color(p.muted_foreground)
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .child(upd_lbl),
                        )
                        .child(action_buttons)
                        .into_any_element()
                } else {
                    div()
                        .pt(px(10.0))
                        .border_t_1()
                        .border_color(p.border.opacity(0.6))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(
                            div()
                                .text_size(px(10.0))
                                .text_color(p.muted_foreground)
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .child(upd_lbl),
                        )
                        .child(action_buttons)
                        .into_any_element()
                }
            })
    }
}
