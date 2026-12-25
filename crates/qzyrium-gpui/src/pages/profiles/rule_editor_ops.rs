//! Rule editor interaction, drag-scroll, inline edit animation, and dirty-state helpers.

use super::ProfilesPageView;
use crate::state::rules::validate_rule_pair;
use crate::state::{AppState, ToastKind};
use gpui::{px, App, Context, Focusable, Window};
use qzyrium_core::rule_editor::{
    convert_visual_rule_to_string, supports_no_resolve, supports_src, validate_rule_proxy,
    VisualRuleItem, RULE_DEFINITIONS,
};

fn inline_edit_differs(
    item: &VisualRuleItem,
    rule_type: &str,
    payload: &str,
    proxy: &str,
    no_resolve: bool,
    src: bool,
) -> bool {
    let orig_no_resolve = item
        .additional_params
        .iter()
        .any(|p| p.eq_ignore_ascii_case("no-resolve"))
        && supports_no_resolve(&item.rule_type);
    let orig_src = item
        .additional_params
        .iter()
        .any(|p| p.eq_ignore_ascii_case("src"))
        && supports_src(&item.rule_type);
    let cur_no_resolve = no_resolve && supports_no_resolve(rule_type);
    let cur_src = src && supports_src(rule_type);
    !item.rule_type.eq_ignore_ascii_case(rule_type)
        || item.payload.trim() != payload
        || item.proxy.trim() != proxy
        || orig_no_resolve != cur_no_resolve
        || orig_src != cur_src
}

impl ProfilesPageView {
    pub(super) fn splice_rule_row(&mut self, pos: usize) {
        if pos < self.rule_list_state.item_count() {
            self.rule_list_state.splice(pos..pos + 1, 1);
        }
    }

    pub(super) fn step_rule_drag_scroll(&mut self, cx: &mut Context<Self>) -> bool {
        if !cx.has_active_drag() || self.rule_drag_scroll_speed.abs() < 0.1 {
            self.rule_drag_scroll_speed = 0.0;
            self.rule_drag_source_idx = None;
            return false;
        }
        let cur = -self.rule_list_state.scroll_px_offset_for_scrollbar().y;
        let max = self.rule_list_state.max_offset_for_scrollbar().y;
        let delta = px(self.rule_drag_scroll_speed);
        let clamped = if delta > px(0.0) {
            delta.min((max - cur).max(px(0.0)))
        } else {
            delta.max(-cur.max(px(0.0)))
        };
        if clamped != px(0.0) {
            self.rule_list_state.scroll_by(clamped);
            cx.notify();
        }
        true
    }

