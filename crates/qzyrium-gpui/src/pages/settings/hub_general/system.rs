use super::super::{inline_save_btn, SettingsPageView};
use crate::components::form::{
    setting_input_row, setting_row, setting_toggle_row, settings_select,
};
use crate::i18n::ActiveI18n;
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    div, prelude::FluentBuilder as _, px, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled,
};
use gpui_component::StyledExt;
use serde_json::json;

impl SettingsPageView {
    pub(in crate::pages::settings) fn render_startup_group(
        &mut self,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let (close_action, auto_start, auto_start_admin, auto_connect, silent_start) = {
            let g = &self.state.read(cx).settings["general"];
            (
                g["closeAction"].as_str().unwrap_or("tray").to_string(),
                g["autoStart"].as_bool().unwrap_or(false),
                g["autoStartAsAdmin"].as_bool().unwrap_or(false),
                g["autoConnect"].as_bool().unwrap_or(false),
                g["silentStart"].as_bool().unwrap_or(false),
            )
        };

        self.render_group_card(
            "startup",
            cx.t("networksettings", "startupGroup"),
            cx,
            |this, cx| {
                let st_as = this.state.clone();
                let st_sil = this.state.clone();
                #[cfg(windows)]
                let auto_start_admin_row = {
                    let st_asa = this.state.clone();
                    Some(
                        setting_toggle_row(
                            &p,
                            "set-autostart-adm",
                            cx.t("networksettings", "autoStartAsAdmin"),
                            cx.t("networksettings", "autoStartAsAdminDescription"),
                            auto_start_admin,
                            move |cx| {
                                st_asa.update(cx, |s, cx| {
                                    s.persist_startup_settings(
                                        auto_start,
                                        !auto_start_admin,
                                        silent_start,
                                        cx,
                                    );
                                });
                            },
                        )
                        .into_any_element(),
                    )
                };
                #[cfg(not(windows))]
                let auto_start_admin_row: Option<gpui::AnyElement> = None;

                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(setting_toggle_row(
                        &p,
                        "set-autostart",
                        cx.t("networksettings", "autoStart"),
                        cx.t("networksettings", "autoStartDescription"),
                        auto_start,
                        move |cx| {
                            st_as.update(cx, |s, cx| {
                                s.persist_startup_settings(
                                    !auto_start,
                                    auto_start_admin,
                                    silent_start,
                                    cx,
                                );
                            });
                        },
                    ))
                    .when_some(auto_start_admin_row, |col, row| col.child(row))
                    .child(this.general_toggle_row(
                        &p,
                        "set-autoconn",
                        "autoConnect",
                        cx.t("networksettings", "startCoreOnLaunch"),
                        cx.t(
                            "networksettings",
                            "automaticallyStartMihomoWhenQzyriumOpens",
                        ),
                        auto_connect,
                    ))
                    .child(setting_toggle_row(
                        &p,
                        "set-silent",
                        cx.t("networksettings", "silentStart"),
                        cx.t("networksettings", "silentStartDescription"),
                        silent_start,
                        move |cx| {
                            st_sil.update(cx, |s, cx| {
                                s.persist_startup_settings(
                                    auto_start,
                                    auto_start_admin,
                                    !silent_start,
                                    cx,
                                );
                            });
                        },
                    ))
                    .child(setting_row(
                        &p,
                        cx.t("networksettings", "closeAction"),
                        cx.t("networksettings", "closeActionDescription"),
                        {
                            let st_ca = this.state.clone();
                            settings_select(
                                "set-close-action",
                                close_action.clone(),
                                vec![
                                    ("tray", cx.t("networksettings", "closeToTray")),
                                    ("quit", cx.t("networksettings", "closeQuit")),
                                    ("core-only", cx.t("networksettings", "closeCoreOnly")),
                                ],
                                move |val, cx| {
                                    st_ca.update(cx, |s, cx| {
                                        s.save_settings_patch(
                                            json!({ "general": { "closeAction": val } }),
                                            cx,
                                        );
                                    });
                                },
                            )
                        },
                    ))
            },
        )
    }

