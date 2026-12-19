pub mod connections;
pub mod dashboard;
pub mod logs;
pub mod profile_config;
pub mod profiles;
pub mod proxies;
pub mod rules;
pub mod settings;

use crate::AppState;
use gpui::{AppContext, Context, Entity, SharedString, Subscription, Window};
use gpui_component::input::{InputEvent, InputState};
use similar::{ChangeTag, TextDiff};
use std::borrow::Cow;

#[derive(Clone, Debug)]
pub(crate) struct UnifiedDiffRow {
    pub tag: ChangeTag,
    pub old_line: Option<usize>,
    pub new_line: Option<usize>,
    pub text: SharedString,
}

#[derive(Clone, Debug)]
pub(crate) struct SideDiffCell {
    pub tag: ChangeTag,
    pub line_no: usize,
    pub text: SharedString,
}

pub(crate) type DiffCell = Option<SideDiffCell>;
pub(crate) type NormalizedDiff = (Vec<UnifiedDiffRow>, Vec<(DiffCell, DiffCell)>);

/// Normalize CRLF/CR line endings to LF so line-based diffs never flag every unchanged
/// line on Windows profiles as deleted + inserted.
pub(crate) fn normalize_newlines(input: &str) -> Cow<'_, str> {
    if input.contains('\r') {
        Cow::Owned(input.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        Cow::Borrowed(input)
    }
}

/// Compute unified diff lines and hunk-paired side-by-side diff rows with normalized newlines.
pub(crate) fn compute_normalized_diff(orig: &str, current: &str) -> NormalizedDiff {
    let orig_norm = normalize_newlines(orig);
    let curr_norm = normalize_newlines(current);
    let diff = TextDiff::from_lines(orig_norm.as_ref(), curr_norm.as_ref());

    let unified: Vec<UnifiedDiffRow> = diff
        .iter_all_changes()
        .map(|ch| {
            let line = ch.to_string_lossy();
            let clean = line.trim_end_matches(['\r', '\n']);
            UnifiedDiffRow {
                tag: ch.tag(),
                old_line: ch.old_index().map(|i| i + 1),
                new_line: ch.new_index().map(|i| i + 1),
                text: SharedString::from(clean.to_owned()),
            }
        })
        .collect();

    let mut paired: Vec<(DiffCell, DiffCell)> = Vec::with_capacity(unified.len());
    let mut idx = 0usize;
    while idx < unified.len() {
        match unified[idx].tag {
            ChangeTag::Equal => {
                let row = &unified[idx];
                paired.push((
                    Some(SideDiffCell {
                        tag: ChangeTag::Equal,
                        line_no: row.old_line.unwrap_or(0),
                        text: row.text.clone(),
                    }),
                    Some(SideDiffCell {
                        tag: ChangeTag::Equal,
                        line_no: row.new_line.unwrap_or(0),
                        text: row.text.clone(),
                    }),
                ));
                idx += 1;
            }
            ChangeTag::Delete | ChangeTag::Insert => {
                let mut dels = Vec::new();
                let mut ins = Vec::new();
                while idx < unified.len() && unified[idx].tag != ChangeTag::Equal {
                    let row = &unified[idx];
                    match row.tag {
                        ChangeTag::Delete => dels.push(SideDiffCell {
                            tag: ChangeTag::Delete,
                            line_no: row.old_line.unwrap_or(0),
                            text: row.text.clone(),
                        }),
                        ChangeTag::Insert => ins.push(SideDiffCell {
                            tag: ChangeTag::Insert,
                            line_no: row.new_line.unwrap_or(0),
                            text: row.text.clone(),
                        }),
                        ChangeTag::Equal => break,
                    }
                    idx += 1;
                }
                let rows = dels.len().max(ins.len());
                for r in 0..rows {
                    let left = dels.get(r).cloned();
                    let right = ins.get(r).cloned();
                    paired.push((left, right));
                }
            }
        }
    }
    (unified, paired)
}

// Keep the query across page changes without retaining the input or its subscriptions.
fn search_field<T: 'static>(
    state: &Entity<AppState>,
    placeholder: String,
    query: &str,
    save: fn(&mut AppState, String),
    window: &mut Window,
    cx: &mut Context<T>,
) -> (Entity<InputState>, Subscription) {
    let input = cx.new(|cx| {
        let mut input = InputState::new(window, cx).placeholder(placeholder);
        if !query.is_empty() {
            input.set_value(query.to_owned(), window, cx);
        }
        input
    });
    let state = state.clone();
    let subscription = cx.subscribe(&input, move |_, input, event: &InputEvent, cx| {
        if matches!(event, InputEvent::Change) {
            let query = input.read(cx).value().to_string();
            state.update(cx, |s, cx| {
                save(s, query);
                cx.notify();
            });
        }
    });
    (input, subscription)
}

#[cfg(test)]
mod diff_tests {
    use super::*;

    #[test]
    fn crlf_and_lf_identical_yaml_has_zero_changes() {
        let (unified, paired) = compute_normalized_diff(
            "proxies: []\r\nrules:\r\n  - MATCH,DIRECT\r\n",
            "proxies: []\nrules:\n  - MATCH,DIRECT\n",
        );
        assert!(unified.iter().all(|row| row.tag == ChangeTag::Equal));
        assert_eq!(unified[0].old_line, Some(1));
        assert_eq!(unified[0].new_line, Some(1));
        assert_eq!(paired.len(), 3);
        assert_eq!(paired[2].0.as_ref().unwrap().line_no, 3);
    }

    #[test]
    fn side_by_side_pairs_adjacent_delete_and_insert_hunks() {
        let (_, paired) = compute_normalized_diff(
            "mode: rule\nlog-level: info\n",
            "mode: global\nlog-level: debug\nipv6: true\n",
        );
        assert_eq!(paired.len(), 3);
        assert_eq!(paired[0].0.as_ref().unwrap().text.as_ref(), "mode: rule");
        assert_eq!(paired[0].0.as_ref().unwrap().line_no, 1);
        assert_eq!(paired[0].1.as_ref().unwrap().text.as_ref(), "mode: global");
        assert_eq!(paired[0].1.as_ref().unwrap().line_no, 1);
        assert_eq!(paired[1].0.as_ref().unwrap().text.as_ref(), "log-level: info");
        assert_eq!(paired[1].0.as_ref().unwrap().line_no, 2);
        assert_eq!(paired[1].1.as_ref().unwrap().text.as_ref(), "log-level: debug");
        assert_eq!(paired[1].1.as_ref().unwrap().line_no, 2);
        assert!(paired[2].0.is_none());
        assert_eq!(paired[2].1.as_ref().unwrap().text.as_ref(), "ipv6: true");
        assert_eq!(paired[2].1.as_ref().unwrap().line_no, 3);
    }
}
