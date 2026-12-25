//! Reusable virtualized YAML & diff viewer (unified + side-by-side) with click-to-copy.

use crate::components::{app_tooltip, copy_with_toast};
use crate::pages::{compute_normalized_diff, DiffCell, SideDiffCell, UnifiedDiffRow};
use crate::state::AppState;
use crate::theme::QzyriumPalette;
use gpui::{
    div, prelude::FluentBuilder as _, px, uniform_list, Div, Entity, Hsla, InteractiveElement,
    IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled,
    UniformListScrollHandle,
};
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::StyledExt as _;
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
    unified: Rc<Vec<UnifiedDiffRow>>,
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

    pub(crate) fn unified(&self) -> Rc<Vec<UnifiedDiffRow>> {
        self.unified.clone()
    }

    pub(crate) fn paired(&self) -> Rc<Vec<(DiffCell, DiffCell)>> {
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

/// Column header row shown above a side-by-side diff pane.
pub fn render_sbs_column_headers(
    p: &QzyriumPalette,
    left_label: impl Into<String>,
    right_label: impl Into<String>,
) -> Div {
    div()
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(px(4.0))
        .pr(px(crate::components::SCROLLBAR_GUTTER))
        .text_xs()
        .font_medium()
        .text_color(p.muted_foreground)
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .px(px(6.0))
                .truncate()
                .child(left_label.into()),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .px(px(6.0))
                .truncate()
                .child(right_label.into()),
        )
}

/// Bordered background frame wrapping a virtualized diff or YAML lines pane.
pub fn diff_pane_frame(p: &QzyriumPalette, pad: f32, radius: f32) -> Div {
    div()
        .relative()
        .flex_1()
        .min_w(px(0.0))
        .min_h(px(0.0))
        .p(px(pad))
        .rounded(px(radius))
        .bg(p.background)
        .border_1()
        .border_color(p.border)
        .overflow_hidden()
}

fn diff_tag_style(p: &QzyriumPalette, tag: ChangeTag) -> (Hsla, Hsla, &'static str) {
    match tag {
        ChangeTag::Insert => (p.success.opacity(0.14), p.success, "+ "),
        ChangeTag::Delete => (p.destructive.opacity(0.14), p.destructive, "- "),
        ChangeTag::Equal => (gpui::transparent_black(), p.muted_foreground, "  "),
    }
}

/// Element IDs used by `render_diff_pane` for its virtualized list and row elements.
#[derive(Clone, Copy)]
pub struct DiffPaneIds {
    pub list: &'static str,
    pub row: &'static str,
    pub sbs_left: &'static str,
    pub sbs_right: &'static str,
}

