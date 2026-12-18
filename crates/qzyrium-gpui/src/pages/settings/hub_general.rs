use super::{SettingsPageView, persist_startup};
use crate::components::form::{
    field_block, setting_row, settings_input, settings_select, toggle_pill,
};
use crate::components::{app_tooltip, lucide_icon};
use crate::i18n::ActiveI18n;
use crate::state::{SidebarPosition, ToastKind};
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    div, prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use gpui_component::slider::Slider;
use qzyrium_core::ServiceCheckTarget;
use qzyrium_core::service_check::{default_service_check_targets, validate_service_check_targets};
use serde_json::{Value, json};

impl SettingsPageView {
    pub(super) fn render_interface_group(
        &mut self,
        settings: &Value,
        appearance: gpui::WindowAppearance,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let (sb_pos, lite_dash, custom_themes, custom_locs) = {
            let s = self.state.read(cx);
            (
                s.sidebar_position,
                s.lite_dashboard,
                s.custom_themes
                    .iter()
                    .map(|theme| (theme.id.clone(), theme.name.clone()))
                    .collect::<Vec<_>>(),
                s.custom_localizations
                    .iter()
                    .map(|loc| (format!("custom:{}", loc.id), loc.name.clone()))
                    .collect::<Vec<_>>(),
            )
        };
        let lang = settings["general"]["language"]
            .as_str()
            .unwrap_or("ru")
            .to_string();
        let theme_pref = settings["general"]["theme"]
            .as_str()
            .unwrap_or("dark")
            .to_string();
        let tray_hover = settings["general"]["trayHoverMode"]
            .as_str()
            .unwrap_or("window")
            .to_string();
        let selected_loc = settings["general"]["customLocalization"]
            .as_str()
            .map(String::from);

        self.render_group_card(
            "interface",
            cx.t("networksettings", "interfaceGroup"),
            cx.t("networksettings", "interfaceDescription"),
            cx,
            |this, cx| {
                let st_lang = this.state.clone();
                let st_theme = this.state.clone();
                let st_pos = this.state.clone();
                let st_lite = this.state.clone();
                let st_thover = this.state.clone();
                let mut languages = vec![
                    ("ru".to_owned(), "Русский".to_owned()),
                    ("en".to_owned(), "English".to_owned()),
                ];
                languages.extend(custom_locs);
                let mut themes = vec![
                    ("dark".to_owned(), cx.t("networksettings", "dark")),
                    ("light".to_owned(), cx.t("networksettings", "light")),
                    ("system".to_owned(), cx.t("networksettings", "system")),
                ];
                themes.extend(custom_themes);

                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(setting_row(
                                &p,
                                cx.t("networksettings", "language"),
                                cx.t("networksettings", "languageHint"),
                                settings_select(
                                    "set-lang",
                                    selected_loc.map(|id| format!("custom:{id}")).unwrap_or(lang),
                                    languages,
                                    move |val, cx| {
                                        st_lang.update(cx, |s, cx| {
                                            let id = val.strip_prefix("custom:");
                                            let base = s
                                                .custom_localizations
                                                .iter()
                                                .find(|pack| Some(pack.id.as_str()) == id)
                                                .map(|pack| pack.base_language.as_str())
                                                .unwrap_or(&val);
                                            let mut next = s.settings.clone();
                                            next["general"]["language"] = json!(base);
                                            next["general"]["customLocalization"] = json!(id);
                                            let patch = json!({"general":{"language":base, "customLocalization":id}});
                                            s.apply_settings_snapshot(&next, appearance, cx);
                                            s.save_settings_patch(patch, cx);
                                        });
                                    },
                                ),
                            ))
                            .child(this.pack_manager(false, appearance, cx)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(setting_row(
                                &p,
                                cx.t("networksettings", "themeLabel"),
                                cx.t("networksettings", "followYourSystemThemeOrChooseOneExplicitly"),
                                settings_select("set-theme", theme_pref.clone(), themes, move |val, cx| {
                                    st_theme.update(cx, |s, cx| {
                                        let mut next = s.settings.clone();
                                        next["general"]["theme"] = json!(val);
                                        s.apply_settings_snapshot(&next, appearance, cx);
                                        s.save_settings_patch(json!({"general":{"theme":val}}), cx);
                                    });
                                }),
                            ))
                            .child(this.pack_manager(true, appearance, cx)),
                    )
                    // Page Background: file picker + reset icon + pre-baked blur slider + display toggle
                    .child({
                        let s_bg = this.state.read(cx);
                        let has_custom_bg = s_bg.custom_background_path.is_some();
                        let bg_loading = s_bg.background_loading;
                        let bg_enabled = s_bg.background_enabled;
                        let bg_blur = s_bg.background_blur;
                        let st_pick = this.state.clone();
                        let st_clear = this.state.clone();
                        let st_toggle = this.state.clone();
                        let blur_tip = cx.t("networksettings", "backgroundBlur");

                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .py(px(8.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(160.0))
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_medium()
                                            .text_color(p.foreground)
                                            .child(cx.t("networksettings", "pageBackground")),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(p.muted_foreground)
                                            .child(cx.t("networksettings", "pageBackgroundHint")),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .max_w_full()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .justify_end()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .id("set-bg-pick")
                                            .flex_shrink_0()
                                            .whitespace_nowrap()
                                            .h(px(30.0))
                                            .px(px(9.0))
                                            .rounded(px(7.0))
                                            .bg(p.card.opacity(0.88))
                                            .border_1()
                                            .border_color(p.border)
                                            .flex()
                                            .items_center()
                                            .gap(px(6.0))
                                            .text_xs()
                                            .text_color(p.foreground)
                                            .when(bg_loading, |b| b.opacity(0.5))
                                            .when(!bg_loading, |b| {
                                                b.cursor_pointer()
                                                    .hover(move |st| st.bg(p.muted))
                                                    .on_click(move |_, _, cx| {
                                                        st_pick.update(cx, |s, cx| {
                                                            s.pick_custom_background_file(cx);
                                                        });
                                                    })
                                            })
                                            .child(lucide_icon("image", px(13.0), p.muted_foreground))
                                            .child(cx.t("networksettings", "chooseBackgroundImage")),
                                    )
                                    .when(has_custom_bg, |row| {
                                        let clear_tip = cx.t("networksettings", "clearBackground");
                                        row.child(
                                            div()
                                                .id("set-bg-clear")
                                                .flex_shrink_0()
                                                .size(px(30.0))
                                                .rounded(px(7.0))
                                                .bg(crate::theme::mix_hsla(
                                                    p.destructive,
                                                    0.18,
                                                    p.card,
                                                ))
                                                .border_1()
                                                .border_color(p.destructive.opacity(0.4))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .cursor_pointer()
                                                .tooltip(app_tooltip(clear_tip))
                                                .hover(move |st| {
                                                    st.bg(crate::theme::mix_hsla(
                                                        p.destructive,
                                                        0.30,
                                                        p.card,
                                                    ))
                                                })
                                                .on_click(move |_, _, cx| {
                                                    st_clear.update(cx, |s, cx| {
                                                        s.clear_custom_background(cx);
                                                    });
                                                })
                                                .child(lucide_icon("trash", px(14.0), p.destructive)),
                                        )
                                    })
                                    .child(
                                        div()
                                            .id("set-bg-blur")
                                            .flex_shrink_0()
                                            .h(px(30.0))
                                            .px(px(10.0))
                                            .rounded(px(7.0))
                                            .bg(p.card.opacity(0.88))
                                            .border_1()
                                            .border_color(p.border)
                                            .flex()
                                            .items_center()
                                            .gap(px(6.0))
                                            .tooltip(app_tooltip(blur_tip))
                                            .when(!bg_enabled, |el| el.opacity(0.45))
                                            .child(
                                                div()
                                                    .flex_shrink_0()
                                                    .flex()
                                                    .items_center()
                                                    .child(lucide_icon(
                                                        "sparkles",
                                                        px(12.0),
                                                        p.muted_foreground,
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .pl(px(10.0))
                                                    .pr(px(10.0))
                                                    .flex()
                                                    .items_center()
                                                    .child(
                                                        Slider::new(&this.bg_blur_slider)
                                                            .w(px(88.0))
                                                            .disabled(!bg_enabled),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .min_w(px(28.0))
                                                    .flex_shrink_0()
                                                    .text_right()
                                                    .font_family("Consolas")
                                                    .text_size(px(11.0))
                                                    .text_color(p.muted_foreground)
                                                    .child(format!("{bg_blur}px")),
                                            ),
                                    )
                                    .child(toggle_pill(&p, "set-bg-enabled", bg_enabled, move |cx| {
                                        st_toggle.update(cx, |s, cx| {
                                            s.set_background_enabled(!s.background_enabled, cx);
                                        });
                                    })),
                            )
                    })
                    // Sidebar Position
                    .child(setting_row(
                        &p,
                        cx.t("networksettings", "sidebarPosition"),
                        cx.t("networksettings", "sidebarPositionHint"),
                        settings_select(
                            "set-sidebar-pos",
                            match sb_pos {
                                SidebarPosition::Left => "left",
                                SidebarPosition::Right => "right",
                                SidebarPosition::Top => "top",
                                SidebarPosition::Bottom => "bottom",
                            }
                            .to_string(),
                            vec![
                                ("left", cx.t("networksettings", "sidebarPositionLeft")),
                                ("right", cx.t("networksettings", "sidebarPositionRight")),
                                ("top", cx.t("networksettings", "sidebarPositionTop")),
                                ("bottom", cx.t("networksettings", "sidebarPositionBottom")),
                            ],
                            move |val, cx| {
                                let pos = match val {
                                    "right" => SidebarPosition::Right,
                                    "top" => SidebarPosition::Top,
                                    "bottom" => SidebarPosition::Bottom,
                                    _ => SidebarPosition::Left,
                                };
                                st_pos.update(cx, |s, cx| {
                                    s.sidebar_position = pos;
                                    s.save_settings_patch(
                                        json!({ "general": { "sidebarPosition": val } }),
                                        cx,
                                    );
                                    cx.notify();
                                });
                            },
                        ),
                    ))
                    // Lite Dashboard + Tray Hover Mode
                    .child(setting_row(
                        &p,
                        cx.t("networksettings", "liteDashboard"),
                        cx.t("networksettings", "liteDashboardDescription"),
                        toggle_pill(&p, "set-lite", lite_dash, move |cx| {
                            st_lite.update(cx, |s, cx| {
                                let next = !s.lite_dashboard;
                                s.lite_dashboard = next;
                                s.save_settings_patch(
                                    json!({ "general": { "liteDashboard": next } }),
                                    cx,
                                );
                                cx.notify();
                            });
                        }),
                    ))
                    .child(setting_row(
                        &p,
                        cx.t("networksettings", "trayHoverMode"),
                        cx.t("networksettings", "trayHoverModeDescription"),
                        settings_select(
                            "set-tray-hover",
                            tray_hover.clone(),
                            vec![
                                ("window", cx.t("networksettings", "trayHoverWindow")),
                                ("tooltip", cx.t("networksettings", "trayHoverTooltip")),
                            ],
                            move |val, cx| {
                                st_thover.update(cx, |s, cx| {
                                    s.save_settings_patch(
                                        json!({ "general": { "trayHoverMode": val } }),
                                        cx,
                                    );
                                });
                            },
                        ),
                    ))
            },
        )
    }

    pub(super) fn render_startup_group(
        &mut self,
        settings: &Value,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let close_action = settings["general"]["closeAction"]
            .as_str()
            .unwrap_or("tray")
            .to_string();
        let auto_start = settings["general"]["autoStart"].as_bool().unwrap_or(false);
        let auto_start_admin = settings["general"]["autoStartAsAdmin"]
            .as_bool()
            .unwrap_or(false);
        let auto_connect = settings["general"]["autoConnect"].as_bool().unwrap_or(false);
        let silent_start = settings["general"]["silentStart"].as_bool().unwrap_or(false);

        self.render_group_card(
            "startup",
            cx.t("networksettings", "startupGroup"),
            cx.t("networksettings", "startupDescription"),
            cx,
            |this, cx| {
                let st_as = this.state.clone();
                let st_asa = this.state.clone();
                let st_ac = this.state.clone();
                let st_sil = this.state.clone();

                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(setting_row(
                        &p,
                        cx.t("networksettings", "autoStart"),
                        cx.t("networksettings", "autoStartDescription"),
                        toggle_pill(&p, "set-autostart", auto_start, move |cx| {
                            st_as.update(cx, |s, cx| {
                                persist_startup(s, !auto_start, auto_start_admin, silent_start, cx);
                            });
                        }),
                    ))
                    .child(setting_row(
                        &p,
                        cx.t("networksettings", "autoStartAsAdmin"),
                        cx.t("networksettings", "autoStartAsAdminDescription"),
                        toggle_pill(&p, "set-autostart-adm", auto_start_admin, move |cx| {
                            st_asa.update(cx, |s, cx| {
                                persist_startup(s, auto_start, !auto_start_admin, silent_start, cx);
                            });
                        }),
                    ))
                    .child(setting_row(
                        &p,
                        cx.t("networksettings", "startCoreOnLaunch"),
                        cx.t("networksettings", "automaticallyStartMihomoWhenQzyriumOpens"),
                        toggle_pill(&p, "set-autoconn", auto_connect, move |cx| {
                            st_ac.update(cx, |s, cx| {
                                s.save_settings_patch(
                                    json!({ "general": { "autoConnect": !auto_connect } }),
                                    cx,
                                );
                            });
                        }),
                    ))
                    .child(setting_row(
                        &p,
                        cx.t("networksettings", "silentStart"),
                        cx.t("networksettings", "silentStartDescription"),
                        toggle_pill(&p, "set-silent", silent_start, move |cx| {
                            st_sil.update(cx, |s, cx| {
                                persist_startup(s, auto_start, auto_start_admin, !silent_start, cx);
                            });
                        }),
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

    pub(super) fn render_performance_group(
        &mut self,
        settings: &Value,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let low_mem_mode = settings["general"]["lowMemoryMode"]
            .as_bool()
            .unwrap_or(false);
        let auto_release = settings["general"]["autoReleaseWindow"]
            .as_bool()
            .unwrap_or(true);

        self.render_group_card(
            "performance",
            cx.t("networksettings", "performanceGroup"),
            cx.t("networksettings", "performanceDescription"),
            cx,
            |this, cx| {
                let st_lm = this.state.clone();
                let st_ar = this.state.clone();
                let st_co = this.state.clone();
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(setting_row(
                        &p,
                        cx.t("networksettings", "lowMemoryMode"),
                        cx.t("networksettings", "lowMemoryModeDescription"),
                        toggle_pill(&p, "set-lowmem", low_mem_mode, move |cx| {
                            st_lm.update(cx, |s, cx| {
                                s.save_settings_patch(
                                    json!({ "general": { "lowMemoryMode": !low_mem_mode } }),
                                    cx,
                                );
                            });
                        }),
                    ))
                    .child(setting_row(
                        &p,
                        cx.t("networksettings", "autoReleaseWindow"),
                        cx.t("networksettings", "autoReleaseWindowDescription"),
                        toggle_pill(&p, "set-autorelease", auto_release, move |cx| {
                            st_ar.update(cx, |s, cx| {
                                s.save_settings_patch(
                                    json!({ "general": { "autoReleaseWindow": !auto_release } }),
                                    cx,
                                );
                            });
                        }),
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_end()
                            .gap(px(8.0))
                            .child(div().w(px(190.0)).child(field_block(
                                &p,
                                cx.t("networksettings", "connectionInterval"),
                                &this.conn_interval_input,
                            )))
                            .child(div().w(px(160.0)).child(field_block(
                                &p,
                                cx.t("networksettings", "maxLogs"),
                                &this.max_logs_input,
                            )))
                            .child(div().w(px(160.0)).child(field_block(
                                &p,
                                cx.t("networksettings", "autoReleaseWindowMinutes"),
                                &this.auto_release_mins_input,
                            )))
                            .child(
                                div()
                                    .id("save-perf-nums")
                                    .px(px(12.0))
                                    .py(px(7.0))
                                    .rounded(px(7.0))
                                    .bg(p.primary)
                                    .text_xs()
                                    .font_medium()
                                    .text_color(p.primary_foreground)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let ci = this.conn_interval_input.read(cx).value().trim().parse::<u64>().unwrap_or(2000).clamp(500, 15000);
                                        let ml = this.max_logs_input.read(cx).value().trim().parse::<u64>().unwrap_or(500).clamp(100, 10000);
                                        let arm = this.auto_release_mins_input.read(cx).value().trim().parse::<u64>().unwrap_or(10).clamp(1, 240);
                                        this.state.update(cx, |s, cx| {
                                            s.save_settings_patch_then(json!({
                                                "general": {
                                                    "connectionInterval": ci,
                                                    "maxLogs": ml,
                                                    "autoReleaseWindowMinutes": arm
                                                }
                                            }), cx, |saved, s, cx| {
                                                if saved { s.push_toast(cx.t("networksettings", "changesSaved"), ToastKind::Success, cx); }
                                            });
                                        });
                                    }))
                                    .child(cx.t("common", "save")),
                            ),
                    )
                    .child(setting_row(
                        &p,
                        cx.t("networksettings", "coreOnlyMode"),
                        cx.t("networksettings", "coreOnlyDescription"),
                        div()
                            .id("btn-enter-core-only")
                            .px(px(12.0))
                            .py(px(6.0))
                            .rounded(px(7.0))
                            .bg(p.muted)
                            .border_1()
                            .border_color(p.border)
                            .text_xs()
                            .font_medium()
                            .text_color(p.foreground)
                            .cursor_pointer()
                            .on_click(move |_, _, cx| {
                                st_co.update(cx, |s, cx| s.enter_core_only(cx));
                            })
                            .child(cx.t("networksettings", "enableCoreOnly")),
                    ))
            },
        )
    }

    pub(super) fn render_subscriptions_group(
        &mut self,
        settings: &Value,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let auto_upd_profs = settings["general"]["autoUpdateProfiles"]
            .as_bool()
            .unwrap_or(false);
        let upd_on_start = settings["general"]["updateProfilesOnStart"]
            .as_bool()
            .unwrap_or(false);
        let sub_notifs = settings["general"]["subscriptionNotifications"]
            .as_bool()
            .unwrap_or(true);

        self.render_group_card(
            "subscriptions",
            cx.t("networksettings", "subscriptionsGroup"),
            cx.t("networksettings", "subscriptionsDescription"),
            cx,
            |this, cx| {
                let st1 = this.state.clone();
                let st2 = this.state.clone();
                let st3 = this.state.clone();

                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(setting_row(&p, cx.t("networksettings", "autoUpdateProfiles"), cx.t("networksettings", "autoUpdateProfilesDescription"), toggle_pill(&p, "set-aup", auto_upd_profs, move |cx| {
                        st1.update(cx, |s, cx| s.save_settings_patch(json!({ "general": { "autoUpdateProfiles": !auto_upd_profs } }), cx));
                    })))
                    .child(setting_row(&p, cx.t("networksettings", "updateProfilesOnStart"), cx.t("networksettings", "updateProfilesOnStartDescription"), toggle_pill(&p, "set-uos", upd_on_start, move |cx| {
                        st2.update(cx, |s, cx| s.save_settings_patch(json!({ "general": { "updateProfilesOnStart": !upd_on_start } }), cx));
                    })))
                    .child(setting_row(&p, cx.t("networksettings", "subscriptionNotifications"), cx.t("networksettings", "subscriptionNotificationsDescription"), toggle_pill(&p, "set-snot", sub_notifs, move |cx| {
                        st3.update(cx, |s, cx| s.save_settings_patch(json!({ "general": { "subscriptionNotifications": !sub_notifs } }), cx));
                    })))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_end()
                            .gap(px(8.0))
                            .child(div().w(px(210.0)).child(field_block(&p, cx.t("networksettings", "profileUpdateInterval"), &this.prof_upd_interval_input)))
                            .child(div().w(px(210.0)).child(field_block(&p, cx.t("networksettings", "profileStartupMaxAgeHours"), &this.prof_stale_hours_input)))
                            .child(
                                div()
                                    .id("save-sub-nums")
                                    .px(px(12.0))
                                    .py(px(7.0))
                                    .rounded(px(7.0))
                                    .bg(p.primary)
                                    .text_xs()
                                    .font_medium()
                                    .text_color(p.primary_foreground)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let iv = this.prof_upd_interval_input.read(cx).value().trim().parse::<u64>().unwrap_or(60).clamp(5, 10080);
                                        let mh = this.prof_stale_hours_input.read(cx).value().trim().parse::<u64>().unwrap_or(24).clamp(1, 720);
                                        this.state.update(cx, |s, cx| {
                                            s.save_settings_patch_then(json!({
                                                "general": {
                                                    "profileUpdateInterval": iv,
                                                    "profileStartupMaxAgeHours": mh
                                                }
                                            }), cx, |saved, s, cx| {
                                                if saved { s.push_toast(cx.t("networksettings", "changesSaved"), ToastKind::Success, cx); }
                                            });
                                        });
                                    }))
                                    .child(cx.t("common", "save")),
                            ),
                    )
            },
        )
    }

    pub(super) fn render_connection_group(
        &mut self,
        settings: &Value,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let only_vpn = self.state.read(cx).only_vpn_traffic;
        let auto_close_conn = settings["general"]["autoCloseConnection"]
            .as_bool()
            .unwrap_or(false);
        let reconnect_sleep = settings["general"]["reconnectAfterSleep"]
            .as_bool()
            .unwrap_or(false);
        let auto_restart = settings["general"]["autoRestartCore"]
            .as_bool()
            .unwrap_or(false);

        self.render_group_card(
            "connection",
            cx.t("networksettings", "connectionGroup"),
            cx.t("networksettings", "connectionDescription"),
            cx,
            |this, cx| {
                let st4 = this.state.clone();
                let st5 = this.state.clone();
                let st6 = this.state.clone();
                let st7 = this.state.clone();
                div().flex().flex_col().gap(px(6.0))
                    .child(setting_row(&p, cx.t("networksettings", "onlyVpnTraffic"), cx.t("networksettings", "onlyVpnTrafficDescription"), toggle_pill(&p, "set-ovpn", only_vpn, move |cx| {
                        st4.update(cx, |s, cx| {
                            s.only_vpn_traffic = !only_vpn;
                            s.save_settings_patch(json!({ "general": { "onlyVpnTraffic": !only_vpn } }), cx);
                        });
                    })))
                    .child(setting_row(&p, cx.t("networksettings", "autoCloseConnection"), cx.t("networksettings", "autoCloseConnectionDescription"), toggle_pill(&p, "set-acc", auto_close_conn, move |cx| {
                        st5.update(cx, |s, cx| s.save_settings_patch(json!({ "general": { "autoCloseConnection": !auto_close_conn } }), cx));
                    })))
                    .child(setting_row(&p, cx.t("networksettings", "reconnectAfterSleep"), cx.t("networksettings", "reconnectAfterSleepDescription"), toggle_pill(&p, "set-ras", reconnect_sleep, move |cx| {
                        st6.update(cx, |s, cx| s.save_settings_patch(json!({ "general": { "reconnectAfterSleep": !reconnect_sleep } }), cx));
                    })))
                    .child(setting_row(&p, cx.t("networksettings", "autoRestartCore"), cx.t("networksettings", "autoRestartCoreDescription"), toggle_pill(&p, "set-arc", auto_restart, move |cx| {
                        st7.update(cx, |s, cx| s.save_settings_patch(json!({ "general": { "autoRestartCore": !auto_restart } }), cx));
                    })))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_end()
                            .gap(px(8.0))
                            .pt(px(4.0))
                            .child(div().w(px(175.0)).child(field_block(&p, cx.t("networksettings", "resumeDelaySeconds"), &this.resume_delay_input)))
                            .child(div().w(px(195.0)).child(field_block(&p, cx.t("networksettings", "coreRestartDelaySeconds"), &this.restart_delay_input)))
                            .child(div().w(px(185.0)).child(field_block(&p, cx.t("networksettings", "coreRestartMaxAttempts"), &this.restart_max_input)))
                            .child(
                                div()
                                    .id("save-conn-nums")
                                    .px(px(12.0))
                                    .py(px(7.0))
                                    .rounded(px(7.0))
                                    .bg(p.primary)
                                    .text_xs()
                                    .font_medium()
                                    .text_color(p.primary_foreground)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let rd = this.resume_delay_input.read(cx).value().trim().parse::<u64>().unwrap_or(5).clamp(0, 30);
                                        let cd = this.restart_delay_input.read(cx).value().trim().parse::<u64>().unwrap_or(3).clamp(1, 60);
                                        let ma = this.restart_max_input.read(cx).value().trim().parse::<u64>().unwrap_or(3).clamp(1, 20);
                                        this.state.update(cx, |s, cx| {
                                            s.save_settings_patch_then(json!({
                                                "general": {
                                                    "resumeDelaySeconds": rd,
                                                    "coreRestartDelaySeconds": cd,
                                                    "coreRestartMaxAttempts": ma
                                                }
                                            }), cx, |saved, s, cx| {
                                                if saved { s.push_toast(cx.t("networksettings", "changesSaved"), ToastKind::Success, cx); }
                                            });
                                        });
                                    }))
                                    .child(cx.t("common", "save")),
                            ),
                    )
            },
        )
    }

    pub(super) fn render_latency_group(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        self.render_group_card(
            "latency",
            cx.t("networksettings", "latencyGroup"),
            cx.t("networksettings", "latencyDescription"),
            cx,
            |this, cx| {
                div().flex().flex_col()
                    .child(
                        div()
                            .flex_wrap().items_end().flex()
                            .gap(px(8.0))
                            .child(div().flex_1().min_w(px(200.)).child(field_block(&p, cx.t("networksettings", "userAgentLabel"), &this.ua_input)))
                            .child(div().flex_1().min_w(px(200.)).child(field_block(&p, cx.t("networksettings", "delayTestUrlLabel"), &this.delay_url_input)))
                            .child(div().w(px(120.)).child(field_block(&p, cx.t("networksettings", "delayTestTimeoutLabel"), &this.delay_timeout_input)))
                            .child(div().w(px(110.)).child(field_block(&p, cx.t("networksettings", "delayTestConcurrencyLabel"), &this.delay_conc_input)))
                            .child(
                                div()
                                    .id("save-latency-ua")
                                    .px(px(12.0))
                                    .py(px(7.0))
                                    .rounded(px(7.0))
                                    .bg(p.primary)
                                    .text_xs()
                                    .font_medium()
                                    .text_color(p.primary_foreground)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        let ua = this.ua_input.read(cx).value().trim().to_string();
                                        let url = this.delay_url_input.read(cx).value().trim().to_string();
                                        let to_raw = this.delay_timeout_input.read(cx).value().trim().to_string();
                                        let Ok(to_parsed) = to_raw.parse::<u64>() else {
                                            this.state.update(cx, |s, cx| {
                                                s.push_toast(cx.t("networksettings", "delayTestTimeoutInvalid"), ToastKind::Error, cx);
                                            });
                                            return;
                                        };
                                        let conc_raw = this.delay_conc_input.read(cx).value().trim().to_string();
                                        let Ok(conc_parsed) = conc_raw.parse::<u64>() else {
                                            this.state.update(cx, |s, cx| {
                                                s.push_toast(cx.t("networksettings", "delayTestConcurrencyInvalid"), ToastKind::Error, cx);
                                            });
                                            return;
                                        };
                                        let to = to_parsed.clamp(500, 30000);
                                        let conc = conc_parsed.clamp(1, 32);
                                        this.delay_timeout_input.update(cx, |i, cx| i.set_value(to.to_string(), window, cx));
                                        this.delay_conc_input.update(cx, |i, cx| i.set_value(conc.to_string(), window, cx));
                                        this.state.update(cx, |s, cx| {
                                            s.save_settings_patch_then(json!({
                                                "general": {
                                                    "userAgent": ua,
                                                    "delayTestUrl": url,
                                                    "delayTestTimeout": to,
                                                    "delayTestConcurrency": conc
                                                }
                                            }), cx, |saved,s,cx| {
                                                if saved { s.push_toast(cx.t("networksettings", "changesSaved"), ToastKind::Success, cx); }
                                            });
                                        });
                                    }))
                                    .child(cx.t("common", "save")),
                            ),
                    )
            },
        )
    }

    pub(super) fn render_service_checks_group(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let svc_targets: Vec<ServiceCheckTarget> =
            self.state.read(cx).cached_service_check_targets.clone();

        self.render_group_card(
            "service_checks",
            cx.t("networksettings", "serviceChecksGroup"),
            cx.t("networksettings", "serviceChecksDescription"),
            cx,
            |this, cx| {
                let targets_clone = svc_targets.clone();
                let st_reset = this.state.clone();
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .children(svc_targets.iter().enumerate().map(|(idx, t)| {
                        let mut next_list = targets_clone.clone();
                        next_list.remove(idx);
                        let st_rm = this.state.clone();
                        div()
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded(px(7.0))
                            .bg(p.background)
                            .border_1()
                            .border_color(p.border)
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(div().text_xs().font_medium().text_color(p.foreground).child(crate::components::flag_text(&t.name)))
                                    .child(div().text_size(px(10.5)).font_family("Consolas").text_color(p.muted_foreground).child(t.url.clone()))
                                    .child(div().px(px(5.0)).py(px(1.0)).rounded(px(4.0)).bg(p.muted).text_size(px(10.0)).font_family("Consolas").text_color(p.primary).child(t.expected.clone())),
                            )
                            .child(
                                div()
                                    .id(("rm-svc", idx))
                                    .p(px(4.0))
                                    .cursor_pointer()
                                    .on_click(move |_, _, cx| {
                                        st_rm.update(cx, |s, cx| {
                                            s.save_settings_patch(json!({ "general": { "serviceCheckTargets": next_list } }), cx);
                                        });
                                    })
                                    .child(lucide_icon("trash", px(13.0), p.destructive)),
                            )
                    }))
                    .child(
                        div()
                            .flex_wrap().items_center().flex()
                            .gap(px(6.0))
                            .child(div().w(px(140.0)).child(settings_input(&this.svc_name_input)))
                            .child(div().flex_1().min_w(px(200.)).child(settings_input(&this.svc_url_input)))
                            .child(div().w(px(120.)).child(settings_input(&this.svc_codes_input)))
                            .child(
                                div()
                                    .id("add-svc-target")
                                    .px(px(10.0))
                                    .py(px(7.0))
                                    .rounded(px(7.0))
                                    .bg(p.primary)
                                    .text_xs()
                                    .font_medium()
                                    .text_color(p.primary_foreground)
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        let name = this.svc_name_input.read(cx).value().trim().to_string();
                                        let url = this.svc_url_input.read(cx).value().trim().to_string();
                                        let expected = this.svc_codes_input.read(cx).value().trim().to_string();
                                        let id = name.to_ascii_lowercase().replace(|c: char| !c.is_ascii_alphanumeric(), "-");
                                        let mut list = targets_clone.clone();
                                        list.push(ServiceCheckTarget {
                                            id: if id.is_empty() { format!("svc-{}", list.len()) } else { id },
                                            name,
                                            url,
                                            expected: if expected.is_empty() { "200-399".into() } else { expected },
                                            kind: Some("http".into()),
                                            preset: None,
                                            content: None,
                                        });
                                        if let Err(e) = validate_service_check_targets(&list) {
                                            this.state.update(cx, |s, cx| s.push_toast(e.to_string(), ToastKind::Error, cx));
                                            return;
                                        }
                                        this.state.update(cx, |s, cx| {
                                            s.save_settings_patch_then(json!({ "general": { "serviceCheckTargets": list } }), cx, |saved,s,cx| {
                                                if saved { s.push_toast(cx.t("networksettings", "serviceTargetAdded"), ToastKind::Success, cx); }
                                            });
                                        });
                                        this.svc_name_input.update(cx, |i, cx| i.set_value("", window, cx));
                                        this.svc_url_input.update(cx, |i, cx| i.set_value("", window, cx));
                                    }))
                                    .child(cx.t("networksettings", "addService")),
                            )
                            .child(
                                div()
                                    .id("reset-svc-targets")
                                    .px(px(10.0))
                                    .py(px(7.0))
                                    .rounded(px(7.0))
                                    .bg(p.muted)
                                    .text_xs()
                                    .text_color(p.foreground)
                                    .cursor_pointer()
                                    .on_click(move |_, _, cx| {
                                        let def = default_service_check_targets();
                                        st_reset.update(cx, |s, cx| {
                                            s.save_settings_patch(json!({ "general": { "serviceCheckTargets": def } }), cx);
                                        });
                                    })
                                    .child(cx.t("networksettings", "resetServices")),
                            ),
                    )
            },
        )
    }

    pub(super) fn render_updates_group(
        &mut self,
        settings: &Value,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let auto_check_upd = settings["general"]["autoCheckUpdates"]
            .as_bool()
            .unwrap_or(true);

        self.render_group_card(
            "updates",
            cx.t("networksettings", "updatesGroup"),
            cx.t("networksettings", "updatesDescription"),
            cx,
            |this, cx| {
                let st4 = this.state.clone();
                div().flex().flex_col()
                    .child(setting_row(&p, cx.t("networksettings", "autoCheckUpdates"), cx.t("networksettings", "autoCheckUpdatesDescription"), toggle_pill(&p, "set-acu", auto_check_upd, move |cx| {
                        st4.update(cx, |s, cx| s.save_settings_patch(json!({ "general": { "autoCheckUpdates": !auto_check_upd } }), cx));
                    })))
            },
        )
    }

    pub(super) fn render_log_storage_group(
        &mut self,
        settings: &Value,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let app_log_en = settings["general"]["appLogEnabled"].as_bool().unwrap_or(true);
        let conn_log_en = settings["general"]["connectionLogEnabled"]
            .as_bool()
            .unwrap_or(true);

        self.render_group_card(
            "logStorage",
            cx.t("networksettings", "logStorageGroup"),
            cx.t("networksettings", "logStorageDescription"),
            cx,
            |this, cx| {
                let st2 = this.state.clone();
                let st3 = this.state.clone();
                div().flex().flex_col().gap(px(8.0))
                    .child(setting_row(&p, cx.t("networksettings", "appLogEnabled"), cx.t("networksettings", "appLogEnabledDescription"), toggle_pill(&p, "set-ale", app_log_en, move |cx| {
                        st2.update(cx, |s, cx| s.save_settings_patch(json!({ "general": { "appLogEnabled": !app_log_en } }), cx));
                    })))
                    .when(app_log_en, |col| {
                        col.child(
                            div().flex().flex_wrap().gap(px(8.0))
                                .child(div().w(px(140.0)).child(field_block(&p, cx.t("networksettings", "logMaxSizeMb"), &this.app_log_mb_input)))
                                .child(div().w(px(120.0)).child(field_block(&p, cx.t("networksettings", "logArchives"), &this.app_log_arch_input)))
                                .child(div().w(px(130.0)).child(field_block(&p, cx.t("networksettings", "logRetentionDays"), &this.app_log_days_input))),
                        )
                    })
                    .child(setting_row(&p, cx.t("networksettings", "connectionLogEnabled"), cx.t("networksettings", "connectionLogEnabledDescription"), toggle_pill(&p, "set-cle", conn_log_en, move |cx| {
                        st3.update(cx, |s, cx| s.save_settings_patch(json!({ "general": { "connectionLogEnabled": !conn_log_en } }), cx));
                    })))
                    .when(conn_log_en, |col| {
                        col.child(
                            div().flex().flex_wrap().gap(px(8.0))
                                .child(div().w(px(140.0)).child(field_block(&p, cx.t("networksettings", "logMaxSizeMb"), &this.conn_log_mb_input)))
                                .child(div().w(px(120.0)).child(field_block(&p, cx.t("networksettings", "logArchives"), &this.conn_log_arch_input)))
                                .child(div().w(px(130.0)).child(field_block(&p, cx.t("networksettings", "logRetentionDays"), &this.conn_log_days_input))),
                        )
                    })
                    .child(
                        div().flex().justify_end().child(
                            div()
                                .id("save-log-limits")
                                .px(px(12.0))
                                .py(px(6.0))
                                .rounded(px(7.0))
                                .bg(p.primary)
                                .text_xs()
                                .font_medium()
                                .text_color(p.primary_foreground)
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    let amb = this.app_log_mb_input.read(cx).value().trim().parse::<u64>().unwrap_or(10).clamp(1, 500);
                                    let aar = this.app_log_arch_input.read(cx).value().trim().parse::<u64>().unwrap_or(20).clamp(1, 100);
                                    let ady = this.app_log_days_input.read(cx).value().trim().parse::<u64>().unwrap_or(30).clamp(1, 365);
                                    let cmb = this.conn_log_mb_input.read(cx).value().trim().parse::<u64>().unwrap_or(10).clamp(1, 500);
                                    let car = this.conn_log_arch_input.read(cx).value().trim().parse::<u64>().unwrap_or(20).clamp(1, 100);
                                    let cdy = this.conn_log_days_input.read(cx).value().trim().parse::<u64>().unwrap_or(30).clamp(1, 365);
                                    this.state.update(cx, |s, cx| {
                                        s.save_settings_patch_then(json!({
                                            "general": {
                                                "appLogMaxSizeMb": amb,
                                                "appLogArchives": aar,
                                                "appLogRetentionDays": ady,
                                                "connectionLogMaxSizeMb": cmb,
                                                "connectionLogArchives": car,
                                                "connectionLogRetentionDays": cdy
                                            }
                                        }), cx, |saved, s, cx| {
                                            if saved { s.push_toast(cx.t("networksettings", "changesSaved"), ToastKind::Success, cx); }
                                        });
                                    });
                                }))
                                .child(cx.t("common", "save")),
                        ),
                    )
            },
        )
    }
}
