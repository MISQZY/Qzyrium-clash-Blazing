use super::SettingsPageView;
use crate::components::dialog::{dialog_close_btn, dialog_footer, dialog_header};
use crate::components::diff_viewer::{
    diff_pane_frame, render_diff_pane, render_sbs_column_headers, render_yaml_lines_pane,
    DiffPaneIds,
};
use crate::components::form::checkbox_toggle;
use crate::components::toolbar::toolbar_btn_el;
use crate::components::{copy_with_feedback, flag_text, lucide_icon, modal_backdrop};
use crate::i18n::ActiveI18n;
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    div, prelude::FluentBuilder as _, px, Context, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window,
};
use gpui_component::StyledExt;

impl SettingsPageView {
    pub(super) fn render_config_preview_dialog(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let (show_diff, side_by_side, yaml, raw, profile_name) = {
            let s = self.state.read(cx);
            (
                s.config_preview_diff,
                s.config_preview_side_by_side,
                s.config_preview_yaml.clone(),
                s.config_preview_raw.clone(),
                s.active_profile().map(|prof| prof.name.clone()),
            )
        };
        let st_close = self.state.clone();
        let st_diff = self.state.clone();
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

        let content_size = crate::components::content_viewport_size(self.state.read(cx), window);
        modal_backdrop(
            "cfg-prev-backdrop",
            self.state.read(cx).closing_dialog,
            crate::components::dialog::large_dialog_card_for(&p, content_size)
                .child(
                    dialog_header(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(3.0))
                            .min_w(px(0.0))
                            .child(
                                div()
                                    .text_base()
                                    .font_semibold()
                                    .text_color(p.foreground)
                                    .child(cx.t("networksettings", "configPreviewTitle")),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(p.muted_foreground)
                                    .child(cx.t("networksettings", "configPreviewHint")),
                            )
                            .when_some(profile_name.filter(|n| !n.is_empty()), |col, name| {
                                col.child(
                                    div()
                                        .text_xs()
                                        .font_medium()
                                        .text_color(p.muted_foreground)
                                        .truncate()
                                        .child(flag_text(&name)),
                                )
                            }),
                        dialog_close_btn(&p, "cp-close", move |cx| {
                            st_close.update(cx, |s, cx| {
                                s.close_active_modal(cx);
                            });
                        }),
                    )
                    .items_start()
                    .flex_shrink_0()
                    .pb(px(10.0))
                    .border_b_1()
                    .border_color(p.border.opacity(0.6)),
                )
                .when(show_diff && side_by_side, |dlg| {
                    dlg.child(render_sbs_column_headers(
                        &p,
                        cx.t("networksettings", "configPreviewOriginal"),
                        cx.t("networksettings", "configPreviewYaml"),
                    ))
                })
                .child(
                    diff_pane_frame(&p, 10.0, 9.0)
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
                                    list: if side_by_side {
                                        "cp-diff-sbs"
                                    } else {
                                        "cp-diff-list"
                                    },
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
                )
                .child(
                    dialog_footer(
                        Some(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap_x(px(14.0))
                                .gap_y(px(6.0))
                                .child(checkbox_toggle(
                                    &p,
                                    "cp-diff",
                                    show_diff,
                                    cx.t("networksettings", "configPreviewDiff"),
                                    move |cx| {
                                        st_diff.update(cx, |s, cx| {
                                            s.config_preview_diff = !s.config_preview_diff;
                                            cx.notify();
                                        });
                                    },
                                ))
                                .when(show_diff, |bar| {
                                    bar.child(checkbox_toggle(
                                        &p,
                                        "cp-sbs",
                                        side_by_side,
                                        cx.t("profiles", "sideBySide"),
                                        move |cx| {
                                            st_sbs.update(cx, |s, cx| {
                                                s.config_preview_side_by_side =
                                                    !s.config_preview_side_by_side;
                                                cx.notify();
                                            });
                                        },
                                    ))
                                })
                                .into_any_element(),
                        ),
                        [{
                            let cfg_copied = self.state.read(cx).is_copied("cfg:copy");
                            toolbar_btn_el(
                                &p,
                                "cp-copy",
                                None,
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(lucide_icon(
                                        if cfg_copied { "check" } else { "copy" },
                                        px(14.0),
                                        if cfg_copied {
                                            p.success
                                        } else {
                                            p.muted_foreground
                                        },
                                    ))
                                    .child(cx.t("connections", "copy")),
                            )
                            .when(cfg_copied, |b| b.border_color(p.success.opacity(0.45)))
                            .text_color(if cfg_copied { p.success } else { p.foreground })
                            .on_click(move |_, _, cx| {
                                let copied = cx.t("connections", "copied");
                                copy_with_feedback(
                                    &st_copy,
                                    "cfg:copy",
                                    yaml_for_copy.to_string(),
                                    copied,
                                    cx,
                                );
                            })
                            .into_any_element()
                        }],
                    )
                    .pt(px(8.0))
                    .border_t_1()
                    .border_color(p.border.opacity(0.4)),
                ),
        )
    }
}