/// Render a virtualized unified or side-by-side diff list with horizontal scroll, tooltips, and click-to-copy.
pub fn render_diff_pane(
    ids: DiffPaneIds,
    cache: &DiffCache,
    side_by_side: bool,
    p: &QzyriumPalette,
    state: Entity<AppState>,
    copied_msg: String,
) -> impl IntoElement {
    let list_id = ids.list;
    let row_id_prefix = ids.row;
    let sbs_left_id = ids.sbs_left;
    let sbs_right_id = ids.sbs_right;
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
                    uniform_list(list_id, count, move |range, _, cx| {
                        let mono = crate::theme::mono_font(cx);
                        range
                            .filter_map(|i| c_u.get(i).map(|row| (i, row)))
                            .map(|(i, row)| {
                                let (bg, fg, prefix) = diff_tag_style(&p_u, row.tag);
                                let txt = &row.text;
                                let old_s = row.old_line.map(|n| n.to_string()).unwrap_or_default();
                                let new_s = row.new_line.map(|n| n.to_string()).unwrap_or_default();
                                let long = txt.len() > 80;
                                let tip = txt.clone();
                                let line_cp = txt.clone();
                                let st_row = st_cp.clone();
                                let msg_row = cp_msg.clone();
                                let hover_bg = p_u.muted.opacity(0.45);
                                let gutter_fg = p_u.muted_foreground.opacity(0.65);
                                div()
                                    .id((row_id_prefix, i))
                                    .h(px(20.0))
                                    .px(px(6.0))
                                    .bg(bg)
                                    .hover(move |st| st.bg(hover_bg))
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .font_family(mono.clone())
                                    .text_size(px(11.5))
                                    .on_click(move |_, _, cx| {
                                        copy_with_toast(
                                            &st_row,
                                            line_cp.as_ref(),
                                            msg_row.clone(),
                                            cx,
                                        );
                                    })
                                    .when(long, |el| el.tooltip(app_tooltip(tip)))
                                    .child(
                                        div()
                                            .w(px(34.0))
                                            .flex_shrink_0()
                                            .text_right()
                                            .text_color(gutter_fg)
                                            .child(old_s),
                                    )
                                    .child(
                                        div()
                                            .w(px(34.0))
                                            .flex_shrink_0()
                                            .text_right()
                                            .text_color(gutter_fg)
                                            .child(new_s),
                                    )
                                    .child(
                                        div()
                                            .w(px(1.0))
                                            .h(px(14.0))
                                            .flex_shrink_0()
                                            .bg(p_u.border.opacity(0.5)),
                                    )
                                    .child(
                                        div()
                                            .id((row_id_prefix, i.saturating_add(1_000_000)))
                                            .flex_1()
                                            .min_w(px(0.0))
                                            .text_color(fg)
                                            .overflow_x_scroll()
                                            .whitespace_nowrap()
                                            .child(format!("{}{}", prefix, txt)),
                                    )
                            })
                            .collect()
                    })
                    .track_scroll(&scroll_u)
                    .size_full()
                    .pr(px(crate::components::SCROLLBAR_GUTTER)),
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
                    uniform_list(list_id, p_cnt, move |range, _, cx| {
                        let mono = crate::theme::mono_font(cx);
                        range
                            .filter_map(|i| paired.get(i).map(|row| (i, row)))
                            .map(|(i, (left, right))| {
                                let render_cell = |side: &'static str, opt: &DiffCell| {
                                    let (bg, fg, line_s, text, tip) = match opt {
                                        Some(SideDiffCell {
                                            tag,
                                            line_no,
                                            text: t,
                                        }) => {
                                            let (bg, fg, prefix) = diff_tag_style(&p_d, *tag);
                                            (
                                                bg,
                                                fg,
                                                line_no.to_string(),
                                                format!("{prefix}{t}"),
                                                Some(t.clone()),
                                            )
                                        }
                                        None => (
                                            p_d.muted.opacity(0.18),
                                            p_d.muted_foreground,
                                            String::new(),
                                            String::new(),
                                            None,
                                        ),
                                    };
                                    let long = tip.as_ref().is_some_and(|t| t.len() > 45);
                                    let copy_txt = tip.clone();
                                    let st_row = st_cp.clone();
                                    let msg_row = cp_msg.clone();
                                    let gutter_fg = p_d.muted_foreground.opacity(0.65);
                                    let hover_bg = p_d.muted.opacity(0.45);
                                    div()
                                        .id((side, i))
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .h(px(20.0))
                                        .px(px(6.0))
                                        .bg(bg)
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .font_family(mono.clone())
                                        .text_size(px(11.0))
                                        .when_some(copy_txt, |el, raw_t| {
                                            el.cursor_pointer()
                                                .hover(move |st| st.bg(hover_bg))
                                                .on_click(move |_, _, cx| {
                                                    copy_with_toast(
                                                        &st_row,
                                                        raw_t.as_ref(),
                                                        msg_row.clone(),
                                                        cx,
                                                    );
                                                })
                                        })
                                        .when(long, |el| {
                                            if let Some(t) = tip {
                                                el.tooltip(app_tooltip(t))
                                            } else {
                                                el
                                            }
                                        })
                                        .child(
                                            div()
                                                .w(px(34.0))
                                                .flex_shrink_0()
                                                .text_right()
                                                .text_color(gutter_fg)
                                                .child(line_s),
                                        )
                                        .child(
                                            div()
                                                .w(px(1.0))
                                                .h(px(14.0))
                                                .flex_shrink_0()
                                                .bg(p_d.border.opacity(0.5)),
                                        )
                                        .child(
                                            div()
                                                .id((side, i.saturating_add(1_000_000)))
                                                .flex_1()
                                                .min_w(px(0.0))
                                                .text_color(fg)
                                                .overflow_x_scroll()
                                                .whitespace_nowrap()
                                                .child(text),
                                        )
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
                    .pr(px(crate::components::SCROLLBAR_GUTTER)),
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
            uniform_list(list_id, line_count, move |range, _, cx| {
                let mono = crate::theme::mono_font(cx);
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
                            .font_family(mono.clone())
                            .text_size(px(11.5))
                            .on_click(move |_, _, cx| {
                                copy_with_toast(&st_row, line_cp.as_ref(), msg_row.clone(), cx);
                            })
                            .when(long, |el| el.tooltip(app_tooltip(tip)))
                            .child(
                                div()
                                    .w(px(36.0))
                                    .flex_shrink_0()
                                    .text_right()
                                    .text_color(muted.opacity(0.65))
                                    .child(format!("{}", i + 1)),
                            )
                            .child(
                                div()
                                    .id((row_id_prefix, i.saturating_add(1_000_000)))
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .text_color(fg)
                                    .overflow_x_scroll()
                                    .whitespace_nowrap()
                                    .child(line.clone()),
                            )
                    })
                    .collect()
            })
            .track_scroll(&scroll)
            .size_full()
            .pr(px(crate::components::SCROLLBAR_GUTTER)),
        )
        .vertical_scrollbar(&scroll)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diff_cache_syncs_reuses_and_invalidates_properly() {
        let mut cache = DiffCache::new();
        assert!(cache.is_empty());

        cache.sync("a: 1\nb: 2\n", "a: 1\nb: 3\n");
        assert!(!cache.is_empty());
        let first_unified = cache.unified();
        let first_paired = cache.paired();
        assert_eq!(first_unified.len(), 3);
        assert_eq!(first_paired.len(), 2);

        // Re-sync with identical inputs reuses cached Rc buffers without recomputing.
        cache.sync("a: 1\nb: 2\n", "a: 1\nb: 3\n");
        assert!(Rc::ptr_eq(&first_unified, &cache.unified()));
        assert!(Rc::ptr_eq(&first_paired, &cache.paired()));

        // Changed input invalidates cache and replaces rows.
        cache.sync("a: 1\nb: 2\n", "a: 1\nb: 2\nc: 4\n");
        assert!(!Rc::ptr_eq(&first_unified, &cache.unified()));
        assert_eq!(cache.unified().len(), 3);
        assert_eq!(cache.paired().len(), 3);

        // Clear resets key & drops cached buffers; re-sync recomputes cleanly.
        cache.clear();
        assert!(cache.is_empty());
        assert!(cache.paired().is_empty());
        cache.sync("a: 1\nb: 2\n", "a: 1\nb: 2\nc: 4\n");
        assert_eq!(cache.unified().len(), 3);
    }

    #[test]
    fn yaml_lines_cache_syncs_strips_cr_and_invalidates() {
        let mut cache = YamlLinesCache::new();
        assert!(cache.is_empty());

        cache.sync("mode: rule\r\nmixed-port: 7895\r\n");
        let first = cache.lines();
        assert_eq!(first.len(), 2);
        assert_eq!(first[0].as_ref(), "mode: rule");
        assert_eq!(first[1].as_ref(), "mixed-port: 7895");

        // Identical input reuses cached Rc.
        cache.sync("mode: rule\r\nmixed-port: 7895\r\n");
        assert!(Rc::ptr_eq(&first, &cache.lines()));

        // Modified input invalidates cache.
        cache.sync("mode: global\n");
        assert!(!Rc::ptr_eq(&first, &cache.lines()));
        assert_eq!(cache.lines().len(), 1);
        assert_eq!(cache.lines()[0].as_ref(), "mode: global");

        // Clear resets to empty.
        cache.clear();
        assert!(cache.is_empty());
        assert!(cache.lines().is_empty());
    }
}