    pub(in crate::pages::settings) fn render_performance_group(
        &mut self,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let (low_mem_mode, auto_release) = {
            let g = &self.state.read(cx).settings["general"];
            (
                g["lowMemoryMode"].as_bool().unwrap_or(false),
                g["autoReleaseWindow"].as_bool().unwrap_or(true),
            )
        };

        self.render_group_card(
            "performance",
            cx.t("networksettings", "performanceGroup"),
            cx,
            |this, cx| {
                let st_co = this.state.clone();
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(this.general_toggle_row(
                        &p,
                        "set-lowmem",
                        "lowMemoryMode",
                        cx.t("networksettings", "lowMemoryMode"),
                        cx.t("networksettings", "lowMemoryModeDescription"),
                        low_mem_mode,
                    ))
                    .child(this.general_toggle_row(
                        &p,
                        "set-autorelease",
                        "autoReleaseWindow",
                        cx.t("networksettings", "autoReleaseWindow"),
                        cx.t("networksettings", "autoReleaseWindowDescription"),
                        auto_release,
                    ))
                    .child(setting_input_row(
                        &p,
                        cx.t("networksettings", "connectionInterval"),
                        String::new(),
                        &this.conn_interval_input,
                        220.0,
                    ))
                    .child(setting_input_row(
                        &p,
                        cx.t("networksettings", "maxLogs"),
                        String::new(),
                        &this.max_logs_input,
                        220.0,
                    ))
                    .child(setting_input_row(
                        &p,
                        cx.t("networksettings", "autoReleaseWindowMinutes"),
                        String::new(),
                        &this.auto_release_mins_input,
                        220.0,
                    ))
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .pt(px(2.0))
                            .child(inline_save_btn(
                                &p,
                                "save-perf-nums",
                                cx.t("common", "save"),
                                cx.listener(|this, _, window, cx| {
                                    this.save_general_u64_fields(
                                        &[
                                            (
                                                &this.conn_interval_input,
                                                "connectionInterval",
                                                "connectionInterval",
                                                500,
                                                15000,
                                            ),
                                            (&this.max_logs_input, "maxLogs", "maxLogs", 100, 5000),
                                            (
                                                &this.auto_release_mins_input,
                                                "autoReleaseWindowMinutes",
                                                "autoReleaseWindowMinutes",
                                                1,
                                                240,
                                            ),
                                        ],
                                        window,
                                        cx,
                                    );
                                }),
                            )),
                    )
                    .child(setting_row(
                        &p,
                        cx.t("networksettings", "coreOnlyMode"),
                        cx.t("networksettings", "coreOnlyDescription"),
                        div()
                            .id("btn-enter-core-only")
                            .px(px(12.0))
                            .py(px(6.0))
                            .rounded(px(10.0))
                            .bg(crate::components::tonal_control_bg(&p))
                            .text_xs()
                            .font_medium()
                            .text_color(p.foreground)
                            .cursor_pointer()
                            .hover({
                                let hover_bg = crate::components::tonal_control_hover_bg(&p);
                                move |st| st.bg(hover_bg)
                            })
                            .on_click(move |_, _, cx| {
                                st_co.update(cx, |s, cx| s.enter_core_only(cx));
                            })
                            .child(cx.t("networksettings", "enableCoreOnly")),
                    ))
            },
        )
    }

    pub(in crate::pages::settings) fn render_subscriptions_group(
        &mut self,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let (auto_upd_profs, upd_on_start, sub_notifs) = {
            let g = &self.state.read(cx).settings["general"];
            (
                g["autoUpdateProfiles"].as_bool().unwrap_or(false),
                g["updateProfilesOnStart"].as_bool().unwrap_or(false),
                g["subscriptionNotifications"].as_bool().unwrap_or(true),
            )
        };

        self.render_group_card(
            "subscriptions",
            cx.t("networksettings", "subscriptionsGroup"),
            cx,
            |this, cx| {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(this.general_toggle_row(
                        &p,
                        "set-aup",
                        "autoUpdateProfiles",
                        cx.t("networksettings", "autoUpdateProfiles"),
                        cx.t("networksettings", "autoUpdateProfilesDescription"),
                        auto_upd_profs,
                    ))
                    .child(this.general_toggle_row(
                        &p,
                        "set-uos",
                        "updateProfilesOnStart",
                        cx.t("networksettings", "updateProfilesOnStart"),
                        cx.t("networksettings", "updateProfilesOnStartDescription"),
                        upd_on_start,
                    ))
                    .child(this.general_toggle_row(
                        &p,
                        "set-snot",
                        "subscriptionNotifications",
                        cx.t("networksettings", "subscriptionNotifications"),
                        cx.t("networksettings", "subscriptionNotificationsDescription"),
                        sub_notifs,
                    ))
                    .child(setting_input_row(
                        &p,
                        cx.t("networksettings", "profileUpdateInterval"),
                        String::new(),
                        &this.prof_upd_interval_input,
                        220.0,
                    ))
                    .child(setting_input_row(
                        &p,
                        cx.t("networksettings", "profileStartupMaxAgeHours"),
                        String::new(),
                        &this.prof_stale_hours_input,
                        220.0,
                    ))
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .pt(px(2.0))
                            .child(inline_save_btn(
                                &p,
                                "save-sub-nums",
                                cx.t("common", "save"),
                                cx.listener(|this, _, window, cx| {
                                    this.save_general_u64_fields(
                                        &[
                                            (
                                                &this.prof_upd_interval_input,
                                                "profileUpdateInterval",
                                                "profileUpdateInterval",
                                                5,
                                                10080,
                                            ),
                                            (
                                                &this.prof_stale_hours_input,
                                                "profileStartupMaxAgeHours",
                                                "profileStartupMaxAgeHours",
                                                1,
                                                720,
                                            ),
                                        ],
                                        window,
                                        cx,
                                    );
                                }),
                            )),
                    )
            },
        )
    }
}
