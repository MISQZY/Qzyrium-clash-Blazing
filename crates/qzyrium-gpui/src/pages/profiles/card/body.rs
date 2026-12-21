use super::CardSubscriptionSummary;
use super::super::ProfilesPageView;
use crate::components::{lucide_icon, quota_progress_bar};
use crate::format::format_bytes_locale;
use crate::i18n::ActiveI18n;
use crate::theme::QzyriumPalette;
use gpui::{
    App, Div, Hsla, InteractiveElement, IntoElement, ParentElement, SharedString, Styled, div,
    prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use gpui_component::scroll::ScrollableElement as _;
use qzyrium_core::ProfileItem;

impl ProfilesPageView {
    pub(super) fn render_card_body_cards(
        &self,
        p: &QzyriumPalette,
        prof: &ProfileItem,
        summary: CardSubscriptionSummary,
        cx: &App,
    ) -> impl IntoElement {
        let is_remote = prof.profile_type == "remote";
        let disp_mode = prof.display_mode.as_deref().unwrap_or("full");
        let global_interval_mins = self.state.read(cx).settings["general"]["profileUpdateInterval"]
            .as_u64()
            .and_then(|v| u32::try_from(v).ok())
            .filter(|&m| m > 0);
        let interval_val =
            qzyrium_core::profile_manager::effective_profile_interval_mins(prof, global_interval_mins);
        let auto_upd_val = if is_remote {
            if prof.auto_update.unwrap_or(true) {
                cx.t_args(
                    "profiles",
                    "minutesShort",
                    &[("count", &interval_val.to_string())],
                )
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
            .id(SharedString::from(format!("prof-card-body-{}", prof.id)))
            .flex_1()
            .min_h(px(0.0))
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
                                    .text_color(if summary.is_quota_zero {
                                        p.warning
                                    } else {
                                        p.foreground
                                    })
                                    .child(summary.rem_str),
                            ),
                    )
                    .when_some(summary.bar_data, |c, (pct, bar_color)| {
                        c.child(quota_progress_bar(p, pct, bar_color))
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
                                    .child(stat_cell(
                                        p,
                                        "clock-3",
                                        cx.t("profiles", "daysRemaining"),
                                        summary.days_str,
                                        if summary.is_expired || summary.is_expiring_soon {
                                            p.warning
                                        } else {
                                            p.foreground
                                        },
                                        false,
                                    ))
                                    .child(stat_cell(
                                        p,
                                        "calendar-days",
                                        cx.t("profiles", "expiresOn"),
                                        summary.exp_date,
                                        if summary.is_expired {
                                            p.warning
                                        } else {
                                            p.foreground
                                        },
                                        false,
                                    )),
                            )
                            .when(
                                summary.dl_opt.is_some() || summary.ul_opt.is_some(),
                                |grid| {
                                    grid.child(
                                        div()
                                            .flex()
                                            .gap(px(10.0))
                                            .when_some(summary.dl_opt, |row, dl| {
                                                row.child(stat_cell(
                                                    p,
                                                    "arrow-down",
                                                    cx.t("profiles", "trafficDownload"),
                                                    format_bytes_locale(dl, &summary.locale),
                                                    p.foreground,
                                                    false,
                                                ))
                                            })
                                            .when_some(summary.ul_opt, |row, ul| {
                                                row.child(stat_cell(
                                                    p,
                                                    "arrow-up",
                                                    cx.t("profiles", "trafficUpload"),
                                                    format_bytes_locale(ul, &summary.locale),
                                                    p.foreground,
                                                    false,
                                                ))
                                            }),
                                    )
                                },
                            ),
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
            .when_some(summary.device_banner, |body, el| body.child(el))
            .when_some(summary.announce_banner, |body, el| body.child(el))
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
                            .child(meta_cell(p, cx.t("profiles", "autoUpdate"), auto_upd_val))
                            .child(meta_cell(
                                p,
                                cx.t("profiles", "displayMode"),
                                if disp_mode == "single" {
                                    cx.t("profiles", "displayModeSingle")
                                } else {
                                    cx.t("profiles", "displayModeFull")
                                },
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(10.0))
                            .child(meta_cell(
                                p,
                                cx.t("profiles", "customRulesTab"),
                                custom_rules_val,
                            ))
                            .child(meta_cell(
                                p,
                                cx.t("profiles", "updateViaProxy"),
                                if prof.update_via_proxy.unwrap_or(false) {
                                    cx.t("profiles", "enabledShort")
                                } else {
                                    cx.t("profiles", "disabledShort")
                                },
                            )),
                    ),
            )
            .pr(px(crate::components::SCROLLBAR_GUTTER))
            .overflow_y_scrollbar()
    }

    pub(super) fn render_card_body_list(
        &self,
        p: &QzyriumPalette,
        is_remote: bool,
        summary: CardSubscriptionSummary,
        cx: &App,
    ) -> impl IntoElement {
        // List mode: 3-column SubscriptionInfo + device/announce banners
        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .when_some(summary.device_banner, |col, el| col.child(el))
            .when_some(summary.announce_banner, |col, el| col.child(el))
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
                                .child(stat_cell(
                                    p,
                                    "gauge",
                                    cx.t("profiles", "trafficRemaining"),
                                    summary.rem_str,
                                    if summary.is_quota_zero {
                                        p.warning
                                    } else {
                                        p.foreground
                                    },
                                    true,
                                ))
                                .child(stat_cell(
                                    p,
                                    "clock-3",
                                    cx.t("profiles", "daysRemaining"),
                                    summary.days_str,
                                    if summary.is_expired || summary.is_expiring_soon {
                                        p.warning
                                    } else {
                                        p.foreground
                                    },
                                    true,
                                ))
                                .child(stat_cell(
                                    p,
                                    "calendar-days",
                                    cx.t("profiles", "expiresOn"),
                                    summary.exp_date,
                                    if summary.is_expired {
                                        p.warning
                                    } else {
                                        p.foreground
                                    },
                                    true,
                                )),
                        )
                        .when_some(summary.bar_data, |c, (pct, bar_color)| {
                            c.child(quota_progress_bar(p, pct, bar_color))
                        }),
                )
            })
    }
}

fn stat_cell(
    p: &QzyriumPalette,
    icon: &str,
    label: String,
    value: String,
    value_color: Hsla,
    side_icon: bool,
) -> Div {
    if side_icon {
        div()
            .flex_1()
            .min_w(px(0.0))
            .flex()
            .items_start()
            .gap(px(8.0))
            .child(
                div()
                    .mt(px(2.0))
                    .child(lucide_icon(icon, px(13.0), p.muted_foreground)),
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
                            .child(label),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_medium()
                            .text_color(value_color)
                            .child(value),
                    ),
            )
    } else {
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
                    .child(lucide_icon(icon, px(11.0), p.muted_foreground))
                    .child(label),
            )
            .child(
                div()
                    .text_xs()
                    .font_medium()
                    .text_color(value_color)
                    .child(value),
            )
    }
}

fn meta_cell(p: &QzyriumPalette, label: String, value: String) -> Div {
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
                .child(label),
        )
        .child(
            div()
                .text_xs()
                .font_medium()
                .text_color(p.foreground)
                .overflow_hidden()
                .whitespace_nowrap()
                .child(value),
        )
}
