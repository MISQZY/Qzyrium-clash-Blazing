use super::{SettingsPageView, persist_proxy_settings, subpage_footer_bar, subpage_header_with_reset};
use crate::components::form::{
    join_json_string_list, multiline_field, parse_string_list, setting_input_row, setting_row,
    settings_select, warning_banner,
};
use crate::components::{page_spacing, render_switch_visual};
use crate::i18n::ActiveI18n;
use crate::state::NavTab;
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    Window, div, prelude::FluentBuilder as _, px,
};
use gpui_component::scroll::ScrollableElement as _;
use serde_json::json;

impl SettingsPageView {
    pub(super) fn render_sysproxy_subpage(&mut self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let appearance = window.appearance();
        let s = self.state.read(cx);
        let sp_en = s.sys_proxy_enabled;
        let tun_en = s.tun_enabled;
        let sp_mode = s.settings["sysProxy"]["mode"].as_str().unwrap_or("manual").to_string();
        let mixed_port = s.effective_core.mixed_port;

        let st_back = self.state.clone();
        let st_toggle = self.state.clone();
        let st_mode = self.state.clone();
        let host = s.settings["sysProxy"]["host"].as_str().unwrap_or("127.0.0.1").to_owned();
        let saved_bypass = join_json_string_list(&s.settings["sysProxy"]["bypass"]);
        let saved_pac = s.settings["sysProxy"]["pacScript"].as_str().unwrap_or("").to_owned();
        let sp_dirty = self.sp_host_input.read(cx).value().trim() != host
            || parse_string_list(&self.sp_bypass_input.read(cx).value())
                != parse_string_list(&saved_bypass)
            || self.sp_pac_input.read(cx).value().as_str() != saved_pac;
        let disabled = tun_en || s.busy;

        let (pad, _gap) = page_spacing(window);
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("sp-sub-scroll")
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
                        cx.t("networksettings", "systemProxy"),
                        "sp-reset-btn",
                        cx.t("networksettings", "resetSection"),
                        cx.listener(move |this, _, _, cx| {
                            let was_sp = this.state.read(cx).sys_proxy_enabled;
                            let def_sp = qzyrium_core::settings::default_app_config_json()["sysProxy"].clone();
                            this.reset_settings_section(json!({ "sysProxy": def_sp }), appearance, cx, move |s, cx| {
                                if was_sp && !s.sys_proxy_enabled && s.core_status == crate::state::CoreState::Running {
                                    s.disable_sys_proxy_now(cx);
                                } else {
                                    s.reapply_sys_proxy_if_active(cx);
                                }
                            });
                        }),
                        cx.t("networksettings", "backToSettings"),
                        move |cx| {
                            st_back.update(cx, |s, cx| s.set_tab(NavTab::Settings, cx));
                        },
                    ))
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
                            .gap(px(14.0))
                            .when(tun_en, |card| {
                                card.child(warning_banner(&p, cx.t("networksettings", "sysProxyDisabledDueToTun")))
                            })
                            .child(setting_row(
                                &p,
                                cx.t("networksettings", "systemProxy"),
                                cx.t_args("networksettings", "endpoint", &[("host", &host), ("port", &mixed_port.to_string())]),
                                div().id("sp-en-tog")
                                    .when(disabled, |el| el.opacity(0.5))
                                    .when(!disabled, |el| el.cursor_pointer().on_click(move |_, _, cx| {
                                        st_toggle.update(cx, |s, cx| s.set_connection_routing(if sp_en { "off" } else { "sysproxy" }, cx));
                                    }))
                                    .child(render_switch_visual(sp_en, &p)),
                            ))
                            .child(setting_row(
                                &p,
                                cx.t("networksettings", "proxyMode"),
                                String::new(),
                                settings_select("sp-mode", sp_mode.clone(), vec![("manual", cx.t("networksettings", "manualProxy")), ("pac", "PAC".into())],
                                    move |mode, cx| st_mode.update(cx, |s, cx| persist_proxy_settings(s, json!({"sysProxy":{"mode":mode}}), cx))),
                            ))
                            .child(setting_input_row(&p, cx.t("networksettings", "proxyHost"), String::new(), &self.sp_host_input, 220.0))
                            .when(sp_mode == "pac", |c| {
                                c.child(multiline_field(&p, cx.t("networksettings", "pacScript"),
                                    cx.t("networksettings", "pacScriptHint"), &self.sp_pac_input, 7))
                            })
                            .child(div().text_xs().text_color(p.muted_foreground).child(cx.t("networksettings",
                                "applicationsThatHonorWindowsProxySettingsWillUseThisEndpointTUNCanCaptureTrafficFromOtherApplications")))
                            .child(multiline_field(&p, cx.t("networksettings", "bypassList"),
                                cx.t("networksettings", "oneHostOrWildcardPerLineLocalDestinationsAreExcludedByDefault"),
                                &self.sp_bypass_input, 9)),
                    ),
            )
            // Sticky footer Save/Discard bar — shown only when there are unapplied changes
            .when(sp_dirty, |page| {
                page.child(subpage_footer_bar(
                    &p,
                    pad,
                    Some(cx.t("networksettings", "unsavedChangesNotice")),
                    "sp-discard-btn",
                    cx.t("networksettings", "discard"),
                    cx.listener(|this, _, window, cx| {
                        this.sync_inputs_from_settings(window, cx);
                        cx.notify();
                    }),
                    "sp-save-btn",
                    cx.t("networksettings", "saveChanges"),
                    cx.listener(|this, _, _, cx| {
                        let host = this.sp_host_input.read(cx).value().trim().to_string();
                        let bypass = parse_string_list(&this.sp_bypass_input.read(cx).value());
                        let pac = this.sp_pac_input.read(cx).value().to_string();
                        this.state.update(cx, |s, cx| {
                            persist_proxy_settings(s, json!({
                                "sysProxy": { "host": host, "bypass": bypass, "pacScript": pac }
                            }), cx);
                        });
                    }),
                ))
            })
    }
}
