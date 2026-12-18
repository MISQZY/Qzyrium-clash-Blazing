use super::ProfilesPageView;
use crate::components::dialog::{dialog_card, dialog_close_btn, dialog_header};
use crate::components::diff_viewer::render_diff_pane;
use crate::components::modal_backdrop;
use crate::i18n::ActiveI18n;
use crate::state::ToastKind;
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    Window, div, px,
};
use gpui_component::StyledExt;

impl ProfilesPageView {
    pub(super) fn render_config_diff_dialog(&mut self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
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
        let copied_msg = cx.t("connections", "copied");
        let rendered_copy = rendered.clone();

        modal_backdrop(
            "diff-backdrop",
            self.state.read(cx).closing_dialog,
            dialog_card(
                &p,
                (window.viewport_size().width * 0.96).min(px(1152.0)),
                12.0,
                px(if window.viewport_size().width < px(640.) { 16. } else { 20. }),
                px(12.0),
            )
            .h(window.viewport_size().height * 0.92)
            .max_h_full()
            .child(dialog_header(
                div()
                    .text_sm()
                    .font_semibold()
                    .text_color(p.foreground)
                    .child(cx.t("networksettings", "configPreviewDiff")),
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id("diff-copy")
                            .px(px(10.0))
                            .py(px(5.0))
                            .rounded(px(7.0))
                            .bg(p.muted)
                            .text_xs()
                            .text_color(p.foreground)
                            .cursor_pointer()
                            .on_click(move |_, _, cx| {
                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                    rendered_copy.clone(),
                                ));
                                let copied = cx.t("connections", "copied");
                                st_copy.update(cx, |s, cx| {
                                    s.push_toast(copied, ToastKind::Info, cx);
                                });
                            })
                            .child(cx.t("connections", "copy")),
                    )
                    .child(
                        div()
                            .id("diff-sbs")
                            .px(px(10.0))
                            .py(px(5.0))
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
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.config_diff_side_by_side = !this.config_diff_side_by_side;
                                cx.notify();
                            }))
                            .child(cx.t("profiles", "sideBySide")),
                    )
                    .child(dialog_close_btn(&p, "diff-close-x", move |cx| {
                        st_close.update(cx, |s, cx| {
                            s.close_active_modal(cx);
                        });
                    })),
            ))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h(px(0.0))
                    .p(px(8.0))
                    .rounded(px(8.0))
                    .bg(p.background)
                    .border_1()
                    .border_color(p.border)
                    .overflow_hidden()
                    .child(render_diff_pane(
                        if side_by_side {
                            "prof-config-diff-sbs"
                        } else {
                            "prof-config-diff-list"
                        },
                        "cd-dl",
                        "cd-sbs-l",
                        "cd-sbs-r",
                        &self.config_diff_cache,
                        side_by_side,
                        &p,
                        st_line_copy,
                        copied_msg,
                    )),
            ),
        )
    }
}
