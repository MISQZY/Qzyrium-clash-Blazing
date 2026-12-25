use super::super::SettingsPageView;
use crate::components::form::{
    icon_select, setting_row, setting_toggle_row, settings_select, toggle_pill_disabled,
};
use crate::components::toolbar::outline_btn;
use crate::components::{app_tooltip, info_tooltip_icon, lucide_icon};
use crate::i18n::ActiveI18n;
use crate::state::SidebarPosition;
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    div, prelude::FluentBuilder as _, px, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled,
};
use gpui_component::slider::Slider;
use gpui_component::StyledExt;
use serde_json::json;

impl SettingsPageView {
    pub(in crate::pages::settings) fn render_interface_group(
        &mut self,
        appearance: gpui::WindowAppearance,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        #[cfg(windows)]
        let (
            sb_pos,
            lite_dash,
            globe_twinkle,
            seasonal_themes,
            custom_themes,
            custom_locs,
            lang,
            theme_pref,
            selected_loc,
            tray_hover,
        ) = {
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
                s.globe_twinkle,
                s.seasonal_themes,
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
                s.settings["general"]["language"]
                    .as_str()
                    .unwrap_or("ru")
                    .to_string(),
                s.settings["general"]["theme"]
                    .as_str()
                    .unwrap_or("dark")
                    .to_string(),
                s.settings["general"]["customLocalization"]
                    .as_str()
                    .map(String::from),
                s.settings["general"]["trayHoverMode"]
                    .as_str()
                    .unwrap_or("window")
                    .to_string(),
            )
        };
        #[cfg(not(windows))]
        let (
            sb_pos,
            lite_dash,
            globe_twinkle,
            seasonal_themes,
            custom_themes,
            custom_locs,
            lang,
            theme_pref,
            selected_loc,
        ) = {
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
                s.globe_twinkle,
                s.seasonal_themes,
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
                s.settings["general"]["language"]
                    .as_str()
                    .unwrap_or("ru")
                    .to_string(),
                s.settings["general"]["theme"]
                    .as_str()
                    .unwrap_or("dark")
                    .to_string(),
                s.settings["general"]["customLocalization"]
                    .as_str()
                    .map(String::from),
            )
        };

        self.render_group_card(
            "interface",
            cx.t("networksettings", "interfaceGroup"),
            cx,
            |this, cx| {
                let st_lang = this.state.clone();
                let st_seasonal = this.state.clone();
                let st_theme = this.state.clone();
                let st_pos = this.state.clone();
                let st_lite = this.state.clone();
                let st_twinkle = this.state.clone();
                let active_seasonal = qzyrium_core::active_seasonal_theme_today();
                let seasonal_overriding = seasonal_themes && active_seasonal.is_some();
                let seasonal_desc = cx.t("networksettings", "seasonalThemesDescription");
                let theme_hint = if seasonal_overriding {
                    cx.t("networksettings", "themeOverriddenBySeasonal")
                } else {
                    cx.t(
                        "networksettings",
                        "followYourSystemThemeOrChooseOneExplicitly",
                    )
                };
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
                    .child(setting_toggle_row(
                        &p,
                        "set-seasonal-themes",
                        cx.t("networksettings", "seasonalThemes"),
                        seasonal_desc,
                        seasonal_themes,
                        move |cx| {
                            st_seasonal.update(cx, |s, cx| {
                                let next_val = !s.seasonal_themes;
                                let mut next = s.settings.clone();
                                next["general"]["seasonalThemes"] = json!(next_val);
                                s.apply_settings_snapshot(&next, appearance, cx);
                                s.save_settings_patch(
                                    json!({ "general": { "seasonalThemes": next_val } }),
                                    cx,
                                );
                                cx.notify();
                            });
                        },
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .when(seasonal_overriding, |el| el.opacity(0.6))
                                    .child(setting_row(
                                        &p,
                                        cx.t("networksettings", "themeLabel"),
                                        theme_hint,
                                        icon_select(
                                            &p,
                                            "set-theme",
                                            theme_pref.clone(),
                                            themes,
                                            move |val, cx| {
                                                st_theme.update(cx, |s, cx| {
                                                    let mut next = s.settings.clone();
                                                    next["general"]["theme"] = json!(val);
                                                    s.apply_settings_snapshot(
                                                        &next, appearance, cx,
                                                    );
                                                    s.save_settings_patch(
                                                        json!({"general":{"theme":val}}),
                                                        cx,
                                                    );
                                                });
                                            },
                                        ),
                                    )),
                            )
                            .child(this.pack_manager(true, appearance, cx)),
                    )
                    // Page Background: file picker + reset icon + pre-baked blur slider + display toggle
                    .child({
                        let s_bg = this.state.read(cx);
                        let has_custom_bg = s_bg.custom_background_path.is_some();
                        let has_bg = s_bg.has_any_background_source();
                        let bg_loading = s_bg.background_loading;
                        let bg_enabled = s_bg.background_enabled;
                        let bg_controls_active = has_bg && bg_enabled;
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
                                    .items_center()
                                    .gap(px(5.0))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_medium()
                                            .text_color(p.foreground)
                                            .child(cx.t("networksettings", "pageBackground")),
                                    )
                                    .child(info_tooltip_icon(
                                        &p,
                                        "setting-help-page-background",
                                        cx.t("networksettings", "pageBackgroundHint"),
                                    )),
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
                                        outline_btn(&p, "set-bg-pick", 30.0)
                                            .px(px(9.0))
                                            .when(bg_loading, |b| b.opacity(0.5).cursor_default())
                                            .when(!bg_loading, |b| {
                                                b.on_click(move |_, _, cx| {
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
                                                .rounded_full()
                                                .bg(crate::theme::mix_hsla(
                                                    p.destructive,
                                                    0.14,
                                                    p.card,
                                                ))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .cursor_pointer()
                                                .tooltip(app_tooltip(clear_tip))
                                                .hover(move |st| {
                                                    st.bg(crate::theme::mix_hsla(
                                                        p.destructive,
                                                        0.22,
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
                                            .rounded(px(10.0))
                                            .bg(crate::components::tonal_well_bg(&p))
                                            .flex()
                                            .items_center()
                                            .gap(px(6.0))
                                            .tooltip(app_tooltip(blur_tip))
                                            .when(!bg_controls_active, |el| el.opacity(0.45))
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
                                                            .disabled(!bg_controls_active),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .min_w(px(58.0))
                                                    .flex_shrink_0()
                                                    .whitespace_nowrap()
                                                    .text_right()
                                                    .font_family(crate::theme::mono_font(cx))
                                                    .text_size(px(11.0))
                                                    .text_color(p.muted_foreground)
                                                    .child(cx.t_args(
                                                        "networksettings",
                                                        "backgroundBlurValue",
                                                        &[("value", &bg_blur.to_string())],
                                                    )),
                                            ),
                                    )
                                    .child(toggle_pill_disabled(
                                        &p,
                                        "set-bg-enabled",
                                        bg_enabled,
                                        !has_bg,
                                        move |cx| {
                                            st_toggle.update(cx, |s, cx| {
                                                s.set_background_enabled(
                                                    !s.background_enabled,
                                                    cx,
                                                );
                                            });
                                        },
                                    )),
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
                    .child(setting_toggle_row(
                        &p,
                        "set-lite",
                        cx.t("networksettings", "liteDashboard"),
                        cx.t("networksettings", "liteDashboardDescription"),
                        lite_dash,
                        move |cx| {
                            st_lite.update(cx, |s, cx| {
                                let next = !s.lite_dashboard;
                                s.lite_dashboard = next;
                                if next {
                                    s.clear_traffic_history();
                                } else {
                                    s.ensure_globe_origin(cx);
                                    s.recompute_globe_locations(cx);
                                }
                                s.save_settings_patch(
                                    json!({ "general": { "liteDashboard": next } }),
                                    cx,
                                );
                                cx.notify();
                            });
                        },
                    ))
                    .child(setting_toggle_row(
                        &p,
                        "set-globe-twinkle",
                        cx.t("networksettings", "globeTwinkle"),
                        cx.t("networksettings", "globeTwinkleDescription"),
                        globe_twinkle,
                        move |cx| {
                            st_twinkle.update(cx, |s, cx| {
                                let next = !s.globe_twinkle;
                                s.globe_twinkle = next;
                                s.save_settings_patch(
                                    json!({ "general": { "globeTwinkle": next } }),
                                    cx,
                                );
                                cx.notify();
                            });
                        },
                    ))
                    .when_some(tray_hover_row, |col, row| col.child(row))
            },
        )
    }
}
