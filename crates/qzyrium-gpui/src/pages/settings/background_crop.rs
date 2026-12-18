use super::{CropDragKind, CropDragState, SettingsPageView};
use crate::components::{lucide_icon, modal_backdrop};
use crate::i18n::ActiveI18n;
use crate::state::SidebarPosition;
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ObjectFit, ParentElement, Pixels, Point, StatefulInteractiveElement, Styled,
    StyledImage, Window, div, img, prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use qzyrium_core::background::{BackgroundCropRect, PreparedBackgroundCrop};

impl SettingsPageView {
    fn apply_crop_aspect_preset(&mut self, aspect: Option<f32>, img_w: f32, img_h: f32) {
        self.crop_aspect = aspect;
        let Some(target_ar) = aspect else {
            return;
        };
        let img_ar = (img_w / img_h.max(1.0)).max(0.01);
        let norm_ar = (target_ar / img_ar).max(0.01);
        let (nw, nh) = if norm_ar >= 1.0 {
            (1.0_f32, (1.0 / norm_ar).min(1.0))
        } else {
            (norm_ar.min(1.0), 1.0_f32)
        };
        let nx = ((1.0 - nw) * 0.5).clamp(0.0, 1.0 - nw);
        let ny = ((1.0 - nh) * 0.5).clamp(0.0, 1.0 - nh);
        self.crop_rect = [nx, ny, nw, nh];
    }

    fn update_crop_from_drag(&mut self, pos: Point<Pixels>) {
        let Some(drag) = self.crop_drag else {
            return;
        };
        let dx = (f32::from(pos.x) - f32::from(drag.start_pos.x)) / drag.stage_w.max(1.0);
        let dy = (f32::from(pos.y) - f32::from(drag.start_pos.y)) / drag.stage_h.max(1.0);
        let [sx, sy, sw, sh] = drag.start_rect;
        let min_w = (32.0 / drag.img_w.max(32.0)).clamp(0.05, 0.25);
        let min_h = (32.0 / drag.img_h.max(32.0)).clamp(0.05, 0.25);

        if drag.kind == CropDragKind::Move {
            let nx = (sx + dx).clamp(0.0, (1.0 - sw).max(0.0));
            let ny = (sy + dy).clamp(0.0, (1.0 - sh).max(0.0));
            self.crop_rect = [nx, ny, sw, sh];
            return;
        }

        let (ax, ay, raw_w, raw_h, max_w, max_h, anchor_left, anchor_top) = match drag.kind {
            CropDragKind::TopLeft => (sx + sw, sy + sh, sw - dx, sh - dy, sx + sw, sy + sh, false, false),
            CropDragKind::TopRight => (sx, sy + sh, sw + dx, sh - dy, 1.0 - sx, sy + sh, true, false),
            CropDragKind::BottomLeft => (sx + sw, sy, sw - dx, sh + dy, sx + sw, 1.0 - sy, false, true),
            CropDragKind::BottomRight => (sx, sy, sw + dx, sh + dy, 1.0 - sx, 1.0 - sy, true, true),
            CropDragKind::Move => unreachable!(),
        };

        let (nw, nh) = if let Some(target_ar) = self.crop_aspect {
            let img_ar = (drag.img_w / drag.img_h.max(1.0)).max(0.01);
            let norm_ar = (target_ar / img_ar).max(0.01);
            let max_w_eff = max_w.min(max_h * norm_ar).max(0.01);
            let min_w_eff = min_w.max(min_h * norm_ar).min(max_w_eff);
            let w_from_x = raw_w;
            let w_from_y = raw_h * norm_ar;
            let chosen_w = if (w_from_x - sw).abs() >= (w_from_y - sw).abs() {
                w_from_x
            } else {
                w_from_y
            };
            let nw = chosen_w.clamp(min_w_eff, max_w_eff);
            let nh = (nw / norm_ar).clamp(0.01, max_h);
            (nw, nh)
        } else {
            (
                raw_w.clamp(min_w.min(max_w), max_w),
                raw_h.clamp(min_h.min(max_h), max_h),
            )
        };

        let nx = if anchor_left { ax } else { ax - nw }.clamp(0.0, (1.0 - nw).max(0.0));
        let ny = if anchor_top { ay } else { ay - nh }.clamp(0.0, (1.0 - nh).max(0.0));
        self.crop_rect = [nx, ny, nw, nh];
    }

