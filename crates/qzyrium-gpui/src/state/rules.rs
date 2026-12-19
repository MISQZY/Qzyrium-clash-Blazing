//! Live rules fetching, profile visual rule editor, quick custom rules, and split tunneling.

use super::{AppState, CoreState, NavTab, ToastKind};
use crate::i18n::ActiveI18n;
use gpui::Context;
use qzyrium_core::ProfileItem;
use qzyrium_core::rule_editor::{
    VisualRuleItem, collect_proxy_groups_from_yaml, merge_rule_overrides, normalize_moved_flags,
    parse_base_rules_from_yaml, to_custom_rules,
};
use std::sync::Arc;

impl AppState {
    pub(super) fn release_rules(&mut self) {
        // Invalidate pending responses even if the user immediately reopens Rules.
        self.rules_request = self.rules_request.wrapping_add(1);
        self.rules = Arc::default();
        self.rules_version = self.rules_version.wrapping_add(1);
    }

    pub fn fetch_rules(&mut self, cx: &mut Context<Self>) {
        if self.view_suspended
            || self.active_tab != NavTab::Rules
            || self.core_status != CoreState::Running
        {
            return;
        }
        self.rules_request = self.rules_request.wrapping_add(1);
        let request = self.rules_request;
        self.spawn_tokio(
            cx,
            |services| async move { services.api_client.get_rules().await },
            move |res, s, cx| {
                if request != s.rules_request || s.core_status != CoreState::Running {
                    return;
                }
                if let Ok(rules) = res {
                    if s.rule_type_filter != "all"
                        && !rules.iter().any(|r| r.rule_type == s.rule_type_filter)
                    {
                        s.rule_type_filter = "all".into();
                    }
                    s.rules = Arc::new(rules);
                    s.rules_version = s.rules_version.wrapping_add(1);
                    cx.notify();
                }
            },
        );
    }

