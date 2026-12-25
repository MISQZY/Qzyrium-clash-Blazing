use super::SettingsPageView;
use crate::components::toolbar::outline_btn;
use crate::components::{badge_pill, lucide_icon, maybe_scroll_box, modal_backdrop, BadgeTone};
use crate::i18n::ActiveI18n;
use crate::theme::{ActiveQzyriumPalette, QzyriumPalette};
use gpui::{
    div, prelude::FluentBuilder as _, px, Context, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled,
};
use gpui_component::StyledExt;
use serde_json::json;
use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

thread_local! {
    static THEME_SWATCH_CACHE: RefCell<HashMap<String, (u64, [gpui::Hsla; 4])>> =
        RefCell::new(HashMap::new());
}

fn cached_theme_swatches(theme: &crate::theme::CustomThemePack) -> [gpui::Hsla; 4] {
    let mut hasher = DefaultHasher::new();
    match theme.mode {
        crate::theme::ThemeModeKind::Dark => 0u8.hash(&mut hasher),
        crate::theme::ThemeModeKind::Light => 1u8.hash(&mut hasher),
    }
    let mut entries: Vec<_> = theme.colors.iter().collect();
    entries.sort_unstable_by_key(|(k, _)| *k);
    for (k, v) in entries {
        k.hash(&mut hasher);
        v.hash(&mut hasher);
    }
    let fingerprint = hasher.finish();

    THEME_SWATCH_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some((cached_fp, swatches)) = cache.get(&theme.id) {
            if *cached_fp == fingerprint {
                return *swatches;
            }
        }
        let colors = QzyriumPalette::from_pack(theme);
        let swatches = [
            colors.background,
            colors.card,
            colors.primary,
            colors.foreground,
        ];
        cache.insert(theme.id.clone(), (fingerprint, swatches));
        swatches
    })
}

