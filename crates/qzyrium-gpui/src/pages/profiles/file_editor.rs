use super::ProfilesPageView;
use crate::components::dialog::{
    DialogBtnTone, dialog_action_btn, dialog_cancel_btn, dialog_card, dialog_close_btn,
    dialog_footer, dialog_header, dialog_title_block,
};
use crate::components::diff_viewer::{DiffPaneIds, render_diff_pane};
use crate::components::{lucide_icon, modal_backdrop};
use crate::i18n::ActiveI18n;
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    Window, div, prelude::FluentBuilder as _, px,
};
use gpui_component::input::Editor;

impl ProfilesPageView {
    pub(super) fn render_file_editor_dialog(&mut self, id: String, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let s = self.state.read(cx);
        let show_diff = s.profiles_ui.editor_show_diff;
        let side_by_side = s.profiles_ui.editor_side_by_side;
        let orig = &s.profiles_ui.editor_original;
        let custom_rules_count = s
            .profiles_ui
            .items
            .iter()
            .find(|prof| prof.id == id)
            .map(|prof| prof.custom_rules.iter().filter(|r| !r.is_deleted).count())
            .unwrap_or(0);
        let st_close = self.state.clone();
        let st_cancel = self.state.clone();
        let st_diff_toggle = self.state.clone();
        let st_sbs_toggle = self.state.clone();
        let st_line_copy = self.state.clone();
        let copied_msg = cx.t("connections", "copied");

        modal_backdrop(
            "file-editor-backdrop",
            self.state.read(cx).closing_dialog,
            dialog_card(
                &p,
                (window.viewport_size().width * 0.96).min(px(1152.0)),
                12.0,
                px(if window.viewport_size().width < px(640.) {
                    16.
                } else {
                    20.
                }),
                px(12.0),
            )
            .h(window.viewport_size().height * 0.92)
            .max_h_full()
            .child(dialog_header(
                dialog_title_block(&p, cx.t("profiles", "editProfileFile"), None),
                dialog_close_btn(&p, "file-ed-x", move |cx| {
                    st_close.update(cx, |s, cx| {
                        s.close_active_modal(cx);
                    });
                }),
            ))
                    .when(custom_rules_count > 0, |dlg| {
                        let cnt_s = custom_rules_count.to_string();
                        dlg.child(
                            div()
                                .px(px(10.0))
                                .py(px(6.0))
                                .rounded(px(7.0))
                                .bg(p.primary.opacity(0.08))
                                .border_1()
                                .border_color(p.primary.opacity(0.25))
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .text_xs()
                                .text_color(p.foreground)
                                .child(lucide_icon("info", px(14.0), p.primary))
                                .child(cx.t_args("profiles", "customRulesOverlayHint", &[("count", &cnt_s)])),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_h(px(0.0))
                            .when(!show_diff, |c| {
                                c.child(Editor::new(&self.file_editor_input).h_full())
                            })
                            .when(show_diff, |c| {
                                let current = self.file_editor_input.read(cx).value().to_string();
                                self.file_diff_cache.sync(orig, &current);
                                c.child(
                                    div()
                                        .relative()
                                        .size_full()
                                        .p(px(8.0))
                                        .rounded(px(8.0))
                                        .bg(p.background)
                                        .border_1()
                                        .border_color(p.border)
                                        .overflow_hidden()
                                        .child(render_diff_pane(
                                            DiffPaneIds {
                                                list: if side_by_side { "file-ed-diff-sbs" } else { "file-ed-diff-list" },
                                                row: "fe-dl",
                                                sbs_left: "fe-sbs-l",
                                                sbs_right: "fe-sbs-r",
                                            },
                                            &self.file_diff_cache,
                                            side_by_side,
                                            &p,
                                            st_line_copy.clone(),
                                            copied_msg.clone(),
                                        )),
                                )
                            }),
                    )
            .child(dialog_footer(
                Some(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .id("file-ed-show-diff")
                                .px(px(10.0))
                                .py(px(6.0))
                                .rounded(px(7.0))
                                .bg(if show_diff {
                                    p.primary.opacity(0.15)
                                } else {
                                    p.muted
                                })
                                .text_xs()
                                .text_color(if show_diff {
                                    p.primary
                                } else {
                                    p.foreground
                                })
                                .cursor_pointer()
                                .on_click(move |_, _, cx| {
                                    st_diff_toggle.update(cx, |s, cx| {
                                        s.profiles_ui.editor_show_diff =
                                            !s.profiles_ui.editor_show_diff;
                                        cx.notify();
                                    });
                                })
                                .child(cx.t("profiles", "showChanges")),
                        )
                        .when(show_diff, |bar| {
                            bar.child(
                                div()
                                    .id("file-ed-sbs")
                                    .px(px(10.0))
                                    .py(px(6.0))
                                    .rounded(px(7.0))
                                    .bg(if side_by_side {
                                        p.primary.opacity(0.15)
                                    } else {
                                        p.muted
                                    })
                                    .text_xs()
                                    .text_color(if side_by_side {
                                        p.primary
                                    } else {
                                        p.foreground
                                    })
                                    .cursor_pointer()
                                    .on_click(move |_, _, cx| {
                                        st_sbs_toggle.update(cx, |s, cx| {
                                            s.profiles_ui.editor_side_by_side =
                                                !s.profiles_ui.editor_side_by_side;
                                            cx.notify();
                                        });
                                    })
                                    .child(cx.t("profiles", "sideBySide")),
                            )
                        })
                        .into_any_element(),
                ),
                [
                    dialog_cancel_btn(&p, "file-ed-cancel", cx.t("profiles", "cancel"), st_cancel)
                        .into_any_element(),
                    dialog_action_btn(
                        &p,
                        "file-ed-save",
                        cx.t("profiles", "saveAndApply"),
                        DialogBtnTone::Primary,
                        cx.listener(move |this, _, _, cx| {
                            let yaml = this.file_editor_input.read(cx).value().to_string();
                            this.state.update(cx, |s, cx| {
                                s.save_profile_editor(id.clone(), yaml, cx);
                            });
                        }),
                    )
                    .into_any_element(),
                ],
            )),
        )
    }
}
