//! Reusable virtualized YAML & diff viewer (unified + side-by-side) with click-to-copy.

use crate::components::app_tooltip;
use crate::pages::{DiffCell, compute_normalized_diff};
use crate::state::{AppState, ToastKind};
use crate::theme::QzyriumPalette;
use gpui::{
    ClipboardItem, Entity, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, UniformListScrollHandle, div, prelude::FluentBuilder as _,
    px, uniform_list,
};
use gpui_component::scroll::ScrollableElement as _;
use similar::ChangeTag;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

/// Fast content fingerprint for caching parsed diff / YAML line slices.
pub fn text_pair_fingerprint(a: &str, b: &str) -> u64 {
    let mut h = DefaultHasher::new();
    a.hash(&mut h);
    0xff_u8.hash(&mut h);
    b.hash(&mut h);
    h.finish()
}

/// Cached unified + side-by-side diff state paired with its virtualized scroll handle.
pub struct DiffCache {
    key: u64,
    unified: Rc<Vec<(ChangeTag, SharedString)>>,
    paired: Rc<Vec<(DiffCell, DiffCell)>>,
    scroll: UniformListScrollHandle,
}

impl Default for DiffCache {
    fn default() -> Self {
        Self::new()
    }
}

impl DiffCache {
    pub fn new() -> Self {
        Self {
            key: 0,
            unified: Rc::new(Vec::new()),
            paired: Rc::new(Vec::new()),
            scroll: UniformListScrollHandle::new(),
        }
    }

    pub fn clear(&mut self) {
        self.key = 0;
        self.unified = Rc::new(Vec::new());
        self.paired = Rc::new(Vec::new());
    }

    pub fn is_empty(&self) -> bool {
        self.unified.is_empty()
    }

    /// Recomputes cached diff lines only when `(orig, current)` changed.
    pub fn sync(&mut self, orig: &str, current: &str) {
        let fp = text_pair_fingerprint(orig, current);
        if self.key != fp {
            let (unified, paired) = compute_normalized_diff(orig, current);
            self.key = fp;
            self.unified = Rc::new(unified);
            self.paired = Rc::new(paired);
        }
    }

    pub fn unified(&self) -> Rc<Vec<(ChangeTag, SharedString)>> {
        self.unified.clone()
    }

    pub fn paired(&self) -> Rc<Vec<(DiffCell, DiffCell)>> {
        self.paired.clone()
    }

    pub fn scroll(&self) -> &UniformListScrollHandle {
        &self.scroll
    }
}

/// Cached numbered YAML lines view paired with its virtualized scroll handle.
pub struct YamlLinesCache {
    key: u64,
    lines: Rc<Vec<SharedString>>,
    scroll: UniformListScrollHandle,
}

impl Default for YamlLinesCache {
    fn default() -> Self {
        Self::new()
    }
}

impl YamlLinesCache {
    pub fn new() -> Self {
        Self {
            key: 0,
            lines: Rc::new(Vec::new()),
            scroll: UniformListScrollHandle::new(),
        }
    }

