mod body;
mod footer;
mod header;

use super::ProfilesPageView;
use crate::components::{lucide_icon, pulse_alpha, quota_health_color};
use crate::format::{format_bytes_locale, format_unix_date};
use crate::i18n::ActiveI18n;
use crate::theme::{ActiveQzyriumPalette, QzyriumPalette};
use gpui::{
    div, prelude::FluentBuilder as _, px, Animation, AnimationExt, App, Context, Div, Hsla,
    InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement,
    Styled,
};
use qzyrium_core::converter::compute_subscription_health;
use qzyrium_core::ProfileItem;

struct CardSubscriptionSummary {
    locale: String,
    rem_str: String,
    is_quota_zero: bool,
    days_str: String,
    exp_date: String,
    is_expired: bool,
    is_expiring_soon: bool,
    bar_data: Option<(f64, Hsla)>,
    dl_opt: Option<u64>,
    ul_opt: Option<u64>,
    device_banner: Option<Div>,
    announce_banner: Option<gpui::AnyElement>,
}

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
        open_menu_up: bool,
        runtime_delta: u64,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let pid = prof.id.clone();
        let is_remote = prof.profile_type == "remote";
        let summary = self.build_subscription_summary(&p, prof, is_cards, runtime_delta, cx);

        div()
            .id(SharedString::from(format!("profile-card-{}", pid)))
            .relative()
            .when(is_cards, |c| {
                c.w(px(if compact { 320.0 } else { 352.0 }))
                    .h_full()
                    .max_h(px(480.0))
                    .flex_shrink_0()
                    .justify_between()
            })
            .when(!is_cards, |c| c.w_full().flex_shrink_0())
            .p(px(if compact { 16.0 } else { 20.0 }))
            .rounded(px(16.0))
            .bg(if is_active {
                crate::theme::mix_hsla(p.primary, 0.055, p.card)
            } else {
                p.card
            })
            .border_1()
            .border_color(if is_activating {
                p.primary.opacity(0.5)
            } else if is_active {
                p.primary.opacity(0.52)
            } else {
                crate::components::card_border_color(&p)
            })
            .when(!is_active && !is_activating, |card| {
                let hover_bg = crate::theme::mix_hsla(
                    p.foreground,
                    if p.mode == crate::theme::ThemeModeKind::Dark {
                        0.025
                    } else {
                        0.02
                    },
                    p.card,
                );
                card.hover(move |st| st.bg(hover_bg))
            })
            .when(is_activating && animate, |card| {
                let primary = p.primary;
                card.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(px(16.0))
                        .border_1()
                        .border_color(primary.opacity(0.65))
                        .with_animation(
                            "profile-switching",
                            Animation::new(std::time::Duration::from_millis(1600)).repeat(),
                            |el, t| el.opacity(pulse_alpha(t, 1.0)),
                        ),
                )
            })
            .flex()
            .flex_col()
            .gap(px(if is_cards { 14.0 } else { 16.0 }))
            .when(p.seasonal_effect.is_some(), |card| {
                card.child(crate::components::seasonal::card_seasonal_overlay(
                    &p, 16.0, false,
                ))
            })
            .child(self.render_card_header(&p, prof, is_updating, animate, open_menu_up, cx))
            .child(if is_cards {
                self.render_card_body_cards(&p, prof, summary, cx)
                    .into_any_element()
            } else {
                self.render_card_body_list(&p, is_remote, summary, cx)
                    .into_any_element()
            })
            .child(self.render_card_footer(&p, prof, is_active, is_activating, is_cards, cx))
    }

    fn build_subscription_summary(
        &self,
        p: &QzyriumPalette,
        prof: &ProfileItem,
        is_cards: bool,
        runtime_delta: u64,
        cx: &App,
    ) -> CardSubscriptionSummary {
        let info = prof.extra.as_ref();
        let health = info.map(|e| compute_subscription_health(e, runtime_delta));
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
        let bar_data = health
            .as_ref()
            .filter(|h| h.total > 0)
            .map(|h| (h.percent, quota_health_color(p, h.quota_state)));

        let st_sup = self.state.clone();
        let device_banner = prof.device_status.clone().map(|ds| {
            let msg = if ds == "limit" {
                cx.t("profiles", "deviceLimitNotice")
            } else {
                cx.t("profiles", "hwidRequiredNotice")
            };
            let sup_url = prof
                .support_url
                .clone()
                .filter(|url| url.starts_with("https://"));
            let pid_sup = prof.id.clone();
            div()
                .w_full()
                .min_w(px(0.0))
                .flex_shrink_0()
                .p(px(if is_cards { 10.0 } else { 12.0 }))
                .rounded(px(10.0))
                .bg(p.warning.opacity(0.14))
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
                                if let Err(e) = st_sup
                                    .read(cx)
                                    .services
                                    .hooks
                                    .open_external_url(url.clone())
                                {
                                    st_sup.update(cx, |s, cx| {
                                        s.push_toast(
                                            e.to_string(),
                                            crate::state::ToastKind::Error,
                                            cx,
                                        );
                                    });
                                }
                            })
                            .child(cx.t("profiles", "providerSupport")),
                    )
                })
        });

        let announce_open = self.open_announce_id.as_deref() == Some(prof.id.as_str());
        let announce_banner = if announce_open {
            prof.announce.clone().map(|ann| {
                let banner = div()
                    .flex_shrink_0()
                    .px(px(10.0))
                    .py(px(8.0))
                    .rounded(px(10.0))
                    .bg(p.primary.opacity(0.10))
                    .flex()
                    .items_start()
                    .gap(px(6.0))
                    .text_size(px(11.0))
                    .text_color(p.foreground)
                    .child(div().flex_shrink_0().pt(px(1.0)).child(lucide_icon(
                        "megaphone",
                        px(12.0),
                        p.primary,
                    )))
                    .child(div().flex_1().min_w(px(0.0)).whitespace_normal().child(ann));
                crate::components::animate_enter(
                    SharedString::from(format!("prof-ann-in-{}", prof.id)),
                    -2.0,
                    120,
                    banner,
                )
            })
        } else {
            None
        };

        CardSubscriptionSummary {
            locale,
            rem_str,
            is_quota_zero,
            days_str,
            exp_date,
            is_expired,
            is_expiring_soon,
            bar_data,
            dl_opt,
            ul_opt,
            device_banner,
            announce_banner,
        }
    }
}
