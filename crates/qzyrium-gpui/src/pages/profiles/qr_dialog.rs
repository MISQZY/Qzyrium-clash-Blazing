use super::ProfilesPageView;
use crate::components::dialog::{
    DialogBtnTone, dialog_action_btn, dialog_action_btn_el, dialog_card, dialog_close_btn,
    dialog_footer, dialog_header, dialog_title_block,
};
use crate::components::form::{mode_card, warning_callout};
use crate::components::toolbar::segmented_tabs_full;
use crate::components::{app_tooltip, copy_with_feedback, lucide_icon, modal_backdrop};
use crate::i18n::ActiveI18n;
use crate::theme::{ActiveQzyriumPalette, mono_font};
use gpui::{
    BorderStyle, Bounds, Context, Corners, Edges, Hsla, InteractiveElement, IntoElement,
    ParentElement, Pixels, StatefulInteractiveElement, Styled, canvas, div, point, px, quad, size,
};
use qzyrium_core::ProfileItem;
use qzyrium_core::qr::{QrMatrix, build_clash_install_uri, encode_str};

const QR_QUIET_ZONE: usize = 4;
const QR_TARGET_SIZE_PX: f32 = 240.0;

fn render_qr_canvas(qr: QrMatrix) -> impl IntoElement {
    let total_modules = qr.size + QR_QUIET_ZONE * 2;
    let cell_px = (QR_TARGET_SIZE_PX / total_modules as f32).floor().max(2.0);
    let canvas_px = cell_px * total_modules as f32;

    canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, _, window, _| {
            let ox = f32::from(bounds.origin.x).floor();
            let oy = f32::from(bounds.origin.y).floor();
            let white = gpui::white();
            let black = gpui::black();

            // Pure white quiet-zone background so cameras scan reliably in dark themes.
            window.paint_quad(quad(
                Bounds::new(point(px(ox), px(oy)), size(px(canvas_px), px(canvas_px))),
                Corners::default(),
                white,
                Edges::default(),
                Hsla::transparent_black(),
                BorderStyle::default(),
            ));

            // Paint merged horizontal runs of dark modules snapped to integer pixels.
            for y in 0..qr.size {
                let mut x = 0;
                while x < qr.size {
                    if qr.get(x, y) {
                        let start = x;
                        while x < qr.size && qr.get(x, y) {
                            x += 1;
                        }
                        let run = x - start;
                        window.paint_quad(quad(
                            Bounds::new(
                                point(
                                    px(ox + (start + QR_QUIET_ZONE) as f32 * cell_px),
                                    px(oy + (y + QR_QUIET_ZONE) as f32 * cell_px),
                                ),
                                size(px(run as f32 * cell_px), px(cell_px)),
                            ),
                            Corners::default(),
                            black,
                            Edges::default(),
                            Hsla::transparent_black(),
                            BorderStyle::default(),
                        ));
                    } else {
                        x += 1;
                    }
                }
            }
        },
    )
    .size(px(canvas_px))
    .flex_shrink_0()
}

impl ProfilesPageView {
    pub(super) fn render_qr_dialog(
        &self,
        prof: ProfileItem,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let raw_url = prof.url.clone().unwrap_or_default();
        let as_deeplink = self.qr_as_deeplink;
        let payload = if as_deeplink {
            build_clash_install_uri(&raw_url, &prof.name)
        } else {
            raw_url
        };
        let qr_result = encode_str(&payload);

        let copied = self.state.read(cx).is_copied("qr:copy");
        let st_copy = self.state.clone();
        let view_close = cx.entity().clone();
        let payload_copy = payload.clone();
        let payload_preview = payload.clone();
        let payload_tip = payload;

        let subtitle = format!(
            "{} — {}",
            cx.t("profiles", "qrDialogSubtitle"),
            prof.name
        );

        modal_backdrop(
            "prof-qr-backdrop",
            self.state.read(cx).closing_dialog,
            dialog_card(&p, px(396.0), 14.0, px(22.0), px(14.0))
                .id("prof-qr-modal")
                .child(dialog_header(
                    dialog_title_block(&p, cx.t("profiles", "qrDialogTitle"), Some(subtitle)),
                    dialog_close_btn(&p, "prof-qr-x", move |cx| {
                        view_close.update(cx, |this, cx| {
                            this.qr_dialog_id = None;
                            cx.notify();
                        });
                    }),
                ))
                .child(segmented_tabs_full(
                    &p,
                    [
                        mode_card(
                            &p,
                            "qr-mode-url",
                            None,
                            cx.t("profiles", "qrModeUrl"),
                            !as_deeplink,
                            true,
                            cx.listener(|this, _, _, cx| {
                                this.qr_as_deeplink = false;
                                cx.notify();
                            }),
                        )
                        .flex_1()
                        .justify_center()
                        .py(px(6.0))
                        .into_any_element(),
                        mode_card(
                            &p,
                            "qr-mode-deeplink",
                            None,
                            cx.t("profiles", "qrModeDeepLink"),
                            as_deeplink,
                            true,
                            cx.listener(|this, _, _, cx| {
                                this.qr_as_deeplink = true;
                                cx.notify();
                            }),
                        )
                        .flex_1()
                        .justify_center()
                        .py(px(6.0))
                        .into_any_element(),
                    ],
                ))
                .child(match qr_result {
                    Ok(qr) => div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .py(px(4.0))
                        .child(
                            div()
                                .rounded(px(12.0))
                                .overflow_hidden()
                                .border_1()
                                .border_color(p.border)
                                .bg(gpui::white())
                                .child(render_qr_canvas(qr)),
                        )
                        .into_any_element(),
                    Err(_) => warning_callout(&p, cx.t("profiles", "qrTooLong"), false)
                        .into_any_element(),
                })
                .child(
                    div()
                        .id("qr-url-preview")
                        .w_full()
                        .px(px(10.0))
                        .py(px(7.0))
                        .rounded(px(8.0))
                        .bg(p.background.opacity(0.65))
                        .border_1()
                        .border_color(p.border)
                        .font_family(mono_font(cx))
                        .text_xs()
                        .text_color(p.muted_foreground)
                        .truncate()
                        .tooltip(app_tooltip(payload_tip))
                        .child(payload_preview),
                )
                .child(dialog_footer(
                    None,
                    [
                        dialog_action_btn(
                            &p,
                            "qr-close",
                            cx.t("common", "close"),
                            DialogBtnTone::Secondary,
                            cx.listener(|this, _, _, cx| {
                                this.qr_dialog_id = None;
                                cx.notify();
                            }),
                        )
                        .into_any_element(),
                        dialog_action_btn_el(
                            &p,
                            "qr-copy",
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(lucide_icon(
                                    if copied { "check" } else { "copy" },
                                    px(14.0),
                                    p.primary_foreground,
                                ))
                                .child(if copied {
                                    cx.t("connections", "copied")
                                } else {
                                    cx.t("connections", "copy")
                                }),
                            DialogBtnTone::Primary,
                            move |_, _, cx| {
                                let copied_lbl = cx.t("connections", "copied");
                                copy_with_feedback(
                                    &st_copy,
                                    "qr:copy",
                                    payload_copy.clone(),
                                    copied_lbl,
                                    cx,
                                );
                            },
                        )
                        .into_any_element(),
                    ],
                )),
        )
    }
}
