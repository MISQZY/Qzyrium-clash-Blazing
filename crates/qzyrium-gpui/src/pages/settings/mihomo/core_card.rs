use super::super::{SettingsPageView, format_core_channel_label};
use crate::components::form::{
    setting_input_row, setting_row, settings_select_disabled, warning_banner,
};
use crate::components::{
    BadgeTone, app_tooltip, badge_pill, lucide_icon, spinning_icon, stable_label, surface_card,
};
use crate::i18n::ActiveI18n;
use crate::state::{CoreState, ToastKind, normalized_core_channel};
use crate::theme::{QzyriumPalette, mix_hsla, mono_font};
use gpui::{
    App, Context, Div, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement,
    Styled, div, prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use serde_json::json;

impl SettingsPageView {
    pub(super) fn render_mihomo_core_source_card(
        &self,
        p: &QzyriumPalette,
        window_active: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = p.clone();
        let s = self.state.read(cx);
        let channel = normalized_core_channel(&s.settings);
        let core_running = s.core_status == CoreState::Running;
        let core_ver_raw = s.core_version.clone();
        let core_type = match channel.as_str() {
            "prizrak" => "prizrak",
            "custom" => "custom",
            "local" => "local",
            _ => "mihomo",
        };
        let core_variants: &[(&'static str, &'static str)] = match core_type {
            "mihomo" => &[
                ("stable", "coreVariantStable"),
                ("alpha", "coreVariantAlpha"),
            ],
            _ => &[],
        };
        let active_variant = if core_type == "mihomo" && channel == "alpha" {
            "alpha"
        } else {
            "stable"
        };
        let core_info = s.core_update_info.clone();
        let checking = s.core_checking;
        let installing = s.core_installing;
        let core_actions_busy = s.busy || installing;

        let update_available = core_info.filter(|info| {
            channel != "local"
                && info.channel.eq_ignore_ascii_case(&channel)
                && info.update_available
                && info.download_url.is_some()
        });

        // CoreVersionSection Card
        surface_card(&p, 16.0, 10.0).child(self.render_core_source_header(
            &p,
            &channel,
            checking,
            core_actions_busy,
            window_active,
            cx,
        ))
            // Setting rows for Core Type + Variant (aligned with all other settings rows)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .border_t_1()
                    .border_color(p.border.opacity(0.5))
                    .pt(px(4.0))
                    .when(core_actions_busy, |d| d.opacity(0.6))
                    .child({
                        let st_type = self.state.clone();
                        let cur_type = core_type.to_string();
                        setting_row(
                            &p,
                            cx.t("networksettings", "coreTypeTitle"),
                            String::new(),
                            settings_select_disabled(
                                "set-core-type",
                                cur_type.clone(),
                                vec![
                                    ("mihomo", cx.t("networksettings", "coreTypeMihomo")),
                                    ("prizrak", cx.t("networksettings", "coreTypePrizrak")),
                                    ("custom", cx.t("networksettings", "coreTypeCustom")),
                                    ("local", cx.t("networksettings", "coreTypeLocal")),
                                ],
                                core_actions_busy,
                                move |val, cx| {
                                    if core_actions_busy || val == cur_type {
                                        return;
                                    }
                                    let target_ch = match val {
                                        "mihomo" => "stable",
                                        other => other,
                                    };
                                    st_type.update(cx, |s, cx| {
                                        s.switch_core_channel(target_ch.to_string(), cx);
                                    });
                                },
                            ),
                        )
                    })
                    .when(!core_variants.is_empty(), |col| {
                        let st_var = self.state.clone();
                        let items: Vec<(&'static str, String)> = core_variants
                            .iter()
                            .map(|(val, key)| (*val, cx.t("networksettings", key)))
                            .collect();
                        col.child(setting_row(
                            &p,
                            cx.t("networksettings", "coreVariantTitle"),
                            String::new(),
                            settings_select_disabled(
                                "set-core-variant",
                                active_variant.to_string(),
                                items,
                                core_actions_busy,
                                move |val, cx| {
                                    if core_actions_busy {
                                        return;
                                    }
                                    st_var.update(cx, |s, cx| {
                                        s.switch_core_channel(val.to_string(), cx);
                                    });
                                },
                            ),
                        ))
                    })
                    .when(channel == "custom", |col| {
                        col.child(setting_input_row(
                            &p,
                            cx.t("networksettings", "coreCustomRepo"),
                            String::new(),
                            &self.core_custom_repo_input,
                            260.0,
                        ))
                        .child(setting_input_row(
                            &p,
                            cx.t("networksettings", "coreCustomAssetPrefix"),
                            String::new(),
                            &self.core_custom_prefix_input,
                            260.0,
                        ))
                        .child(setting_input_row(
                            &p,
                            cx.t("networksettings", "coreCustomTag"),
                            String::new(),
                            &self.core_custom_tag_input,
                            260.0,
                        ))
                    }),
            )
            // Highlighted warning callout when core binary is missing, or crisp version info box when installed
            .child(self.render_core_version_banner(&p, &core_ver_raw, core_running, cx))
            // Highlighted update-available banner (matching Electron CoreVersionSection)
            .when_some(update_available, |card, info| {
                card.child(self.render_core_update_banner(
                    &p,
                    info.latest_version.unwrap_or_default(),
                    installing,
                    core_actions_busy,
                    cx,
                ))
            })
    }

    fn render_core_source_header(
        &self,
        p: &QzyriumPalette,
        channel: &str,
        checking: bool,
        core_actions_busy: bool,
        window_active: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let p = p.clone();
        let core_badge_label = format_core_channel_label(channel, cx);
        let is_alpha = channel == "alpha";
        let st_imp_bin = self.state.clone();

        // Header row: title + badge + subtitle on left, action buttons on right
        div()
            .flex()
            .flex_wrap()
            .items_start()
            .justify_between()
            .gap(px(10.0))
            .child(
                div()
                    .flex_1()
                    .min_w(px(220.0))
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(p.foreground)
                                    .child(cx.t("networksettings", "coreChannelTitle")),
                            )
                            .child({
                                let tone = if is_alpha {
                                    BadgeTone::Custom(mix_hsla(p.warning, 0.16, p.card), p.warning)
                                } else {
                                    BadgeTone::Primary
                                };
                                badge_pill(&p, core_badge_label, tone, false)
                                    .px(px(7.0))
                                    .py(px(1.5))
                                    .rounded(px(5.0))
                                    .border_1()
                                    .border_color(if is_alpha {
                                        p.warning.opacity(0.38)
                                    } else {
                                        p.primary.opacity(0.32)
                                    })
                                    .text_size(px(10.5))
                                    .font_semibold()
                            }),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(p.muted_foreground)
                            .child(cx.t("networksettings", "coreChannelExplanation")),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.0))
                    .when(channel != "local", |row| {
                        let check_disabled = checking || core_actions_busy;
                        row.child(
                            div()
                                .id("core-check-upd")
                                .flex_shrink_0()
                                .whitespace_nowrap()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(spinning_icon(
                                    "core-update-spin",
                                    "refresh-cw",
                                    checking,
                                    px(14.0),
                                    p.muted_foreground,
                                    window_active,
                                ))
                                .px(px(11.0))
                                .py(px(6.0))
                                .rounded(px(7.0))
                                .bg(p.muted)
                                .border_1()
                                .border_color(p.border)
                                .text_xs()
                                .text_color(p.foreground)
                                .when(check_disabled, |d| d.opacity(0.6))
                                .when(!check_disabled, |d| {
                                    d.cursor_pointer().hover(move |s| s.bg(p.border))
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if check_disabled {
                                        return;
                                    }
                                    let repo = this
                                        .core_custom_repo_input
                                        .read(cx)
                                        .value()
                                        .trim()
                                        .to_string();
                                    let prefix = this
                                        .core_custom_prefix_input
                                        .read(cx)
                                        .value()
                                        .trim()
                                        .to_string();
                                    let tag = this
                                        .core_custom_tag_input
                                        .read(cx)
                                        .value()
                                        .trim()
                                        .to_string();
                                    this.state.update(cx, |s, cx| {
                                        let active_ch = normalized_core_channel(&s.settings);
                                        if active_ch == "custom" {
                                            if let Err(err) =
                                                qzyrium_core::updater::resolve_core_source(
                                                    "custom",
                                                    Some(&repo),
                                                    Some(&prefix),
                                                    Some(&tag),
                                                )
                                            {
                                                s.push_toast(
                                                    err.to_string(),
                                                    ToastKind::Error,
                                                    cx,
                                                );
                                                return;
                                            }
                                            s.invalidate_core_update_check();
                                            s.save_settings_patch_then(
                                                json!({
                                                    "kernel": {
                                                        "coreCustomRepo": repo,
                                                        "coreCustomAssetPrefix": prefix,
                                                        "coreCustomTag": tag,
                                                    }
                                                }),
                                                cx,
                                                |saved, s, cx| {
                                                    if saved {
                                                        s.check_for_core_updates(cx);
                                                    }
                                                },
                                            );
                                        } else {
                                            s.check_for_core_updates(cx);
                                        }
                                    });
                                }))
                                .child(stable_label(
                                    if checking {
                                        cx.t("networksettings", "checkingForCoreUpdates")
                                    } else {
                                        cx.t("networksettings", "checkForCoreUpdates")
                                    },
                                    [
                                        cx.t("networksettings", "checkForCoreUpdates"),
                                        cx.t("networksettings", "checkingForCoreUpdates"),
                                    ],
                                )),
                        )
                    })
                    .child(
                        div()
                            .id("core-import-local")
                            .flex_shrink_0()
                            .whitespace_nowrap()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .px(px(11.0))
                            .py(px(6.0))
                            .rounded(px(7.0))
                            .bg(p.muted)
                            .border_1()
                            .border_color(p.border)
                            .text_xs()
                            .text_color(p.foreground)
                            .when(core_actions_busy, |d| d.opacity(0.6))
                            .when(!core_actions_busy, |d| {
                                d.cursor_pointer().hover(move |s| s.bg(p.border))
                            })
                            .on_click(move |_, _, cx| {
                                if !core_actions_busy {
                                    st_imp_bin
                                        .update(cx, |s, cx| s.import_local_core_binary(cx));
                                }
                            })
                            .child(lucide_icon("upload", px(13.0), p.muted_foreground))
                            .child(cx.t("networksettings", "importLocalCoreBinary")),
                    ),
            )
    }

    fn render_core_version_banner(
        &self,
        p: &QzyriumPalette,
        core_ver_raw: &str,
        core_running: bool,
        cx: &App,
    ) -> gpui::AnyElement {
        if core_ver_raw == "not installed" {
            let msg = if core_running {
                cx.t("networksettings", "coreChannelNotInstalledRunning")
            } else {
                cx.t("networksettings", "coreChannelNotInstalled")
            };
            return warning_banner(p, msg).into_any_element();
        }
        let display_ver = if core_ver_raw.is_empty() {
            cx.t("profiles", "notProvided")
        } else {
            core_ver_raw.to_string()
        };
        let ver_tip = display_ver.clone();
        div()
            .id("core-ver-label")
            .px(px(12.0))
            .py(px(8.0))
            .rounded(px(8.0))
            .bg(p.background.opacity(0.55))
            .border_1()
            .border_color(p.border.opacity(0.6))
            .flex()
            .items_center()
            .gap(px(8.0))
            .tooltip(app_tooltip(ver_tip))
            .child(lucide_icon("circle-check", px(14.0), p.success))
            .child(
                div()
                    .text_xs()
                    .text_color(p.muted_foreground)
                    .flex_shrink_0()
                    .child(format!(
                        "{}:",
                        cx.t("networksettings", "installedCoreVersion")
                    )),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .text_xs()
                    .font_family(mono_font(cx))
                    .font_medium()
                    .text_color(p.foreground)
                    .truncate()
                    .child(display_ver),
            )
            .into_any_element()
    }

    fn render_core_update_banner(
        &self,
        p: &QzyriumPalette,
        latest_version: String,
        installing: bool,
        core_actions_busy: bool,
        cx: &App,
    ) -> Div {
        let p = p.clone();
        let st_inst = self.state.clone();
        div()
            .px(px(12.0))
            .py(px(9.0))
            .rounded(px(8.0))
            .bg(mix_hsla(p.primary, 0.12, p.card))
            .border_1()
            .border_color(p.primary.opacity(0.38))
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .child(
                div()
                    .flex_1()
                    .min_w(px(180.0))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(lucide_icon("download", px(15.0), p.primary))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(1.0))
                            .child(
                                div()
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(p.foreground)
                                    .child(cx.t("networksettings", "coreUpdateAvailable")),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(mono_font(cx))
                                    .text_color(p.muted_foreground)
                                    .child(latest_version),
                            ),
                    ),
            )
            .child(
                div()
                    .id("core-install-upd")
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .px(px(12.0))
                    .py(px(6.0))
                    .rounded(px(7.0))
                    .bg(p.primary)
                    .text_xs()
                    .font_medium()
                    .whitespace_nowrap()
                    .text_color(p.primary_foreground)
                    .when(core_actions_busy, |d| d.opacity(0.65))
                    .when(!core_actions_busy, |d| {
                        d.cursor_pointer()
                            .hover(move |st| st.bg(p.primary.opacity(0.9)))
                    })
                    .on_click(move |_, _, cx| {
                        if !core_actions_busy {
                            st_inst.update(cx, |s, cx| s.install_core_update(cx));
                        }
                    })
                    .child(lucide_icon("download", px(13.0), p.primary_foreground))
                    .child(if installing {
                        cx.t("networksettings", "downloadingCoreBinary")
                    } else {
                        cx.t("networksettings", "downloadAndInstallCore")
                    }),
            )
    }

    pub(super) fn render_mihomo_effective_card(
        &self,
        p: &QzyriumPalette,
        cx: &App,
    ) -> impl IntoElement {
        let eff = self.state.read(cx).effective_core.clone();
        let st_prev = self.state.clone();
        let fmt_source = |src: &str, cx: &App| match src {
            "profile" => cx.t("networksettings", "valueFromProfile"),
            "override" => cx.t("networksettings", "valueOverride"),
            _ => cx.t("networksettings", "valueFallback"),
        };
        let mp_src_lbl = fmt_source(&eff.mixed_port_source, cx);
        let ll_src_lbl = fmt_source(&eff.log_level_source, cx);

        // EffectiveCoreSummary + ConfigPreviewDialog Trigger
        surface_card(p, 16.0, 12.0)
            .flex_row()
            .flex_wrap()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex_1()
                    .min_w(px(240.0))
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .text_color(p.foreground)
                            .child(cx.t("networksettings", "effectiveCoreTitle")),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_x(px(8.0))
                            .gap_y(px(2.0))
                            .text_xs()
                            .font_family(mono_font(cx))
                            .text_color(p.muted_foreground)
                            .child(div().whitespace_nowrap().child(format!(
                                "mixed-port: {} ({})",
                                eff.mixed_port, mp_src_lbl
                            )))
                            .child(
                                div()
                                    .whitespace_nowrap()
                                    .child(format!(
                                        "· {}: {}",
                                        cx.t("networksettings", "coreControllerLabel"),
                                        eff.controller_port
                                    )),
                            )
                            .child(div().whitespace_nowrap().child(format!(
                                "· log-level: {} ({})",
                                eff.log_level, ll_src_lbl
                            ))),
                    ),
            )
            .child(
                div()
                    .id("open-config-preview")
                    .flex_shrink_0()
                    .px(px(12.0))
                    .py(px(7.0))
                    .rounded(px(8.0))
                    .bg(p.primary.opacity(0.15))
                    .text_xs()
                    .font_medium()
                    .whitespace_nowrap()
                    .text_color(p.primary)
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        st_prev.update(cx, |s, cx| s.open_config_preview(cx))
                    })
                    .child(cx.t("networksettings", "configPreviewTitle")),
            )
    }
}
