use super::ProfilesPageView;
use crate::components::dialog::{dialog_card, dialog_close_btn, dialog_header, dialog_title_block};
use crate::components::form::{mode_card, warning_callout};
use crate::components::toolbar::segmented_tabs_full;
use crate::components::{app_tooltip, copy_with_feedback, lucide_icon, modal_backdrop};
use crate::i18n::ActiveI18n;
use crate::theme::{mono_font, ActiveQzyriumPalette};
use gpui::{
    canvas, div, point, prelude::FluentBuilder as _, px, quad, size, BorderStyle, Bounds, Context,
    Corners, Edges, Hsla, InteractiveElement, IntoElement, ParentElement, Pixels,
    StatefulInteractiveElement, Styled,
};
use gpui_component::scroll::ScrollableElement as _;
use qzyrium_core::qr::{build_clash_install_uri, encode_str, QrMatrix};
use qzyrium_core::ProfileItem;

const QR_QUIET_ZONE: usize = 4;
const QR_BOX_SIZE_PX: f32 = 248.0;

fn render_qr_canvas(qr: QrMatrix) -> impl IntoElement {
    let total_modules = qr.size + QR_QUIET_ZONE * 2;
    let raw_cell = QR_BOX_SIZE_PX / total_modules as f32;
    let cell_px = if raw_cell >= 2.0 {
        raw_cell.floor()
    } else {
        raw_cell
    };
    let drawn_px = cell_px * qr.size as f32;

    canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, _, window, _| {
            let bw = f32::from(bounds.size.width);
            let bh = f32::from(bounds.size.height);
            let ox = f32::from(bounds.origin.x) + ((bw - drawn_px) * 0.5).floor();
            let oy = f32::from(bounds.origin.y) + ((bh - drawn_px) * 0.5).floor();
            let black = gpui::black();

            // Parent rounded white div supplies the quiet-zone background so corners clip cleanly.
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
                                point(px(ox + start as f32 * cell_px), px(oy + y as f32 * cell_px)),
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
    .size_full()
}

impl ProfilesPageView {
    pub(super) fn render_qr_dialog(
        &mut self,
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
        let cache_key = (prof.id.clone(), payload.clone());
        let qr_result = match self.qr_cache.as_ref() {
            Some((k, res)) if k == &cache_key => res.clone(),
            _ => {
                let encoded = encode_str(&payload);
                self.qr_cache = Some((cache_key, encoded.clone()));
                encoded
            }
        };

        let copied = self.state.read(cx).is_copied("qr:copy");
        let st_copy = self.state.clone();
        let st_close = self.state.clone();
        let payload_copy = payload.clone();
        let payload_preview = payload.clone();
        let payload_tip = payload;
        let hover_bg = p.muted.opacity(0.65);
        let hover_border = p.primary.opacity(0.45);

        let subtitle = format!("{} — {}", cx.t("profiles", "qrDialogSubtitle"), prof.name);

        modal_backdrop(
            "prof-qr-backdrop",
            self.state.read(cx).closing_dialog,
            dialog_card(&p, px(396.0), 14.0, px(22.0), px(14.0))
                .id("prof-qr-modal")
                .max_h_full()
                .child(dialog_header(
                    dialog_title_block(&p, cx.t("profiles", "qrDialogTitle"), Some(subtitle)),
                    dialog_close_btn(&p, "prof-qr-x", move |cx| {
                        st_close.update(cx, |s, cx| s.close_active_modal(cx));
                    }),
                ))
                .child(
                    div()
                        .id("prof-qr-scroll")
                        .flex_1()
                        .min_h(px(0.0))
                        .flex()
                        .flex_col()
                        .gap(px(14.0))
                        .overflow_y_scrollbar()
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
                                        .size(px(QR_BOX_SIZE_PX))
                                        .overflow_hidden()
                                        .flex_shrink_0()
                                        .rounded(px(14.0))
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
                                .py(px(8.0))
                                .rounded(px(8.0))
                                .bg(p.background.opacity(0.65))
                                .border_1()
                                .border_color(p.border)
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .cursor_pointer()
                                .hover(move |st| st.bg(hover_bg).border_color(hover_border))
                                .when(copied, |el| el.border_color(p.success.opacity(0.55)))
                                .tooltip(app_tooltip(payload_tip))
                                .on_click(move |_, _, cx| {
                                    let copied_lbl = cx.t("connections", "copied");
                                    copy_with_feedback(
                                        &st_copy,
                                        "qr:copy",
                                        payload_copy.clone(),
                                        copied_lbl,
                                        cx,
                                    );
                                })
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .font_family(mono_font(cx))
                                        .text_xs()
                                        .text_color(if copied { p.success } else { p.foreground })
                                        .truncate()
                                        .child(payload_preview),
                                )
                                .child(lucide_icon(
                                    if copied { "check" } else { "copy" },
                                    px(14.0),
                                    if copied {
                                        p.success
                                    } else {
                                        p.muted_foreground
                                    },
                                )),
                        ),
                ),
        )
    }
}
