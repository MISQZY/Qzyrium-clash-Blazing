//! Vertical 3D cylindrical drum carousel transform for the proxy groups list.
//!
//! Rows inside the comfortable middle band render completely flat at 100% width and opacity.
//! Approaching either the top or bottom viewport edge, the real cards smoothly curve inward
//! (`1 - cos(θ)` cylindrical projection), bunch slightly toward center, and fade into depth —
//! zero separate overlays, zero double borders, and zero layout jitter.

use super::group_section::{ProxyListRow, GROUP_HEADER_HEIGHT};
use gpui::{
    canvas, div, fill, point, px, size, Bounds, Hsla, InteractiveElement, IntoElement, ListOffset,
    ListState, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels,
    Point, Size, Styled,
};
use gpui_component::scroll::ScrollbarHandle;
use std::cell::{Cell, Ref, RefCell};
use std::rc::Rc;

pub(super) const LOOP_COPIES: usize = 7;
pub(super) const CENTER_COPY: usize = 3;
pub(super) const CYCLE_DIVIDER_HEIGHT: f32 = 29.0;
pub(super) const EMPTY_GROUP_BOX_HEIGHT: f32 = 58.0;

const NODE_CARD_HEIGHT: f32 = 56.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct CarouselRowTransform {
    pub inset_x: f32,
    pub opacity: f32,
}

impl CarouselRowTransform {
    pub const IDENTITY: Self = Self {
        inset_x: 0.0,
        opacity: 1.0,
    };
}

/// C¹-continuous cylindrical drum curve for a single row centered at `row_center_y`.
/// `top_strength` and `bottom_strength` (`0.0..=1.0`) relax the top/bottom curl smoothly right at
/// the very start/end of the list so the first/last group header sits flush with its node rows.
pub(super) fn compute_row_transform_with_strength(
    row_center_y: f32,
    viewport_h: f32,
    viewport_w: f32,
    top_strength: f32,
    bottom_strength: f32,
) -> CarouselRowTransform {
    if viewport_h <= 1.0 || viewport_w <= 1.0 {
        return CarouselRowTransform::IDENTITY;
    }

    let edge_zone = (viewport_h * 0.22).clamp(90.0, 160.0);
    let max_inset = (viewport_w * 0.018).clamp(10.0, 20.0);
    let fade_span = edge_zone + 20.0;

    let (dist, strength) = if row_center_y < edge_zone {
        (edge_zone - row_center_y, top_strength.clamp(0.0, 1.0))
    } else if row_center_y > viewport_h - edge_zone {
        (
            row_center_y - (viewport_h - edge_zone),
            bottom_strength.clamp(0.0, 1.0),
        )
    } else {
        return CarouselRowTransform::IDENTITY;
    };
    if strength <= 0.001 {
        return CarouselRowTransform::IDENTITY;
    }

    let c = (dist / edge_zone).clamp(0.0, 1.0);
    let cyl = (1.0 - (c * std::f32::consts::FRAC_PI_2).cos()) * strength;
    let fade_u = (dist / fade_span).clamp(0.0, 1.0);
    let fade_s = fade_u * fade_u * (3.0 - 2.0 * fade_u);
    CarouselRowTransform {
        inset_x: max_inset * cyl,
        opacity: (1.0 - fade_s * strength).clamp(0.0, 1.0),
    }
}

#[cfg(test)]
pub(super) fn compute_row_transform(
    row_center_y: f32,
    viewport_h: f32,
    viewport_w: f32,
) -> CarouselRowTransform {
    compute_row_transform_with_strength(row_center_y, viewport_h, viewport_w, 1.0, 1.0)
}

/// Precomputed per-visible-row transforms. Built BEFORE calling `list(...)` because GPUI's
/// `ListState` holds a mutable `RefCell` borrow inside its `render_item` closure.
#[derive(Clone, Debug, Default)]
pub(super) struct CarouselTransforms {
    first_idx: usize,
    items: Vec<CarouselRowTransform>,
}

