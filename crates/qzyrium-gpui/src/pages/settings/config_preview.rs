use super::SettingsPageView;
use crate::components::dialog::{dialog_card, dialog_close_btn, dialog_footer, dialog_header};
use crate::components::diff_viewer::{DiffPaneIds, render_diff_pane, render_yaml_lines_pane};
use crate::components::form::switch_toggle;
use crate::components::toolbar::toolbar_btn;
use crate::components::{copy_with_toast, flag_text, modal_backdrop};
use crate::i18n::ActiveI18n;
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    Context, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder as _, px,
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

        let vw = window.viewport_size().width;
        let vh = window.viewport_size().height;

        modal_backdrop(
            "cfg-prev-backdrop",
            self.state.read(cx).closing_dialog,
            dialog_card(
                &p,
                (vw * 0.96).min(px(1152.0)),
                12.0,
                px(if vw < px(640.0) { 16.0 } else { 20.0 }),
                px(12.0),
            )
            .h(vh * 0.92)
            .max_h_full()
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
                dlg.child(
                    div()
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .px(px(4.0))
                        .text_xs()
                        .font_medium()
                        .text_color(p.muted_foreground)
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .truncate()
                                .child(cx.t("networksettings", "configPreviewOriginal")),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .truncate()
                                .child(cx.t("networksettings", "configPreviewYaml")),
                        ),
                )
            })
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
                            .child(switch_toggle(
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
                                bar.child(switch_toggle(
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
                    [toolbar_btn(&p, "cp-copy", Some("copy"), cx.t("connections", "copy"))
                        .text_color(p.foreground)
                        .on_click(move |_, _, cx| {
                            let copied = cx.t("connections", "copied");
                            copy_with_toast(&st_copy, yaml_for_copy.to_string(), copied, cx);
                        })
                        .into_any_element()],
                )
                .pt(px(8.0))
                .border_t_1()
                .border_color(p.border.opacity(0.4)),
            ),
        )
    }
}
