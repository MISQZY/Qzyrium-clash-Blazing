use super::SettingsPageView;
use crate::components::dialog::{dialog_card, dialog_close_btn};
use crate::components::diff_viewer::{DiffPaneIds, render_diff_pane, render_yaml_lines_pane};
use crate::components::form::pill_btn;
use crate::components::{copy_with_toast, modal_backdrop};
use crate::i18n::ActiveI18n;
use crate::theme::ActiveQzyriumPalette;
use gpui::{Context, IntoElement, ParentElement, Styled, div, prelude::FluentBuilder as _, px};
use gpui_component::StyledExt;

impl SettingsPageView {
    pub(super) fn render_config_preview_dialog(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let (show_diff, side_by_side, yaml, raw) = {
            let s = self.state.read(cx);
            (
                s.config_preview_diff,
                s.config_preview_side_by_side,
                s.config_preview_yaml.clone(),
                s.config_preview_raw.clone(),
            )
        };
        let st_close = self.state.clone();
        let st_tab1 = self.state.clone();
        let st_tab2 = self.state.clone();
        let st_sbs = self.state.clone();
        let st_copy = self.state.clone();
        let st_line_copy = self.state.clone();
        let copied_msg = cx.t("connections", "copied");
        let yaml_for_copy = yaml.clone();

        if show_diff {
            self.preview_diff_cache.sync(&raw, yaml.as_ref());
        } else {
            self.preview_yaml_cache.sync(yaml.as_ref());
        }

        modal_backdrop(
            "cfg-prev-backdrop",
            self.state.read(cx).closing_dialog,
            dialog_card(&p, px(860.0), 14.0, px(20.0), px(12.0))
                .h(px(620.0))
                .max_h_full()
                .child(
                    div()
                        .flex_shrink_0()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_base()
                                .font_semibold()
                                .text_color(p.foreground)
                                .child(cx.t("networksettings", "configPreviewTitle")),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(px(8.0))
                                .child(pill_btn(
                                    &p,
                                    "cp-copy",
                                    cx.t("connections", "copy"),
                                    false,
                                    move |cx| {
                                        let copied = cx.t("connections", "copied");
                                        copy_with_toast(&st_copy, yaml_for_copy.to_string(), copied, cx);
                                    },
                                ))
                                .child(pill_btn(
                                    &p,
                                    "cp-yaml",
                                    cx.t("networksettings", "configPreviewYaml"),
                                    !show_diff,
                                    move |cx| {
                                        st_tab1.update(cx, |s, cx| {
                                            s.config_preview_diff = false;
                                            cx.notify();
                                        });
                                    },
                                ))
                                .child(pill_btn(
                                    &p,
                                    "cp-diff",
                                    cx.t("networksettings", "configPreviewDiff"),
                                    show_diff,
                                    move |cx| {
                                        st_tab2.update(cx, |s, cx| {
                                            s.config_preview_diff = true;
                                            cx.notify();
                                        });
                                    },
                                ))
                                .when(show_diff, |bar| {
                                    bar.child(pill_btn(
                                        &p,
                                        "cp-sbs",
                                        cx.t("profiles", "sideBySide"),
                                        side_by_side,
                                        move |cx| {
                                            st_sbs.update(cx, |s, cx| {
                                                s.config_preview_side_by_side =
                                                    !s.config_preview_side_by_side;
                                                cx.notify();
                                            });
                                        },
                                    ))
                                })
                                .child(dialog_close_btn(&p, "cp-close", move |cx| {
                                    st_close.update(cx, |s, cx| {
                                        s.close_active_modal(cx);
                                    });
                                })),
                        ),
                )
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h(px(0.0))
                        .p(px(10.0))
                        .rounded(px(9.0))
                        .bg(p.background)
                        .border_1()
                        .border_color(p.border)
                        .overflow_hidden()
                        .when(!show_diff, |c| {
                            c.child(render_yaml_lines_pane(
                                "cp-yaml-list",
                                "cp-yl",
                                &self.preview_yaml_cache,
                                &p,
                                st_line_copy.clone(),
                                copied_msg.clone(),
                            ))
                        })
                        .when(show_diff, |c| {
                            c.child(render_diff_pane(
                                DiffPaneIds {
                                    list: if side_by_side { "cp-diff-sbs" } else { "cp-diff-list" },
                                    row: "cp-dl",
                                    sbs_left: "cp-sbs-l",
                                    sbs_right: "cp-sbs-r",
                                },
                                &self.preview_diff_cache,
                                side_by_side,
                                &p,
                                st_line_copy.clone(),
                                copied_msg.clone(),
                            ))
                        }),
                ),
        )
    }
}