    /// Deterministic semantic fingerprint of the visual rule list so dirty detection
    /// accurately reflects real changes (and clears automatically if a user reverts an edit).
    pub fn visual_rules_fingerprint(rules: &[VisualRuleItem]) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        rules.len().hash(&mut h);
        for r in rules {
            r.rule_type.hash(&mut h);
            r.payload.hash(&mut h);
            r.proxy.hash(&mut h);
            r.additional_params.hash(&mut h);
            r.is_deleted.hash(&mut h);
            r.enabled.hash(&mut h);
            r.validation_error.hash(&mut h);
        }
        h.finish()
    }

    pub fn sync_rule_editor_dirty(&mut self) {
        self.rule_editor_dirty = Self::visual_rules_fingerprint(&self.visual_rules)
            != self.visual_rules_initial_fingerprint;
    }

    pub fn open_profile_rule_editor(&mut self, profile_id: String, cx: &mut Context<Self>) {
        self.modal_open_gen = self.modal_open_gen.wrapping_add(1);
        let gen = self.modal_open_gen;
        let pid = profile_id.clone();
        self.spawn_tokio(
            cx,
            move |services| async move {
                let profile = services
                    .profiles
                    .get_profile_by_id(&pid)
                    .await
                    .ok_or_else(|| anyhow::anyhow!("Profile not found"))?;
                let yaml = services.profiles.get_profile_content(&pid).await?;
                Ok::<(ProfileItem, String), anyhow::Error>((profile, yaml))
            },
            move |res, s, cx| {
                if s.modal_open_gen != gen
                    || s.active_tab != NavTab::Profiles
                    || !s.profiles_ui.items.iter().any(|p| p.id == profile_id)
                {
                    return;
                }
                match res {
                    Ok((profile, yaml)) => {
                        let base = parse_base_rules_from_yaml(&yaml);
                        let merged = merge_rule_overrides(&base, &profile.custom_rules);
                        let targets = collect_proxy_groups_from_yaml(&yaml);
                        s.closing_dialog = None;
                        s.visual_base_rules = base;
                        s.visual_rules_initial_fingerprint =
                            Self::visual_rules_fingerprint(&merged);
                        s.visual_rules = merged;
                        s.rule_editor_targets = targets;
                        s.rule_editor_dirty = false;
                        s.rule_editor_error = None;
                        s.profiles_ui.rule_editor_profile_id = Some(profile_id);
                        cx.notify();
                    }
                    Err(e) => {
                        s.push_toast(e.to_string(), ToastKind::Error, cx);
                        cx.notify();
                    }
                }
            },
        );
    }

    pub fn save_profile_visual_rules(&mut self, cx: &mut Context<Self>) {
        if self.rule_editor_saving {
            return;
        }
        let Some(profile_id) = self.profiles_ui.rule_editor_profile_id.clone() else {
            return;
        };
        self.rule_editor_saving = true;
        cx.notify();
        normalize_moved_flags(&mut self.visual_rules, &self.visual_base_rules);
        let overrides = to_custom_rules(&self.visual_rules);
        let is_active = self.profiles_ui.active_id.as_deref() == Some(profile_id.as_str());
        let saved_profile_id = profile_id.clone();
        self.spawn_tokio(
            cx,
            move |services| async move {
                let profile_yaml = services.profiles.get_profile_content(&profile_id).await?;
                let validated = services
                    .hooks
                    .validate_profile_rules(profile_yaml, overrides)
                    .await?;
                let quarantined_count = validated
                    .iter()
                    .filter(|r| !r.is_deleted && r.validation_error.is_some())
                    .count();
                let updated = services
                    .profiles
                    .save_custom_rules(&profile_id, validated)
                    .await?;
                Ok::<(ProfileItem, usize), anyhow::Error>((updated, quarantined_count))
            },
            move |res, s, cx| {
                s.rule_editor_saving = false;
                let same_editor_open =
                    s.profiles_ui.rule_editor_profile_id.as_deref() == Some(saved_profile_id.as_str());
                match res {
                    Ok((updated, quarantined_count)) => {
                        if let Some(p) = s.profiles_ui.items.iter_mut().find(|p| p.id == updated.id)
                        {
                            *p = updated.clone();
                        }
                        if same_editor_open {
                            let merged =
                                merge_rule_overrides(&s.visual_base_rules, &updated.custom_rules);
                            s.visual_rules_initial_fingerprint =
                                Self::visual_rules_fingerprint(&merged);
                            s.visual_rules = merged;
                            s.rule_editor_dirty = false;
                            s.rule_editor_error = None;
                            s.finish_close("prof-rule-ed-backdrop");
                        }
                        if quarantined_count > 0 {
                            let count_s = quarantined_count.to_string();
                            let msg = cx.t_args(
                                "profiles",
                                "rulesSavedWithQuarantined",
                                &[("count", &count_s)],
                            );
                            s.push_toast(msg, ToastKind::Warning, cx);
                        } else {
                            let msg = cx.t("profiles", "rulesSaved");
                            s.push_toast(msg, ToastKind::Success, cx);
                        }
                        if is_active {
                            s.reload_core_if_running(cx);
                        }
                    }
                    Err(e) => {
                        if same_editor_open {
                            s.rule_editor_error = Some(Self::localize_error(&e, cx));
                        }
                        s.push_toast(e.to_string(), ToastKind::Error, cx);
                    }
                }
                cx.notify();
            },
        );
    }

    /// Add a quick custom rule to the active profile (non-destructively via `custom_rules`) and reload core!
    pub fn add_quick_custom_rule(
        &mut self,
        rule_type: String,
        payload: String,
        proxy: String,
        position: String,
        cx: &mut Context<Self>,
    ) {
        let Some(active_id) = self.profiles_ui.active_id.clone() else {
            let msg = cx.t("connections", "noActiveProfile");
            self.push_toast(msg, ToastKind::Warning, cx);
            return;
        };
        if let Err(err) = qzyrium_core::rule_editor::validate_rule_payload(&rule_type, &payload) {
            self.push_toast(err, ToastKind::Error, cx);
            return;
        }
        if let Err(err) = qzyrium_core::rule_editor::validate_rule_proxy(&proxy) {
            self.push_toast(err, ToastKind::Error, cx);
            return;
        }
        self.spawn_tokio_ok(
            cx,
            move |services| async move {
                let is_bottom = position == "bottom";
                let item = qzyrium_core::CustomRuleItem {
                    id: uuid::Uuid::new_v4().to_string(),
                    rule_type: rule_type.trim().to_ascii_uppercase(),
                    payload: payload.trim().to_string(),
                    proxy: proxy.trim().to_string(),
                    additional_params: Vec::new(),
                    position: Some(position),
                    offset: if is_bottom { None } else { Some(0) },
                    source_rule: None,
                    source_occurrence: None,
                    replacement_rule: None,
                    is_deleted: false,
                    enabled: true,
                    validation_error: None,
                };
                services
                    .profiles
                    .mutate_custom_rules(&active_id, move |rules| {
                        if is_bottom {
                            rules.push(item);
                        } else {
                            for existing in rules.iter_mut() {
                                if existing.position.as_deref() != Some("bottom") {
                                    if let Some(off) = existing.offset {
                                        existing.offset = Some(off + 1);
                                    }
                                }
                            }
                            rules.insert(0, item);
                        }
                    })
                    .await
            },
            |res, s, cx| {
                if let Some(updated) = res {
                    if let Some(p) = s.profiles_ui.items.iter_mut().find(|p| p.id == updated.id) {
                        *p = updated;
                    }
                    let msg = cx.t("connections", "ruleCreated");
                    s.push_toast(msg, ToastKind::Success, cx);
                    s.reload_core_if_running(cx);
                }
                cx.notify();
            },
        );
    }

    /// Save split-tunneling process rules into active profile's `custom_rules` non-destructively!
    pub fn save_split_tunneling_rules(
        &mut self,
        entries: Vec<(String, String, String)>, // (rule_type: PROCESS-NAME|PROCESS-PATH, payload, proxy)
        cx: &mut Context<Self>,
    ) {
        let Some(active_id) = self.profiles_ui.active_id.clone() else {
            let msg = cx.t("connections", "noActiveProfile");
            self.push_toast(msg, ToastKind::Warning, cx);
            return;
        };
        for (rt, payload, proxy) in &entries {
            if let Err(err) = qzyrium_core::rule_editor::validate_rule_payload(rt, payload) {
                self.push_toast(err, ToastKind::Error, cx);
                return;
            }
            if let Err(err) = qzyrium_core::rule_editor::validate_rule_proxy(proxy) {
                self.push_toast(err, ToastKind::Error, cx);
                return;
            }
        }
        self.spawn_tokio_ok(
            cx,
            move |services| async move {
                services
                    .profiles
                    .mutate_custom_rules(&active_id, move |rules| {
                        let is_managed_split = |r: &qzyrium_core::CustomRuleItem| {
                            r.source_rule.is_none()
                                && !r.is_deleted
                                && r.enabled
                                && r.position.as_deref() != Some("bottom")
                                && matches!(
                                    r.rule_type.as_str(),
                                    "PROCESS-NAME" | "PROCESS-PATH"
                                )
                        };
                        let removed_offsets: Vec<Option<usize>> = rules
                            .iter()
                            .filter(|r| is_managed_split(r))
                            .map(|r| r.offset)
                            .collect();
                        rules.retain(|r| !is_managed_split(r));

                        let new_count = entries.len();
                        for existing in rules.iter_mut() {
                            if existing.position.as_deref() != Some("bottom") {
                                if let Some(off) = existing.offset {
                                    let removed_before = removed_offsets
                                        .iter()
                                        .filter(|ro| ro.is_none_or(|v| v < off))
                                        .count();
                                    existing.offset =
                                        Some(off.saturating_sub(removed_before) + new_count);
                                }
                            }
                        }

                        for (idx, (rt, payload, proxy)) in entries.into_iter().enumerate() {
                            rules.insert(
                                idx,
                                qzyrium_core::CustomRuleItem {
                                    id: uuid::Uuid::new_v4().to_string(),
                                    rule_type: rt,
                                    payload: payload.trim().to_string(),
                                    proxy: proxy.trim().to_string(),
                                    additional_params: Vec::new(),
                                    position: Some("top".into()),
                                    offset: Some(idx),
                                    source_rule: None,
                                    source_occurrence: None,
                                    replacement_rule: None,
                                    is_deleted: false,
                                    enabled: true,
                                    validation_error: None,
                                },
                            );
                        }
                    })
                    .await
            },
            |res, s, cx| {
                if let Some(updated) = res {
                    if let Some(p) = s.profiles_ui.items.iter_mut().find(|p| p.id == updated.id) {
                        *p = updated;
                    }
                    let msg = cx.t("rules", "splitTunnelingSaved");
                    s.push_toast(msg, ToastKind::Success, cx);
                    s.reload_core_if_running(cx);
                }
                cx.notify();
            },
        );
    }
}