impl CarouselTransforms {
    #[inline]
    pub fn get(&self, row_idx: usize) -> CarouselRowTransform {
        row_idx
            .checked_sub(self.first_idx)
            .and_then(|offset| self.items.get(offset).copied())
            .unwrap_or(CarouselRowTransform::IDENTITY)
    }
}

pub(super) fn exact_row_height(row: &ProxyListRow, suppress_bottom_pad: bool) -> f32 {
    match row {
        ProxyListRow::CycleDivider => CYCLE_DIVIDER_HEIGHT,
        ProxyListRow::GroupHeader {
            expanded, empty, ..
        } => {
            if *expanded && !*empty {
                GROUP_HEADER_HEIGHT + 6.0
            } else if *expanded && *empty {
                GROUP_HEADER_HEIGHT
                    + 6.0
                    + EMPTY_GROUP_BOX_HEIGHT
                    + if suppress_bottom_pad { 0.0 } else { 10.0 }
            } else {
                GROUP_HEADER_HEIGHT + if suppress_bottom_pad { 0.0 } else { 10.0 }
            }
        }
        ProxyListRow::NodeRow { last, .. } => {
            if *last {
                NODE_CARD_HEIGHT + if suppress_bottom_pad { 0.0 } else { 14.0 }
            } else {
                NODE_CARD_HEIGHT + 6.0
            }
        }
    }
}

pub(super) fn estimate_cycle_height(rows: &[ProxyListRow]) -> f32 {
    rows.iter().map(|row| exact_row_height(row, false)).sum()
}

/// Prefix-sum row height table for a single cycle.
/// Gives the scrollbar deterministic content size and thumb offset across both
/// unmeasured virtualized rows and silent loop recentering.
#[derive(Clone, Debug, Default)]
pub(super) struct CycleScrollMetrics {
    row_offsets: Vec<f32>,
    is_looped: bool,
}

impl CycleScrollMetrics {
    pub(super) fn from_rows(rows: &[ProxyListRow], is_looped: bool) -> Self {
        let mut row_offsets = Vec::with_capacity(rows.len() + 1);
        let mut acc = 0.0_f32;
        row_offsets.push(acc);
        for (i, row) in rows.iter().enumerate() {
            let suppress_bottom_pad = is_looped && i + 1 == rows.len();
            acc += exact_row_height(row, suppress_bottom_pad);
            row_offsets.push(acc);
        }
        Self {
            row_offsets,
            is_looped,
        }
    }

    #[inline]
    pub(super) fn cycle_len(&self) -> usize {
        self.row_offsets.len().saturating_sub(1)
    }

    #[inline]
    pub(super) fn total_height(&self) -> f32 {
        self.row_offsets.last().copied().unwrap_or(0.0)
    }

    #[inline]
    pub(super) fn row_height(&self, local_idx: usize) -> f32 {
        match (
            self.row_offsets.get(local_idx),
            self.row_offsets.get(local_idx + 1),
        ) {
            (Some(&start), Some(&end)) => (end - start).max(1.0),
            _ => NODE_CARD_HEIGHT + 6.0,
        }
    }

    pub(super) fn scroll_position(&self, top: ListOffset, viewport_h: f32) -> f32 {
        let cycle_len = self.cycle_len();
        let total_h = self.total_height();
        if cycle_len == 0 || total_h <= 0.0 {
            return 0.0;
        }
        if self.is_looped {
            let local_idx = top.item_ix % cycle_len;
            let row_start = self.row_offsets[local_idx];
            let row_h = self.row_height(local_idx);
            (row_start + f32::from(top.offset_in_item).clamp(0.0, row_h)).rem_euclid(total_h)
        } else {
            let extent = (total_h - viewport_h).max(0.0);
            if extent <= 0.0 {
                return 0.0;
            }
            if top.item_ix >= cycle_len {
                return extent;
            }
            let row_start = self.row_offsets[top.item_ix];
            let row_h = self.row_height(top.item_ix);
            (row_start + f32::from(top.offset_in_item).clamp(0.0, row_h)).clamp(0.0, extent)
        }
    }