    pub(super) fn ensure_rule_drag_scroll_loop(&mut self, cx: &mut Context<Self>) {
        if self.rule_drag_scroll_running {
            return;
        }
        self.rule_drag_scroll_running = true;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(16))
                .await;
            let keep_going = this
                .update(cx, |page, cx| {
                    let cont = page.step_rule_drag_scroll(cx);
                    if !cont {
                        page.rule_drag_scroll_running = false;
                    }
                    cont
                })
                .unwrap_or(false);
            if !keep_going {
                break;
            }
        })
        .detach();
    }

    pub(super) fn insert_new_visual_rule(
        &mut self,
        position: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let def = RULE_DEFINITIONS[self.rule_type_idx % RULE_DEFINITIONS.len()];
        let payload = if def.name == "MATCH" {
            String::new()
        } else {
            self.rule_payload_input.read(cx).value().trim().to_string()
        };
        let targets = self.state.read(cx).rule_editor_targets.clone();
        let proxy = targets
            .get(self.rule_target_idx % targets.len().max(1))
            .cloned()
            .unwrap_or_else(|| "DIRECT".to_string());
        if let Err(err) = validate_rule_pair(def.name, &payload, &proxy) {
            self.state
                .update(cx, |s, cx| s.push_toast(err, ToastKind::Error, cx));
            return;
        }
        let mut additional_params = Vec::new();
        if self.rule_no_resolve && supports_no_resolve(def.name) {
            additional_params.push("no-resolve".to_string());
        }
        if self.rule_src && supports_src(def.name) {
            additional_params.push("src".to_string());
        }
        let item = VisualRuleItem {
            id: uuid::Uuid::new_v4().to_string(),
            rule_type: def.name.to_string(),
            payload,
            proxy,
            additional_params,
            position: Some(position.to_string()),
            is_custom: true,
            is_deleted: false,
            offset: Some(0),
            source_rule: None,
            source_occurrence: None,
            is_moved: false,
            enabled: true,
            validation_error: None,
        };
        self.state.update(cx, |s, cx| {
            let list = std::sync::Arc::make_mut(&mut s.visual_rules);
            if position == "top" {
                list.insert(0, item);
            } else {
                let match_idx = list
                    .iter()
                    .rposition(|r| r.rule_type.eq_ignore_ascii_case("MATCH"))
                    .unwrap_or(list.len());
                list.insert(match_idx, item);
            }
            s.sync_rule_editor_dirty();
            cx.notify();
        });
        self.rule_payload_input
            .update(cx, |inp, cx| inp.set_value("", window, cx));
    }

    pub(super) fn is_rule_editor_dirty(&self, cx: &App) -> bool {
        let s = self.state.read(cx);
        if AppState::visual_rules_fingerprint(&s.visual_rules) != s.visual_rules_initial_fingerprint
        {
            return true;
        }
        if self.rule_yaml_mode {
            let cur_yaml = self.rule_yaml_input.read(cx).value();
            if cur_yaml.as_str() != self.rule_yaml_snapshot.as_str() {
                return true;
            }
        }
        if let Some(ref edit_id) = self.editing_rule_id {
            if let Some(r) = s.visual_rules.iter().find(|item| &item.id == edit_id) {
                let is_match = self.edit_rule_type.eq_ignore_ascii_case("MATCH");
                let cur_payload = if is_match {
                    String::new()
                } else {
                    self.edit_rule_payload_input
                        .read(cx)
                        .value()
                        .trim()
                        .to_string()
                };
                if inline_edit_differs(
                    r,
                    self.edit_rule_type.trim(),
                    &cur_payload,
                    self.edit_rule_proxy.trim(),
                    self.edit_rule_no_resolve,
                    self.edit_rule_src,
                ) {
                    return true;
                }
            }
        }
        false
    }

    fn find_filtered_rule_pos(&self, rule_id: &str, cx: &App) -> Option<usize> {
        let search_q = self
            .rule_search_input
            .read(cx)
            .value()
            .trim()
            .to_lowercase();
        let s = self.state.read(cx);
        if let Some((v, q, indices, _, _)) = self.rule_filter_cache.as_ref() {
            if *v == s.visual_rules_version && q == &search_q {
                return indices.iter().position(|&orig_idx| {
                    s.visual_rules
                        .get(orig_idx)
                        .is_some_and(|item| item.id == rule_id)
                });
            }
        }
        s.visual_rules
            .iter()
            .filter(|item| {
                search_q.is_empty()
                    || crate::format::contains_ci(&convert_visual_rule_to_string(item), &search_q)
            })
            .position(|item| item.id == rule_id)
    }

    fn animate_inline_rule_transition(
        &mut self,
        opening_id: Option<String>,
        closing_id: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.edit_anim_gen = self.edit_anim_gen.wrapping_add(1);
        let gen = self.edit_anim_gen;

        if crate::components::reduced_motion() {
            self.edit_open_t = 1.0;
            self.closing_edit_rule_id = None;
            self.closing_edit_t = 0.0;
            if let Some(ref id) = opening_id {
                if let Some(p) = self.find_filtered_rule_pos(id, cx) {
                    self.splice_rule_row(p);
                }
            }
            if let Some(ref id) = closing_id {
                if let Some(p) = self.find_filtered_rule_pos(id, cx) {
                    self.splice_rule_row(p);
                }
            }
            cx.notify();
            return;
        }

        if opening_id.is_some() {
            self.edit_open_t = 0.0;
        } else {
            self.edit_open_t = 1.0;
        }
        if let Some(ref cid) = closing_id {
            self.closing_edit_rule_id = Some(cid.clone());
            self.closing_edit_t = 1.0;
        } else {
            self.closing_edit_rule_id = None;
            self.closing_edit_t = 0.0;
        }

        if let Some(ref id) = opening_id {
            if let Some(p) = self.find_filtered_rule_pos(id, cx) {
                self.splice_rule_row(p);
            }
        }
        if let Some(ref id) = closing_id {
            if let Some(p) = self.find_filtered_rule_pos(id, cx) {
                self.splice_rule_row(p);
            }
        }
        cx.notify();

        const STEPS: u32 = 12;
        cx.spawn(async move |this, cx| {
            for step in 1..=STEPS {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(14))
                    .await;
                let linear = step as f32 / STEPS as f32;
                let eased = 1.0 - (1.0 - linear).powi(3);
                let finished = step == STEPS;
                let keep = this
                    .update(cx, |page, cx| {
                        if page.edit_anim_gen != gen {
                            return false;
                        }
                        if let Some(ref oid) = opening_id {
                            page.edit_open_t = if finished { 1.0 } else { eased };
                            if let Some(p) = page.find_filtered_rule_pos(oid, cx) {
                                page.splice_rule_row(p);
                            }
                        }
                        if let Some(ref cid) = closing_id {
                            if finished {
                                page.closing_edit_rule_id = None;
                                page.closing_edit_t = 0.0;
                            } else {
                                page.closing_edit_t = (1.0 - eased).max(0.0);
                            }
                            if let Some(p) = page.find_filtered_rule_pos(cid, cx) {
                                page.splice_rule_row(p);
                            }
                        }
                        cx.notify();
                        !finished
                    })
                    .unwrap_or(false);
                if !keep {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn commit_inline_edit_if_changed(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(edit_id) = self.editing_rule_id.clone() else {
            return true;
        };
        let is_match = self.edit_rule_type.trim().eq_ignore_ascii_case("MATCH");
        let payload = if is_match {
            String::new()
        } else {
            self.edit_rule_payload_input
                .read(cx)
                .value()
                .trim()
                .to_string()
        };
        let proxy = self.edit_rule_proxy.trim().to_string();
        let rule_type_name = self.edit_rule_type.trim().to_string();
        let differs = self
            .state
            .read(cx)
            .visual_rules
            .iter()
            .find(|r| r.id == edit_id)
            .is_some_and(|item| {
                inline_edit_differs(
                    item,
                    &rule_type_name,
                    &payload,
                    &proxy,
                    self.edit_rule_no_resolve,
                    self.edit_rule_src,
                )
            });
        if differs {
            self.apply_inline_rule_edit(&edit_id, window, cx)
        } else {
            self.editing_rule_id = None;
            true
        }
    }

    pub(super) fn begin_inline_rule_edit(
        &mut self,
        rule_id: &str,
        list_pos: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.state.read(cx).rule_editor_saving {
            return;
        }
        let prev_id = self
            .editing_rule_id
            .clone()
            .filter(|id| id.as_str() != rule_id);
        if prev_id.is_some() && !self.commit_inline_edit_if_changed(window, cx) {
            return;
        }
        let Some(r) = self
            .state
            .read(cx)
            .visual_rules
            .iter()
            .find(|r| r.id == rule_id)
            .cloned()
        else {
            return;
        };
        // Preserve existing rule proxy target even if it comes from a proxy-provider or external group
        self.state.update(cx, |s, _| {
            if !r.proxy.trim().is_empty() && !s.rule_editor_targets.iter().any(|t| t == &r.proxy) {
                std::sync::Arc::make_mut(&mut s.rule_editor_targets).push(r.proxy.clone());
            }
        });
        self.edit_rule_type = r.rule_type.clone();
        self.edit_rule_proxy = r.proxy.clone();
        self.edit_rule_no_resolve = r
            .additional_params
            .iter()
            .any(|p| p.eq_ignore_ascii_case("no-resolve"));
        self.edit_rule_src = r
            .additional_params
            .iter()
            .any(|p| p.eq_ignore_ascii_case("src"));
        let is_match = r.rule_type.eq_ignore_ascii_case("MATCH");
        self.edit_rule_payload_input
            .update(cx, |inp, cx| inp.set_value(r.payload, window, cx));
        let opened_id = r.id.clone();
        self.editing_rule_id = Some(opened_id.clone());
        self.animate_inline_rule_transition(Some(opened_id), prev_id, cx);
        self.rule_list_state.scroll_to_reveal_item(list_pos);
        if !is_match {
            let handle = self.edit_rule_payload_input.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
        }
    }

    pub(super) fn cancel_inline_rule_edit(
        &mut self,
        list_pos: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let closing_id = self.editing_rule_id.take();
        self.edit_rule_no_resolve = false;
        self.edit_rule_src = false;
        self.edit_rule_payload_input
            .update(cx, |inp, cx| inp.set_value("", window, cx));
        if closing_id.is_some() {
            self.animate_inline_rule_transition(None, closing_id, cx);
        } else {
            self.splice_rule_row(list_pos);
            cx.notify();
        }
    }

    pub(super) fn apply_inline_rule_edit(
        &mut self,
        rule_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let rule_type_name = self.edit_rule_type.trim().to_string();
        let is_known_type = RULE_DEFINITIONS
            .iter()
            .any(|d| d.name.eq_ignore_ascii_case(&rule_type_name));
        let is_match = rule_type_name.eq_ignore_ascii_case("MATCH");
        let payload = if is_match {
            String::new()
        } else {
            self.edit_rule_payload_input
                .read(cx)
                .value()
                .trim()
                .to_string()
        };
        let proxy = self.edit_rule_proxy.trim().to_string();
        let validation = if is_known_type {
            validate_rule_pair(&rule_type_name, &payload, &proxy)
        } else {
            validate_rule_proxy(&proxy)
        };
        if let Err(err) = validation {
            self.state
                .update(cx, |s, cx| s.push_toast(err, ToastKind::Error, cx));
            return false;
        }
        let mut additional_params = Vec::new();
        if self.edit_rule_no_resolve && supports_no_resolve(&rule_type_name) {
            additional_params.push("no-resolve".to_string());
        }
        if self.edit_rule_src && supports_src(&rule_type_name) {
            additional_params.push("src".to_string());
        }

        self.state.update(cx, |s, cx| {
            let list = std::sync::Arc::make_mut(&mut s.visual_rules);
            if let Some(item) = list.iter_mut().find(|r| r.id == rule_id) {
                let changed = inline_edit_differs(
                    item,
                    &rule_type_name,
                    &payload,
                    &proxy,
                    self.edit_rule_no_resolve,
                    self.edit_rule_src,
                ) || item.is_deleted
                    || !item.enabled;
                if changed {
                    let mut preserved_extra: Vec<String> = item
                        .additional_params
                        .iter()
                        .filter(|p| {
                            !p.eq_ignore_ascii_case("no-resolve") && !p.eq_ignore_ascii_case("src")
                        })
                        .cloned()
                        .collect();
                    let mut merged_params = additional_params;
                    merged_params.append(&mut preserved_extra);
                    item.rule_type = rule_type_name.clone();
                    item.payload = payload;
                    item.proxy = proxy;
                    item.additional_params = merged_params;
                    if item.source_rule.is_none() {
                        item.is_custom = true;
                    }
                    item.is_deleted = false;
                    item.enabled = true;
                    item.validation_error = None;
                    s.sync_rule_editor_dirty();
                    cx.notify();
                }
            }
        });
        let closing_id = self.editing_rule_id.take();
        self.edit_rule_no_resolve = false;
        self.edit_rule_src = false;
        self.edit_rule_payload_input
            .update(cx, |inp, cx| inp.set_value("", window, cx));
        self.animate_inline_rule_transition(
            None,
            closing_id.or_else(|| Some(rule_id.to_string())),
            cx,
        );
        true
    }
}
