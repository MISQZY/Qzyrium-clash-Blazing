use super::{SettingsPageView, inline_save_btn, parse_u64_field};
use crate::components::form::{
    icon_select, setting_input_row, setting_row, settings_select, toggle_pill,
};
use crate::components::{app_tooltip, lucide_icon};
use crate::i18n::ActiveI18n;
use crate::state::SidebarPosition;
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    div, prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use gpui_component::slider::Slider;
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
            let mut sorted_themes: Vec<_> = s.custom_themes.iter().collect();
            sorted_themes.sort_by(|a, b| {
                let rank = |m: crate::theme::ThemeModeKind| match m {
                    crate::theme::ThemeModeKind::Dark => 0u8,
                    crate::theme::ThemeModeKind::Light => 1u8,
                };
                rank(a.mode)
                    .cmp(&rank(b.mode))
                    .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            });
            (
                s.sidebar_position,
                s.lite_dashboard,
                sorted_themes
                    .into_iter()
                    .map(|theme| {
                        let icon = match theme.mode {
                            crate::theme::ThemeModeKind::Dark => "moon",
                            crate::theme::ThemeModeKind::Light => "sun",
                        };
                        (theme.id.clone(), theme.name.clone(), Some(icon))
                    })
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
        #[cfg(windows)]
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
                #[cfg(windows)]
                let tray_hover_row = {
                    let st_thover = this.state.clone();
                    Some(
                        setting_row(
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
                        )
                        .into_any_element(),
                    )
                };
                #[cfg(not(windows))]
                let tray_hover_row: Option<gpui::AnyElement> = None;
                let mut languages = vec![
                    ("ru".to_owned(), "Русский".to_owned()),
                    ("en".to_owned(), "English".to_owned()),
                ];
                languages.extend(custom_locs);
                let mut themes = vec![
                    ("dark".to_owned(), cx.t("networksettings", "dark"), Some("moon")),
                    ("light".to_owned(), cx.t("networksettings", "light"), Some("sun")),
                    ("system".to_owned(), cx.t("networksettings", "system"), Some("monitor")),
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
                                icon_select(&p, "set-theme", theme_pref.clone(), themes, move |val, cx| {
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
                    // Lite Dashboard + Tray Hover Mode (Windows only)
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
                    .when_some(tray_hover_row, |col, row| col.child(row))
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
                let st_ac = this.state.clone();
                let st_sil = this.state.clone();
                #[cfg(windows)]
                let auto_start_admin_row = {
                    let st_asa = this.state.clone();
                    Some(
                        setting_row(
                            &p,
                            cx.t("networksettings", "autoStartAsAdmin"),
                            cx.t("networksettings", "autoStartAsAdminDescription"),
                            toggle_pill(&p, "set-autostart-adm", auto_start_admin, move |cx| {
                                st_asa.update(cx, |s, cx| {
                                    s.persist_startup_settings(
                                        auto_start,
                                        !auto_start_admin,
                                        silent_start,
                                        cx,
                                    );
                                });
                            }),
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
                    .child(setting_row(
                        &p,
                        cx.t("networksettings", "autoStart"),
                        cx.t("networksettings", "autoStartDescription"),
                        toggle_pill(&p, "set-autostart", auto_start, move |cx| {
                            st_as.update(cx, |s, cx| {
                                s.persist_startup_settings(!auto_start, auto_start_admin, silent_start, cx);
                            });
                        }),
                    ))
                    .when_some(auto_start_admin_row, |col, row| col.child(row))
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
                                s.persist_startup_settings(auto_start, auto_start_admin, !silent_start, cx);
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
                        div().flex().justify_end().pt(px(2.0)).child(inline_save_btn(
                            &p,
                            "save-perf-nums",
                            cx.t("common", "save"),
                            cx.listener(|this, _, window, cx| {
                                let ci_lbl = cx.t("networksettings", "connectionInterval");
                                let Some(ci) = parse_u64_field(
                                    &this.conn_interval_input,
                                    500,
                                    15000,
                                    &ci_lbl,
                                    &this.state,
                                    cx,
                                ) else {
                                    return;
                                };
                                let ml_lbl = cx.t("networksettings", "maxLogs");
                                let Some(ml) = parse_u64_field(
                                    &this.max_logs_input,
                                    100,
                                    5000,
                                    &ml_lbl,
                                    &this.state,
                                    cx,
                                ) else {
                                    return;
                                };
                                let arm_lbl = cx.t("networksettings", "autoReleaseWindowMinutes");
                                let Some(arm) = parse_u64_field(
                                    &this.auto_release_mins_input,
                                    1,
                                    240,
                                    &arm_lbl,
                                    &this.state,
                                    cx,
                                ) else {
                                    return;
                                };
                                this.conn_interval_input
                                    .update(cx, |i, cx| i.set_value(ci.to_string(), window, cx));
                                this.max_logs_input
                                    .update(cx, |i, cx| i.set_value(ml.to_string(), window, cx));
                                this.auto_release_mins_input
                                    .update(cx, |i, cx| i.set_value(arm.to_string(), window, cx));
                                this.state.update(cx, |s, cx| {
                                    s.save_settings_with_toast(json!({
                                        "general": {
                                            "connectionInterval": ci,
                                            "maxLogs": ml,
                                            "autoReleaseWindowMinutes": arm
                                        }
                                    }), cx);
                                });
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
                        div().flex().justify_end().pt(px(2.0)).child(inline_save_btn(
                            &p,
                            "save-sub-nums",
                            cx.t("common", "save"),
                            cx.listener(|this, _, window, cx| {
                                let iv_lbl = cx.t("networksettings", "profileUpdateInterval");
                                let Some(iv) = parse_u64_field(
                                    &this.prof_upd_interval_input,
                                    5,
                                    10080,
                                    &iv_lbl,
                                    &this.state,
                                    cx,
                                ) else {
                                    return;
                                };
                                let mh_lbl = cx.t("networksettings", "profileStartupMaxAgeHours");
                                let Some(mh) = parse_u64_field(
                                    &this.prof_stale_hours_input,
                                    1,
                                    720,
                                    &mh_lbl,
                                    &this.state,
                                    cx,
                                ) else {
                                    return;
                                };
                                this.prof_upd_interval_input
                                    .update(cx, |i, cx| i.set_value(iv.to_string(), window, cx));
                                this.prof_stale_hours_input
                                    .update(cx, |i, cx| i.set_value(mh.to_string(), window, cx));
                                this.state.update(cx, |s, cx| {
                                    s.save_settings_with_toast(json!({
                                        "general": {
                                            "profileUpdateInterval": iv,
                                            "profileStartupMaxAgeHours": mh
                                        }
                                    }), cx);
                                });
                            }),
                        )),
                    )
            },
        )
    }
}