    pub(super) fn list_offset_for_position(
        &self,
        target_y: f32,
        viewport_h: f32,
        current_item_ix: usize,
    ) -> Option<ListOffset> {
        let cycle_len = self.cycle_len();
        let total_h = self.total_height();
        if cycle_len == 0 || total_h <= 0.0 {
            return None;
        }
        let clamped = if self.is_looped {
            // Keep dragging at the bottom just inside the cycle so `rem_euclid` never wraps to 0.
            target_y.clamp(0.0, (total_h - 0.5).max(0.0))
        } else {
            target_y.clamp(0.0, (total_h - viewport_h).max(0.0))
        };
        let pos = self.row_offsets.partition_point(|&y| y <= clamped);
        let local_idx = pos.saturating_sub(1).min(cycle_len - 1);
        let offset_in_item = (clamped - self.row_offsets[local_idx]).max(0.0);
        let item_ix = if self.is_looped {
            let cur_copy = current_item_ix / cycle_len;
            let copy = if (2..=(LOOP_COPIES - 3)).contains(&cur_copy) {
                cur_copy
            } else {
                CENTER_COPY
            };
            copy * cycle_len + local_idx
        } else {
            local_idx
        };
        Some(ListOffset {
            item_ix,
            offset_in_item: px(offset_in_item),
        })
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct LoopScrollbarUiState {
    hovered: bool,
    dragging: bool,
    drag_grab_y: f32,
}

/// Deterministic scrollbar adapter for the proxy carousel.
/// Uses exact prefix-sum metrics instead of GPUI's rolling unmeasured-row height estimate
/// and keeps the thumb position strictly periodic modulo one cycle when looped.
#[derive(Clone)]
pub(super) struct CarouselScrollbarHandle {
    list: ListState,
    metrics: Rc<RefCell<CycleScrollMetrics>>,
    ui: Rc<Cell<LoopScrollbarUiState>>,
}

impl CarouselScrollbarHandle {
    pub(super) fn new(list: ListState) -> Self {
        Self {
            list,
            metrics: Rc::new(RefCell::new(CycleScrollMetrics::default())),
            ui: Rc::new(Cell::new(LoopScrollbarUiState::default())),
        }
    }

    pub(super) fn update(&self, rows: &[ProxyListRow], is_looped: bool) {
        *self.metrics.borrow_mut() = CycleScrollMetrics::from_rows(rows, is_looped);
    }

    pub(super) fn borrow_metrics(&self) -> Ref<'_, CycleScrollMetrics> {
        self.metrics.borrow()
    }
}

pub(super) type LoopThumbSegments = (Option<(f32, f32)>, Option<(f32, f32)>);

/// Splits a circular scrollbar thumb into 1 or 2 `(top, height)` segments within `[0, track_h]`.
/// When the thumb crosses the bottom of the track, its tail smoothly reappears from the top.
pub(super) fn loop_scrollbar_segments(
    progress: f32,
    viewport_h: f32,
    total_h: f32,
    track_h: f32,
) -> LoopThumbSegments {
    if track_h <= 1.0 || total_h <= 1.0 || viewport_h <= 1.0 {
        return (None, None);
    }
    let min_thumb = 48.0_f32.min(track_h * 0.5);
    let max_thumb = (track_h * 0.85).max(min_thumb);
    let thumb_h = (viewport_h / (total_h + viewport_h) * track_h).clamp(min_thumb, max_thumb);
    let start = progress.rem_euclid(1.0) * track_h;
    if start + thumb_h <= track_h {
        (Some((start, thumb_h)), None)
    } else {
        let bottom_h = (track_h - start).max(0.0);
        let top_h = (thumb_h - bottom_h).max(0.0);
        (
            (bottom_h > 0.5).then_some((start, bottom_h)),
            (top_h > 0.5).then_some((0.0, top_h)),
        )
    }
}

/// Seamless wrap-around circular scrollbar painted on the right gutter when looping is active.
pub(super) fn render_loop_scrollbar(
    handle: CarouselScrollbarHandle,
    thumb_color: Hsla,
    thumb_active_color: Hsla,
) -> gpui::AnyElement {
    let handle_paint = handle;
    div()
        .id("proxy-loop-scrollbar")
        .absolute()
        .top_0()
        .bottom_0()
        .right_0()
        .w(px(16.0))
        .child(
            canvas(
                |_, _, _| {},
                move |bounds: Bounds<Pixels>, _, window, _| {
                    let vp_h = f32::from(handle_paint.viewport_bounds().size.height);
                    let total_h = handle_paint.borrow_metrics().total_height();
                    let inset_y = 4.0_f32;
                    let track_h = (f32::from(bounds.size.height) - inset_y * 2.0).max(0.0);
                    if vp_h <= 1.0 || total_h <= 1.0 || track_h <= 1.0 {
                        return;
                    }

                    let progress = (-f32::from(handle_paint.offset().y) / total_h).rem_euclid(1.0);
                    let (seg_a, seg_b) = loop_scrollbar_segments(progress, vp_h, total_h, track_h);
                    let ui_state = handle_paint.ui.get();
                    let active = ui_state.hovered || ui_state.dragging;
                    let thumb_w = if active { 8.0 } else { 6.0 };
                    let right_inset = 4.0_f32;
                    let x = f32::from(bounds.origin.x + bounds.size.width) - right_inset - thumb_w;
                    let color = if active {
                        thumb_active_color
                    } else {
                        thumb_color
                    };

                    for (top, h) in [seg_a, seg_b].into_iter().flatten() {
                        let r = (thumb_w * 0.5).min(h * 0.5);
                        let seg_bounds = Bounds::new(
                            point(px(x), px(f32::from(bounds.origin.y) + inset_y + top)),
                            size(px(thumb_w), px(h)),
                        );
                        window.paint_quad(fill(seg_bounds, color).corner_radii(px(r)));
                    }

                    let view_id = window.current_view();
                    let track_top = f32::from(bounds.origin.y) + inset_y;

                    // Hover & drag move listener.
                    let h_move = handle_paint.clone();
                    window.on_mouse_event(move |event: &MouseMoveEvent, _, _, cx| {
                        let mut st = h_move.ui.get();
                        let now_hovered = bounds.contains(&event.position);
                        let mut changed = false;
                        if st.hovered != now_hovered {
                            st.hovered = now_hovered;
                            changed = true;
                        }
                        if st.dragging {
                            if !event.dragging() {
                                st.dragging = false;
                                h_move.end_drag();
                                changed = true;
                            } else {
                                cx.stop_propagation();
                                let local_y = f32::from(event.position.y) - track_top;
                                let new_start = (local_y - st.drag_grab_y).rem_euclid(track_h);
                                let target_y = (new_start / track_h) * total_h;
                                h_move.set_offset(point(px(0.0), px(-target_y)));
                                changed = true;
                            }
                        }
                        h_move.ui.set(st);
                        if changed {
                            cx.notify(view_id);
                        }
                    });

                    // Press listener (grab thumb segment or jump centered to click).
                    let h_down = handle_paint.clone();
                    window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
                        if !phase.bubble()
                            || event.button != MouseButton::Left
                            || !bounds.contains(&event.position)
                        {
                            return;
                        }
                        cx.stop_propagation();
                        h_down.start_drag();

                        let local_y = (f32::from(event.position.y) - track_top).clamp(0.0, track_h);
                        let cur_progress =
                            (-f32::from(h_down.offset().y) / total_h).rem_euclid(1.0);
                        let cur_start = cur_progress * track_h;
                        let (cur_a, cur_b) =
                            loop_scrollbar_segments(cur_progress, vp_h, total_h, track_h);
                        let hit_thumb = [cur_a, cur_b]
                            .into_iter()
                            .flatten()
                            .any(|(top, h)| local_y >= top && local_y <= top + h);

                        let mut st = h_down.ui.get();
                        if hit_thumb {
                            st.drag_grab_y = (local_y - cur_start).rem_euclid(track_h);
                        } else {
                            let min_thumb = 48.0_f32.min(track_h * 0.5);
                            let max_thumb = (track_h * 0.85).max(min_thumb);
                            let thumb_h =
                                (vp_h / (total_h + vp_h) * track_h).clamp(min_thumb, max_thumb);
                            st.drag_grab_y = thumb_h * 0.5;
                            let new_start = (local_y - st.drag_grab_y).rem_euclid(track_h);
                            let target_y = (new_start / track_h) * total_h;
                            h_down.set_offset(point(px(0.0), px(-target_y)));
                        }
                        st.dragging = true;
                        st.hovered = true;
                        h_down.ui.set(st);
                        cx.notify(view_id);
                    });

                    // Release listener.
                    let h_up = handle_paint.clone();
                    window.on_mouse_event(move |_event: &MouseUpEvent, _, _, cx| {
                        let mut st = h_up.ui.get();
                        if st.dragging {
                            st.dragging = false;
                            h_up.ui.set(st);
                            h_up.end_drag();
                            cx.notify(view_id);
                        }
                    });
                },
            )
            .size_full(),
        )
        .into_any_element()
}

