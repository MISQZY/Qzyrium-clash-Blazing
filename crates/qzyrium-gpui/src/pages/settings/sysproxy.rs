use super::{
    SettingsPageView, persist_proxy_settings, subpage_footer_bar, subpage_header_with_reset,
    subpage_shell,
};
use crate::components::form::{
    join_json_string_list, multiline_field, parse_string_list, setting_input_row, setting_row,
    settings_select, warning_banner,
};
use crate::components::{page_spacing, render_switch_visual, surface_card};
use crate::i18n::ActiveI18n;
use crate::state::{NavTab, ToastKind};
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    App, Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement,
    Styled, Window, div, prelude::FluentBuilder as _,
};
use serde_json::json;

impl SettingsPageView {
    pub fn is_sysproxy_dirty(&self, cx: &App) -> bool {
        let s = self.state.read(cx);
        let sp_mode = s.settings["sysProxy"]["mode"].as_str().unwrap_or("manual");
        let host = s.settings["sysProxy"]["host"].as_str().unwrap_or("127.0.0.1");
        let saved_bypass = join_json_string_list(&s.settings["sysProxy"]["bypass"]);
        let saved_pac = s.settings["sysProxy"]["pacScript"].as_str().unwrap_or("");
        self.sp_host_input.read(cx).value().trim() != host
            || parse_string_list(&self.sp_bypass_input.read(cx).value())
                != parse_string_list(&saved_bypass)
            || (sp_mode == "pac" && self.sp_pac_input.read(cx).value().as_str() != saved_pac)
    }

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
        let disabled = tun_en || s.busy;
        let sp_dirty = self.is_sysproxy_dirty(cx);

        let (pad, _gap) = page_spacing(window);
        let footer = sp_dirty.then(|| {
            subpage_footer_bar(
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
                cx.listener(|this, _, window, cx| {
                    let host = this.sp_host_input.read(cx).value().trim().to_string();
                    if host.is_empty() {
                        let msg = cx.t("networksettings", "proxyHostRequired");
                        this.state
                            .update(cx, |s, cx| s.push_toast(msg, ToastKind::Error, cx));
                        return;
                    }
                    let bypass = parse_string_list(&this.sp_bypass_input.read(cx).value());
                    let pac = this.sp_pac_input.read(cx).value().to_string();
                    this.sp_host_input
                        .update(cx, |i, cx| i.set_value(host.clone(), window, cx));
                    this.state.update(cx, |s, cx| {
                        let prev_sp = s.settings["sysProxy"].clone();
                        s.settings["sysProxy"]["host"] = json!(host);
                        s.settings["sysProxy"]["bypass"] = json!(bypass);
                        s.settings["sysProxy"]["pacScript"] = json!(pac);
                        cx.notify();
                        s.save_settings_patch_then(
                            json!({
                                "sysProxy": { "host": host, "bypass": bypass, "pacScript": pac }
                            }),
                            cx,
                            move |saved, s, cx| {
                                if saved {
                                    s.reapply_sys_proxy_if_active(cx);
                                    s.push_toast(
                                        cx.t("networksettings", "changesSaved"),
                                        ToastKind::Success,
                                        cx,
                                    );
                                } else {
                                    s.settings["sysProxy"] = prev_sp;
                                    s.settings_snapshot_gen =
                                        s.settings_snapshot_gen.wrapping_add(1);
                                }
                            },
                        );
                    });
                }),
            )
        });
        subpage_shell(
            "sp-sub-scroll",
            window,
            |body| {
                body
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
                        surface_card(&p, 18.0, 14.0)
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
                    )
            },
            footer,
        )
    }
}