    pub(super) fn render_background_crop_dialog(
        &mut self,
        session: PreparedBackgroundCrop,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        if self.crop_session_preview.as_ref() != Some(&session.preview_path) {
            self.crop_session_preview = Some(session.preview_path.clone());
            self.crop_rect = [0.0, 0.0, 1.0, 1.0];
            self.crop_aspect = None;
            self.crop_drag = None;
        }

        let p = cx.palette().clone();
        let vp = window.viewport_size();
        let win_w = f32::from(vp.width).max(320.0);
        let win_h = f32::from(vp.height).max(240.0);
        let win_aspect = (win_w / win_h).clamp(0.4, 3.5);
        let (sb_pos, sb_collapsed) = {
            let s = self.state.read(cx);
            (s.sidebar_position, !s.sidebar_open)
        };
        let sidebar_w = match sb_pos {
            SidebarPosition::Left | SidebarPosition::Right => {
                if sb_collapsed { 72.0 } else { 228.0 }
            }
            SidebarPosition::Top | SidebarPosition::Bottom => 0.0,
        };
        let avail_w = (win_w - sidebar_w - 32.0).max(380.0);
        let avail_h = (win_h - 112.0).max(360.0);

        let img_w = session.width.max(1) as f32;
        let img_h = session.height.max(1) as f32;
        let max_stage_w = (avail_w - 72.0).clamp(240.0, 580.0);
        let max_stage_h = (avail_h - 210.0).clamp(150.0, 340.0);
        let scale = (max_stage_w / img_w).min(max_stage_h / img_h);
        let stage_w = (img_w * scale).max(60.0);
        let stage_h = (img_h * scale).max(60.0);

        let [rx, ry, rw, rh] = self.crop_rect;
        let sel_l = rx * stage_w;
        let sel_t = ry * stage_h;
        let sel_w = (rw * stage_w).max(16.0).min(stage_w - sel_l);
        let sel_h = (rh * stage_h).max(16.0).min(stage_h - sel_t);
        let sel_r = (stage_w - sel_l - sel_w).max(0.0);
        let sel_b = (stage_h - sel_t - sel_h).max(0.0);

        let px_x = (rx * img_w).round().clamp(0.0, (session.width.saturating_sub(1)) as f32) as u32;
        let px_y = (ry * img_h).round().clamp(0.0, (session.height.saturating_sub(1)) as f32) as u32;
        let px_w = (rw * img_w).round().max(1.0).min((session.width.saturating_sub(px_x)) as f32) as u32;
        let px_h = (rh * img_h).round().max(1.0).min((session.height.saturating_sub(px_y)) as f32) as u32;
        let full_selected = px_x == 0 && px_y == 0 && px_w == session.width && px_h == session.height;
        let crop_rect_px = if full_selected {
            None
        } else {
            Some(BackgroundCropRect {
                x: px_x,
                y: px_y,
                width: px_w,
                height: px_h,
            })
        };

        let active_aspect = self.crop_aspect;
        let is_aspect_eq = |target: f32| active_aspect.is_some_and(|a| (a - target).abs() < 0.01);
        let dragging = self.crop_drag.is_some();

        let st_cancel_hdr = self.state.clone();
        let st_cancel_btn = self.state.clone();
        let st_apply = self.state.clone();

        let make_handle = |id: &'static str,
                           kind: CropDragKind,
                           left: f32,
                           top: f32,
                           cx: &mut Context<Self>| {
            let cur_rect = [rx, ry, rw, rh];
            div()
                .id(id)
                .absolute()
                .left(px(left - 11.0))
                .top(px(top - 11.0))
                .size(px(22.0))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.crop_drag = Some(CropDragState {
                            kind,
                            start_pos: ev.position,
                            start_rect: cur_rect,
                            stage_w,
                            stage_h,
                            img_w,
                            img_h,
                        });
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .size(px(12.0))
                        .rounded(px(3.5))
                        .bg(p.primary)
                        .border_2()
                        .border_color(p.primary_foreground)
                        .shadow_sm(),
                )
        };