impl ScrollbarHandle for CarouselScrollbarHandle {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        self.list.viewport_bounds()
    }

    fn offset(&self) -> Point<Pixels> {
        let vp_h = f32::from(self.list.viewport_bounds().size.height);
        let pos = self
            .metrics
            .borrow()
            .scroll_position(self.list.logical_scroll_top(), vp_h);
        point(px(0.0), px(-pos))
    }

    fn set_offset(&self, offset: Point<Pixels>) {
        let vp_h = f32::from(self.list.viewport_bounds().size.height);
        let current_ix = self.list.logical_scroll_top().item_ix;
        if let Some(target) =
            self.metrics
                .borrow()
                .list_offset_for_position(-f32::from(offset.y), vp_h, current_ix)
        {
            self.list.scroll_to(target);
        }
    }

    fn content_size(&self) -> Size<Pixels> {
        let vp = self.list.viewport_bounds().size;
        let m = self.metrics.borrow();
        let total_h = m.total_height();
        let content_h = if m.is_looped && total_h > 0.0 {
            total_h + f32::from(vp.height)
        } else {
            total_h.max(f32::from(vp.height))
        };
        size(vp.width, px(content_h))
    }

    fn start_drag(&self) {
        self.list.scrollbar_drag_started();
    }

    fn end_drag(&self) {
        self.list.scrollbar_drag_ended();
    }
}

