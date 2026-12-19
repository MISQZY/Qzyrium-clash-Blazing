use super::{SettingsPageView, persist_capture_settings, subpage_footer_bar, subpage_header_with_reset};
use crate::components::form::{
    accent_chip, setting_input_row, setting_row, settings_input, settings_select, toggle_pill,
    warning_banner,
};
use crate::components::{app_tooltip, lucide_icon, page_spacing, spinning_icon};
use crate::i18n::ActiveI18n;
use crate::state::{CoreState, NavTab, ToastKind};
use crate::theme::{ActiveQzyriumPalette, mix_hsla};
use gpui::{
    App, Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use gpui_component::scroll::ScrollableElement as _;
use serde_json::{Value, json};

impl SettingsPageView {
    pub(super) fn render_mihomo_subpage(&mut self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let appearance = window.appearance();
        let s = self.state.read(cx);
        let channel = s.settings["kernel"]["channel"]
            .as_str()
            .unwrap_or("stable")
            .trim()
            .to_ascii_lowercase();
        let log_level = s.settings["kernel"]["logLevel"].as_str().unwrap_or("info").to_string();
        let allow_lan = s.settings["kernel"]["allowLan"].as_bool().unwrap_or(false);
        let ipv6 = s.settings["kernel"]["ipv6"].as_bool().unwrap_or(false);
        let inherit_mp = s.settings["kernel"]["inheritMixedPort"].as_bool().unwrap_or(false);
        let inherit_ll = s.settings["kernel"]["inheritLogLevel"].as_bool().unwrap_or(false);
        let mirror_rp = s.settings["kernel"]["mirrorRuleProviders"].as_bool().unwrap_or(false);
        let geo_auto_upd = s.settings["kernel"]["geoAutoUpdate"].as_bool().unwrap_or(true);
        let kopts = s.settings["kernel"]["options"].clone();
        let k_unified_delay = kopts["unified-delay"].as_bool().unwrap_or(false);
        let k_tcp_conc = kopts["tcp-concurrent"].as_bool().unwrap_or(false);
        let k_find_proc = kopts["find-process-mode"].as_str().unwrap_or("strict").to_string();
        let adv_core_open = self.expanded_groups.contains("adv_core");
        let core_running = s.core_status == CoreState::Running;
        let core_ver_raw = s.core_version.clone();
        let core_not_installed = core_ver_raw == "not installed";
        let core_not_installed_msg = if core_running {
            cx.t("networksettings", "coreChannelNotInstalledRunning")
        } else {
            cx.t("networksettings", "coreChannelNotInstalled")
        };
        let core_type = match channel.as_str() {
            "prizrak" => "prizrak",
            "custom" => "custom",
            "local" => "local",
            _ => "mihomo",
        };
        let core_variants: &[(&'static str, &'static str)] = match core_type {
            "mihomo" => &[("stable", "coreVariantStable"), ("alpha", "coreVariantAlpha")],
            _ => &[],
        };
        let active_variant = if core_type == "mihomo" && channel == "alpha" {
            "alpha"
        } else {
            "stable"
        };
        let core_badge_label = match channel.as_str() {
            "alpha" => format!(
                "{} · {}",
                cx.t("networksettings", "coreTypeMihomo"),
                cx.t("networksettings", "coreVariantAlpha")
            ),
            "prizrak" => cx.t("networksettings", "coreTypePrizrak"),
            "custom" => cx.t("networksettings", "coreTypeCustom"),
            "local" => cx.t("networksettings", "coreTypeLocal"),
            _ => format!(
                "{} · {}",
                cx.t("networksettings", "coreTypeMihomo"),
                cx.t("networksettings", "coreVariantStable")
            ),
        };
        let is_alpha = channel == "alpha";
        let core_info = s.core_update_info.clone();
        let checking = s.core_checking;
        let installing = s.core_installing;
        let busy = s.busy;
        let core_actions_busy = busy || installing;
        let eff = s.effective_core.clone();
        let saved_k = s.settings["kernel"].clone();
        let mihomo_dirty = {
            let opt_str = |k: &str| kopts[k].as_str().unwrap_or("");
            let opt_u64_s = |k: &str| kopts[k].as_u64().map(|v| v.to_string()).unwrap_or_default();
            self.mixed_port_input.read(cx).value().trim()
                != saved_k["mixedPort"].as_u64().unwrap_or(7895).to_string()
                || self.ctrl_port_input.read(cx).value().trim()
                    != saved_k["controllerPort"].as_u64().unwrap_or(9095).to_string()
                || self.ctrl_secret_input.read(cx).value().as_str()
                    != saved_k["controllerSecret"].as_str().unwrap_or("")
                || self.mirror_input.read(cx).value().trim()
                    != saved_k["coreDownloadMirror"].as_str().unwrap_or("")
                || self.sub_timeout_input.read(cx).value().trim()
                    != saved_k["subscriptionTimeoutSeconds"].as_u64().unwrap_or(60).to_string()
                || (channel == "custom"
                    && (self.core_custom_repo_input.read(cx).value().trim()
                        != saved_k["coreCustomRepo"].as_str().unwrap_or("")
                        || self.core_custom_prefix_input.read(cx).value().trim()
                            != saved_k["coreCustomAssetPrefix"].as_str().unwrap_or("")
                        || self.core_custom_tag_input.read(cx).value().trim()
                            != saved_k["coreCustomTag"].as_str().unwrap_or("")))
                || self.core_iface_input.read(cx).value().trim() != opt_str("interface-name")
                || self.core_fp_input.read(cx).value().trim() != opt_str("global-client-fingerprint")
                || self.core_bind_addr_input.read(cx).value().trim() != opt_str("bind-address")
                || self.core_http_port_input.read(cx).value().trim() != opt_u64_s("port")
                || self.core_socks_port_input.read(cx).value().trim() != opt_u64_s("socks-port")
                || self.core_ka_idle_input.read(cx).value().trim() != opt_u64_s("keep-alive-idle")
                || self.core_ka_interval_input.read(cx).value().trim() != opt_u64_s("keep-alive-interval")
        };

        let st_back = self.state.clone();
        let st_inst = self.state.clone();
        let st_imp_bin = self.state.clone();
        let st_prev = self.state.clone();
        let st_lan = self.state.clone();
        let st_v6 = self.state.clone();
        let st_imp = self.state.clone();
        let st_ill = self.state.clone();
        let st_mrp = self.state.clone();
        let st_gau = self.state.clone();
        let st_ud = self.state.clone();
        let st_tc = self.state.clone();
        let st_fp = self.state.clone();
        let kopts_ud = kopts.clone();
        let kopts_tc = kopts.clone();
        let kopts_fp = kopts.clone();

        let (pad, _gap) = page_spacing(window);
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("mihomo-sub-scroll")
                    .flex_1()
                    .min_h(px(0.0))
                    .p(pad)
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .when_some(crate::components::page_content_max_width(window), |el, mw| {
                        el.w_full().max_w(mw).mx_auto()
                    })
                    .overflow_y_scrollbar()
            .child(subpage_header_with_reset(
                &p,
                cx.t("networksettings", "mihomoCore"),
                "core-reset-btn",
                cx.t("networksettings", "resetSection"),
                cx.listener(move |this, _, _, cx| {
                    // Only reset Mihomo subpage fields — never wipe TUN, DNS, Sniffer, Resources, mode, or channel!
                    let def_k = qzyrium_core::settings::default_app_config_json()["kernel"].clone();
                    let scoped = json!({
                        "kernel": {
                            "mixedPort": def_k["mixedPort"],
                            "controllerPort": def_k["controllerPort"],
                            "controllerSecret": def_k["controllerSecret"],
                            "logLevel": def_k["logLevel"],
                            "allowLan": def_k["allowLan"],
                            "ipv6": def_k["ipv6"],
                            "inheritMixedPort": def_k["inheritMixedPort"],
                            "inheritLogLevel": def_k["inheritLogLevel"],
                            "mirrorRuleProviders": def_k["mirrorRuleProviders"],
                            "geoAutoUpdate": def_k["geoAutoUpdate"],
                            "coreDownloadMirror": def_k["coreDownloadMirror"],
                            "coreCustomRepo": def_k["coreCustomRepo"],
                            "coreCustomAssetPrefix": def_k["coreCustomAssetPrefix"],
                            "coreCustomTag": def_k["coreCustomTag"],
                            "subscriptionTimeoutSeconds": def_k["subscriptionTimeoutSeconds"],
                            "options": def_k["options"],
                        }
                    });
                    this.reset_settings_section(scoped, appearance, cx, |s, cx| {
                        s.core_update_info = None;
                        s.core_checking = false;
                        s.core_check_gen = s.core_check_gen.wrapping_add(1);
                        s.reload_core_if_running(cx);
                    });
                }),
                cx.t("networksettings", "backToSettings"),
                move |cx| {
                    st_back.update(cx, |s, cx| s.set_tab(NavTab::Settings, cx));
                },
            ))
            // CoreVersionSection Card
            .child(
                div()
                    .flex_shrink_0()
                    .p(px(16.0))
                    .rounded(px(12.0))
                    .bg(p.card)
                    .border_1()
                    .border_color(p.border)
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    // Header row: title + badge + subtitle on left, action buttons on right
                    .child(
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
                                            .child(
                                                div()
                                                    .flex_shrink_0()
                                                    .px(px(7.0))
                                                    .py(px(1.5))
                                                    .rounded(px(5.0))
                                                    .bg(if is_alpha {
                                                        mix_hsla(p.warning, 0.16, p.card)
                                                    } else {
                                                        p.primary.opacity(0.14)
                                                    })
                                                    .border_1()
                                                    .border_color(if is_alpha {
                                                        p.warning.opacity(0.38)
                                                    } else {
                                                        p.primary.opacity(0.32)
                                                    })
                                                    .text_size(px(10.5))
                                                    .font_semibold()
                                                    .text_color(if is_alpha { p.warning } else { p.primary })
                                                    .child(core_badge_label),
                                            ),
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
                                                .when(!check_disabled, |d| d.cursor_pointer().hover(move |s| s.bg(p.border)))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    if check_disabled {
                                                        return;
                                                    }
                                                    let repo = this.core_custom_repo_input.read(cx).value().trim().to_string();
                                                    let prefix = this.core_custom_prefix_input.read(cx).value().trim().to_string();
                                                    let tag = this.core_custom_tag_input.read(cx).value().trim().to_string();
                                                    this.state.update(cx, |s, cx| {
                                                        let active_ch = s.settings["kernel"]["channel"]
                                                            .as_str()
                                                            .unwrap_or("stable")
                                                            .trim()
                                                            .to_ascii_lowercase();
                                                        if active_ch == "custom" {
                                                            if let Err(err) = qzyrium_core::updater::resolve_core_source(
                                                                "custom",
                                                                Some(&repo),
                                                                Some(&prefix),
                                                                Some(&tag),
                                                            ) {
                                                                s.push_toast(err.to_string(), ToastKind::Error, cx);
                                                                return;
                                                            }
                                                            s.core_update_info = None;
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
                                                .child(if checking {
                                                    cx.t("networksettings", "checkingForCoreUpdates")
                                                } else {
                                                    cx.t("networksettings", "checkForCoreUpdates")
                                                }),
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
                                            .when(!core_actions_busy, |d| d.cursor_pointer().hover(move |s| s.bg(p.border)))
                                            .on_click(move |_, _, cx| {
                                                if !core_actions_busy {
                                                    st_imp_bin.update(cx, |s, cx| s.import_local_core_binary(cx));
                                                }
                                            })
                                            .child(lucide_icon("upload", px(13.0), p.muted_foreground))
                                            .child(cx.t("networksettings", "importLocalCoreBinary")),
                                    ),
                            ),
                    )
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
                                    settings_select(
                                        "set-core-type",
                                        cur_type.clone(),
                                        vec![
                                            ("mihomo", cx.t("networksettings", "coreTypeMihomo")),
                                            ("prizrak", cx.t("networksettings", "coreTypePrizrak")),
                                            ("custom", cx.t("networksettings", "coreTypeCustom")),
                                            ("local", cx.t("networksettings", "coreTypeLocal")),
                                        ],
                                        move |val, cx| {
                                            if val == cur_type {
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
                                    settings_select(
                                        "set-core-variant",
                                        active_variant.to_string(),
                                        items,
                                        move |val, cx| {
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
                    .when(core_not_installed, |card| {
                        card.child(warning_banner(&p, core_not_installed_msg.clone()))
                    })
                    .when(!core_not_installed, |card| {
                        let display_ver = if core_ver_raw.is_empty() {
                            cx.t("profiles", "notProvided")
                        } else {
                            core_ver_raw.clone()
                        };
                        let ver_tip = display_ver.clone();
                        card.child(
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
                                        .child(format!("{}:", cx.t("networksettings", "installedCoreVersion"))),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .text_xs()
                                        .font_family("Consolas")
                                        .font_medium()
                                        .text_color(p.foreground)
                                        .truncate()
                                        .child(display_ver),
                                ),
                        )
                    })
                    // Highlighted update-available banner (matching Electron CoreVersionSection)
                    .when_some(
                        core_info.filter(|info| {
                            channel != "local"
                                && info.channel.eq_ignore_ascii_case(&channel)
                                && info.update_available
                                && info.download_url.is_some()
                        }),
                        |card, info| {
                            card.child(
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
                                                            .font_family("Consolas")
                                                            .text_color(p.muted_foreground)
                                                            .child(info.latest_version.clone().unwrap_or_default()),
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
                                            .when(!core_actions_busy, |d| d.cursor_pointer().hover(move |st| st.bg(p.primary.opacity(0.9))))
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
                                    ),
                            )
                        },
                    ),
            )
            // EffectiveCoreSummary + ConfigPreviewDialog Trigger
            .child({
                let fmt_source = |src: &str, cx: &App| match src {
                    "profile" => cx.t("networksettings", "valueFromProfile"),
                    "override" => cx.t("networksettings", "valueOverride"),
                    _ => cx.t("networksettings", "valueFallback"),
                };
                let mp_src_lbl = fmt_source(&eff.mixed_port_source, cx);
                let ll_src_lbl = fmt_source(&eff.log_level_source, cx);
                div()
                    .flex_shrink_0()
                    .p(px(16.0))
                    .rounded(px(12.0))
                    .bg(p.card)
                    .border_1()
                    .border_color(p.border)
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(240.0))
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(div().text_sm().font_semibold().text_color(p.foreground).child(cx.t("networksettings", "effectiveCoreTitle")))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_x(px(8.0))
                                    .gap_y(px(2.0))
                                    .text_xs()
                                    .font_family("Consolas")
                                    .text_color(p.muted_foreground)
                                    .child(div().whitespace_nowrap().child(format!(
                                        "mixed-port: {} ({})",
                                        eff.mixed_port, mp_src_lbl
                                    )))
                                    .child(div().whitespace_nowrap().child(format!(
                                        "· controller: {}",
                                        eff.controller_port
                                    )))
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
                            .on_click(move |_, _, cx| st_prev.update(cx, |s, cx| s.open_config_preview(cx)))
                            .child(cx.t("networksettings", "configPreviewTitle")),
                    )
            })
            // Core Ports, Secret, Log Level, Mirrors
            .child(
                div()
                    .flex_shrink_0()
                    .p(px(18.0))
                    .rounded(px(12.0))
                    .bg(p.card)
                    .border_1()
                    .border_color(p.border)
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(
                        div()
                            .when(inherit_mp, |el| el.opacity(0.5))
                            .child(setting_input_row(
                                &p,
                                cx.t("networksettings", "mixedPortHTTPSOCKS5"),
                                String::new(),
                                &self.mixed_port_input,
                                220.0,
                            )),
                    )
                    .child(setting_input_row(
                        &p,
                        cx.t("networksettings", "controllerPort"),
                        String::new(),
                        &self.ctrl_port_input,
                        220.0,
                    ))
                    .child(setting_row(
                        &p,
                        cx.t("networksettings", "controllerSecret"),
                        String::new(),
                        div()
                            .w(px(260.0))
                            .max_w_full()
                            .child(settings_input(&self.ctrl_secret_input).mask_toggle()),
                    ))
                    .child(setting_row(
                        &p,
                        cx.t("networksettings", "logLevel"),
                        cx.t("networksettings", "controlsTheVerbosityOfTheCoreLogStream"),
                        div().when(inherit_ll, |el| el.opacity(0.5)).child({
                            let st_l = self.state.clone();
                            settings_select(
                                "set-log-level",
                                log_level.clone(),
                                vec![
                                    ("debug", cx.t("common", "debug")),
                                    ("info", cx.t("common", "info")),
                                    ("warning", cx.t("common", "warning")),
                                    ("error", cx.t("common", "error")),
                                    ("silent", cx.t("common", "silent")),
                                ],
                                move |val, cx| {
                                    if !inherit_ll {
                                        st_l.update(cx, |s, cx| persist_capture_settings(s, json!({ "kernel": { "logLevel": val } }), cx));
                                    }
                                },
                            )
                        }),
                    ))
                    .child(setting_row(&p, cx.t("networksettings", "allowLANAccess"), cx.t("networksettings", "letOtherDevicesConnectToTheLocalProxy"), toggle_pill(&p, "k-lan", allow_lan, move |cx| {
                        st_lan.update(cx, |s, cx| persist_capture_settings(s, json!({ "kernel": { "allowLan": !allow_lan } }), cx));
                    })))
                    .child(setting_row(&p, "IPv6".into(), cx.t("profileconfig", "dnsIpv6"), toggle_pill(&p, "k-v6", ipv6, move |cx| {
                        st_v6.update(cx, |s, cx| persist_capture_settings(s, json!({ "kernel": { "ipv6": !ipv6 } }), cx));
                    })))
                    .child(setting_row(&p, cx.t("networksettings", "inheritProfile") + " (mixed-port)", "".into(), toggle_pill(&p, "k-imp", inherit_mp, move |cx| {
                        st_imp.update(cx, |s, cx| persist_capture_settings(s, json!({ "kernel": { "inheritMixedPort": !inherit_mp } }), cx));
                    })))
                    .child(setting_row(&p, cx.t("networksettings", "inheritProfile") + " (log-level)", "".into(), toggle_pill(&p, "k-ill", inherit_ll, move |cx| {
                        st_ill.update(cx, |s, cx| persist_capture_settings(s, json!({ "kernel": { "inheritLogLevel": !inherit_ll } }), cx));
                    })))
                    .child(setting_row(&p, cx.t("networksettings", "mirrorRuleProviders"), cx.t("networksettings", "mirrorRuleProvidersDescription"), toggle_pill(&p, "k-mrp", mirror_rp, move |cx| {
                        st_mrp.update(cx, |s, cx| persist_capture_settings(s, json!({ "kernel": { "mirrorRuleProviders": !mirror_rp } }), cx));
                    })))
                    .child(setting_row(&p, cx.t("networksettings", "geoAutoUpdate"), cx.t("networksettings", "geoAutoUpdateDescription"), toggle_pill(&p, "k-gau", geo_auto_upd, move |cx| {
                        st_gau.update(cx, |s, cx| persist_capture_settings(s, json!({ "kernel": { "geoAutoUpdate": !geo_auto_upd } }), cx));
                    })))
                    .child(setting_input_row(
                        &p,
                        cx.t("networksettings", "coreDownloadMirror"),
                        cx.t("networksettings", "coreDownloadMirrorDescription"),
                        &self.mirror_input,
                        260.0,
                    ))
                    // Mirror preset chips
                    .child({
                        let cur_mirror = self.mirror_input.read(cx).value().trim().to_string();
                        div()
                            .flex()
                            .flex_wrap()
                            .justify_end()
                            .gap(px(6.0))
                            .children([
                                ("direct", cx.t("networksettings", "coreMirrorDirect"), ""),
                                ("ghfast", "ghfast.top".to_string(), "https://ghfast.top"),
                                ("ghproxy", "ghproxy.net".to_string(), "https://ghproxy.net"),
                            ].into_iter().map(|(id, label, url)| {
                                let url_s = url.to_string();
                                accent_chip(
                                    &p,
                                    SharedString::from(format!("mirror-pre-{}", id)),
                                    label,
                                    cur_mirror == url,
                                    cx.listener(move |this, _, window, cx| {
                                        this.mirror_input.update(cx, |i, cx| i.set_value(url_s.clone(), window, cx));
                                        cx.notify();
                                    }),
                                )
                                .px(px(8.0))
                                .py(px(3.0))
                                .rounded(px(5.0))
                                .text_size(px(11.0))
                            }))
                    })
                    .child(setting_input_row(
                        &p,
                        cx.t("networksettings", "subscriptionTimeout"),
                        cx.t("networksettings", "subscriptionTimeoutDescription"),
                        &self.sub_timeout_input,
                        220.0,
                    ))
                    // Collapsible Advanced Core (kernel.options)
                    .child(
                        div()
                            .rounded(px(8.0))
                            .border_1()
                            .border_color(p.border.opacity(0.7))
                            .bg(p.muted.opacity(0.2))
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .id("toggle-adv-core")
                                    .px(px(12.0))
                                    .py(px(10.0))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if !this.expanded_groups.remove("adv_core") {
                                            this.expanded_groups.insert("adv_core");
                                        }
                                        cx.notify();
                                    }))
                                    .child(div().text_xs().font_semibold().text_color(p.foreground).child(cx.t("networksettings", "advancedCore")))
                                    .child(lucide_icon(if adv_core_open { "chevron-down" } else { "chevron-right" }, px(14.0), p.muted_foreground)),
                            )
                            .when(adv_core_open, |box_el| {
                                box_el.child(
                                    div()
                                        .px(px(12.0))
                                        .pb(px(12.0))
                                        .flex()
                                        .flex_col()
                                        .gap(px(10.0))
                                        .child(setting_row(&p, cx.t("networksettings", "coreUnifiedDelay"), String::new(), toggle_pill(&p, "kopt-ud", k_unified_delay, move |cx| {
                                            let mut opts = kopts_ud.as_object().cloned().unwrap_or_default();
                                            opts.insert("unified-delay".into(), json!(!k_unified_delay));
                                            st_ud.update(cx, |s, cx| persist_capture_settings(s, json!({ "kernel": { "options": opts } }), cx));
                                        })))
                                        .child(setting_row(&p, cx.t("networksettings", "coreTcpConcurrent"), String::new(), toggle_pill(&p, "kopt-tc", k_tcp_conc, move |cx| {
                                            let mut opts = kopts_tc.as_object().cloned().unwrap_or_default();
                                            opts.insert("tcp-concurrent".into(), json!(!k_tcp_conc));
                                            st_tc.update(cx, |s, cx| persist_capture_settings(s, json!({ "kernel": { "options": opts } }), cx));
                                        })))
                                        .child(setting_row(
                                            &p,
                                            cx.t("networksettings", "coreFindProcessMode"),
                                            String::new(),
                                            settings_select(
                                                "kopt-fp",
                                                k_find_proc.clone(),
                                                vec![
                                                    ("strict", cx.t("networksettings", "optionStrict")),
                                                    ("always", cx.t("networksettings", "optionAlways")),
                                                    ("off", cx.t("networksettings", "optionOff")),
                                                ],
                                                move |val, cx| {
                                                    let mut opts = kopts_fp.as_object().cloned().unwrap_or_default();
                                                    opts.insert("find-process-mode".into(), json!(val));
                                                    st_fp.update(cx, |s, cx| persist_capture_settings(s, json!({ "kernel": { "options": opts } }), cx));
                                                },
                                            ),
                                        ))
                                        .child(setting_input_row(&p, cx.t("networksettings", "coreInterfaceName"), String::new(), &self.core_iface_input, 220.0))
                                        .child(setting_input_row(&p, cx.t("networksettings", "coreClientFingerprint"), String::new(), &self.core_fp_input, 220.0))
                                        .child(setting_input_row(&p, cx.t("networksettings", "coreBindAddress"), String::new(), &self.core_bind_addr_input, 220.0))
                                        .child(setting_input_row(&p, cx.t("networksettings", "coreHttpPort"), String::new(), &self.core_http_port_input, 220.0))
                                        .child(setting_input_row(&p, cx.t("networksettings", "coreSocksPort"), String::new(), &self.core_socks_port_input, 220.0))
                                        .child(setting_input_row(&p, cx.t("networksettings", "coreKeepAliveIdle"), String::new(), &self.core_ka_idle_input, 220.0))
                                        .child(setting_input_row(&p, cx.t("networksettings", "coreKeepAliveInterval"), String::new(), &self.core_ka_interval_input, 220.0)),
                                )
                            }),
                    ),
            )
            )
            // Sticky footer Save/Discard bar — shown only when there are unapplied changes
            .when(mihomo_dirty, |page| {
                page.child(subpage_footer_bar(
                    &p,
                    pad,
                    Some(cx.t("networksettings", "savingCoreSettingsRestartsMihomoExistingSessionsWillReconnect")),
                    "core-discard-btn",
                    cx.t("networksettings", "discard"),
                    cx.listener(|this, _, window, cx| {
                        this.sync_inputs_from_settings(window, cx);
                        cx.notify();
                    }),
                    "core-save-btn",
                    cx.t("networksettings", "saveChanges"),
                    cx.listener(|this, _, _, cx| {
                        let mp_raw = this.mixed_port_input.read(cx).value().trim().to_string();
                        let Some(mp) = mp_raw.parse::<u16>().ok().filter(|&p| p >= 1) else {
                            this.state.update(cx, |s, cx| {
                                s.push_toast(cx.t("networksettings", "mixedPortInvalid"), ToastKind::Error, cx);
                            });
                            return;
                        };
                        let cp_raw = this.ctrl_port_input.read(cx).value().trim().to_string();
                        let Some(cp) = cp_raw.parse::<u16>().ok().filter(|&p| p >= 1) else {
                            this.state.update(cx, |s, cx| {
                                s.push_toast(cx.t("networksettings", "controllerPortInvalid"), ToastKind::Error, cx);
                            });
                            return;
                        };
                        if mp == cp {
                            this.state.update(cx, |s, cx| {
                                s.push_toast(cx.t("networksettings", "mixedAndControllerPortsMustBeDifferent"), ToastKind::Error, cx);
                            });
                            return;
                        }
                        let sec = this.ctrl_secret_input.read(cx).value().to_string();
                        let mir = this.mirror_input.read(cx).value().trim().to_string();
                        let to_raw = this.sub_timeout_input.read(cx).value().trim().to_string();
                        let to = if to_raw.is_empty() {
                            60
                        } else if let Ok(v) = to_raw.parse::<u64>() {
                            v.clamp(5, 300)
                        } else {
                            this.state.update(cx, |s, cx| {
                                s.push_toast(cx.t("networksettings", "subscriptionTimeoutInvalid"), ToastKind::Error, cx);
                            });
                            return;
                        };
                        let mut opts = this.state.read(cx).settings["kernel"]["options"]
                            .as_object()
                            .cloned()
                            .unwrap_or_default();
                        let set_opt_str = |map: &mut serde_json::Map<String, Value>, k: &str, v: String| {
                            if v.is_empty() { map.remove(k); } else { map.insert(k.into(), json!(v)); }
                        };
                        let http_port_raw = this.core_http_port_input.read(cx).value().trim().to_string();
                        if http_port_raw.is_empty() {
                            opts.remove("port");
                        } else if let Ok(p) = http_port_raw.parse::<u16>() {
                            opts.insert("port".into(), json!(p));
                        } else {
                            this.state.update(cx, |s, cx| {
                                s.push_toast(cx.t("networksettings", "httpPortInvalid"), ToastKind::Error, cx);
                            });
                            return;
                        }
                        let socks_port_raw = this.core_socks_port_input.read(cx).value().trim().to_string();
                        if socks_port_raw.is_empty() {
                            opts.remove("socks-port");
                        } else if let Ok(p) = socks_port_raw.parse::<u16>() {
                            opts.insert("socks-port".into(), json!(p));
                        } else {
                            this.state.update(cx, |s, cx| {
                                s.push_toast(cx.t("networksettings", "socksPortInvalid"), ToastKind::Error, cx);
                            });
                            return;
                        }
                        let set_opt_u64 = |map: &mut serde_json::Map<String, Value>, k: &'static str, raw: String| -> Result<(), &'static str> {
                            if raw.is_empty() {
                                map.remove(k);
                                Ok(())
                            } else if let Ok(n) = raw.parse::<u64>() {
                                map.insert(k.into(), json!(n));
                                Ok(())
                            } else {
                                Err(k)
                            }
                        };
                        if let Err(field) = set_opt_u64(&mut opts, "keep-alive-idle", this.core_ka_idle_input.read(cx).value().trim().to_string())
                            .and_then(|_| set_opt_u64(&mut opts, "keep-alive-interval", this.core_ka_interval_input.read(cx).value().trim().to_string()))
                        {
                            this.state.update(cx, |s, cx| {
                                let msg = cx.t_args("networksettings", "invalidNumericOption", &[("field", field)]);
                                s.push_toast(msg, ToastKind::Error, cx);
                            });
                            return;
                        }
                        set_opt_str(&mut opts, "interface-name", this.core_iface_input.read(cx).value().trim().to_string());
                        set_opt_str(&mut opts, "global-client-fingerprint", this.core_fp_input.read(cx).value().trim().to_string());
                        set_opt_str(&mut opts, "bind-address", this.core_bind_addr_input.read(cx).value().trim().to_string());
                        let custom_repo = this.core_custom_repo_input.read(cx).value().trim().to_string();
                        let custom_prefix = this.core_custom_prefix_input.read(cx).value().trim().to_string();
                        let custom_tag = this.core_custom_tag_input.read(cx).value().trim().to_string();
                        this.state.update(cx, |s, cx| {
                            let cur_k = &s.settings["kernel"];
                            let active_ch = cur_k["channel"]
                                .as_str()
                                .unwrap_or("stable")
                                .trim()
                                .to_ascii_lowercase();
                            let runtime_changed = cur_k["mixedPort"].as_u64() != Some(mp as u64)
                                || cur_k["controllerPort"].as_u64() != Some(cp as u64)
                                || cur_k["controllerSecret"].as_str().unwrap_or("") != sec
                                || cur_k["coreDownloadMirror"].as_str().unwrap_or("") != mir
                                || cur_k["subscriptionTimeoutSeconds"].as_u64() != Some(to)
                                || cur_k["options"] != json!(opts);
                            let mut kernel_patch = serde_json::Map::new();
                            kernel_patch.insert("mixedPort".into(), json!(mp));
                            kernel_patch.insert("controllerPort".into(), json!(cp));
                            kernel_patch.insert("controllerSecret".into(), json!(sec));
                            kernel_patch.insert("coreDownloadMirror".into(), json!(mir));
                            kernel_patch.insert("subscriptionTimeoutSeconds".into(), json!(to));
                            kernel_patch.insert("options".into(), json!(opts));
                            let mut source_changed =
                                cur_k["coreDownloadMirror"].as_str().unwrap_or("") != mir;
                            if active_ch == "custom" {
                                if cur_k["coreCustomRepo"].as_str().unwrap_or("") != custom_repo
                                    || cur_k["coreCustomAssetPrefix"].as_str().unwrap_or("") != custom_prefix
                                    || cur_k["coreCustomTag"].as_str().unwrap_or("") != custom_tag
                                {
                                    source_changed = true;
                                }
                                kernel_patch.insert("coreCustomRepo".into(), json!(custom_repo));
                                kernel_patch.insert("coreCustomAssetPrefix".into(), json!(custom_prefix));
                                kernel_patch.insert("coreCustomTag".into(), json!(custom_tag));
                            }
                            let patch = json!({ "kernel": Value::Object(kernel_patch) });
                            s.save_settings_patch_then(patch, cx, move |saved, s, cx| {
                                if !saved {
                                    return;
                                }
                                if source_changed {
                                    s.core_update_info = None;
                                    s.core_checking = false;
                                    s.core_check_gen = s.core_check_gen.wrapping_add(1);
                                }
                                if runtime_changed {
                                    s.reload_core_if_running(cx);
                                }
                                if !runtime_changed || s.core_status != CoreState::Running {
                                    s.push_toast(
                                        cx.t("networksettings", "changesSaved"),
                                        ToastKind::Success,
                                        cx,
                                    );
                                }
                            });
                        });
                    }),
                ))
            })
    }
}
