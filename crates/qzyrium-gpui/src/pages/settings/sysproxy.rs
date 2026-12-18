use super::{SettingsPageView, persist_proxy_settings, subpage_header};
use crate::components::form::{field_block, multiline_field, setting_row, settings_select};
use crate::components::{page_spacing, render_switch_visual};
use crate::i18n::ActiveI18n;
use crate::state::{NavTab, ToastKind};
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    Window, div, prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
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
                    .child(subpage_header(&p, cx.t("networksettings", "systemProxy"), cx.t("networksettings", "backToSettings"), move |cx| {
                        st_back.update(cx, |s, cx| s.set_tab(NavTab::Settings, cx));
                    }))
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
                            .child(setting_row(
                                &p,
                                cx.t("networksettings", "systemProxy"),
                                if tun_en { cx.t("networksettings","sysProxyDisabledDueToTun") } else {
                                    cx.t_args("networksettings", "endpoint", &[("host", &host), ("port", &mixed_port.to_string())])
                                },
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
                            .child(field_block(&p, cx.t("networksettings", "proxyHost"), &self.sp_host_input))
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
            // Sticky footer Save/Reset bar
            .child(
                div()
                    .flex_shrink_0()
                    .px(pad)
                    .py(px(10.0))
                    .border_t_1()
                    .border_color(p.border)
                    .bg(p.card)
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .id("sp-reset-btn")
                            .px(px(12.0))
                            .py(px(7.0))
                            .rounded(px(8.0))
                            .bg(p.muted)
                            .text_xs()
                            .text_color(p.muted_foreground)
                            .cursor_pointer()
                            .hover(move |st| st.text_color(p.foreground))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let page_e = cx.entity().downgrade();
                                let def_sp = qzyrium_core::settings::default_app_config_json()["sysProxy"].clone();
                                this.state.update(cx, |s, cx| {
                                    let was_sp = s.sys_proxy_enabled;
                                    s.save_settings_patch_then(json!({ "sysProxy": def_sp }), cx, move |saved, s, cx| {
                                        if saved {
                                            let snapshot = s.settings.clone();
                                            s.apply_settings_snapshot(&snapshot, appearance, cx);
                                            if was_sp && !s.sys_proxy_enabled && s.core_status == crate::state::CoreState::Running {
                                                let services = s.services.clone();
                                                cx.spawn(async move |_, _| {
                                                    let _ = services.tokio.clone().spawn(async move {
                                                        services.hooks.set_sys_proxy(false).await
                                                    }).await;
                                                }).detach();
                                            } else {
                                                s.reapply_sys_proxy_if_active(cx);
                                            }
                                            let _ = page_e.update(cx, |page, cx| { page.loaded_tab = None; cx.notify(); });
                                            s.push_toast(cx.t("networksettings", "changesSaved"), ToastKind::Success, cx);
                                        }
                                    });
                                });
                            }))
                            .child(cx.t("networksettings", "resetSection")),
                    )
                    .child(
                        div()
                            .id("sp-save-btn")
                            .px(px(16.0))
                            .py(px(7.0))
                            .rounded(px(8.0))
                            .bg(p.primary)
                            .text_xs()
                            .font_medium()
                            .text_color(p.primary_foreground)
                            .cursor_pointer()
                            .hover(move |st| st.bg(p.primary.opacity(0.9)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                let host = this.sp_host_input.read(cx).value().trim().to_string();
                                let bypass: Vec<String> = this
                                    .sp_bypass_input
                                    .read(cx)
                                    .value()
                                    .split([',', ';', '\n'])
                                    .map(|x| x.trim().to_string())
                                    .filter(|x| !x.is_empty())
                                    .collect();
                                let pac = this.sp_pac_input.read(cx).value().to_string();
                                this.state.update(cx, |s, cx| {
                                    persist_proxy_settings(s, json!({
                                        "sysProxy": { "host": host, "bypass": bypass, "pacScript": pac }
                                    }), cx);
                                });
                            }))
                            .child(cx.t("networksettings", "saveChanges")),
                    ),
            )
    }
}
