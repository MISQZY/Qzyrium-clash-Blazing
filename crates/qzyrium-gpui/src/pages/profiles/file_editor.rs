use super::ProfilesPageView;
use crate::components::dialog::{
    dialog_action_btn, dialog_close_btn, dialog_footer, dialog_header, dialog_title_block,
    discard_confirm_footer_controls, large_dialog_card_for, DialogBtnTone,
};
use crate::components::diff_viewer::{
    diff_pane_frame, render_diff_pane, render_sbs_column_headers, DiffPaneIds,
};
use crate::components::form::checkbox_toggle;
use crate::components::{lucide_icon, modal_backdrop};
use crate::i18n::ActiveI18n;
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    div, prelude::FluentBuilder as _, px, Context, IntoElement, ParentElement, Styled, Window,
};
use gpui_component::input::Editor;

impl ProfilesPageView {
    pub(super) fn render_file_editor_dialog(
        &mut self,
        id: String,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let s = self.state.read(cx);
        let show_diff = s.profiles_ui.editor_show_diff;
        let side_by_side = s.profiles_ui.editor_side_by_side;
        let saving = s.profiles_ui.editor_saving;
        let orig = &s.profiles_ui.editor_original;
        let custom_rules_count = s
            .profiles_ui
            .items
            .iter()
            .find(|prof| prof.id == id)
            .map(|prof| prof.custom_rules.iter().filter(|r| !r.is_deleted).count())
            .unwrap_or(0);
        let discard_confirm = self.file_editor_discard_confirm;
        let view_close = cx.entity().clone();
        let st_diff_toggle = self.state.clone();
        let st_sbs_toggle = self.state.clone();
        let st_line_copy = self.state.clone();
        let copied_msg = cx.t("connections", "copied");

        let content_size = crate::components::content_viewport_size(self.state.read(cx), window);
        modal_backdrop(
            "file-editor-backdrop",
            self.state.read(cx).closing_dialog,
            large_dialog_card_for(&p, content_size)
                .child(
                    dialog_header(
                        dialog_title_block(&p, cx.t("profiles", "editProfileFile"), None),
                        dialog_close_btn(&p, "file-ed-x", move |cx| {
                            view_close.update(cx, |this, cx| {
                                if this.is_file_editor_dirty(cx)
                                    && !this.file_editor_discard_confirm
                                {
                                    this.file_editor_discard_confirm = true;
                                    cx.notify();
                                } else {
                                    this.file_editor_discard_confirm = false;
                                    this.state.update(cx, |s, cx| {
                                        s.close_active_modal(cx);
                                    });
                                }
                            });
                        }),
                    )
                    .flex_shrink_0()
                    .pb(px(10.0))
                    .border_b_1()
                    .border_color(p.border.opacity(0.6)),
                )
                .when(custom_rules_count > 0, |dlg| {
                    let cnt_s = custom_rules_count.to_string();
                    dlg.child(
                        div()
                            .flex_shrink_0()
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
                            .child(div().flex_1().min_w(px(0.0)).child(cx.t_args(
                                "profiles",
                                "customRulesOverlayHint",
                                &[("count", &cnt_s)],
                            ))),
                    )
                })
                .when(show_diff && side_by_side, |dlg| {
                    dlg.child(render_sbs_column_headers(
                        &p,
                        cx.t("networksettings", "configPreviewOriginal"),
                        cx.t("networksettings", "configPreviewYaml"),
                    ))
                })
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .min_h(px(0.0))
                        .when(!show_diff, |c| {
                            c.child(Editor::new(&self.file_editor_input).h_full())
                        })
                        .when(show_diff, |c| {
                            if self.file_editor_synced_rev != self.file_editor_dirty_rev {
                                let current = self.file_editor_input.read(cx).value().to_string();
                                self.file_diff_cache.sync(orig, &current);
                                self.file_editor_synced_rev = self.file_editor_dirty_rev;
                            }
                            c.child(diff_pane_frame(&p, 8.0, 8.0).size_full().child(
                                render_diff_pane(
                                    DiffPaneIds {
                                        list: if side_by_side {
                                            "file-ed-diff-sbs"
                                        } else {
                                            "file-ed-diff-list"
                                        },
                                        row: "fe-dl",
                                        sbs_left: "fe-sbs-l",
                                        sbs_right: "fe-sbs-r",
                                    },
                                    &self.file_diff_cache,
                                    side_by_side,
                                    &p,
                                    st_line_copy.clone(),
                                    copied_msg.clone(),
                                ),
                            ))
                        }),
                )
                .child({
                    let mut footer_right: Vec<gpui::AnyElement> = Vec::new();
                    if discard_confirm {
                        footer_right.extend(discard_confirm_footer_controls(
                            &p,
                            "file-ed-keep-editing",
                            "file-ed-confirm-discard",
                            cx.t("profiles", "discardUnsavedChanges"),
                            cx.t("profiles", "keepEditing"),
                            cx.t("profiles", "discard"),
                            cx.listener(|this, _, _, cx| {
                                this.file_editor_discard_confirm = false;
                                cx.notify();
                            }),
                            cx.listener(|this, _, _, cx| {
                                this.file_editor_discard_confirm = false;
                                this.state.update(cx, |s, cx| {
                                    s.close_active_modal(cx);
                                });
                            }),
                        ));
                    } else {
                        footer_right.push(
                            dialog_action_btn(
                                &p,
                                "file-ed-cancel",
                                cx.t("profiles", "cancel"),
                                DialogBtnTone::Secondary,
                                cx.listener(|this, _, _, cx| {
                                    if this.is_file_editor_dirty(cx) {
                                        this.file_editor_discard_confirm = true;
                                        cx.notify();
                                    } else {
                                        this.state.update(cx, |s, cx| {
                                            s.close_active_modal(cx);
                                        });
                                    }
                                }),
                            )
                            .into_any_element(),
                        );
                    }
                    footer_right.push(
                        dialog_action_btn(
                            &p,
                            "file-ed-save",
                            cx.t("profiles", "saveAndApply"),
                            DialogBtnTone::Primary,
                            cx.listener(move |this, _, _, cx| {
                                if this.state.read(cx).profiles_ui.editor_saving {
                                    return;
                                }
                                this.file_editor_discard_confirm = false;
                                let yaml = this.file_editor_input.read(cx).value().to_string();
                                this.state.update(cx, |s, cx| {
                                    s.save_profile_editor(id.clone(), yaml, cx);
                                });
                            }),
                        )
                        .when(saving, |b| b.opacity(0.6))
                        .into_any_element(),
                    );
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
                                    "file-ed-show-diff",
                                    show_diff,
                                    cx.t("profiles", "showChanges"),
                                    move |cx| {
                                        st_diff_toggle.update(cx, |s, cx| {
                                            s.profiles_ui.editor_show_diff =
                                                !s.profiles_ui.editor_show_diff;
                                            cx.notify();
                                        });
                                    },
                                ))
                                .when(show_diff, |bar| {
                                    bar.child(checkbox_toggle(
                                        &p,
                                        "file-ed-sbs",
                                        side_by_side,
                                        cx.t("profiles", "sideBySide"),
                                        move |cx| {
                                            st_sbs_toggle.update(cx, |s, cx| {
                                                s.profiles_ui.editor_side_by_side =
                                                    !s.profiles_ui.editor_side_by_side;
                                                cx.notify();
                                            });
                                        },
                                    ))
                                })
                                .into_any_element(),
                        ),
                        footer_right,
                    )
                    .flex_wrap()
                    .pt(px(8.0))
                    .border_t_1()
                    .border_color(p.border.opacity(0.4))
                }),
        )
    }
}