/// Silently recenters scroll position back into `CENTER_COPY` when approaching the outer copies.
pub(super) fn recentered_offset(scroll_top: ListOffset, cycle_len: usize) -> Option<ListOffset> {
    if cycle_len == 0 {
        return None;
    }
    let copy = scroll_top.item_ix / cycle_len;
    if copy <= 1 || copy >= LOOP_COPIES - 2 {
        Some(ListOffset {
            item_ix: CENTER_COPY * cycle_len + (scroll_top.item_ix % cycle_len),
            offset_in_item: scroll_top.offset_in_item,
        })
    } else {
        None
    }
}

pub(super) fn compute_carousel_transforms(
    cycle_rows: &[ProxyListRow],
    virtual_count: usize,
    is_looped: bool,
    list: &ListState,
    scrollbar: &CarouselScrollbarHandle,
    animate: bool,
) -> CarouselTransforms {
    if !animate || cycle_rows.is_empty() || virtual_count == 0 {
        return CarouselTransforms::default();
    }

    let vp = list.viewport_bounds();
    let vp_h = f32::from(vp.size.height);
    let vp_w = f32::from(vp.size.width);
    if vp_h <= 1.0 || vp_w <= 1.0 {
        return CarouselTransforms::default();
    }

    let scroll_top = list.logical_scroll_top();
    let metrics = scrollbar.borrow_metrics();
    let (top_strength, bottom_strength) = if is_looped {
        (1.0, 1.0)
    } else {
        let scroll_y = metrics.scroll_position(scroll_top, vp_h);
        let max_scroll = (metrics.total_height() - vp_h).max(0.0);
        let dist_to_bottom = (max_scroll - scroll_y).max(0.0);
        (
            (scroll_y / 90.0).clamp(0.0, 1.0),
            (dist_to_bottom / 90.0).clamp(0.0, 1.0),
        )
    };

    let first_idx = scroll_top.item_ix.min(virtual_count);
    let cycle_len = cycle_rows.len();
    let mut items = Vec::with_capacity(16);
    let mut cursor_y = -f32::from(scroll_top.offset_in_item);

    for v_idx in first_idx..virtual_count {
        let h = metrics.row_height(v_idx % cycle_len);
        let top_y = cursor_y;
        cursor_y += h;
        let center_y = top_y + h * 0.5;
        items.push(compute_row_transform_with_strength(
            center_y,
            vp_h,
            vp_w,
            top_strength,
            bottom_strength,
        ));
        if top_y > vp_h + 180.0 {
            break;
        }
    }

    CarouselTransforms { first_idx, items }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_rows() -> Vec<ProxyListRow> {
        vec![
            ProxyListRow::CycleDivider,
            ProxyListRow::GroupHeader {
                name: "A".into(),
                group_type: "Select".into(),
                now: "N1".into(),
                fixed: None,
                icon: None,
                expanded: true,
                empty: false,
                rotation: 1.0,
            },
            ProxyListRow::NodeRow {
                group_name: "A".into(),
                last: false,
                opacity: 1.0,
                active_node: "N1".into(),
                nodes: vec!["N1".into()],
            },
            ProxyListRow::NodeRow {
                group_name: "A".into(),
                last: true,
                opacity: 1.0,
                active_node: "N1".into(),
                nodes: vec!["N2".into()],
            },
            ProxyListRow::GroupHeader {
                name: "B".into(),
                group_type: "Select".into(),
                now: "N3".into(),
                fixed: None,
                icon: None,
                expanded: false,
                empty: false,
                rotation: 0.0,
            },
        ]
    }

    #[test]
    fn center_band_returns_identity() {
        let vp_h = 600.0_f32;
        let vp_w = 1000.0_f32;
        let edge_zone = (vp_h * 0.22).clamp(90.0, 160.0);
        for y in [edge_zone, vp_h * 0.5, vp_h - edge_zone] {
            assert_eq!(
                compute_row_transform(y, vp_h, vp_w),
                CarouselRowTransform::IDENTITY
            );
        }
    }

    #[test]
    fn top_and_bottom_edges_are_exact_vertical_mirrors() {
        let vp_h = 600.0;
        let vp_w = 1000.0;
        for d in [15.0_f32, 60.0, 100.0, 132.0] {
            let top = compute_row_transform(d, vp_h, vp_w);
            let bot = compute_row_transform(vp_h - d, vp_h, vp_w);
            assert!((top.inset_x - bot.inset_x).abs() < 1e-4);
            assert!((top.opacity - bot.opacity).abs() < 1e-4);
        }
    }

    #[test]
    fn cylindrical_curve_is_monotonic_with_soft_fade_to_zero() {
        let vp_h = 600.0_f32;
        let vp_w = 1000.0_f32;
        let edge_zone = (vp_h * 0.22).clamp(90.0, 160.0);
        let near_boundary = compute_row_transform(edge_zone - 2.0, vp_h, vp_w);
        assert!(near_boundary.inset_x < 0.05);
        assert!(near_boundary.opacity > 0.99);

        let mut prev_inset = 0.0;
        let mut prev_opacity = 1.0;
        for step in 1..=10 {
            let y = edge_zone * (1.0 - step as f32 / 10.0);
            let t = compute_row_transform(y, vp_h, vp_w);
            assert!(t.inset_x >= prev_inset);
            assert!(t.opacity <= prev_opacity);
            prev_inset = t.inset_x;
            prev_opacity = t.opacity;
        }
        assert!((prev_inset - 18.0).abs() < 1e-3);
        assert!(prev_opacity < 0.1);
        let past_edge = compute_row_transform(-20.0, vp_h, vp_w);
        assert_eq!(past_edge.opacity, 0.0);
    }

    #[test]
    fn max_inset_clamps_on_narrow_and_ultrawide_viewports() {
        let narrow = compute_row_transform(0.0, 600.0, 320.0);
        let ultrawide = compute_row_transform(0.0, 600.0, 2400.0);
        assert!((narrow.inset_x - 10.0).abs() < 1e-3);
        assert!((ultrawide.inset_x - 20.0).abs() < 1e-3);
    }

    #[test]
    fn zero_edge_strength_keeps_first_and_last_headers_flush() {
        assert_eq!(
            compute_row_transform_with_strength(20.0, 600.0, 1000.0, 0.0, 1.0),
            CarouselRowTransform::IDENTITY
        );
        assert_eq!(
            compute_row_transform_with_strength(580.0, 600.0, 1000.0, 1.0, 0.0),
            CarouselRowTransform::IDENTITY
        );
        let half = compute_row_transform_with_strength(0.0, 600.0, 1000.0, 0.5, 1.0);
        let full = compute_row_transform_with_strength(0.0, 600.0, 1000.0, 1.0, 1.0);
        assert!((half.inset_x - full.inset_x * 0.5).abs() < 1e-3);
    }

    #[test]
    fn recentered_offset_triggers_only_in_outer_copies() {
        let cycle_len = 12;
        for copy in 2..=(LOOP_COPIES - 3) {
            let offset = ListOffset {
                item_ix: copy * cycle_len + 5,
                offset_in_item: gpui::px(14.5),
            };
            assert!(recentered_offset(offset, cycle_len).is_none());
        }
        for copy in [0, 1, LOOP_COPIES - 2, LOOP_COPIES - 1] {
            let offset = ListOffset {
                item_ix: copy * cycle_len + 7,
                offset_in_item: gpui::px(19.0),
            };
            let next = recentered_offset(offset, cycle_len).expect("should recenter");
            assert_eq!(next.item_ix, CENTER_COPY * cycle_len + 7);
            assert_eq!(next.offset_in_item, gpui::px(19.0));
        }
        assert!(recentered_offset(
            ListOffset {
                item_ix: 0,
                offset_in_item: gpui::px(0.0)
            },
            0
        )
        .is_none());
    }

    #[test]
    fn estimate_cycle_height_includes_divider_headers_and_nodes() {
        let rows = sample_rows();
        let expected = rows
            .iter()
            .map(|row| exact_row_height(row, false))
            .sum::<f32>();
        assert!((estimate_cycle_height(&rows) - expected).abs() < 1e-4);
    }

    #[test]
    fn cycle_metrics_suppresses_bottom_pad_only_on_last_looped_row() {
        let rows = sample_rows();
        let looped = CycleScrollMetrics::from_rows(&rows, true);
        let plain = CycleScrollMetrics::from_rows(&rows, false);
        let last = rows.len() - 1;
        assert!((plain.row_height(last) - (GROUP_HEADER_HEIGHT + 10.0)).abs() < 1e-4);
        assert!((looped.row_height(last) - GROUP_HEADER_HEIGHT).abs() < 1e-4);
        assert!((plain.total_height() - looped.total_height() - 10.0).abs() < 1e-4);
    }

    #[test]
    fn scrollbar_position_is_invariant_across_loop_copies() {
        let rows = sample_rows();
        let metrics = CycleScrollMetrics::from_rows(&rows, true);
        let cycle_len = metrics.cycle_len();
        for local_idx in 0..cycle_len {
            let base = metrics.scroll_position(
                ListOffset {
                    item_ix: CENTER_COPY * cycle_len + local_idx,
                    offset_in_item: px(12.5),
                },
                200.0,
            );
            for copy in 0..LOOP_COPIES {
                let p = metrics.scroll_position(
                    ListOffset {
                        item_ix: copy * cycle_len + local_idx,
                        offset_in_item: px(12.5),
                    },
                    200.0,
                );
                assert!((p - base).abs() < 1e-4);
            }
        }
    }

    #[test]
    fn scrollbar_drag_round_trips_and_never_wraps_at_bottom() {
        let rows = sample_rows();
        let looped = CycleScrollMetrics::from_rows(&rows, true);
        let total_h = looped.total_height();
        let cycle_len = looped.cycle_len();

        for target_y in [0.0_f32, 18.0, 95.0, 175.0, total_h - 1.0] {
            let off = looped
                .list_offset_for_position(target_y, 200.0, CENTER_COPY * cycle_len)
                .expect("offset");
            let back = looped.scroll_position(off, 200.0);
            assert!((back - target_y).abs() < 1e-3);
        }

        // Dragging to exact total_h stays just before wrap instead of snapping to 0.
        let end_off = looped
            .list_offset_for_position(total_h, 200.0, CENTER_COPY * cycle_len)
            .expect("end offset");
        let end_pos = looped.scroll_position(end_off, 200.0);
        assert!(end_pos > total_h - 1.0);

        let plain = CycleScrollMetrics::from_rows(&rows, false);
        let extent = plain.total_height() - 200.0;
        for target_y in [0.0_f32, 42.0, extent] {
            let off = plain
                .list_offset_for_position(target_y, 200.0, 0)
                .expect("plain offset");
            let back = plain.scroll_position(off, 200.0);
            assert!((back - target_y).abs() < 1e-3);
        }
    }

    #[test]
    fn loop_scrollbar_segments_wrap_with_constant_total_length() {
        let vp_h = 468.0_f32;
        let total_h = 1493.0_f32;
        let track_h = 460.0_f32;
        let expected_len = vp_h / (total_h + vp_h) * track_h;

        // Single segment inside track.
        let (a, b) = loop_scrollbar_segments(0.25, vp_h, total_h, track_h);
        assert!(b.is_none());
        let (start, len) = a.expect("single segment");
        assert!((start - 0.25 * track_h).abs() < 1e-3);
        assert!((len - expected_len).abs() < 1e-3);

        // Wrapped across bottom/top seam — combined length stays constant.
        for progress in [0.85_f32, 0.90, 0.95, 0.99, 0.0, 0.01] {
            let (seg_a, seg_b) = loop_scrollbar_segments(progress, vp_h, total_h, track_h);
            let sum_h = seg_a.map_or(0.0, |(_, h)| h) + seg_b.map_or(0.0, |(_, h)| h);
            assert!(
                (sum_h - expected_len).abs() < 1e-3,
                "progress={progress}: sum_h={sum_h} vs expected={expected_len}"
            );
            if let Some((top, h)) = seg_a {
                assert!(top >= 0.0 && top + h <= track_h + 1e-3);
            }
            if let Some((top, h)) = seg_b {
                assert!(top.abs() < 1e-3 && h <= track_h + 1e-3);
            }
        }
    }
}
