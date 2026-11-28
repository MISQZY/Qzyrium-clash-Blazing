//! NetworkSettingsPage, GeneralPreferencesPanel, NetworkSettingsPanel, ThemeSelect, and Tour trigger.

use crate::components::lucide_icon;
use crate::i18n::ActiveI18n;
use crate::state::AppState;
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    App, Entity, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    Window, div, px,
};
use gpui_component::StyledExt;
use gpui_component::switch::Switch;
use serde_json::json;

pub fn render_settings(
    state_entity: Entity<AppState>,
    _window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let p = cx.palette().clone();
    let s = state_entity.read(cx);
    let lang = s.settings["general"]["language"]
        .as_str()
        .unwrap_or("en")
        .to_string();
    let theme_pref = s.settings["general"]["theme"]
        .as_str()
        .unwrap_or("dark")
        .to_string();
    let sidebar_pos = s.settings["general"]["sidebarPosition"]
        .as_str()
        .unwrap_or("left")
        .to_string();
    let lite_dashboard = s.lite_dashboard;
    let tun_enabled = s.tun_enabled;
    let sys_proxy_enabled = s.sys_proxy_enabled;
    let mixed_port = s.settings["kernel"]["mixedPort"].as_u64().unwrap_or(7895);
    let controller_port = s.settings["kernel"]["controllerPort"]
        .as_u64()
        .unwrap_or(9095);

    let tour_ent = state_entity.clone();

    let pill_btn = |id: (&'static str, usize), label: String, active: bool| {
        div()
            .id(id)
            .px(px(12.0))
            .py(px(6.0))
            .rounded(px(8.0))
            .border_1()
            .border_color(if active { p.primary } else { p.border })
            .bg(if active {
                p.primary.opacity(0.14)
            } else {
                p.background
            })
            .text_xs()
            .font_medium()
            .text_color(if active { p.primary } else { p.foreground })
            .cursor_pointer()
            .child(label)
    };

    div()
        .id("settings-scroll")
        .size_full()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .px(px(24.0))
        .py(px(16.0))
        // Header
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xl()
                        .font_semibold()
                        .text_color(p.foreground)
                        .child(cx.t("common", "settings")),
                )
                .child(
                    div()
                        .id("settings-start-tour")
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .px(px(12.0))
                        .py(px(6.0))
                        .rounded(px(8.0))
                        .border_1()
                        .border_color(p.border)
                        .bg(p.card)
                        .text_xs()
                        .text_color(p.foreground)
                        .cursor_pointer()
                        .hover(move |st| st.bg(p.muted))
                        .on_click(move |_, _, cx| {
                            tour_ent.update(cx, |s, cx| {
                                s.tour_step = 0;
                                s.tour_open = true;
                                cx.notify();
                            });
                        })
                        .child(lucide_icon("sparkles", px(14.0), p.primary))
                        .child("Interactive Tour"),
                ),
        )
        // General Preferences Card
        .child(
            div()
                .p(px(18.0))
                .rounded(px(14.0))
                .border_1()
                .border_color(p.border)
                .bg(p.card)
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(
                    div()
                        .text_sm()
                        .font_semibold()
                        .text_color(p.foreground)
                        .child("Appearance & Interface"),
                )
                // Language
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.foreground)
                                .child(cx.t("common", "language")),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(6.0))
                                .child(
                                    pill_btn(("lang-en", 0), "English".into(), lang == "en")
                                        .on_click({
                                            let ent = state_entity.clone();
                                            move |_, window, cx| {
                                                ent.update(cx, |s, cx| {
                                                    s.save_settings_patch(
                                                        json!({ "general": { "language": "en" } }),
                                                        window,
                                                        cx,
                                                    );
                                                });
                                            }
                                        }),
                                )
                                .child(
                                    pill_btn(("lang-ru", 1), "Русский".into(), lang == "ru")
                                        .on_click({
                                            let ent = state_entity.clone();
                                            move |_, window, cx| {
                                                ent.update(cx, |s, cx| {
                                                    s.save_settings_patch(
                                                        json!({ "general": { "language": "ru" } }),
                                                        window,
                                                        cx,
                                                    );
                                                });
                                            }
                                        }),
                                ),
                        ),
                )
                // Theme
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.foreground)
                                .child(cx.t("common", "theme")),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(6.0))
                                .children(["dark", "light", "system"].into_iter().enumerate().map(
                                    |(i, th)| {
                                        let ent = state_entity.clone();
                                        let th_str = th.to_string();
                                        pill_btn(
                                            ("theme-opt", i),
                                            cx.t("common", th),
                                            theme_pref == th,
                                        )
                                        .on_click(move |_, window, cx| {
                                            ent.update(cx, |s, cx| {
                                                s.save_settings_patch(
                                                    json!({ "general": { "theme": th_str } }),
                                                    window,
                                                    cx,
                                                );
                                            });
                                        })
                                    },
                                )),
                        ),
                )
                // Sidebar Position
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.foreground)
                                .child("Sidebar Position"),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(6.0))
                                .children(
                                    ["left", "right", "top", "bottom"]
                                        .into_iter()
                                        .enumerate()
                                        .map(|(i, pos)| {
                                            let ent = state_entity.clone();
                                            let pos_str = pos.to_string();
                                            pill_btn(
                                                ("sb-pos", i),
                                                pos.to_uppercase(),
                                                sidebar_pos == pos,
                                            )
                                            .on_click(move |_, window, cx| {
                                                ent.update(cx, |s, cx| {
                                                    s.save_settings_patch(
                                                        json!({ "general": { "sidebarPosition": pos_str } }),
                                                        window,
                                                        cx,
                                                    );
                                                });
                                            })
                                        }),
                                ),
                        ),
                )
                // Lite Dashboard toggle
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_medium()
                                        .text_color(p.foreground)
                                        .child("Lite Dashboard"),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(p.muted_foreground)
                                        .child("Hide 3D Globe on Home page and center the control card"),
                                ),
                        )
                        .child(
                            Switch::new("lite-dash-switch")
                                .checked(lite_dashboard)
                                .on_click({
                                    let ent = state_entity.clone();
                                    move |checked, window, cx| {
                                        let val = *checked;
                                        ent.update(cx, |s, cx| {
                                            s.save_settings_patch(
                                                json!({ "general": { "liteDashboard": val } }),
                                                window,
                                                cx,
                                            );
                                        });
                                    }
                                }),
                        ),
                ),
        )
        // Network & Core Settings Card
        .child(
            div()
                .p(px(18.0))
                .rounded(px(14.0))
                .border_1()
                .border_color(p.border)
                .bg(p.card)
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(
                    div()
                        .text_sm()
                        .font_semibold()
                        .text_color(p.foreground)
                        .child("Network & Mihomo Core"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.foreground)
                                .child(cx.t("common", "sysproxy")),
                        )
                        .child(
                            Switch::new("sysproxy-switch")
                                .checked(sys_proxy_enabled)
                                .on_click({
                                    let ent = state_entity.clone();
                                    move |_, _, cx| {
                                        ent.update(cx, |s, cx| s.toggle_sys_proxy(cx));
                                    }
                                }),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.foreground)
                                .child(cx.t("common", "tun")),
                        )
                        .child(
                            Switch::new("tun-switch")
                                .checked(tun_enabled)
                                .on_click({
                                    let ent = state_entity.clone();
                                    move |checked, window, cx| {
                                        let val = *checked;
                                        ent.update(cx, |s, cx| {
                                            s.save_settings_patch(
                                                json!({ "kernel": { "tun": { "enable": val } } }),
                                                window,
                                                cx,
                                            );
                                        });
                                    }
                                }),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .pt(px(8.0))
                        .border_t_1()
                        .border_color(p.border)
                        .text_xs()
                        .text_color(p.muted_foreground)
                        .child(format!(
                            "Mixed Port: {}   •   Controller API Port: {}",
                            mixed_port, controller_port
                        )),
                ),
        )
}
