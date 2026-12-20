use super::ProfilesPageView;
use crate::components::dialog::{
    dialog_close_btn, dialog_footer, dialog_header, dialog_title_block, large_dialog_card,
};
use crate::components::diff_viewer::{
    DiffPaneIds, diff_pane_frame, render_diff_pane, render_sbs_column_headers,
};
use crate::components::form::checkbox_toggle;
use crate::components::toolbar::toolbar_btn;
use crate::components::{copy_with_toast, modal_backdrop};
use crate::i18n::ActiveI18n;
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    Context, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window,
    prelude::FluentBuilder as _, px,
};

impl ProfilesPageView {
    pub(super) fn render_config_diff_dialog(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let (raw, rendered) = {
            let s = self.state.read(cx);
            (
                s.profiles_ui.diff_raw.clone(),
                s.profiles_ui.diff_rendered.clone(),
            )
        };
        self.config_diff_cache.sync(&raw, &rendered);
        let side_by_side = self.config_diff_side_by_side;
        let st_close = self.state.clone();
        let st_copy = self.state.clone();
        let st_line_copy = self.state.clone();
        let view_sbs = cx.entity().clone();
        let copied_msg = cx.t("connections", "copied");
        let rendered_copy = rendered.clone();

        modal_backdrop(
            "diff-backdrop",
            self.state.read(cx).closing_dialog,
            large_dialog_card(&p, window)
            .child(
                dialog_header(
                    dialog_title_block(&p, cx.t("networksettings", "configPreviewDiff"), None),
                    dialog_close_btn(&p, "diff-close-x", move |cx| {
                        st_close.update(cx, |s, cx| {
                            s.close_active_modal(cx);
                        });
                    }),
                )
                .flex_shrink_0()
                .pb(px(10.0))
                .border_b_1()
                .border_color(p.border.opacity(0.6)),
            )
            .when(side_by_side, |dlg| {
                dlg.child(render_sbs_column_headers(
                    &p,
                    cx.t("networksettings", "configPreviewOriginal"),
                    cx.t("networksettings", "configPreviewYaml"),
                ))
            })
            .child(
                diff_pane_frame(&p, 8.0, 8.0)
                    .child(render_diff_pane(
                        DiffPaneIds {
                            list: if side_by_side {
                                "prof-config-diff-sbs"
                            } else {
                                "prof-config-diff-list"
                            },
                            row: "cd-dl",
                            sbs_left: "cd-sbs-l",
                            sbs_right: "cd-sbs-r",
                        },
                        &self.config_diff_cache,
                        side_by_side,
                        &p,
                        st_line_copy,
                        copied_msg,
                    )),
            )
            .child(
                dialog_footer(
                    Some(
                        checkbox_toggle(
                            &p,
                            "diff-sbs",
                            side_by_side,
                            cx.t("profiles", "sideBySide"),
                            move |cx| {
                                view_sbs.update(cx, |this, cx| {
                                    this.config_diff_side_by_side = !this.config_diff_side_by_side;
                                    cx.notify();
                                });
                            },
                        )
                        .into_any_element(),
                    ),
                    [toolbar_btn(&p, "diff-copy", Some("copy"), cx.t("connections", "copy"))
                        .text_color(p.foreground)
                        .on_click(move |_, _, cx| {
                            let copied = cx.t("connections", "copied");
                            copy_with_toast(&st_copy, rendered_copy.clone(), copied, cx);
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