#[cfg(test)]
mod rule_editor_dirty_tests {
    use super::AppState;
    use qzyrium_core::rule_editor::{
        parse_base_rules_from_yaml, parse_yaml_to_visual_rules, serialize_rules_to_yaml,
    };

    #[test]
    fn fingerprint_stays_clean_for_no_op_and_reverted_edits() {
        let yaml = "rules:\n  - DOMAIN-SUFFIX,google.com,DIRECT\n  - RULE-SET,private,DIRECT,no-resolve\n  - MATCH,PROXY\n";
        let base = parse_base_rules_from_yaml(yaml);
        let initial = AppState::visual_rules_fingerprint(&base);

        // Untouched YAML round-trip keeps the exact same fingerprint.
        let mut rules = base.clone();
        let serialized = serialize_rules_to_yaml(&rules);
        let reparsed = parse_yaml_to_visual_rules(&serialized, &base).expect("valid yaml");
        assert_eq!(AppState::visual_rules_fingerprint(&reparsed), initial);

        // Toggle off -> dirty, toggle back on -> clean.
        rules[0].enabled = false;
        assert_ne!(AppState::visual_rules_fingerprint(&rules), initial);
        rules[0].enabled = true;
        assert_eq!(AppState::visual_rules_fingerprint(&rules), initial);

        // Swap -> dirty, swap back -> clean (even if `is_moved` was flipped).
        rules.swap(0, 1);
        rules[0].is_moved = true;
        assert_ne!(AppState::visual_rules_fingerprint(&rules), initial);
        rules.swap(0, 1);
        rules[0].is_moved = true;
        assert_eq!(AppState::visual_rules_fingerprint(&rules), initial);

        // Soft-delete -> dirty, restore -> clean.
        rules[1].is_deleted = true;
        assert_ne!(AppState::visual_rules_fingerprint(&rules), initial);
        rules[1].is_deleted = false;
        assert_eq!(AppState::visual_rules_fingerprint(&rules), initial);
    }
}