        let aspect_pill = |id: &'static str,
                           label: String,
                           active: bool,
                           target: Option<f32>,
                           cx: &mut Context<Self>| {
            let p_c = p.clone();
            div()
                .id(id)
                .h(px(26.0))
                .px(px(9.0))
                .rounded(px(6.0))
                .bg(if active { p_c.primary } else { p_c.muted.opacity(0.6) })
                .text_xs()
                .font_medium()
                .text_color(if active {
                    p_c.primary_foreground
                } else {
                    p_c.muted_foreground
                })
                .flex()
                .items_center()
                .cursor_pointer()
                .when(!active, |b| b.hover(move |st| st.bg(p_c.muted).text_color(p_c.foreground)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.apply_crop_aspect_preset(target, img_w, img_h);
                    cx.notify();
                }))
                .child(label)
        };

        let cur_rect_move = [rx, ry, rw, rh];
        let panel_w = (stage_w + 64.0).clamp(440.0, (avail_w - 8.0).max(440.0));
        let panel = div()
            .w(px(panel_w))
            .max_w_full()
            .max_h_full()
            .overflow_hidden()
            .p(px(16.0))
            .rounded(px(14.0))
            .bg(p.card)
            .border_1()
            .border_color(p.border)
            .shadow_lg()
            .flex()
            .flex_col()
            .gap(px(10.0))
            // Header
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_base()
                                    .font_semibold()
                                    .text_color(p.foreground)
                                    .child(cx.t("networksettings", "cropBackgroundTitle")),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(p.muted_foreground)
                                    .child(cx.t("networksettings", "cropBackgroundHint")),
                            ),
                    )
                    .child(
                        div()
                            .id("bg-crop-close")
                            .size(px(28.0))
                            .rounded(px(7.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(move |st| st.bg(p.muted))
                            .on_click(move |_, _, cx| {
                                st_cancel_hdr.update(cx, |s, cx| s.cancel_background_crop(cx));
                            })
                            .child(lucide_icon("x", px(15.0), p.muted_foreground)),
                    ),
            )
            // Aspect presets + pixel readout
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_between()
                    .flex_wrap()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .gap(px(6.0))
                            .child(aspect_pill(
                                "crop-ar-free",
                                cx.t("networksettings", "cropAspectFree"),
                                active_aspect.is_none(),
                                None,
                                cx,
                            ))
                            .child(aspect_pill(
                                "crop-ar-window",
                                cx.t("networksettings", "cropAspectWindow"),
                                is_aspect_eq(win_aspect),
                                Some(win_aspect),
                                cx,
                            ))
                            .child(aspect_pill(
                                "crop-ar-16-9",
                                "16:9".to_string(),
                                is_aspect_eq(16.0 / 9.0),
                                Some(16.0 / 9.0),
                                cx,
                            ))
                            .child(aspect_pill(
                                "crop-ar-4-3",
                                "4:3".to_string(),
                                is_aspect_eq(4.0 / 3.0),
                                Some(4.0 / 3.0),
                                cx,
                            ))
                            .child(aspect_pill(
                                "crop-ar-1-1",
                                "1:1".to_string(),
                                is_aspect_eq(1.0),
                                Some(1.0),
                                cx,
                            ))
                            .child({
                                let reset_lbl = cx.t("networksettings", "cropResetArea");
                                div()
                                    .id("crop-ar-reset")
                                    .h(px(26.0))
                                    .px(px(8.0))
                                    .rounded(px(6.0))
                                    .bg(p.muted.opacity(0.4))
                                    .border_1()
                                    .border_color(p.border)
                                    .flex()
                                    .items_center()
                                    .gap(px(4.0))
                                    .text_xs()
                                    .text_color(p.muted_foreground)
                                    .cursor_pointer()
                                    .hover(move |st| st.bg(p.muted).text_color(p.foreground))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.crop_aspect = None;
                                        this.crop_rect = [0.0, 0.0, 1.0, 1.0];
                                        cx.notify();
                                    }))
                                    .child(lucide_icon("maximize-2", px(11.0), p.muted_foreground))
                                    .child(reset_lbl)
                            }),
                    )
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(3.0))
                            .rounded(px(6.0))
                            .bg(p.muted.opacity(0.5))
                            .font_family("Consolas")
                            .text_size(px(11.0))
                            .text_color(p.muted_foreground)
                            .child(format!("{px_w} × {px_h}")),
                    ),
            )
            // Interactive crop stage
            .child(
                div()
                    .w_full()
                    .p(px(14.0))
                    .rounded(px(10.0))
                    .bg(p.background.opacity(0.85))
                    .border_1()
                    .border_color(p.border)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .id("bg-crop-stage")
                            .relative()
                            .w(px(stage_w))
                            .h(px(stage_h))
                            .rounded(px(4.0))
                            .bg(p.muted.opacity(0.35))
                            .child(
                                img(session.preview_path)
                                    .size_full()
                                    .object_fit(ObjectFit::Fill),
                            )
                            // Dimmed masks outside crop rect (top, bottom, left, right)
                            .child(
                                div()
                                    .absolute()
                                    .left(px(0.0))
                                    .top(px(0.0))
                                    .w(px(stage_w))
                                    .h(px(sel_t))
                                    .bg(gpui::black().opacity(0.56)),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .left(px(0.0))
                                    .top(px(sel_t + sel_h))
                                    .w(px(stage_w))
                                    .h(px(sel_b))
                                    .bg(gpui::black().opacity(0.56)),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .left(px(0.0))
                                    .top(px(sel_t))
                                    .w(px(sel_l))
                                    .h(px(sel_h))
                                    .bg(gpui::black().opacity(0.56)),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .left(px(sel_l + sel_w))
                                    .top(px(sel_t))
                                    .w(px(sel_r))
                                    .h(px(sel_h))
                                    .bg(gpui::black().opacity(0.56)),
                            )
                            // Draggable selection frame + rule-of-thirds grid
                            .child(
                                div()
                                    .id("bg-crop-selection")
                                    .absolute()
                                    .left(px(sel_l))
                                    .top(px(sel_t))
                                    .w(px(sel_w))
                                    .h(px(sel_h))
                                    .border_2()
                                    .border_color(p.primary)
                                    .when(dragging, |el| el.cursor_grabbing())
                                    .when(!dragging, |el| el.cursor_grab())
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                            cx.stop_propagation();
                                            this.crop_drag = Some(CropDragState {
                                                kind: CropDragKind::Move,
                                                start_pos: ev.position,
                                                start_rect: cur_rect_move,
                                                stage_w,
                                                stage_h,
                                                img_w,
                                                img_h,
                                            });
                                            cx.notify();
                                        }),
                                    )
                                    // Rule-of-thirds guides
                                    .child(
                                        div()
                                            .absolute()
                                            .left(px(sel_w / 3.0))
                                            .top(px(0.0))
                                            .w(px(1.0))
                                            .h_full()
                                            .bg(gpui::white().opacity(0.24)),
                                    )
                                    .child(
                                        div()
                                            .absolute()
                                            .left(px(sel_w * 2.0 / 3.0))
                                            .top(px(0.0))
                                            .w(px(1.0))
                                            .h_full()
                                            .bg(gpui::white().opacity(0.24)),
                                    )
                                    .child(
                                        div()
                                            .absolute()
                                            .left(px(0.0))
                                            .top(px(sel_h / 3.0))
                                            .w_full()
                                            .h(px(1.0))
                                            .bg(gpui::white().opacity(0.24)),
                                    )
                                    .child(
                                        div()
                                            .absolute()
                                            .left(px(0.0))
                                            .top(px(sel_h * 2.0 / 3.0))
                                            .w_full()
                                            .h(px(1.0))
                                            .bg(gpui::white().opacity(0.24)),
                                    ),
                            )
                            // 4 corner resize handles
                            .child(make_handle("crop-h-tl", CropDragKind::TopLeft, sel_l, sel_t, cx))
                            .child(make_handle("crop-h-tr", CropDragKind::TopRight, sel_l + sel_w, sel_t, cx))
                            .child(make_handle("crop-h-bl", CropDragKind::BottomLeft, sel_l, sel_t + sel_h, cx))
                            .child(make_handle(
                                "crop-h-br",
                                CropDragKind::BottomRight,
                                sel_l + sel_w,
                                sel_t + sel_h,
                                cx,
                            )),
                    ),
            )
            // Footer buttons
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id("bg-crop-cancel")
                            .h(px(32.0))
                            .px(px(14.0))
                            .rounded(px(8.0))
                            .bg(p.muted.opacity(0.6))
                            .border_1()
                            .border_color(p.border)
                            .flex()
                            .items_center()
                            .text_xs()
                            .font_medium()
                            .text_color(p.foreground)
                            .cursor_pointer()
                            .hover(move |st| st.bg(p.muted))
                            .on_click(move |_, _, cx| {
                                st_cancel_btn.update(cx, |s, cx| s.cancel_background_crop(cx));
                            })
                            .child(cx.t("networksettings", "cancel")),
                    )
                    .child(
                        div()
                            .id("bg-crop-apply")
                            .h(px(32.0))
                            .px(px(16.0))
                            .rounded(px(8.0))
                            .bg(p.primary)
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .text_xs()
                            .font_medium()
                            .text_color(p.primary_foreground)
                            .cursor_pointer()
                            .hover(move |st| st.bg(p.primary.opacity(0.9)))
                            .on_click(move |_, _, cx| {
                                st_apply.update(cx, |s, cx| {
                                    s.apply_cropped_background(crop_rect_px, cx);
                                });
                            })
                            .child(lucide_icon("check", px(13.0), p.primary_foreground))
                            .child(cx.t("networksettings", "cropApply")),
                    ),
            );

        modal_backdrop("bg-crop-backdrop", None, panel)
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                if this.crop_drag.is_some() {
                    this.update_crop_from_drag(ev.position);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, cx| {
                    if this.crop_drag.take().is_some() {
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, cx| {
                    if this.crop_drag.take().is_some() {
                        cx.notify();
                    }
                }),
            )
    }
}