    pub fn clear(&mut self) {
        self.key = 0;
        self.lines = Rc::new(Vec::new());
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    pub fn sync(&mut self, yaml: &str) {
        let fp = text_pair_fingerprint(yaml, "");
        if self.key != fp {
            let lines: Vec<SharedString> = yaml
                .lines()
                .map(|l| SharedString::from(l.trim_end_matches('\r').to_owned()))
                .collect();
            self.key = fp;
            self.lines = Rc::new(lines);
        }
    }

    pub fn lines(&self) -> Rc<Vec<SharedString>> {
        self.lines.clone()
    }

    pub fn scroll(&self) -> &UniformListScrollHandle {
        &self.scroll
    }
}

/// Render a virtualized unified or side-by-side diff list with horizontal scroll, tooltips, and click-to-copy.
pub fn render_diff_pane(
    list_id: &'static str,
    row_id_prefix: &'static str,
    sbs_left_id: &'static str,
    sbs_right_id: &'static str,
    cache: &DiffCache,
    side_by_side: bool,
    p: &QzyriumPalette,
    state: Entity<AppState>,
    copied_msg: String,
) -> impl IntoElement {
    let p_d = p.clone();
    let unified = cache.unified();
    let paired = cache.paired();
    let scroll = cache.scroll().clone();

    div()
        .relative()
        .size_full()
        .overflow_hidden()
        .when(!side_by_side, |box_el| {
            let p_u = p_d.clone();
            let c_u = unified.clone();
            let count = c_u.len();
            let st_cp = state.clone();
            let cp_msg = copied_msg.clone();
            let scroll_u = scroll.clone();
            box_el
                .child(
                    uniform_list(list_id, count, move |range, _, _| {
                        range
                            .filter_map(|i| c_u.get(i).map(|row| (i, row)))
                            .map(|(i, (tag, txt))| {
                                let (bg, fg, prefix) = match tag {
                                    ChangeTag::Insert => (p_u.success.opacity(0.14), p_u.success, "+ "),
                                    ChangeTag::Delete => (p_u.destructive.opacity(0.14), p_u.destructive, "- "),
                                    ChangeTag::Equal => (gpui::transparent_black(), p_u.muted_foreground, "  "),
                                };
                                let long = txt.len() > 80;
                                let tip = txt.clone();
                                let line_cp = txt.clone();
                                let st_row = st_cp.clone();
                                let msg_row = cp_msg.clone();
                                let hover_bg = p_u.muted.opacity(0.45);
                                div()
                                    .id((row_id_prefix, i))
                                    .h(px(20.0))
                                    .px(px(6.0))
                                    .bg(bg)
                                    .hover(move |st| st.bg(hover_bg))
                                    .cursor_pointer()
                                    .font_family("Consolas")
                                    .text_size(px(11.5))
                                    .text_color(fg)
                                    .overflow_x_scroll()
                                    .whitespace_nowrap()
                                    .on_click(move |_, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            line_cp.to_string(),
                                        ));
                                        let m = msg_row.clone();
                                        st_row.update(cx, |s, cx| s.push_toast(m, ToastKind::Info, cx));
                                    })
                                    .when(long, |el| el.tooltip(app_tooltip(tip)))
                                    .child(format!("{}{}", prefix, txt))
                            })
                            .collect()
                    })
                    .track_scroll(&scroll_u)
                    .size_full()
                    .pr(px(10.0)),
                )
                .vertical_scrollbar(&scroll_u)
        })
        .when(side_by_side, |box_el| {
            let p_cnt = paired.len();
            let st_cp = state.clone();
            let cp_msg = copied_msg.clone();
            let scroll_s = scroll.clone();
            box_el
                .child(
                    uniform_list(list_id, p_cnt, move |range, _, _| {
                        range
                            .filter_map(|i| paired.get(i).map(|row| (i, row)))
                            .map(|(i, (left, right))| {
                                let render_cell = |side: &'static str, opt: &DiffCell| {
                                    let (bg, fg, text, tip) = match opt {
                                        Some((ChangeTag::Delete, t)) => (
                                            p_d.destructive.opacity(0.14),
                                            p_d.destructive,
                                            format!("- {t}"),
                                            Some(t.clone()),
                                        ),
                                        Some((ChangeTag::Insert, t)) => (
                                            p_d.success.opacity(0.14),
                                            p_d.success,
                                            format!("+ {t}"),
                                            Some(t.clone()),
                                        ),
                                        Some((ChangeTag::Equal, t)) => (
                                            gpui::transparent_black(),
                                            p_d.muted_foreground,
                                            format!("  {t}"),
                                            Some(t.clone()),
                                        ),
                                        None => (
                                            p_d.muted.opacity(0.18),
                                            p_d.muted_foreground,
                                            String::new(),
                                            None,
                                        ),
                                    };
                                    let long = tip.as_ref().is_some_and(|t| t.len() > 45);
                                    let copy_txt = tip.clone();
                                    let st_row = st_cp.clone();
                                    let msg_row = cp_msg.clone();
                                    div()
                                        .id((side, i))
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .h(px(20.0))
                                        .px(px(6.0))
                                        .bg(bg)
                                        .font_family("Consolas")
                                        .text_size(px(11.0))
                                        .text_color(fg)
                                        .overflow_x_scroll()
                                        .whitespace_nowrap()
                                        .when_some(copy_txt, |el, raw_t| {
                                            el.cursor_pointer().on_click(move |_, _, cx| {
                                                cx.write_to_clipboard(ClipboardItem::new_string(
                                                    raw_t.to_string(),
                                                ));
                                                let m = msg_row.clone();
                                                st_row.update(cx, |s, cx| {
                                                    s.push_toast(m, ToastKind::Info, cx);
                                                });
                                            })
                                        })
                                        .when(long, |el| {
                                            if let Some(t) = tip {
                                                el.tooltip(app_tooltip(t))
                                            } else {
                                                el
                                            }
                                        })
                                        .child(text)
                                };
                                div()
                                    .w_full()
                                    .h(px(20.0))
                                    .flex()
                                    .gap(px(4.0))
                                    .child(render_cell(sbs_left_id, left))
                                    .child(render_cell(sbs_right_id, right))
                            })
                            .collect()
                    })
                    .track_scroll(&scroll_s)
                    .size_full()
                    .pr(px(10.0)),
                )
                .vertical_scrollbar(&scroll_s)
        })
}

/// Render a virtualized read-only YAML line list with line numbers and click-to-copy.
pub fn render_yaml_lines_pane(
    list_id: &'static str,
    row_id_prefix: &'static str,
    cache: &YamlLinesCache,
    p: &QzyriumPalette,
    state: Entity<AppState>,
    copied_msg: String,
) -> impl IntoElement {
    let yaml_lines = cache.lines();
    let line_count = yaml_lines.len();
    let scroll = cache.scroll().clone();
    let fg = p.foreground;
    let muted = p.muted_foreground;
    let hover_bg = p.muted.opacity(0.45);

    div()
        .relative()
        .size_full()
        .overflow_hidden()
        .child(
            uniform_list(list_id, line_count, move |range, _, _| {
                range
                    .filter_map(|i| yaml_lines.get(i).map(|l| (i, l)))
                    .map(|(i, line)| {
                        let long = line.len() > 80;
                        let tip = line.clone();
                        let line_cp = line.clone();
                        let st_row = state.clone();
                        let msg_row = copied_msg.clone();
                        div()
                            .id((row_id_prefix, i))
                            .h(px(19.0))
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .px(px(6.0))
                            .hover(move |st| st.bg(hover_bg))
                            .cursor_pointer()
                            .font_family("Consolas")
                            .text_size(px(11.5))
                            .overflow_x_scroll()
                            .whitespace_nowrap()
                            .on_click(move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(line_cp.to_string()));
                                let m = msg_row.clone();
                                st_row.update(cx, |s, cx| s.push_toast(m, ToastKind::Info, cx));
                            })
                            .when(long, |el| el.tooltip(app_tooltip(tip)))
                            .child(
                                div()
                                    .w(px(36.0))
                                    .flex_shrink_0()
                                    .text_right()
                                    .text_color(muted.opacity(0.6))
                                    .child(format!("{}", i + 1)),
                            )
                            .child(div().text_color(fg).child(line.clone()))
                    })
                    .collect()
            })
            .track_scroll(&scroll)
            .size_full()
            .pr(px(10.0)),
        )
        .vertical_scrollbar(&scroll)
}