impl SettingsPageView {
    pub(super) fn pack_manager(
        &self,
        themes: bool,
        appearance: gpui::WindowAppearance,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let key = if themes {
            "customThemesTitle"
        } else {
            "customLocalizationTitle"
        };
        let open = self.expanded_groups.contains(key);
        let p = cx.palette().clone();
        let (count, active_theme_id, active_loc_id) = {
            let st = self.state.read(cx);
            let cnt = if themes {
                st.custom_themes.len()
            } else {
                st.custom_localizations.len()
            };
            let cur_theme = st.settings["general"]["theme"]
                .as_str()
                .unwrap_or("dark")
                .to_string();
            let cur_loc = st.settings["general"]["customLocalization"]
                .as_str()
                .map(String::from);
            (cnt, cur_theme, cur_loc)
        };
        let container = div()
            .flex()
            .flex_col()
            .ml(px(12.))
            .pl(px(12.))
            .mb(px(4.))
            .border_l_2()
            .border_color(if open {
                p.primary.opacity(0.45)
            } else {
                p.border.opacity(0.75)
            })
            .text_xs()
            .text_color(p.muted_foreground)
            .child(
                div()
                    .id(key)
                    .flex()
                    .items_center()
                    .justify_between()
                    .py(px(5.))
                    .px(px(6.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(move |el| {
                        el.bg(crate::theme::mix_hsla(p.muted, 0.45, p.card))
                            .text_color(p.foreground)
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.expanded_groups.remove(key) {
                            this.expanded_groups.insert(key);
                        }
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(cx.t("networksettings", key))
                            .when(count > 0, |el| {
                                el.child(
                                    badge_pill(
                                        &p,
                                        count.to_string(),
                                        BadgeTone::MutedSubtle,
                                        false,
                                    )
                                    .rounded(px(999.)),
                                )
                            }),
                    )
                    .child(lucide_icon(
                        if open {
                            "chevron-down"
                        } else {
                            "chevron-right"
                        },
                        px(14.),
                        p.muted_foreground,
                    )),
            );
        if !open {
            return container;
        }

        let mut actions = div().flex().flex_wrap().gap(px(8.));
        for upload in [false, true] {
            let state = self.state.clone();
            let label = if !upload {
                "downloadExample"
            } else if themes {
                "upload"
            } else {
                "uploadLocalization"
            };
            actions = actions.child(
                outline_btn(&p, SharedString::from(format!("{key}-{label}")), 28.0)
                    .rounded(px(6.))
                    .bg(p.card)
                    .on_click(move |_, _, cx| {
                        state.update(cx, |s, cx| match (themes, upload) {
                            (true, true) => s.import_custom_theme(appearance, cx),
                            (true, false) => s.download_theme_example(cx),
                            (false, true) => s.import_custom_localization(appearance, cx),
                            (false, false) => s.download_localization_example(cx),
                        })
                    })
                    .child(lucide_icon(
                        if upload { "upload" } else { "download" },
                        px(13.),
                        p.foreground,
                    ))
                    .child(cx.t("networksettings", label)),
            );
        }
        let mut body = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .pt(px(6.))
            .pb(px(4.))
            .px(px(6.))
            .when(!themes, |el| {
                el.child(
                    div()
                        .line_height(px(18.))
                        .child(cx.t("networksettings", "customLocalizationHint")),
                )
            })
            .child(actions);
        let state = self.state.read(cx);
        let mut list = div().w_full().flex().flex_col().gap(px(5.));
        let page_e = cx.entity();
        let row = |id: &str,
                   name: &str,
                   active: bool,
                   base_lang: Option<String>,
                   leading_icon: Option<&'static str>,
                   detail: gpui::Div| {
            let state_sel = self.state.clone();
            let page_del = page_e.clone();
            let id_sel = id.to_owned();
            let id_del = id.to_owned();
            let name_del = name.to_owned();
            let p_row = p.clone();
            div()
                .id(SharedString::from(format!("select-{key}-{id}")))
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap(px(8.))
                .px(px(10.))
                .py(px(5.))
                .bg(if active {
                    crate::theme::mix_hsla(p.primary, 0.14, p.card)
                } else {
                    crate::components::tonal_well_bg(&p)
                })
                .rounded(px(10.))
                .cursor_pointer()
                .hover(move |el| {
                    el.bg(crate::components::tonal_control_hover_bg(&p_row))
                })
                .on_click(move |_, _, cx| {
                    state_sel.update(cx, |s, cx| {
                        let mut next = s.settings.clone();
                        if themes {
                            next["general"]["theme"] = json!(id_sel);
                            s.apply_settings_snapshot(&next, appearance, cx);
                            s.save_settings_patch(json!({ "general": { "theme": id_sel } }), cx);
                        } else {
                            let base = base_lang.as_deref().unwrap_or("ru");
                            next["general"]["language"] = json!(base);
                            next["general"]["customLocalization"] = json!(id_sel);
                            let patch = json!({ "general": { "language": base, "customLocalization": id_sel } });
                            s.apply_settings_snapshot(&next, appearance, cx);
                            s.save_settings_patch(patch, cx);
                        }
                    });
                })
                .when_some(leading_icon, |el, icon_name| {
                    el.child(lucide_icon(
                        icon_name,
                        px(12.5),
                        if active {
                            p.primary
                        } else {
                            p.muted_foreground
                        },
                    ))
                })
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .truncate()
                        .font_medium()
                        .text_color(if active { p.primary } else { p.foreground })
                        .child(name.to_owned()),
                )
                .child(detail)
                .child(
                    div()
                        .id(SharedString::from(format!("delete-{key}-{id}")))
                        .flex_shrink_0()
                        .p(px(4.))
                        .rounded(px(4.))
                        .cursor_pointer()
                        .hover(move |el| el.bg(p.destructive.opacity(0.15)))
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            let id_for_del = id_del.clone();
                            let name_for_del = name_del.clone();
                            page_del.update(cx, |this, cx| {
                                this.state.update(cx, |s, cx| {
                                    s.open_delete_pack_dialog(
                                        themes,
                                        id_for_del,
                                        name_for_del,
                                        cx,
                                    );
                                });
                            });
                        })
                        .child(lucide_icon("trash", px(13.), p.destructive)),
                )
        };
        if themes && !state.custom_themes.is_empty() {
            let item_count = state.custom_themes.len();
            let active_ids: HashSet<&str> =
                state.custom_themes.iter().map(|t| t.id.as_str()).collect();
            THEME_SWATCH_CACHE.with(|cache| {
                cache
                    .borrow_mut()
                    .retain(|id, _| active_ids.contains(id.as_str()));
            });
            let mut dark_themes: Vec<&crate::theme::CustomThemePack> = state
                .custom_themes
                .iter()
                .filter(|t| t.mode == crate::theme::ThemeModeKind::Dark)
                .collect();
            let mut light_themes: Vec<&crate::theme::CustomThemePack> = state
                .custom_themes
                .iter()
                .filter(|t| t.mode == crate::theme::ThemeModeKind::Light)
                .collect();
            dark_themes.sort_by_key(|a| a.name.to_lowercase());
            light_themes.sort_by_key(|a| a.name.to_lowercase());

            let groups: [(&'static str, String, Vec<&crate::theme::CustomThemePack>); 2] = [
                ("moon", cx.t("networksettings", "dark"), dark_themes),
                ("sun", cx.t("networksettings", "light"), light_themes),
            ];
            let mut first_group = true;
            for (mode_icon, group_label, group_items) in groups {
                if group_items.is_empty() {
                    continue;
                }
                let header = div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap(px(5.))
                    .px(px(4.))
                    .pt(if first_group { px(0.) } else { px(6.) })
                    .pb(px(1.))
                    .child(lucide_icon(mode_icon, px(11.5), p.muted_foreground))
                    .child(
                        div()
                            .text_size(px(10.5))
                            .font_semibold()
                            .text_color(p.muted_foreground)
                            .child(group_label),
                    )
                    .child(
                        badge_pill(
                            &p,
                            group_items.len().to_string(),
                            BadgeTone::MutedSubtle,
                            false,
                        )
                        .px(px(5.))
                        .py(px(0.5)),
                    );
                first_group = false;
                list = list.child(header);
                for theme in group_items {
                    let swatches = cached_theme_swatches(theme);
                    let preview = div()
                        .flex_shrink_0()
                        .flex()
                        .gap(px(4.))
                        .children(swatches.map(|color| {
                            div()
                                .size(px(14.))
                                .flex_shrink_0()
                                .rounded_full()
                                .bg(color)
                                .border_1()
                                .border_color(p.border.opacity(0.35))
                        }));
                    let is_active = active_theme_id == theme.id;
                    list = list.child(row(
                        &theme.id,
                        &theme.name,
                        is_active,
                        None,
                        Some(mode_icon),
                        preview,
                    ));
                }
            }
            body = body.child(maybe_scroll_box(
                SharedString::from(format!("{key}-list-wrap")),
                SharedString::from(format!("{key}-list")),
                item_count > 6,
                px(240.),
                list,
            ));
        } else if !themes && !state.custom_localizations.is_empty() {
            let item_count = state.custom_localizations.len();
            for loc in &state.custom_localizations {
                let locale = if loc.locale.is_empty() {
                    &loc.base_language
                } else {
                    &loc.locale
                };
                let is_active = active_loc_id.as_deref() == Some(loc.id.as_str());
                list = list.child(row(
                    &loc.id,
                    &loc.name,
                    is_active,
                    Some(loc.base_language.clone()),
                    None,
                    div()
                        .flex_shrink_0()
                        .max_w(px(140.0))
                        .truncate()
                        .text_size(px(10.))
                        .child(locale.clone()),
                ));
            }
            body = body.child(maybe_scroll_box(
                SharedString::from(format!("{key}-list-wrap")),
                SharedString::from(format!("{key}-list")),
                item_count > 6,
                px(220.),
                list,
            ));
        }
        container.child(body)
    }

    pub(super) fn render_delete_pack_dialog(
        &self,
        is_theme: bool,
        id: String,
        name: String,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        use crate::components::dialog::{
            dialog_action_btn, dialog_card, dialog_close_btn, dialog_footer, dialog_header,
            dialog_title_block, DialogBtnTone,
        };
        let p = cx.palette().clone();
        let appearance = window.appearance();
        let title_key = if is_theme {
            "customThemesTitle"
        } else {
            "customLocalizationTitle"
        };
        let title = cx.t("networksettings", title_key);
        let prompt = cx.t_args("networksettings", "deleteConfirm", &[("name", &name)]);
        let cancel_label = cx.t("networksettings", "cancel");
        let delete_label = cx.t("profiles", "delete");
        let state_close = self.state.clone();
        let state_cancel = self.state.clone();
        let state_confirm = self.state.clone();
        let closing_dialog = self.state.read(cx).closing_dialog;

        modal_backdrop(
            "pack-delete-backdrop",
            closing_dialog,
            dialog_card(&p, px(400.0), 14.0, px(20.0), px(14.0))
                .id("pack-delete-card")
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(dialog_header(
                    dialog_title_block(&p, title, None),
                    dialog_close_btn(&p, "pack-delete-close", move |cx| {
                        state_close.update(cx, |s, cx| {
                            s.close_active_modal(cx);
                        });
                    }),
                ))
                .child(
                    div()
                        .text_xs()
                        .line_height(px(18.0))
                        .text_color(p.muted_foreground)
                        .child(prompt),
                )
                .child(dialog_footer(
                    None,
                    [
                        dialog_action_btn(
                            &p,
                            "pack-delete-cancel",
                            cancel_label,
                            DialogBtnTone::Secondary,
                            move |_, _, cx| {
                                state_cancel.update(cx, |s, cx| {
                                    s.close_active_modal(cx);
                                });
                            },
                        )
                        .into_any_element(),
                        dialog_action_btn(
                            &p,
                            "pack-delete-confirm",
                            delete_label,
                            DialogBtnTone::Destructive,
                            move |_, _, cx| {
                                let id_c = id.clone();
                                state_confirm.update(cx, |s, cx| {
                                    s.pending_delete_pack = None;
                                    if is_theme {
                                        s.delete_custom_theme(id_c, appearance, cx);
                                    } else {
                                        s.delete_custom_localization(id_c, appearance, cx);
                                    }
                                });
                            },
                        )
                        .into_any_element(),
                    ],
                )),
        )
    }
}
