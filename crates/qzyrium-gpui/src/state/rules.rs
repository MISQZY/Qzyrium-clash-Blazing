//! Live rules fetching, profile visual rule editor, quick custom rules, and split tunneling.

use super::{AppState, CoreState, NavTab, ToastKind};
use crate::i18n::ActiveI18n;
use gpui::Context;
use qzyrium_core::rule_editor::{
    VisualRuleItem, merge_rule_overrides, normalize_moved_flags,
    parse_profile_rules_and_targets_from_yaml, to_custom_rules, validate_rule_payload,
    validate_rule_proxy,
};
use qzyrium_core::{CustomRuleItem, ProfileItem};
use std::sync::Arc;

pub fn is_managed_split_rule(r: &CustomRuleItem) -> bool {
    r.source_rule.is_none()
        && !r.is_deleted
        && r.enabled
        && r.position.as_deref() != Some("bottom")
        && matches!(r.rule_type.as_str(), "PROCESS-NAME" | "PROCESS-PATH")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitTunnelEntry {
    pub id: Option<String>,
    pub rule_type: String,
    pub payload: String,
    pub proxy: String,
}

pub fn validate_rule_pair(rule_type: &str, payload: &str, proxy: &str) -> Result<(), String> {
    validate_rule_payload(rule_type, payload)?;
    validate_rule_proxy(proxy)
}

impl AppState {
    pub(super) fn release_rules(&mut self) {
        // Invalidate pending responses even if the user immediately reopens Rules.
        self.rules_request = self.rules_request.wrapping_add(1);
        self.rules = Arc::default();
        self.rules_version = self.rules_version.wrapping_add(1);
    }

    pub fn fetch_rules(&mut self, cx: &mut Context<Self>) {
        if self.is_view_inactive()
            || self.active_tab != NavTab::Rules
            || self.core_status != CoreState::Running
        {
            return;
        }
        self.rules_request = self.rules_request.wrapping_add(1);
        let request = self.rules_request;
        let session_gen = self.session_gen;
        self.spawn_tokio(
            cx,
            |services| async move { services.api_client.get_rules().await },
            move |res, s, cx| {
                if s.session_gen != session_gen
                    || request != s.rules_request
                    || s.core_status != CoreState::Running
                {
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
        self.visual_rules_version = self.visual_rules_version.wrapping_add(1);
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
                let custom_rules = profile.custom_rules;
                // Parse YAML once and build merged visual rules + fingerprint off the UI thread.
                tokio::task::spawn_blocking(move || {
                    let (base, targets) = parse_profile_rules_and_targets_from_yaml(&yaml);
                    let merged = merge_rule_overrides(&base, &custom_rules);
                    let initial_fp = Self::visual_rules_fingerprint(&merged);
                    (base, merged, targets, initial_fp)
                })
                .await
                .map_err(|e| anyhow::anyhow!("Rule editor parse task panicked: {e}"))
            },
            move |res, s, cx| {
                if s.modal_open_gen != gen
                    || s.active_tab != NavTab::Profiles
                    || !s.profiles_ui.items.iter().any(|p| p.id == profile_id)
                {
                    return;
                }
                match res {
                    Ok((base, merged, targets, initial_fp)) => {
                        s.closing_dialog = None;
                        s.visual_base_rules = base;
                        s.visual_rules_initial_fingerprint = initial_fp;
                        s.visual_rules = Arc::new(merged);
                        s.visual_rules_version = s.visual_rules_version.wrapping_add(1);
                        s.rule_editor_targets = Arc::new(targets);
                        s.rule_editor_dirty = false;
                        s.rule_editor_error = None;
                        s.rule_editor_session_gen = s.rule_editor_session_gen.wrapping_add(1);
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
        let rules_snapshot = self.visual_rules.clone();
        let base_snapshot = self.visual_base_rules.clone();
        let saved_fp = Self::visual_rules_fingerprint(&rules_snapshot);
        let session_gen = self.rule_editor_session_gen;
        let is_active = self.profiles_ui.active_id.as_deref() == Some(profile_id.as_str());
        let saved_profile_id = profile_id.clone();
        self.spawn_tokio(
            cx,
            move |services| async move {
                let overrides = tokio::task::spawn_blocking(move || {
                    let mut rules = (*rules_snapshot).clone();
                    normalize_moved_flags(&mut rules, &base_snapshot);
                    to_custom_rules(&rules)
                })
                .await
                .map_err(|e| anyhow::anyhow!("Rule normalization task panicked: {e}"))?;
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
                let same_editor_open = s.rule_editor_session_gen == session_gen
                    && s.profiles_ui.rule_editor_profile_id.as_deref()
                        == Some(saved_profile_id.as_str());
                s.rule_editor_saving = false;
                match res {
                    Ok((updated, quarantined_count)) => {
                        let updated_rules = updated.custom_rules.clone();
                        s.upsert_profile_item(updated);
                        if same_editor_open {
                            let merged =
                                merge_rule_overrides(&s.visual_base_rules, &updated_rules);
                            let persisted_fp = Self::visual_rules_fingerprint(&merged);
                            let draft_unchanged =
                                Self::visual_rules_fingerprint(&s.visual_rules) == saved_fp;
                            s.visual_rules_initial_fingerprint = persisted_fp;
                            if draft_unchanged {
                                s.visual_rules = Arc::new(merged);
                                s.visual_rules_version = s.visual_rules_version.wrapping_add(1);
                                s.rule_editor_dirty = false;
                                s.rule_editor_error = None;
                                s.finish_close("prof-rule-ed-backdrop");
                            } else {
                                s.rule_editor_error = None;
                                s.sync_rule_editor_dirty();
                            }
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
        if self.quick_rule_saving {
            return;
        }
        let Some(active_id) = self.profiles_ui.active_id.clone() else {
            let msg = cx.t("connections", "noActiveProfile");
            self.push_toast(msg, ToastKind::Warning, cx);
            return;
        };
        if let Err(err) = validate_rule_pair(&rule_type, &payload, &proxy) {
            self.push_toast(err, ToastKind::Error, cx);
            return;
        }
        self.quick_rule_saving = true;
        cx.notify();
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
                s.quick_rule_saving = false;
                if let Some(updated) = res {
                    s.upsert_profile_item(updated);
                    let msg = cx.t("connections", "ruleCreated");
                    s.push_toast(msg, ToastKind::Success, cx);
                    s.reload_core_if_running(cx);
                }
                cx.notify();
            },
        );
    }

    /// Save split-tunneling process rules into active profile's `custom_rules` non-destructively!
    /// Reconciles by existing rule ID so untouched rules preserve ID, order, and extra params.
    pub fn save_split_tunneling_rules(
        &mut self,
        profile_id: String,
        entries: Vec<SplitTunnelEntry>,
        cx: &mut Context<Self>,
    ) {
        if self.split_tunnel_saving {
            return;
        }
        if self.profiles_ui.active_id.as_deref() != Some(profile_id.as_str()) {
            let msg = cx.t("connections", "noActiveProfile");
            self.push_toast(msg, ToastKind::Warning, cx);
            return;
        }
        for entry in &entries {
            if let Err(err) = validate_rule_pair(&entry.rule_type, &entry.payload, &entry.proxy) {
                self.push_toast(err, ToastKind::Error, cx);
                return;
            }
        }
        self.split_tunnel_saving = true;
        cx.notify();
        self.spawn_tokio(
            cx,
            move |services| async move {
                use std::collections::{HashMap, HashSet};
                if let Some(existing_prof) = services.profiles.get_profile_by_id(&profile_id).await {
                    let managed: HashMap<&str, &qzyrium_core::CustomRuleItem> = existing_prof
                        .custom_rules
                        .iter()
                        .filter(|r| is_managed_split_rule(r))
                        .map(|r| (r.id.as_str(), r))
                        .collect();
                    let unchanged = managed.len() == entries.len()
                        && entries.iter().all(|e| {
                            e.id.as_deref()
                                .and_then(|id| managed.get(id))
                                .is_some_and(|r| {
                                    r.rule_type == e.rule_type
                                        && r.payload == e.payload.trim()
                                        && r.proxy == e.proxy.trim()
                                })
                        });
                    if unchanged {
                        return Ok::<(ProfileItem, bool), anyhow::Error>((existing_prof, false));
                    }
                }
                let updated = services
                    .profiles
                    .mutate_custom_rules(&profile_id, move |rules| {
                        let mut kept_by_id: HashMap<String, SplitTunnelEntry> = HashMap::new();
                        let mut added: Vec<SplitTunnelEntry> = Vec::new();
                        for e in entries {
                            if let Some(ref id) = e.id {
                                kept_by_id.insert(id.clone(), e);
                            } else {
                                added.push(e);
                            }
                        }

                        // Remove only managed split rules whose IDs were deleted by the user.
                        let mut removed_offsets: Vec<usize> = Vec::new();
                        let mut retained_ids: HashSet<String> = HashSet::new();
                        rules.retain_mut(|r| {
                            if !is_managed_split_rule(r) {
                                return true;
                            }
                            if let Some(next) = kept_by_id.get(&r.id) {
                                retained_ids.insert(r.id.clone());
                                let new_payload = next.payload.trim().to_string();
                                let new_proxy = next.proxy.trim().to_string();
                                if r.rule_type != next.rule_type
                                    || r.payload != new_payload
                                    || r.proxy != new_proxy
                                {
                                    r.rule_type = next.rule_type.clone();
                                    r.payload = new_payload;
                                    r.proxy = new_proxy;
                                    r.validation_error = None;
                                }
                                true
                            } else {
                                if r.position.as_deref() != Some("bottom") {
                                    if let Some(off) = r.offset {
                                        removed_offsets.push(off);
                                    }
                                }
                                false
                            }
                        });

                        // If an entry carried an ID that no longer exists on disk, treat it as newly added.
                        for (id, entry) in kept_by_id {
                            if !retained_ids.contains(&id) {
                                added.push(entry);
                            }
                        }

                        if removed_offsets.is_empty() && added.is_empty() {
                            return;
                        }

                        // Adjust top-positioned offsets in one pass using sorted removed offsets.
                        removed_offsets.sort_unstable();
                        let added_len = added.len();
                        for existing in rules.iter_mut() {
                            if existing.position.as_deref() != Some("bottom") {
                                if let Some(off) = existing.offset {
                                    let removed_before =
                                        removed_offsets.partition_point(|&ro| ro < off);
                                    existing.offset =
                                        Some(off.saturating_sub(removed_before) + added_len);
                                }
                            }
                        }

                        let mut new_rules: Vec<qzyrium_core::CustomRuleItem> = added
                            .into_iter()
                            .enumerate()
                            .map(|(idx, e)| qzyrium_core::CustomRuleItem {
                                id: uuid::Uuid::new_v4().to_string(),
                                rule_type: e.rule_type,
                                payload: e.payload.trim().to_string(),
                                proxy: e.proxy.trim().to_string(),
                                additional_params: Vec::new(),
                                position: Some("top".into()),
                                offset: Some(idx),
                                source_rule: None,
                                source_occurrence: None,
                                replacement_rule: None,
                                is_deleted: false,
                                enabled: true,
                                validation_error: None,
                            })
                            .collect();
                        if !new_rules.is_empty() {
                            new_rules.append(rules);
                            *rules = new_rules;
                        }
                    })
                    .await?;
                Ok::<(ProfileItem, bool), anyhow::Error>((updated, true))
            },
            |res, s, cx| {
                s.split_tunnel_saving = false;
                match res {
                    Ok((updated, changed)) => {
                        s.upsert_profile_item(updated);
                        s.finish_close("split-tunnel-backdrop");
                        if changed {
                            let msg = cx.t("rules", "splitTunnelingSaved");
                            s.push_toast(msg, ToastKind::Success, cx);
                            s.reload_core_if_running(cx);
                        }
                    }
                    Err(e) => {
                        s.push_toast(e.to_string(), ToastKind::Error, cx);
                    }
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
