//! ProfilesPage ported 1-to-1 from `QzyriumVPN/src/renderer/src/pages/ProfilesPage.tsx`
//! including List/Cards views, real Update All, SubscriptionInfo/UsageBar, ProfileInfoDialog (Settings),
//! AddProfileDialog (Remote + Local YAML + Advanced), ProfileFileEditorDialog (with live diff),
//! ProfileEditorDialog (Visual 33-type + YAML non-destructive rule overrides), and DeleteProfileDialog.

use crate::components::{
    app_tooltip, lucide_icon, modal_backdrop, render_emoji_text, tour_target_probe,
};
use crate::format::{format_bytes_locale, format_unix_date, format_unix_timestamp};
use crate::i18n::ActiveI18n;
use crate::state::{AppState, ToastKind};
use crate::components::{page_heading, page_spacing};
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    Animation, AnimationExt, App, AppContext, Context, DragMoveEvent, Entity, Focusable,
    InteractiveElement, IntoElement, ListAlignment, ListState, MouseButton, ObjectFit,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, StyledImage,
    Subscription, UniformListScrollHandle, Window, deferred, div, img, list,
    prelude::FluentBuilder as _, px, uniform_list,
};
use gpui_component::StyledExt;
use gpui_component::button::Button;
use gpui_component::input::{Editor, EditorState, Input, InputEvent, InputState};
use gpui_component::menu::{DropdownMenu, PopupMenuItem};
use gpui_component::scroll::ScrollableElement as _;
use qzyrium_core::converter::compute_subscription_health;
use qzyrium_core::rule_editor::{
    RULE_DEFINITIONS, VisualRuleItem, convert_visual_rule_to_string, parse_yaml_to_visual_rules,
    serialize_rules_to_yaml, supports_no_resolve, supports_src, validate_rule_payload,
    validate_rule_proxy,
};
use qzyrium_core::{AddProfileDto, ProfileItem, QuotaHealth};
use serde_json::json;
use similar::ChangeTag;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

fn diff_fingerprint(a: &str, b: &str) -> u64 {
    let mut h = DefaultHasher::new();
    a.len().hash(&mut h);
    b.len().hash(&mut h);
    a.hash(&mut h);
    b.hash(&mut h);
    h.finish()
}

#[derive(Clone)]
struct DraggedRule {
    index: usize,
    label: SharedString,
}

struct DraggedRulePreview(SharedString);

impl Render for DraggedRulePreview {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette();
        div()
            .px(px(10.0))
            .py(px(6.0))
            .rounded(px(8.0))
            .bg(p.card)
            .border_1()
            .border_color(p.primary)
            .shadow_md()
            .font_family("Consolas")
            .text_xs()
            .text_color(p.foreground)
            .child(self.0.clone())
    }
}

pub struct ProfilesPageView {
    state: Entity<AppState>,
    open_menu_id: Option<String>,
    open_announce_id: Option<String>,
    // Cached diffs (avoid running Myers TextDiff inside render!)
    file_diff_key: u64,
    file_diff_lines: Rc<Vec<(ChangeTag, SharedString)>>,
    file_diff_paired: Rc<Vec<(super::DiffCell, super::DiffCell)>>,
    file_diff_scroll: UniformListScrollHandle,
    config_diff_key: u64,
    config_diff_lines: Rc<Vec<(ChangeTag, SharedString)>>,
    config_diff_paired: Rc<Vec<(super::DiffCell, super::DiffCell)>>,
    config_diff_side_by_side: bool,
    config_diff_scroll: UniformListScrollHandle,
    // AddProfileDialog state
    add_was_open: bool,
    add_mode_local: bool,
    add_name_input: Entity<InputState>,
    add_url_input: Entity<InputState>,
    add_yaml_input: Entity<EditorState>,
    add_advanced_open: bool,
    add_send_hwid: bool,
    add_update_via_proxy: bool,
    add_prefill_applied: String,
    // ProfileFileEditorDialog state
    file_editor_input: Entity<EditorState>,
    file_editor_loaded_id: Option<String>,
    // ProfileInfoDialog (Settings) state
    info_loaded_id: Option<String>,
    info_name_input: Entity<InputState>,
    info_url_input: Entity<InputState>,
    info_interval_input: Entity<InputState>,
    info_ua_input: Entity<InputState>,
    info_auto_update: bool,
    info_send_hwid: bool,
    info_update_via_proxy: bool,
    info_protocols_hidden: bool,
    info_advanced_open: bool,
    // ProfileEditorDialog (Rules Visual + YAML) state
    rule_editor_loaded_id: Option<String>,
    rule_yaml_mode: bool,
    rule_yaml_input: Entity<EditorState>,
    rule_yaml_snapshot: String,
    rule_type_idx: usize,
    rule_payload_input: Entity<InputState>,
    rule_target_idx: usize,
    rule_no_resolve: bool,
    rule_src: bool,
    rule_search_input: Entity<InputState>,
    rule_list_state: ListState,
    rule_list_key: Option<(usize, String)>,
    rule_create_expanded_narrow: bool,
    // Inline row editing state (mirrors original RuleEditRow)
    editing_rule_id: Option<String>,
    edit_open_t: f32,
    closing_edit_rule_id: Option<String>,
    closing_edit_t: f32,
    edit_anim_gen: u64,
    edit_rule_type: String,
    edit_rule_payload_input: Entity<InputState>,
    edit_rule_proxy: String,
    edit_rule_no_resolve: bool,
    edit_rule_src: bool,
    // Drag-and-drop visual + edge auto-scroll state
    rule_drag_source_idx: Option<usize>,
    rule_drag_scroll_speed: f32,
    rule_drag_scroll_running: bool,
    rule_discard_confirm: bool,
    _subs: Vec<Subscription>,
}

impl ProfilesPageView {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name_ph = cx.t("profiles", "egFastProxyEU");
        let url_ph = cx.t("profiles", "importUrlPlaceholder");
        let payload_ph = cx.t("profiles", "payloadPlaceholder");
        let search_ph = cx.t("profiles", "searchRulesPlaceholder");
        let add_name_input = cx.new(|cx| InputState::new(window, cx).placeholder(name_ph));
        let add_url_input = cx.new(|cx| InputState::new(window, cx).placeholder(url_ph));
        let add_yaml_input = cx.new(|cx| EditorState::new(window, cx).language("yaml"));
        let file_editor_input = cx.new(|cx| EditorState::new(window, cx).language("yaml"));
        let info_name_input = cx.new(|cx| InputState::new(window, cx));
        let info_url_input = cx.new(|cx| InputState::new(window, cx));
        let info_interval_input = cx.new(|cx| InputState::new(window, cx).placeholder("1440"));
        let info_ua_input = cx.new(|cx| InputState::new(window, cx).placeholder("clash.meta/qzyrium"));
        let rule_yaml_input = cx.new(|cx| EditorState::new(window, cx).language("yaml"));
        let rule_payload_input = cx.new(|cx| InputState::new(window, cx).placeholder(payload_ph.clone()));
        let edit_rule_payload_input = cx.new(|cx| InputState::new(window, cx).placeholder(payload_ph));
        let rule_search_input = cx.new(|cx| InputState::new(window, cx).placeholder(search_ph));
        let sub = cx.observe(&state, |_, _, cx| cx.notify());
        let sub_rule_search = cx.subscribe(&rule_search_input, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        let sub_edit_enter = cx.subscribe_in(
            &edit_rule_payload_input,
            window,
            |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    if let Some(edit_id) = this.editing_rule_id.clone() {
                        this.apply_inline_rule_edit(&edit_id, window, cx);
                    }
                }
            },
        );

        Self {
            state,
            open_menu_id: None,
            open_announce_id: None,
            file_diff_key: 0,
            file_diff_lines: Rc::new(Vec::new()),
            file_diff_paired: Rc::new(Vec::new()),
            file_diff_scroll: UniformListScrollHandle::new(),
            config_diff_key: 0,
            config_diff_lines: Rc::new(Vec::new()),
            config_diff_paired: Rc::new(Vec::new()),
            config_diff_side_by_side: false,
            config_diff_scroll: UniformListScrollHandle::new(),
            add_was_open: false,
            add_mode_local: false,
            add_name_input,
            add_url_input,
            add_yaml_input,
            add_advanced_open: false,
            add_send_hwid: false,
            add_update_via_proxy: false,
            add_prefill_applied: String::new(),
            file_editor_input,
            file_editor_loaded_id: None,
            info_loaded_id: None,
            info_name_input,
            info_url_input,
            info_interval_input,
            info_ua_input,
            info_auto_update: true,
            info_send_hwid: false,
            info_update_via_proxy: false,
            info_protocols_hidden: false,
            info_advanced_open: false,
            rule_editor_loaded_id: None,
            rule_yaml_mode: false,
            rule_yaml_input,
            rule_yaml_snapshot: String::new(),
            rule_type_idx: 1, // DOMAIN-SUFFIX
            rule_payload_input,
            rule_target_idx: 0,
            rule_no_resolve: false,
            rule_src: false,
            rule_search_input,
            rule_list_state: ListState::new(0, ListAlignment::Top, px(160.0)),
            rule_list_key: None,
            rule_create_expanded_narrow: false,
            editing_rule_id: None,
            edit_open_t: 1.0,
            closing_edit_rule_id: None,
            closing_edit_t: 0.0,
            edit_anim_gen: 0,
            edit_rule_type: "DOMAIN-SUFFIX".to_string(),
            edit_rule_payload_input,
            edit_rule_proxy: "DIRECT".to_string(),
            edit_rule_no_resolve: false,
            edit_rule_src: false,
            rule_drag_source_idx: None,
            rule_drag_scroll_speed: 0.0,
            rule_drag_scroll_running: false,
            rule_discard_confirm: false,
            _subs: vec![sub, sub_rule_search, sub_edit_enter],
        }
    }
}

impl Render for ProfilesPageView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let compact = window.viewport_size().width < px(640.0);
        let animate = window.is_window_active() && !crate::components::reduced_motion();
        let (padding, gap) = page_spacing(window);
        let p = cx.palette().clone();
        let s = self.state.read(cx);
        let items = s.profiles_ui.items.clone();
        let active_id = s.profiles_ui.active_id.clone();
        let activating_id = s.profiles_ui.activating_id.clone();
        let view_mode = s.profiles_ui.view_mode.clone();
        let is_cards = view_mode == "cards";
        let updating_ids = s.profiles_ui.updating_ids.clone();
        let runtime_delta = s.traffic_accounting.runtime_vpn_delta();

        let add_open = s.profiles_ui.add_dialog_open;
        let prefill_url = s.profiles_ui.add_prefill_url.clone();
        let prefill_name = s.profiles_ui.add_prefill_name.clone();
        let delete_id = s.profiles_ui.delete_confirm_id.clone();
        let editor_id = s.profiles_ui.editor_dialog_id.clone();
        let info_id = s.profiles_ui.info_dialog_id.clone();
        let rule_editor_id = s.profiles_ui.rule_editor_profile_id.clone();
        let diff_id = s.profiles_ui.diff_dialog_id.clone();
        let tour_open = s.tour_open;

        // Apply SmartClipboard prefill into AddProfileDialog; reset all inputs when dialog closes
        if add_open {
            self.add_was_open = true;
            if let Some(ref u) = prefill_url {
                if self.add_prefill_applied != *u {
                    self.add_prefill_applied = u.clone();
                    self.add_mode_local = false;
                    self.add_url_input.update(cx, |inp, cx| inp.set_value(u.clone(), window, cx));
                    if let Some(ref n) = prefill_name {
                        self.add_name_input.update(cx, |inp, cx| inp.set_value(n.clone(), window, cx));
                    }
                }
            }
        } else if self.add_was_open {
            self.add_was_open = false;
            self.add_mode_local = false;
            self.add_advanced_open = false;
            self.add_send_hwid = false;
            self.add_update_via_proxy = false;
            self.add_prefill_applied.clear();
            self.add_name_input.update(cx, |inp, cx| inp.set_value("", window, cx));
            self.add_url_input.update(cx, |inp, cx| inp.set_value("", window, cx));
            self.add_yaml_input.update(cx, |inp, cx| inp.set_value("", window, cx));
        }

        // Reset ProfileEditorDialog state when switching profiles or closing
        if rule_editor_id != self.rule_editor_loaded_id {
            self.rule_editor_loaded_id = rule_editor_id.clone();
            self.rule_yaml_mode = false;
            self.rule_yaml_snapshot.clear();
            self.editing_rule_id = None;
            self.edit_open_t = 1.0;
            self.closing_edit_rule_id = None;
            self.closing_edit_t = 0.0;
            self.edit_anim_gen = self.edit_anim_gen.wrapping_add(1);
            self.rule_create_expanded_narrow = false;
            self.rule_list_key = None;
            self.rule_list_state.reset(0);
            self.rule_drag_source_idx = None;
            self.rule_drag_scroll_speed = 0.0;
            self.rule_discard_confirm = false;
            self.rule_target_idx = 0;
            self.rule_no_resolve = false;
            self.rule_src = false;
            self.rule_payload_input.update(cx, |inp, cx| inp.set_value("", window, cx));
            self.edit_rule_payload_input.update(cx, |inp, cx| inp.set_value("", window, cx));
            self.rule_search_input.update(cx, |inp, cx| inp.set_value("", window, cx));
            if rule_editor_id.is_none() {
                self.rule_yaml_input = cx.new(|cx| EditorState::new(window, cx).language("yaml"));
            }
        }
        if !cx.has_active_drag() && (self.rule_drag_source_idx.is_some() || self.rule_drag_scroll_speed != 0.0) {
            self.rule_drag_source_idx = None;
            self.rule_drag_scroll_speed = 0.0;
        }
        if let Some(ref edit_id) = self.editing_rule_id {
            if !self
                .state
                .read(cx)
                .visual_rules
                .iter()
                .any(|r| r.id == *edit_id)
            {
                self.editing_rule_id = None;
            }
        }

        // Sync file editor input once per opened profile
        if editor_id != self.file_editor_loaded_id {
            self.file_editor_loaded_id = editor_id.clone();
            if editor_id.is_some() {
                let content = self.state.read(cx).profiles_ui.editor_original.clone();
                self.file_editor_input.update(cx, |inp, cx| inp.set_value(content, window, cx));
            } else {
                // Drop the closed document, including its undo history.
                self.file_editor_input = cx.new(|cx| EditorState::new(window, cx).language("yaml"));
                self.file_diff_key = 0;
                self.file_diff_lines = Rc::default();
                self.file_diff_paired = Rc::default();
            }
        }

        if diff_id.is_none() && !self.config_diff_lines.is_empty() {
            self.config_diff_key = 0;
            self.config_diff_lines = Rc::default();
            self.config_diff_paired = Rc::default();
            self.config_diff_side_by_side = false;
        }

        // Sync Profile Settings modal fields once per opened profile
        if info_id != self.info_loaded_id {
            self.info_loaded_id = info_id.clone();
            if let Some(ref pid) = info_id {
                if let Some(prof) = items.iter().find(|x| x.id == *pid) {
                    self.info_name_input.update(cx, |inp, cx| inp.set_value(prof.name.clone(), window, cx));
                    self.info_url_input.update(cx, |inp, cx| {
                        inp.set_value(prof.url.clone().unwrap_or_default(), window, cx)
                    });
                    self.info_interval_input.update(cx, |inp, cx| {
                        inp.set_value(
                            prof.update_interval.unwrap_or(1440).to_string(),
                            window,
                            cx,
                        )
                    });
                    self.info_ua_input.update(cx, |inp, cx| {
                        inp.set_value(prof.custom_ua.clone().unwrap_or_default(), window, cx)
                    });
                    self.info_auto_update = prof.auto_update.unwrap_or(true);
                    self.info_send_hwid = prof.send_hwid.unwrap_or(false);
                    self.info_update_via_proxy = prof.update_via_proxy.unwrap_or(false);
                    self.info_protocols_hidden = prof.protocols_hidden.unwrap_or(false);
                    self.info_advanced_open = false;
                }
            }
        }

        let title = cx.t("profiles", "profiles");
        let add_lbl = cx.t("profiles", "addSubscription");

        let st_view_toggle = self.state.clone();
        let st_add_open = self.state.clone();

        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .p(padding)
            .gap(gap)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.open_menu_id.is_some() {
                        this.open_menu_id = None;
                        cx.notify();
                    }
                }),
            )
            // Header: h1 left | [View toggle -> Primary Add Subscription CTA] right
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(page_heading(title, &p))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_end()
                            .gap(px(8.0))
                            // Single 32x32 view-mode toggle button (matching Electron)
                            .child(
                                div()
                                    .id("profiles-view-toggle")
                                    .size(px(32.0))
                                    .rounded(px(8.0))
                                    .bg(p.card.opacity(0.90))
                                    .border_1()
                                    .border_color(p.border)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .flex_shrink_0()
                                    .cursor_pointer()
                                    .tooltip(app_tooltip(if is_cards {
                                        cx.t("profiles", "viewModeListTooltip")
                                    } else {
                                        cx.t("profiles", "viewModeCardsTooltip")
                                    }))
                                    .hover(move |st| st.bg(p.muted))
                                    .on_click(move |_, _, cx| {
                                        let next = if is_cards { "list" } else { "cards" };
                                        st_view_toggle.update(cx, |s, cx| {
                                            s.profiles_ui.view_mode = next.into();
                                            s.save_settings_patch(
                                                json!({ "general": { "profilesViewMode": next } }),
                                                cx,
                                            );
                                            cx.notify();
                                        });
                                    })
                                    .child(lucide_icon(
                                        if is_cards { "layout-list" } else { "layout-grid" },
                                        px(15.0),
                                        p.muted_foreground,
                                    )),
                            )
                            // Primary Add Subscription CTA button
                            .child(
                                div()
                                    .id("profiles-add-btn")
                                    .relative()
                                    .h(px(32.0))
                                    .px(px(13.0))
                                    .rounded(px(8.0))
                                    .bg(p.primary)
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .text_xs()
                                    .font_medium()
                                    .text_color(p.primary_foreground)
                                    .cursor_pointer()
                                    .on_click(move |_, _, cx| {
                                        st_add_open.update(cx, |s, cx| {
                                            s.profiles_ui.add_error = None;
                                            s.profiles_ui.add_dialog_open = true;
                                            cx.notify();
                                        });
                                    })
                                    .child(tour_target_probe("add-profile", tour_open))
                                    .child(lucide_icon("plus", px(14.0), p.primary_foreground))
                                    .child(add_lbl),
                            ),
                    ),
            )
            // Profiles List (vertical scrollbar) or Cards (horizontal scrollbar carousel matching Electron)
            .child(if is_cards {
                div()
                    .id("profiles-scroll-cards")
                    .flex_1()
                    .min_h(px(0.0))
                    .when(items.is_empty(), |col| {
                        col.h_full()
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .p(px(48.0))
                            .rounded(px(14.0))
                            .border_1()
                            .border_color(p.border)
                            .bg(p.card.opacity(0.86))
                            .child(lucide_icon("globe", px(36.0), p.muted_foreground))
                            .child(
                                div()
                                    .mt(px(12.0))
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(p.foreground)
                                    .child(cx.t("profiles", "noSubscriptionsLoaded")),
                            )
                            .child(
                                div()
                                    .mt(px(4.0))
                                    .text_xs()
                                    .text_color(p.muted_foreground)
                                    .child(cx.t("profiles", "clickAddSubscriptionToImportYourClashMihomoProviderURLOrLocalYAML")),
                            )
                    })
                    .when(!items.is_empty(), |container| {
                        container
                            .flex()
                            .flex_row()
                            .items_stretch()
                            .gap(px(16.0))
                            .pb(px(14.0))
                            .children(items.iter().map(|prof| {
                                self.render_profile_card(
                                    prof,
                                    active_id.as_deref() == Some(prof.id.as_str()),
                                    activating_id.as_deref() == Some(prof.id.as_str()),
                                    updating_ids.contains(&prof.id),
                                    true, compact, animate,
                                    if active_id.as_deref() == Some(prof.id.as_str()) {
                                        runtime_delta
                                    } else {
                                        0
                                    },
                                    cx,
                                )
                            }))
                    })
                    .overflow_x_scrollbar()
                    .into_any_element()
            } else {
                div()
                    .id("profiles-scroll-list")
                    .flex_1()
                    .min_h(px(0.0))
                    .when(items.is_empty(), |col| {
                        col.flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .p(px(48.0))
                            .rounded(px(14.0))
                            .border_1()
                            .border_color(p.border)
                            .bg(p.card.opacity(0.86))
                            .child(lucide_icon("globe", px(36.0), p.muted_foreground))
                            .child(
                                div()
                                    .mt(px(12.0))
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(p.foreground)
                                    .child(cx.t("profiles", "noSubscriptionsLoaded")),
                            )
                            .child(
                                div()
                                    .mt(px(4.0))
                                    .text_xs()
                                    .text_color(p.muted_foreground)
                                    .child(cx.t("profiles", "clickAddSubscriptionToImportYourClashMihomoProviderURLOrLocalYAML")),
                            )
                    })
                    .when(!items.is_empty(), |container| {
                        let max_w = crate::components::page_content_max_width(window);
                        container
                            .flex()
                            .flex_col()
                            .gap(px(12.0))
                            .when_some(max_w, |c, mw| c.w_full().max_w(mw).mx_auto())
                            .children(items.iter().map(|prof| {
                                self.render_profile_card(
                                    prof,
                                    active_id.as_deref() == Some(prof.id.as_str()),
                                    activating_id.as_deref() == Some(prof.id.as_str()),
                                    updating_ids.contains(&prof.id),
                                    false, compact, animate,
                                    if active_id.as_deref() == Some(prof.id.as_str()) {
                                        runtime_delta
                                    } else {
                                        0
                                    },
                                    cx,
                                )
                            }))
                    })
                    .overflow_y_scrollbar()
                    .into_any_element()
            })
            // Modals
            .when(add_open, |el| el.child(self.render_add_profile_dialog(cx)))
            .when_some(delete_id, |el, id| {
                let target_name = items
                    .iter()
                    .find(|x| x.id == id)
                    .map(|x| x.name.clone())
                    .unwrap_or_default();
                el.child(render_delete_dialog(self.state.clone(), id, target_name, cx))
            })
            .when_some(editor_id, |el, id| {
                el.child(self.render_file_editor_dialog(id, window, cx))
            })
            .when_some(info_id, |el, id| {
                if let Some(prof) = items.iter().find(|x| x.id == id).cloned() {
                    el.child(self.render_profile_settings_dialog(prof, cx))
                } else {
                    el
                }
            })
            .when_some(rule_editor_id, |el, id| {
                let pname = items
                    .iter()
                    .find(|x| x.id == id)
                    .map(|x| x.name.clone())
                    .unwrap_or_default();
                el.child(self.render_profile_rule_editor_dialog(pname, window, cx))
            })
            .when_some(diff_id, |el, _id| {
                el.child(self.render_config_diff_dialog(window, cx))
            })
    }
}

impl ProfilesPageView {

    #[allow(clippy::too_many_arguments)]
    fn render_profile_card(
        &self,
        prof: &ProfileItem,
        is_active: bool,
        is_activating: bool,
        is_updating: bool,
        is_cards: bool,
        compact: bool,
        animate: bool,
        runtime_delta: u64,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let pid = prof.id.clone();
        let is_remote = prof.profile_type == "remote";
        let logo_path = prof
            .logo
            .as_deref()
            .and_then(|u| self.state.read(cx).profiles_ui.logo_paths.get(u).cloned());
        let emoji_paths = self.state.read(cx).emoji_paths.clone();
        let health = prof
            .extra
            .as_ref()
            .map(|e| compute_subscription_health(e, runtime_delta));
        let subtitle_label = if is_remote {
            cx.t("profiles", "remoteSubscription")
        } else {
            cx.t("profiles", "localYAML")
        };

        let st_sel = self.state.clone();
        let st_upd = self.state.clone();
        let st_rules = self.state.clone();
        let st_file = self.state.clone();
        let st_info = self.state.clone();
        let st_diff = self.state.clone();
        let st_mode = self.state.clone();
        let st_del = self.state.clone();
        let st_sup = self.state.clone();

        let id_sel = pid.clone();
        let id_upd = pid.clone();
        let id_rules = pid.clone();
        let id_file = pid.clone();
        let id_info = pid.clone();
        let id_diff = pid.clone();
        let id_del = pid.clone();
        let prof_for_mode = prof.clone();

        let select_lbl = if is_activating {
            cx.t("profiles", "activating")
        } else if is_active {
            cx.t("profiles", "active")
        } else {
            cx.t("profiles", "select")
        };
        let disp_mode = prof
            .display_mode
            .clone()
            .unwrap_or_else(|| "full".to_string());

        let menu_open = self.open_menu_id.as_deref() == Some(pid.as_str());
        let announce_open = self.open_announce_id.as_deref() == Some(pid.as_str());
        let pid_menu = pid.clone();
        let pid_ann = pid.clone();

        div()
            .id(SharedString::from(format!("profile-card-{}", pid.clone())))
            .relative()
            .when(is_cards, |c| {
                c.w(px(if compact { 320.0 } else { 352.0 })).h_full().flex_shrink_0().justify_between()
            })
            .when(!is_cards, |c| c.w_full())
            .p(px(if compact { 16.0 } else { 20.0 }))
            .rounded(px(12.0))
            .bg(p.card)
            .border_1()
            .border_color(if is_activating { p.primary.opacity(0.5) } else if is_active { p.primary } else { p.border })
            .when(!is_active && !is_activating, |card| {
                card.hover(move |st| {
                    st.bg(crate::theme::mix_hsla(p.muted, 0.35, p.card))
                        .border_color(p.primary.opacity(0.5))
                })
            })
            .when(is_activating && animate, |card| {
                let primary = p.primary;
                card.child(
                    div().absolute().inset_0().rounded(px(12.0)).border_1()
                        .border_color(primary.opacity(0.65))
                        .with_animation(
                            "profile-switching",
                            Animation::new(std::time::Duration::from_millis(1600)).repeat(),
                            |el, t| {
                                let phase = 1.0 - (2.0 * t - 1.0).abs();
                                el.opacity(0.25 + 0.70 * crate::components::cubic_bezier(phase, 0.42, 0.0, 0.58, 1.0))
                            },
                        ),
                )
            })
            .flex()
            .flex_col()
            .gap(px(if is_cards { 14.0 } else { 16.0 }))
            // Top Row: Icon + Name + Host + Clean Refresh & `...` Overflow Menu
            .child(
                div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .min_w(px(0.0))
                            .flex_1()
                            .child(
                                div()
                                    .size(px(40.0))
                                    .rounded(px(10.0))
                                    .overflow_hidden()
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(if let Some(lp) = logo_path {
                                        img(lp)
                                            .size(px(40.0))
                                            .rounded(px(10.0))
                                            .object_fit(ObjectFit::Contain)
                                            .into_any_element()
                                    } else {
                                        lucide_icon(
                                            if is_remote { "globe" } else { "file-code" },
                                            px(26.0),
                                            if is_remote { p.primary } else { p.warning },
                                        )
                                        .into_any_element()
                                    }),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_semibold()
                                            .text_color(p.foreground)
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .child(render_emoji_text(&prof.name, &emoji_paths, 14.0)),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(p.muted_foreground)
                                            .child(subtitle_label),
                                    ),
                            ),
                    )
                    // Top-right 28x28 outline utility buttons: Announce + Refresh + Vertical Overflow Menu (exact Electron)
                    .child(
                        div()
                            .relative()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .when(prof.announce.is_some(), |bar| {
                                let ann_tip = prof.announce.clone().unwrap_or_default();
                                bar.child(
                                    div()
                                        .id(SharedString::from(format!("prof-ann-{}", pid_ann.clone())))
                                        .size(px(28.0))
                                        .rounded(px(7.0))
                                        .bg(crate::theme::mix_hsla(p.primary, 0.16, p.card))
                                        .border_1()
                                        .border_color(p.primary.opacity(0.35))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .tooltip(app_tooltip(ann_tip))
                                        .hover(move |st| {
                                            st.bg(crate::theme::mix_hsla(p.primary, 0.26, p.card))
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if this.open_announce_id.as_deref() == Some(pid_ann.as_str()) {
                                                this.open_announce_id = None;
                                            } else {
                                                this.open_announce_id = Some(pid_ann.clone());
                                            }
                                            cx.notify();
                                        }))
                                        .child(lucide_icon("megaphone", px(13.0), p.primary)),
                                )
                            })
                            .when(is_remote, |bar| {
                                bar.child(
                                    div()
                                        .id(SharedString::from(format!("prof-refresh-{}", id_upd.clone())))
                                        .size(px(28.0))
                                        .rounded(px(7.0))
                                        .bg(p.card.opacity(0.88))
                                        .border_1()
                                        .border_color(p.border)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .tooltip(app_tooltip(cx.t("profiles", "updateSubscription")))
                                        .hover(move |st| st.bg(p.muted))
                                        .when(!is_updating, |button| button.on_click(move |_, _, cx| {
                                            st_upd.update(cx, |s, cx| s.update_profile(id_upd.clone(), cx));
                                        }))
                                        .child(if is_updating && animate {
                                            crate::components::rotating_icon("refresh-spin", "refresh-cw", px(14.0), p.muted_foreground).into_any_element()
                                        } else {
                                            lucide_icon("refresh-cw", px(14.0), p.muted_foreground).into_any_element()
                                        }),
                                )
                            })
                            .child(
                                div()
                                    .id(SharedString::from(format!("prof-more-{}", pid_menu.clone())))
                                    .size(px(28.0))
                                    .rounded(px(7.0))
                                    .bg(p.card.opacity(0.88))
                                    .border_1()
                                    .border_color(p.border)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .tooltip(app_tooltip(cx.t("profiles", "moreActions")))
                                    .hover(move |st| st.bg(p.muted))
                                    .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if this.open_menu_id.as_deref() == Some(pid_menu.as_str()) {
                                            this.open_menu_id = None;
                                        } else {
                                            this.open_menu_id = Some(pid_menu.clone());
                                        }
                                        cx.notify();
                                    }))
                                    .child(lucide_icon("ellipsis-vertical", px(14.0), p.muted_foreground)),
                            )
                            // Overflow Menu Popover (deferred so it always paints above sibling cards & never clips)
                            .when(menu_open, |bar| {
                                let dm = disp_mode.clone();
                                bar.child(
                                    deferred(
                                        div()
                                            .id(SharedString::from(format!("prof-menu-{}", pid.clone())))
                                            .absolute()
                                            .top(px(34.0))
                                            .right_0()
                                            .min_w(px(236.0))
                                            .p(px(5.0))
                                            .rounded(px(9.0))
                                            .bg(p.popover)
                                            .border_1()
                                            .border_color(p.border)
                                            .shadow_lg()
                                            .occlude()
                                            .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
                                            .on_scroll(|_, _, cx| cx.stop_propagation())
                                            .flex()
                                            .flex_col()
                                            .gap(px(2.0))
                                            .child(
                                                div()
                                                    .id(SharedString::from(format!("prof-settings-{}", id_info.clone())))
                                                    .px(px(10.0))
                                                    .py(px(7.0))
                                                    .rounded(px(6.0))
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(8.0))
                                                    .text_xs()
                                                    .whitespace_nowrap()
                                                    .text_color(p.popover_foreground)
                                                    .cursor_pointer()
                                                    .hover(move |st| st.bg(p.muted))
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.open_menu_id = None;
                                                        st_info.update(cx, |s, cx| {
                                                            s.profiles_ui.info_dialog_id = Some(id_info.clone());
                                                            cx.notify();
                                                        });
                                                    }))
                                                    .child(lucide_icon("sliders-horizontal", px(13.0), p.muted_foreground))
                                                    .child(cx.t("profiles", "profileSettings")),
                                            )
                                            .child(
                                                div()
                                                    .id(SharedString::from(format!("prof-file-{}", id_file.clone())))
                                                    .px(px(10.0))
                                                    .py(px(7.0))
                                                    .rounded(px(6.0))
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(8.0))
                                                    .text_xs()
                                                    .whitespace_nowrap()
                                                    .text_color(p.popover_foreground)
                                                    .cursor_pointer()
                                                    .hover(move |st| st.bg(p.muted))
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.open_menu_id = None;
                                                        st_file.update(cx, |s, cx| s.open_profile_editor(id_file.clone(), cx));
                                                    }))
                                                    .child(lucide_icon("file-code", px(13.0), p.muted_foreground))
                                                    .child(cx.t("profiles", "editProfileFile")),
                                            )
                                            .child(
                                                div()
                                                    .id(SharedString::from(format!("prof-diff-{}", id_diff.clone())))
                                                    .px(px(10.0))
                                                    .py(px(7.0))
                                                    .rounded(px(6.0))
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(8.0))
                                                    .text_xs()
                                                    .whitespace_nowrap()
                                                    .text_color(p.popover_foreground)
                                                    .cursor_pointer()
                                                    .hover(move |st| st.bg(p.muted))
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.open_menu_id = None;
                                                        st_diff.update(cx, |s, cx| s.open_profile_diff(id_diff.clone(), cx));
                                                    }))
                                                    .child(lucide_icon("git-compare", px(13.0), p.muted_foreground))
                                                    .child(cx.t("networksettings", "configPreviewDiff")),
                                            )
                                            .child(
                                                div()
                                                    .id(SharedString::from(format!("prof-toggle-mode-{}", pid.clone())))
                                                    .px(px(10.0))
                                                    .py(px(7.0))
                                                    .rounded(px(6.0))
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(8.0))
                                                    .text_xs()
                                                    .whitespace_nowrap()
                                                    .text_color(p.popover_foreground)
                                                    .cursor_pointer()
                                                    .hover(move |st| st.bg(p.muted))
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.open_menu_id = None;
                                                        let mut next = prof_for_mode.clone();
                                                        next.display_mode = Some(if dm == "single" {
                                                            "full".into()
                                                        } else {
                                                            "single".into()
                                                        });
                                                        st_mode.update(cx, |s, cx| s.save_profile_item(next, cx));
                                                    }))
                                                    .child(lucide_icon("layout-grid", px(13.0), p.muted_foreground))
                                                    .child(if disp_mode == "single" {
                                                        cx.t("profiles", "switchToFullMode")
                                                    } else {
                                                        cx.t("profiles", "switchToSingleMode")
                                                    }),
                                            )
                                            .child(div().h(px(1.0)).my(px(2.0)).bg(p.border))
                                            .child(
                                                div()
                                                    .id(SharedString::from(format!("prof-del-{}", id_del.clone())))
                                                    .px(px(10.0))
                                                    .py(px(7.0))
                                                    .rounded(px(6.0))
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(8.0))
                                                    .text_xs()
                                                    .whitespace_nowrap()
                                                    .text_color(p.destructive)
                                                    .cursor_pointer()
                                                    .hover(move |st| {
                                            st.bg(crate::theme::mix_hsla(
                                                p.destructive,
                                                0.22,
                                                p.card,
                                            ))
                                        })
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.open_menu_id = None;
                                                        st_del.update(cx, |s, cx| {
                                                            s.profiles_ui.delete_confirm_id = Some(id_del.clone());
                                                            cx.notify();
                                                        });
                                                    }))
                                                    .child(lucide_icon("trash", px(13.0), p.destructive))
                                                    .child(cx.t("profiles", "delete")),
                                            ),
                                    )
                                    .with_priority(20),
                                )
                            }),
                    ),
            )
            // Middle Body: Scrollable stacked compact SubscriptionInfo + 2x2 metadata in Cards mode, or 3-col SubscriptionInfo in List mode
            .child({
                let info = prof.extra.as_ref();
                let total_opt = info.and_then(|e| e.total);
                let expire_opt = info.and_then(|e| e.expire);
                let dl_opt = info.and_then(|e| e.download);
                let ul_opt = info.and_then(|e| e.upload);
                let no_expiration = expire_opt == Some(0);

                let locale = cx.locale().to_string();
                let rem_str = match (total_opt, &health) {
                    (Some(0), _) => cx.t("profiles", "unlimitedTraffic"),
                    (Some(_), Some(h)) if h.total > 0 => format_bytes_locale(h.remaining, &locale),
                    _ => cx.t("profiles", "notProvided"),
                };
                let is_quota_zero = health
                    .as_ref()
                    .map(|h| h.total > 0 && h.remaining == 0)
                    .unwrap_or(false);
                let days_str = if no_expiration {
                    cx.t("profiles", "noExpiration")
                } else if let Some(h) = &health {
                    if h.is_expired {
                        cx.t("profiles", "expired")
                    } else if let Some(days) = h.days_remaining {
                        cx.t_args("profiles", "daysValue", &[("count", &days.to_string())])
                    } else {
                        cx.t("profiles", "notProvided")
                    }
                } else {
                    cx.t("profiles", "notProvided")
                };
                let exp_date = if no_expiration {
                    cx.t("profiles", "noExpiration")
                } else if let Some(exp) = expire_opt.filter(|&v| v > 0) {
                    format_unix_date(exp)
                } else {
                    cx.t("profiles", "notProvided")
                };

                let is_expired = health.as_ref().map(|h| h.is_expired).unwrap_or(false);
                let is_expiring_soon = health.as_ref().map(|h| h.is_expiring_soon).unwrap_or(false);
                let bar_data = health.as_ref().filter(|h| h.total > 0).map(|h| {
                    let bar_color = match h.quota_state {
                        Some(QuotaHealth::Exhausted) => p.destructive,
                        Some(QuotaHealth::Near) => p.warning,
                        _ => p.primary,
                    };
                    (h.percent, bar_color)
                });

                let device_banner = prof.device_status.clone().map(|ds| {
                    let msg = if ds == "limit" {
                        cx.t("profiles", "deviceLimitNotice")
                    } else {
                        cx.t("profiles", "hwidRequiredNotice")
                    };
                    let sup_url = prof.support_url.clone().filter(|url| url.starts_with("https://"));
                    let pid_sup = pid.clone();
                    div()
                        .w_full()
                        .min_w(px(0.0))
                        .flex_shrink_0()
                        .p(px(if is_cards { 10.0 } else { 12.0 }))
                        .rounded(px(8.0))
                        .bg(p.warning.opacity(0.05))
                        .border_1()
                        .border_color(p.warning.opacity(0.25))
                        .flex()
                        .flex_col()
                        .items_start()
                        .gap(px(4.0))
                        .text_size(px(if is_cards { 11.0 } else { 12.0 }))
                        .line_height(px(17.0))
                        .text_color(p.warning)
                        .child(div().w_full().whitespace_normal().child(msg))
                        .when_some(sup_url, |r, url| {
                            r.child(
                                div()
                                    .id(SharedString::from(format!("prof-sup-link-{}", pid_sup)))
                                    .max_w_full()
                                    .whitespace_normal()
                                    .underline()
                                    .cursor_pointer()
                                    .on_click(move |_, _, cx| {
                                        let _ = st_sup
                                            .read(cx)
                                            .services
                                            .hooks
                                            .open_external_url(url.clone());
                                    })
                                    .child(cx.t("profiles", "providerSupport")),
                            )
                        })
                });

                let announce_banner = if announce_open {
                    prof.announce.clone().map(|ann| {
                        div()
                            .px(px(10.0))
                            .py(px(7.0))
                            .rounded(px(8.0))
                            .bg(p.primary.opacity(0.08))
                            .border_1()
                            .border_color(p.primary.opacity(0.28))
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .text_size(px(11.0))
                            .text_color(p.foreground)
                            .child(lucide_icon("megaphone", px(12.0), p.primary))
                            .child(ann)
                    })
                } else {
                    None
                };

                if is_cards {
                    let interval_val = prof
                        .update_interval
                        .or(prof.server_interval)
                        .unwrap_or(1440);
                    let auto_upd_val = if is_remote {
                        if prof.auto_update.unwrap_or(true) {
                            cx.t_args("profiles", "minutesShort", &[("count", &interval_val.to_string())])
                        } else {
                            cx.t("profiles", "autoUpdateDisabled")
                        }
                    } else {
                        cx.t("profiles", "localYAML")
                    };
                    let custom_rules_val = if !prof.custom_rules.is_empty() {
                        prof.custom_rules.len().to_string()
                    } else {
                        cx.t("profiles", "noCustomRules")
                    };

                    div()
                        .id(SharedString::from(format!("prof-card-body-{}", pid.clone())))
                        .flex_1()
                        .min_h(px(0.0))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .child(if is_remote {
                            // Exact Electron compact SubscriptionInfo
                            div()
                                .p(px(14.0))
                                .rounded(px(12.0))
                                .bg(p.background.opacity(0.28))
                                .border_1()
                                .border_color(p.border.opacity(0.6))
                                .flex()
                                .flex_col()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(6.0))
                                                .text_size(px(11.0))
                                                .text_color(p.muted_foreground)
                                                .child(lucide_icon("gauge", px(14.0), p.primary))
                                                .child(cx.t("profiles", "trafficRemaining")),
                                        )
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_bold()
                                                .whitespace_nowrap()
                                                .text_color(if is_quota_zero {
                                                    p.warning
                                                } else {
                                                    p.foreground
                                                })
                                                .child(rem_str),
                                        ),
                                )
                                .when_some(bar_data, |c, (pct, bar_color)| {
                                    c.child(
                                        div()
                                            .w_full()
                                            .h(px(6.0))
                                            .rounded_full()
                                            .bg(p.muted)
                                            .overflow_hidden()
                                            .child(
                                                div()
                                                    .h_full()
                                                    .w(gpui::relative(
                                                        (pct as f32 / 100.0).clamp(0.0, 1.0),
                                                    ))
                                                    .rounded_full()
                                                    .bg(bar_color),
                                            ),
                                    )
                                })
                                .child(
                                    div()
                                        .pt(px(10.0))
                                        .border_t_1()
                                        .border_color(p.border.opacity(0.45))
                                        .flex()
                                        .flex_col()
                                        .gap(px(10.0))
                                        .child(
                                            div()
                                                .flex()
                                                .gap(px(10.0))
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w(px(0.0))
                                                        .flex()
                                                        .flex_col()
                                                        .gap(px(3.0))
                                                        .child(
                                                            div()
                                                                .flex()
                                                                .items_center()
                                                                .gap(px(4.0))
                                                                .text_size(px(10.0))
                                                                .text_color(p.muted_foreground)
                                                                .child(lucide_icon(
                                                                    "clock-3",
                                                                    px(11.0),
                                                                    p.muted_foreground,
                                                                ))
                                                                .child(cx.t("profiles", "daysRemaining")),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .font_medium()
                                                                .text_color(
                                                                    if is_expired || is_expiring_soon {
                                                                        p.warning
                                                                    } else {
                                                                        p.foreground
                                                                    },
                                                                )
                                                                .child(days_str),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w(px(0.0))
                                                        .flex()
                                                        .flex_col()
                                                        .gap(px(3.0))
                                                        .child(
                                                            div()
                                                                .flex()
                                                                .items_center()
                                                                .gap(px(4.0))
                                                                .text_size(px(10.0))
                                                                .text_color(p.muted_foreground)
                                                                .child(lucide_icon(
                                                                    "calendar-days",
                                                                    px(11.0),
                                                                    p.muted_foreground,
                                                                ))
                                                                .child(cx.t("profiles", "expiresOn")),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .font_medium()
                                                                .text_color(if is_expired {
                                                                    p.warning
                                                                } else {
                                                                    p.foreground
                                                                })
                                                                .child(exp_date),
                                                        ),
                                                ),
                                        )
                                        .when(dl_opt.is_some() || ul_opt.is_some(), |grid| {
                                            grid.child(
                                                div()
                                                    .flex()
                                                    .gap(px(10.0))
                                                    .when_some(dl_opt, |row, dl| {
                                                        row.child(
                                                            div()
                                                                .flex_1()
                                                                .min_w(px(0.0))
                                                                .flex()
                                                                .flex_col()
                                                                .gap(px(3.0))
                                                                .child(
                                                                    div()
                                                                        .flex()
                                                                        .items_center()
                                                                        .gap(px(4.0))
                                                                        .text_size(px(10.0))
                                                                        .text_color(p.muted_foreground)
                                                                        .child(lucide_icon(
                                                                            "arrow-down",
                                                                            px(11.0),
                                                                            p.muted_foreground,
                                                                        ))
                                                                        .child(cx.t("profiles", "trafficDownload")),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .text_xs()
                                                                        .font_medium()
                                                                        .text_color(p.foreground)
                                                                        .child(format_bytes_locale(dl, &locale)),
                                                                ),
                                                        )
                                                    })
                                                    .when_some(ul_opt, |row, ul| {
                                                        row.child(
                                                            div()
                                                                .flex_1()
                                                                .min_w(px(0.0))
                                                                .flex()
                                                                .flex_col()
                                                                .gap(px(3.0))
                                                                .child(
                                                                    div()
                                                                        .flex()
                                                                        .items_center()
                                                                        .gap(px(4.0))
                                                                        .text_size(px(10.0))
                                                                        .text_color(p.muted_foreground)
                                                                        .child(lucide_icon(
                                                                            "arrow-up",
                                                                            px(11.0),
                                                                            p.muted_foreground,
                                                                        ))
                                                                        .child(cx.t("profiles", "trafficUpload")),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .text_xs()
                                                                        .font_medium()
                                                                        .text_color(p.foreground)
                                                                        .child(format_bytes_locale(ul, &locale)),
                                                                ),
                                                        )
                                                    }),
                                            )
                                        }),
                                )
                                .into_any_element()
                        } else {
                            // Local YAML card block (exact Electron ProfileCard.tsx)
                            div()
                                .p(px(14.0))
                                .rounded(px(12.0))
                                .bg(p.background.opacity(0.28))
                                .border_1()
                                .border_color(p.border.opacity(0.6))
                                .flex()
                                .flex_col()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(10.0))
                                        .child(
                                            div()
                                                .size(px(32.0))
                                                .rounded(px(8.0))
                                                .bg(p.warning.opacity(0.15))
                                                .border_1()
                                                .border_color(p.warning.opacity(0.3))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .child(lucide_icon("file-code", px(15.0), p.warning)),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w(px(0.0))
                                                .flex()
                                                .flex_col()
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_semibold()
                                                        .text_color(p.foreground)
                                                        .child(cx.t("profiles", "localYAML")),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(11.0))
                                                        .text_color(p.muted_foreground)
                                                        .child(cx.t("profiles", "localYAMLConfigDesc")),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .pt(px(6.0))
                                        .border_t_1()
                                        .border_color(p.border.opacity(0.45))
                                        .text_size(px(11.0))
                                        .text_color(p.muted_foreground)
                                        .child(cx.t("profiles", "yamlProfileHint")),
                                )
                                .into_any_element()
                        })
                        .when_some(device_banner, |body, el| body.child(el))
                        .when_some(announce_banner, |body, el| body.child(el))
                        // Exact Electron 2x2 metadata card
                        .child(
                            div()
                                .p(px(12.0))
                                .rounded(px(12.0))
                                .bg(p.background.opacity(0.28))
                                .border_1()
                                .border_color(p.border.opacity(0.6))
                                .flex()
                                .flex_col()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(10.0))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w(px(0.0))
                                                .flex()
                                                .flex_col()
                                                .gap(px(2.0))
                                                .child(
                                                    div()
                                                        .text_size(px(10.0))
                                                        .text_color(p.muted_foreground)
                                                        .child(cx.t("profiles", "autoUpdate")),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_medium()
                                                        .text_color(p.foreground)
                                                        .overflow_hidden()
                                                        .whitespace_nowrap()
                                                        .child(auto_upd_val),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w(px(0.0))
                                                .flex()
                                                .flex_col()
                                                .gap(px(2.0))
                                                .child(
                                                    div()
                                                        .text_size(px(10.0))
                                                        .text_color(p.muted_foreground)
                                                        .child(cx.t("profiles", "displayMode")),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_medium()
                                                        .text_color(p.foreground)
                                                        .overflow_hidden()
                                                        .whitespace_nowrap()
                                                        .child(if disp_mode == "single" {
                                                            cx.t("profiles", "displayModeSingle")
                                                        } else {
                                                            cx.t("profiles", "displayModeFull")
                                                        }),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(10.0))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w(px(0.0))
                                                .flex()
                                                .flex_col()
                                                .gap(px(2.0))
                                                .child(
                                                    div()
                                                        .text_size(px(10.0))
                                                        .text_color(p.muted_foreground)
                                                        .child(cx.t("profiles", "customRulesTab")),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_medium()
                                                        .text_color(p.foreground)
                                                        .overflow_hidden()
                                                        .whitespace_nowrap()
                                                        .child(custom_rules_val),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w(px(0.0))
                                                .flex()
                                                .flex_col()
                                                .gap(px(2.0))
                                                .child(
                                                    div()
                                                        .text_size(px(10.0))
                                                        .text_color(p.muted_foreground)
                                                        .child(cx.t("profiles", "updateViaProxy")),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_medium()
                                                        .text_color(p.foreground)
                                                        .overflow_hidden()
                                                        .whitespace_nowrap()
                                                        .child(if prof.update_via_proxy.unwrap_or(false) {
                                                            cx.t("profiles", "enabledShort")
                                                        } else {
                                                            cx.t("profiles", "disabledShort")
                                                        }),
                                                ),
                                        ),
                                ),
                        )
                        .into_any_element()
                } else {
                    // List mode: 3-column SubscriptionInfo + device/announce banners
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .when_some(device_banner, |col, el| col.child(el))
                        .when_some(announce_banner, |col, el| col.child(el))
                        .when(is_remote, |col| {
                            col.child(
                                div()
                                    .p(px(12.0))
                                    .rounded(px(10.0))
                                    .bg(p.muted.opacity(0.30))
                                    .border_1()
                                    .border_color(p.border)
                                    .flex()
                                    .flex_col()
                                    .gap(px(10.0))
                                    .child(
                                        div()
                                            .flex()
                                            .items_start()
                                            .gap(px(12.0))
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w(px(0.0))
                                                    .flex()
                                                    .items_start()
                                                    .gap(px(8.0))
                                                    .child(
                                                        div().mt(px(2.0)).child(lucide_icon(
                                                            "gauge",
                                                            px(13.0),
                                                            p.muted_foreground,
                                                        )),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .flex_col()
                                                            .gap(px(3.0))
                                                            .child(
                                                                div()
                                                                    .text_size(px(10.0))
                                                                    .text_color(p.muted_foreground)
                                                                    .child(cx.t("profiles", "trafficRemaining")),
                                                            )
                                                            .child(
                                                                div()
                                                                    .text_xs()
                                                                    .font_medium()
                                                                    .text_color(if is_quota_zero {
                                                                        p.warning
                                                                    } else {
                                                                        p.foreground
                                                                    })
                                                                    .child(rem_str),
                                                            ),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w(px(0.0))
                                                    .flex()
                                                    .items_start()
                                                    .gap(px(8.0))
                                                    .child(
                                                        div().mt(px(2.0)).child(lucide_icon(
                                                            "clock-3",
                                                            px(13.0),
                                                            p.muted_foreground,
                                                        )),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .flex_col()
                                                            .gap(px(3.0))
                                                            .child(
                                                                div()
                                                                    .text_size(px(10.0))
                                                                    .text_color(p.muted_foreground)
                                                                    .child(cx.t("profiles", "daysRemaining")),
                                                            )
                                                            .child(
                                                                div()
                                                                    .text_xs()
                                                                    .font_medium()
                                                                    .text_color(
                                                                        if is_expired || is_expiring_soon {
                                                                            p.warning
                                                                        } else {
                                                                            p.foreground
                                                                        },
                                                                    )
                                                                    .child(days_str),
                                                            ),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w(px(0.0))
                                                    .flex()
                                                    .items_start()
                                                    .gap(px(8.0))
                                                    .child(
                                                        div().mt(px(2.0)).child(lucide_icon(
                                                            "calendar-days",
                                                            px(13.0),
                                                            p.muted_foreground,
                                                        )),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .flex_col()
                                                            .gap(px(3.0))
                                                            .child(
                                                                div()
                                                                    .text_size(px(10.0))
                                                                    .text_color(p.muted_foreground)
                                                                    .child(cx.t("profiles", "expiresOn")),
                                                            )
                                                            .child(
                                                                div()
                                                                    .text_xs()
                                                                    .font_medium()
                                                                    .text_color(if is_expired {
                                                                        p.warning
                                                                    } else {
                                                                        p.foreground
                                                                    })
                                                                    .child(exp_date),
                                                            ),
                                                    ),
                                            ),
                                    )
                                    .when_some(bar_data, |c, (pct, bar_color)| {
                                        c.child(
                                            div()
                                                .w_full()
                                                .h(px(6.0))
                                                .rounded_full()
                                                .bg(p.muted)
                                                .overflow_hidden()
                                                .child(
                                                    div()
                                                        .h_full()
                                                        .w(gpui::relative(
                                                            (pct as f32 / 100.0).clamp(0.0, 1.0),
                                                        ))
                                                        .rounded_full()
                                                        .bg(bar_color),
                                                ),
                                        )
                                    }),
                            )
                        })
                        .into_any_element()
                }
            })
            // Bottom Action Bar: Updated timestamp + Select/Active + icon-only Edit Rules (pinned to bottom in Cards mode)
            .child({
                let upd_secs = if prof.updated_at > 10_000_000_000 {
                    prof.updated_at / 1000
                } else {
                    prof.updated_at
                };
                let upd_date = format_unix_timestamp(upd_secs);
                let upd_lbl = cx.t_args("profiles", "updated", &[("date", &upd_date)]);

                let action_buttons = div()
                    .flex()
                    .items_center()
                    .when(is_cards, |row| row.w_full())
                    .gap(px(8.0))
                    .child(
                        div()
                            .id(SharedString::from(format!("prof-select-{}", id_sel.clone())))
                            .when(is_cards, |b| b.flex_1().h(px(36.0)))
                            .when(!is_cards, |b| b.h(px(28.0)).px(px(12.0)))
                            .rounded(px(7.0))
                            .bg(if is_active {
                                p.primary.opacity(0.15)
                            } else {
                                p.card.opacity(0.6)
                            })
                            .border_1()
                            .border_color(if is_active {
                                p.primary.opacity(0.35)
                            } else {
                                p.border
                            })
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(6.0))
                            .text_xs()
                            .font_medium()
                            .text_color(if is_active { p.primary } else { p.foreground })
                            .cursor_pointer()
                            .when(!is_active, |b| {
                                b.hover(move |st| {
                                    st.border_color(p.primary.opacity(0.65))
                                        .bg(crate::theme::mix_hsla(p.primary, 0.14, p.card))
                                        .text_color(p.primary)
                                })
                            })
                            .on_click(move |_, _, cx| {
                                if !is_active {
                                    st_sel.update(cx, |s, cx| s.activate_profile(id_sel.clone(), cx));
                                }
                            })
                            .when(is_active && !is_activating, |b| {
                                b.child(lucide_icon("check", px(14.0), p.primary))
                            })
                            .child(select_lbl),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("prof-edit-rules-{}", id_rules.clone())))
                            .size(if is_cards { px(36.0) } else { px(28.0) })
                            .flex_shrink_0()
                            .rounded(px(7.0))
                            .bg(p.card.opacity(0.88))
                            .border_1()
                            .border_color(p.border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .tooltip(app_tooltip(cx.t("profiles", "editRules")))
                            .hover(move |st| st.bg(p.muted))
                            .on_click(move |_, _, cx| {
                                st_rules.update(cx, |s, cx| {
                                    s.open_profile_rule_editor(id_rules.clone(), cx);
                                });
                            })
                            .child(lucide_icon("route", px(14.0), p.muted_foreground)),
                    );

                if is_cards {
                    div()
                        .mt_auto()
                        .pt(px(12.0))
                        .border_t_1()
                        .border_color(p.border.opacity(0.6))
                        .flex_shrink_0()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(10.0))
                                .text_color(p.muted_foreground)
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .child(upd_lbl),
                        )
                        .child(action_buttons)
                        .into_any_element()
                } else {
                    div()
                        .pt(px(10.0))
                        .border_t_1()
                        .border_color(p.border.opacity(0.6))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(
                            div()
                                .text_size(px(10.0))
                                .text_color(p.muted_foreground)
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .child(upd_lbl),
                        )
                        .child(action_buttons)
                        .into_any_element()
                }
            })
    }

    fn render_add_profile_dialog(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let s = self.state.read(cx);
        let submitting = s.profiles_ui.add_submitting;
        let err = s.profiles_ui.add_error.clone();
        let local = self.add_mode_local;
        let adv = self.add_advanced_open;
        let hwid = self.add_send_hwid;
        let via_proxy = self.add_update_via_proxy;

        let st_close = self.state.clone();
        let st_cancel = self.state.clone();

        modal_backdrop("add-prof-backdrop", self.state.read(cx).closing_dialog,
                div()
                    .w(px(448.0))
                    .max_w_full()
                    .max_h_full()
                    .id("add-profile-scroll").overflow_y_scroll()
                    .p(px(24.0))
                    .rounded(px(12.0))
                    .bg(p.card)
                    .border_1()
                    .border_color(p.border)
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap(px(16.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(p.foreground)
                                    .child(cx.t("profiles", "addSubscription")),
                            )
                            .child(
                                div()
                                    .id("add-prof-x")
                                    .flex_shrink_0()
                                    .p(px(6.0))
                                    .rounded(px(6.0))
                                    .cursor_pointer()
                                    .hover(move |st| st.bg(p.muted))
                                    .on_click(move |_, _, cx| {
                                        st_close.update(cx, |s, cx| {
                                            s.close_active_modal(cx);
                                        });
                                    })
                                    .child(lucide_icon("x", px(16.0), p.muted_foreground)),
                            ),
                    )
                    // Remote vs Local tabs
                    .child(
                        div()
                            .flex()
                            .gap(px(6.0))
                            .p(px(3.0))
                            .rounded(px(8.0))
                            .bg(p.background)
                            .border_1()
                            .border_color(p.border)
                            .child(
                                div()
                                    .id("add-tab-remote")
                                    .flex_1()
                                    .py(px(6.0))
                                    .rounded(px(6.0))
                                    .text_center()
                                    .text_xs()
                                    .cursor_pointer()
                                    .when(!local, |b| b.bg(p.card).font_medium().text_color(p.primary))
                                    .when(local, |b| b.text_color(p.muted_foreground))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.add_mode_local = false;
                                        cx.notify();
                                    }))
                                    .child(cx.t("profiles", "remoteURL")),
                            )
                            .child(
                                div()
                                    .id("add-tab-local")
                                    .flex_1()
                                    .py(px(6.0))
                                    .rounded(px(6.0))
                                    .text_center()
                                    .text_xs()
                                    .cursor_pointer()
                                    .when(local, |b| b.bg(p.card).font_medium().text_color(p.primary))
                                    .when(!local, |b| b.text_color(p.muted_foreground))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.add_mode_local = true;
                                        cx.notify();
                                    }))
                                    .child(cx.t("profiles", "localYAML")),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(p.muted_foreground)
                                    .child(cx.t("profiles", "profileName")),
                            )
                            .child(Input::new(&self.add_name_input)),
                    )
                    .when(!local, |col| {
                        col.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(p.muted_foreground)
                                        .child(cx.t("profiles", "subscriptionURL")),
                                )
                                .child(Input::new(&self.add_url_input))
                                .child(
                                    div()
                                        .text_size(px(10.5))
                                        .text_color(p.muted_foreground)
                                        .child(cx.t("profiles", "clashUrlSupportHint")),
                                ),
                        )
                        // Collapsible Advanced
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .id("add-adv-toggle")
                                        .flex()
                                        .items_center()
                                        .gap(px(5.0))
                                        .text_xs()
                                        .text_color(p.muted_foreground)
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.add_advanced_open = !this.add_advanced_open;
                                            cx.notify();
                                        }))
                                        .child(lucide_icon(
                                            if adv { "chevron-down" } else { "chevron-right" },
                                            px(13.0),
                                            p.muted_foreground,
                                        ))
                                        .child(cx.t("profiles", "advanced")),
                                )
                                .when(adv, |a| {
                                    a.child(
                                        div()
                                            .flex()
                                            .flex_wrap()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .id("add-hwid-toggle")
                                                    .px(px(10.0))
                                                    .py(px(6.0))
                                                    .rounded(px(7.0))
                                                    .bg(if hwid { p.primary.opacity(0.15) } else { p.background })
                                                    .border_1()
                                                    .border_color(if hwid { p.primary } else { p.border })
                                                    .text_xs()
                                                    .text_color(if hwid { p.primary } else { p.foreground })
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.add_send_hwid = !this.add_send_hwid;
                                                        cx.notify();
                                                    }))
                                                    .child(cx.t("profiles", "sendHwid")),
                                            )
                                            .child(
                                                div()
                                                    .id("add-proxy-toggle")
                                                    .px(px(10.0))
                                                    .py(px(6.0))
                                                    .rounded(px(7.0))
                                                    .bg(if via_proxy { p.primary.opacity(0.15) } else { p.background })
                                                    .border_1()
                                                    .border_color(if via_proxy { p.primary } else { p.border })
                                                    .text_xs()
                                                    .text_color(if via_proxy { p.primary } else { p.foreground })
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.add_update_via_proxy = !this.add_update_via_proxy;
                                                        cx.notify();
                                                    }))
                                                    .child(cx.t("profiles", "updateViaProxy")),
                                            ),
                                    )
                                }),
                        )
                    })
                    .when(local, |col| {
                        col.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(p.muted_foreground)
                                        .child(cx.t("profiles", "yAMLContent")),
                                )
                                .child(div().h(px(220.0)).child(Editor::new(&self.add_yaml_input).h_full())),
                        )
                    })
                    .when_some(err, |col, msg| {
                        col.child(
                            div()
                                .px(px(10.0))
                                .py(px(7.0))
                                .rounded(px(7.0))
                                .bg(p.destructive.opacity(0.12))
                                .text_xs()
                                .text_color(p.destructive)
                                .child(msg),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("add-prof-cancel")
                                    .px(px(14.0))
                                    .py(px(7.0))
                                    .rounded(px(8.0))
                                    .bg(p.muted)
                                    .text_xs()
                                    .text_color(p.foreground)
                                    .cursor_pointer()
                                    .on_click(move |_, _, cx| {
                                        st_cancel.update(cx, |s, cx| {
                                            s.close_active_modal(cx);
                                        });
                                    })
                                    .child(cx.t("profiles", "cancel")),
                            )
                            .child(
                                div()
                                    .id("add-prof-submit")
                                    .px(px(16.0))
                                    .py(px(7.0))
                                    .rounded(px(8.0))
                                    .bg(p.primary)
                                    .text_xs()
                                    .font_medium()
                                    .text_color(p.primary_foreground)
                                    .cursor_pointer()
                                    .when(submitting, |b| b.opacity(0.6))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if this.state.read(cx).profiles_ui.add_submitting {
                                            return;
                                        }
                                        let name = this.add_name_input.read(cx).value().trim().to_string();
                                        let dto = if this.add_mode_local {
                                            let yaml = this.add_yaml_input.read(cx).value().to_string();
                                            AddProfileDto {
                                                name: if name.is_empty() { None } else { Some(name) },
                                                url: None,
                                                profile_type: "local".into(),
                                                content: Some(yaml),
                                                ..Default::default()
                                            }
                                        } else {
                                            let url = this.add_url_input.read(cx).value().trim().to_string();
                                            if url.is_empty() {
                                                let err_msg = cx.t("profiles", "subscriptionUrlRequired");
                                                this.state.update(cx, |s, cx| {
                                                    s.profiles_ui.add_error = Some(err_msg);
                                                    cx.notify();
                                                });
                                                return;
                                            }
                                            AddProfileDto {
                                                name: if name.is_empty() { None } else { Some(name) },
                                                url: Some(url),
                                                profile_type: "remote".into(),
                                                content: None,
                                                send_hwid: Some(this.add_send_hwid),
                                                update_via_proxy: Some(this.add_update_via_proxy),
                                                custom_ua: None,
                                            }
                                        };
                                        this.state.update(cx, |s, cx| s.add_profile(dto, cx));
                                    }))
                                    .child(if submitting {
                                        cx.t("profiles", "downloading")
                                    } else {
                                        cx.t("profiles", "saveSubscription")
                                    }),
                            ),
                    ),
            )
    }

    fn render_profile_settings_dialog(
        &mut self,
        prof: ProfileItem,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let is_remote = prof.profile_type == "remote";
        let auto_upd = self.info_auto_update;
        let send_hwid = self.info_send_hwid;
        let via_proxy = self.info_update_via_proxy;
        let hide_proto = self.info_protocols_hidden;
        let adv = self.info_advanced_open;
        let st_close = self.state.clone();
        let st_cancel = self.state.clone();

        let presets: &[(&str, u32)] = &[
            ("1h", 60),
            ("6h", 360),
            ("12h", 720),
            ("24h", 1440),
        ];

        modal_backdrop("prof-settings-backdrop", self.state.read(cx).closing_dialog,
                div()
                    .w(px(576.0))
                    .max_w_full()
                    .max_h(px(620.0))
                    .overflow_hidden()
                    .p(px(22.0))
                    .rounded(px(12.0))
                    .bg(p.card)
                    .border_1()
                    .border_color(p.border)
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(p.foreground)
                                    .child(cx.t("profiles", "profileSettings")),
                            )
                            .child(
                                div()
                                    .id("prof-set-x")
                                    .flex_shrink_0()
                                    .p(px(6.0))
                                    .rounded(px(6.0))
                                    .cursor_pointer()
                                    .hover(move |st| st.bg(p.muted))
                                    .on_click(move |_, _, cx| {
                                        st_close.update(cx, |s, cx| {
                                            s.close_active_modal(cx);
                                        });
                                    })
                                    .child(lucide_icon("x", px(16.0), p.muted_foreground)),
                            ),
                    )
                    .child(
                        div()
                            .id("prof-settings-scroll")
                            .flex_1()
                            .min_h(px(0.0))
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(p.muted_foreground)
                                            .child(cx.t("profiles", "displayName")),
                                    )
                                    .child(Input::new(&self.info_name_input)),
                            )
                            .when(is_remote, |col| {
                                col.child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.0))
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(p.muted_foreground)
                                                .child(cx.t("profiles", "subscriptionURL")),
                                        )
                                        .child(Input::new(&self.info_url_input)),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .id("info-auto-upd")
                                                .px(px(10.0))
                                                .py(px(6.0))
                                                .rounded(px(7.0))
                                                .bg(if auto_upd { p.primary.opacity(0.15) } else { p.background })
                                                .border_1()
                                                .border_color(if auto_upd { p.primary } else { p.border })
                                                .text_xs()
                                                .whitespace_nowrap()
                                                .text_color(if auto_upd { p.primary } else { p.foreground })
                                                .cursor_pointer()
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.info_auto_update = !this.info_auto_update;
                                                    cx.notify();
                                                }))
                                                .child(cx.t("profiles", "autoUpdate")),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(4.0))
                                                .children(presets.iter().map(|(lbl, mins)| {
                                                    let m = *mins;
                                                    div()
                                                        .id(SharedString::from(format!("info-preset-{}", *lbl)))
                                                        .px(px(8.0))
                                                        .py(px(4.0))
                                                        .rounded(px(5.0))
                                                        .bg(p.muted)
                                                        .text_size(px(11.0))
                                                        .text_color(p.foreground)
                                                        .cursor_pointer()
                                                        .on_click(cx.listener(move |this, _, window, cx| {
                                                            this.info_interval_input.update(cx, |inp, cx| {
                                                                inp.set_value(m.to_string(), window, cx);
                                                            });
                                                        }))
                                                        .child(*lbl)
                                                })),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.0))
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(p.muted_foreground)
                                                .child(cx.t("profiles", "updateIntervalMinutes")),
                                        )
                                        .child(Input::new(&self.info_interval_input)),
                                )
                            })
                            // Advanced toggle
                            .child(
                                div()
                                    .id("info-adv-toggle")
                                    .flex()
                                    .items_center()
                                    .gap(px(5.0))
                                    .text_xs()
                                    .text_color(p.muted_foreground)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.info_advanced_open = !this.info_advanced_open;
                                        cx.notify();
                                    }))
                                    .child(lucide_icon(
                                        if adv { "chevron-down" } else { "chevron-right" },
                                        px(13.0),
                                        p.muted_foreground,
                                    ))
                                    .child(cx.t("profiles", "advanced")),
                            )
                            .when(adv, |col| {
                                col.child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .gap(px(8.0))
                                        .when(is_remote, |row| {
                                            row.child(
                                                div()
                                                    .id("info-hwid")
                                                    .px(px(10.0))
                                                    .py(px(5.0))
                                                    .rounded(px(6.0))
                                                    .bg(if send_hwid { p.primary.opacity(0.15) } else { p.background })
                                                    .border_1()
                                                    .border_color(if send_hwid { p.primary } else { p.border })
                                                    .text_xs()
                                                    .text_color(if send_hwid { p.primary } else { p.foreground })
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.info_send_hwid = !this.info_send_hwid;
                                                        cx.notify();
                                                    }))
                                                    .child(cx.t("profiles", "sendHwid")),
                                            )
                                            .child(
                                                div()
                                                    .id("info-via-proxy")
                                                    .px(px(10.0))
                                                    .py(px(5.0))
                                                    .rounded(px(6.0))
                                                    .bg(if via_proxy { p.primary.opacity(0.15) } else { p.background })
                                                    .border_1()
                                                    .border_color(if via_proxy { p.primary } else { p.border })
                                                    .text_xs()
                                                    .text_color(if via_proxy { p.primary } else { p.foreground })
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.info_update_via_proxy = !this.info_update_via_proxy;
                                                        cx.notify();
                                                    }))
                                                    .child(cx.t("profiles", "updateViaProxy")),
                                            )
                                        })
                                        .child(
                                            div()
                                                .id("info-hide-proto")
                                                .px(px(10.0))
                                                .py(px(5.0))
                                                .rounded(px(6.0))
                                                .bg(if hide_proto { p.primary.opacity(0.15) } else { p.background })
                                                .border_1()
                                                .border_color(if hide_proto { p.primary } else { p.border })
                                                .text_xs()
                                                .text_color(if hide_proto { p.primary } else { p.foreground })
                                                .cursor_pointer()
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.info_protocols_hidden = !this.info_protocols_hidden;
                                                    cx.notify();
                                                }))
                                                .child(cx.t("profiles", "protocolsHidden")),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.0))
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(p.muted_foreground)
                                                .child(cx.t("profiles", "customUA")),
                                        )
                                        .child(Input::new(&self.info_ua_input)),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(8.0))
                            .pt(px(8.0))
                            .child(
                                div()
                                    .id("prof-set-cancel")
                                    .px(px(14.0))
                                    .py(px(7.0))
                                    .rounded(px(8.0))
                                    .bg(p.muted)
                                    .text_xs()
                                    .text_color(p.foreground)
                                    .cursor_pointer()
                                    .on_click(move |_, _, cx| {
                                        st_cancel.update(cx, |s, cx| {
                                            s.close_active_modal(cx);
                                        });
                                    })
                                    .child(cx.t("profiles", "cancel")),
                            )
                            .child(
                                div()
                                    .id("prof-set-save")
                                    .px(px(16.0))
                                    .py(px(7.0))
                                    .rounded(px(8.0))
                                    .bg(p.primary)
                                    .text_xs()
                                    .font_medium()
                                    .text_color(p.primary_foreground)
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let mut updated = prof.clone();
                                        let n = this.info_name_input.read(cx).value().trim().to_string();
                                        if !n.is_empty() {
                                            updated.name = n;
                                        }
                                        if is_remote {
                                            let u = this.info_url_input.read(cx).value().trim().to_string();
                                            if !u.is_empty() {
                                                updated.url = Some(u);
                                            }
                                            if let Ok(iv) = this.info_interval_input.read(cx).value().trim().parse::<u32>() {
                                                updated.update_interval = Some(iv.clamp(15, 43200));
                                            }
                                        }
                                        let ua = this.info_ua_input.read(cx).value().trim().to_string();
                                        updated.custom_ua = if ua.is_empty() { None } else { Some(ua) };
                                        updated.auto_update = Some(this.info_auto_update);
                                        updated.send_hwid = Some(this.info_send_hwid);
                                        updated.update_via_proxy = Some(this.info_update_via_proxy);
                                        updated.protocols_hidden = Some(this.info_protocols_hidden);
                                        this.state.update(cx, |s, cx| s.save_profile_item(updated, cx));
                                    }))
                                    .child(cx.t("profiles", "saveChanges")),
                            ),
                    ),
            )
    }

    fn render_file_editor_dialog(&mut self, id: String, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let s = self.state.read(cx);
        let show_diff = s.profiles_ui.editor_show_diff;
        let side_by_side = s.profiles_ui.editor_side_by_side;
        let orig = &s.profiles_ui.editor_original;
        let custom_rules_count = s
            .profiles_ui
            .items
            .iter()
            .find(|prof| prof.id == id)
            .map(|prof| prof.custom_rules.iter().filter(|r| !r.is_deleted).count())
            .unwrap_or(0);
        let st_close = self.state.clone();
        let st_cancel = self.state.clone();
        let st_diff_toggle = self.state.clone();
        let st_sbs_toggle = self.state.clone();
        let st_line_copy = self.state.clone();
        let copied_msg = cx.t("connections", "copied");

        modal_backdrop("file-editor-backdrop", self.state.read(cx).closing_dialog,
                div()
                    .w((window.viewport_size().width * 0.96).min(px(1152.0)))
                    .max_w_full()
                    .h(window.viewport_size().height * 0.92)
                    .max_h_full()
                    .overflow_hidden()
                    .p(px(if window.viewport_size().width < px(640.) { 16. } else { 20. }))
                    .rounded(px(12.0))
                    .bg(p.card)
                    .border_1()
                    .border_color(p.border)
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(p.foreground)
                                    .child(cx.t("profiles", "editProfileFile")),
                            )
                            .child(
                                div()
                                    .id("file-ed-x")
                                    .flex_shrink_0()
                                    .p(px(6.0))
                                    .rounded(px(6.0))
                                    .cursor_pointer()
                                    .hover(move |st| st.bg(p.muted))
                                    .on_click(move |_, _, cx| {
                                        st_close.update(cx, |s, cx| {
                                            s.close_active_modal(cx);
                                        });
                                    })
                                    .child(lucide_icon("x", px(16.0), p.muted_foreground)),
                            ),
                    )
                    .when(custom_rules_count > 0, |dlg| {
                        let cnt_s = custom_rules_count.to_string();
                        dlg.child(
                            div()
                                .px(px(10.0))
                                .py(px(6.0))
                                .rounded(px(7.0))
                                .bg(p.primary.opacity(0.08))
                                .border_1()
                                .border_color(p.primary.opacity(0.25))
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .text_xs()
                                .text_color(p.foreground)
                                .child(lucide_icon("info", px(14.0), p.primary))
                                .child(cx.t_args("profiles", "customRulesOverlayHint", &[("count", &cnt_s)])),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_h(px(0.0))
                            .when(!show_diff, |c| {
                                c.child(Editor::new(&self.file_editor_input).h_full())
                            })
                            .when(show_diff, |c| {
                                let current = self.file_editor_input.read(cx).value().to_string();
                                let fp = diff_fingerprint(orig, &current);
                                if self.file_diff_key != fp {
                                    let (unified, paired) =
                                        super::compute_normalized_diff(orig, &current);
                                    self.file_diff_key = fp;
                                    self.file_diff_lines = Rc::new(unified);
                                    self.file_diff_paired = Rc::new(paired);
                                }
                                let cached = self.file_diff_lines.clone();
                                let cached_paired = self.file_diff_paired.clone();
                                let count = cached.len();
                                let p_d = p.clone();
                                c.child(
                                    div()
                                        .relative()
                                        .size_full()
                                        .p(px(8.0))
                                        .rounded(px(8.0))
                                        .bg(p.background)
                                        .border_1()
                                        .border_color(p.border)
                                        .overflow_hidden()
                                        .when(!side_by_side, |box_el| {
                                            let p_u = p_d.clone();
                                            let c_u = cached.clone();
                                            let st_cp = st_line_copy.clone();
                                            let cp_msg = copied_msg.clone();
                                            box_el
                                                .child(
                                                    uniform_list("file-ed-diff-list", count, move |range, _, _| {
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
                                                                    .id(("fe-dl", i))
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
                                                                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(line_cp.to_string()));
                                                                        let m = msg_row.clone();
                                                                        st_row.update(cx, |s, cx| s.push_toast(m, ToastKind::Info, cx));
                                                                    })
                                                                    .when(long, |el| el.tooltip(app_tooltip(tip)))
                                                                    .child(format!("{}{}", prefix, txt))
                                                            })
                                                            .collect()
                                                    })
                                                    .track_scroll(&self.file_diff_scroll)
                                                    .size_full()
                                                    .pr(px(10.0)),
                                                )
                                                .vertical_scrollbar(&self.file_diff_scroll)
                                        })
                                        .when(side_by_side, |box_el| {
                                            let paired = cached_paired.clone();
                                            let p_cnt = paired.len();
                                            let st_cp = st_line_copy.clone();
                                            let cp_msg = copied_msg.clone();
                                            box_el
                                                .child(
                                                    uniform_list("file-ed-diff-sbs", p_cnt, move |range, _, _| {
                                                        range
                                                            .filter_map(|i| paired.get(i).map(|row| (i, row)))
                                                            .map(|(i, (left, right))| {
                                                                let cell = |side: &'static str, opt: &super::DiffCell| {
                                                                    let (bg, fg, txt, tip) = match opt {
                                                                        Some((ChangeTag::Delete, t)) => (p_d.destructive.opacity(0.14), p_d.destructive, format!("- {t}"), Some(t.clone())),
                                                                        Some((ChangeTag::Insert, t)) => (p_d.success.opacity(0.14), p_d.success, format!("+ {t}"), Some(t.clone())),
                                                                        Some((ChangeTag::Equal, t)) => (gpui::transparent_black(), p_d.muted_foreground, format!("  {t}"), Some(t.clone())),
                                                                        None => (p_d.muted.opacity(0.18), p_d.muted_foreground, String::new(), None),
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
                                                                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(raw_t.to_string()));
                                                                                let m = msg_row.clone();
                                                                                st_row.update(cx, |s, cx| s.push_toast(m, ToastKind::Info, cx));
                                                                            })
                                                                        })
                                                                        .when(long, |el| {
                                                                            if let Some(t) = tip {
                                                                                el.tooltip(app_tooltip(t))
                                                                            } else {
                                                                                el
                                                                            }
                                                                        })
                                                                        .child(txt)
                                                                };
                                                                div()
                                                                    .w_full()
                                                                    .h(px(20.0))
                                                                    .flex()
                                                                    .gap(px(4.0))
                                                                    .child(cell("fe-sbs-l", left))
                                                                    .child(cell("fe-sbs-r", right))
                                                            })
                                                            .collect()
                                                    })
                                                    .track_scroll(&self.file_diff_scroll)
                                                    .size_full()
                                                    .pr(px(10.0)),
                                                )
                                                .vertical_scrollbar(&self.file_diff_scroll)
                                        }),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .id("file-ed-show-diff")
                                            .px(px(10.0))
                                            .py(px(6.0))
                                            .rounded(px(7.0))
                                            .bg(if show_diff { p.primary.opacity(0.15) } else { p.muted })
                                            .text_xs()
                                            .text_color(if show_diff { p.primary } else { p.foreground })
                                            .cursor_pointer()
                                            .on_click(move |_, _, cx| {
                                                st_diff_toggle.update(cx, |s, cx| {
                                                    s.profiles_ui.editor_show_diff = !s.profiles_ui.editor_show_diff;
                                                    cx.notify();
                                                });
                                            })
                                            .child(cx.t("profiles", "showChanges")),
                                    )
                                    .when(show_diff, |bar| {
                                        bar.child(
                                            div()
                                                .id("file-ed-sbs")
                                                .px(px(10.0))
                                                .py(px(6.0))
                                                .rounded(px(7.0))
                                                .bg(if side_by_side { p.primary.opacity(0.15) } else { p.muted })
                                                .text_xs()
                                                .text_color(if side_by_side { p.primary } else { p.foreground })
                                                .cursor_pointer()
                                                .on_click(move |_, _, cx| {
                                                    st_sbs_toggle.update(cx, |s, cx| {
                                                        s.profiles_ui.editor_side_by_side = !s.profiles_ui.editor_side_by_side;
                                                        cx.notify();
                                                    });
                                                })
                                                .child(cx.t("profiles", "sideBySide")),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .id("file-ed-cancel")
                                            .px(px(14.0))
                                            .py(px(7.0))
                                            .rounded(px(8.0))
                                            .bg(p.muted)
                                            .text_xs()
                                            .text_color(p.foreground)
                                            .cursor_pointer()
                                            .on_click(move |_, _, cx| {
                                                st_cancel.update(cx, |s, cx| {
                                                    s.close_active_modal(cx);
                                                });
                                            })
                                            .child(cx.t("profiles", "cancel")),
                                    )
                                    .child(
                                        div()
                                            .id("file-ed-save")
                                            .px(px(16.0))
                                            .py(px(7.0))
                                            .rounded(px(8.0))
                                            .bg(p.primary)
                                            .text_xs()
                                            .font_medium()
                                            .text_color(p.primary_foreground)
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                let yaml = this.file_editor_input.read(cx).value().to_string();
                                                this.state.update(cx, |s, cx| {
                                                    s.save_profile_editor(id.clone(), yaml, cx);
                                                });
                                            }))
                                            .child(cx.t("profiles", "saveAndApply")),
                                    ),
                            ),
                    ),
            )
    }

    /// Two-pane Visual (all 33 Mihomo rule types) + YAML per-profile non-destructive Rule Editor Dialog.
    fn render_profile_rule_editor_dialog(
        &mut self,
        profile_name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let vw = window.viewport_size().width;
        let vh = window.viewport_size().height;
        let is_narrow = vw < px(860.0);
        let left_panel_w = if vw < px(1040.0) { px(264.0) } else { px(304.0) };
        let dialog_pad = if is_narrow { px(12.0) } else { px(18.0) };

        let s = self.state.read(cx);
        let rules = s.visual_rules.clone();
        let targets = s.rule_editor_targets.clone();
        let emoji_rc = Rc::new(s.emoji_paths.clone());
        let rule_editor_error = s.rule_editor_error.clone();
        let discard_confirm = self.rule_discard_confirm;
        let yaml_mode = self.rule_yaml_mode;
        let cur_type_idx = self.rule_type_idx % RULE_DEFINITIONS.len();
        let def = RULE_DEFINITIONS[cur_type_idx];
        let selected_target = targets
            .get(self.rule_target_idx % targets.len().max(1))
            .cloned()
            .unwrap_or_else(|| "DIRECT".to_string());
        let search_q = self.rule_search_input.read(cx).value().trim().to_ascii_lowercase();
        let custom_count = rules.iter().filter(|r| r.is_custom && !r.is_deleted).count();
        let deleted_count = rules.iter().filter(|r| r.is_deleted).count();

        let filtered_indices: Vec<usize> = rules
            .iter()
            .enumerate()
            .filter_map(|(orig_idx, r)| {
                if search_q.is_empty()
                    || convert_visual_rule_to_string(r)
                        .to_ascii_lowercase()
                        .contains(&search_q)
                {
                    Some(orig_idx)
                } else {
                    None
                }
            })
            .collect();
        let list_len = filtered_indices.len();
        let new_list_key = (list_len, search_q.clone());
        if self.rule_list_key.as_ref() != Some(&new_list_key) {
            self.rule_list_state.reset(list_len);
            self.rule_list_key = Some(new_list_key);
        }

        let st_err_clear = self.state.clone();
        let st_save = self.state.clone();
        let view_type = cx.entity().clone();
        let view_target = cx.entity().clone();
        let create_expanded = !is_narrow || self.rule_create_expanded_narrow;

        modal_backdrop("prof-rule-ed-backdrop", self.state.read(cx).closing_dialog,
                div()
                    .w((vw - px(16.0)).max(px(280.0)).min(px(1152.0)))
                    .max_w_full()
                    .h((vh - px(16.0)).max(px(300.0)).min(vh * 0.94))
                    .max_h_full()
                    .overflow_hidden()
                    .p(dialog_pad)
                    .rounded(px(12.0))
                    .bg(p.card)
                    .border_1()
                    .border_color(p.border)
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    // Header + Visual / YAML mode switcher (wraps cleanly on narrow screens)
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(160.0))
                                    .overflow_hidden()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w(px(0.0))
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_sm()
                                            .font_semibold()
                                            .text_color(p.foreground)
                                            .child(crate::components::flag_text(&format!("{} — {}", cx.t("profiles", "editRules"), profile_name))),
                                    )
                                    .when(custom_count > 0, |r| {
                                        r.child(
                                            div()
                                                .flex_shrink_0()
                                                .px(px(6.0))
                                                .py(px(1.0))
                                                .rounded(px(5.0))
                                                .bg(p.success.opacity(0.15))
                                                .text_size(px(10.5))
                                                .font_family("Consolas")
                                                .text_color(p.success)
                                                .child(format!("+{}", custom_count)),
                                        )
                                    })
                                    .when(deleted_count > 0, |r| {
                                        r.child(
                                            div()
                                                .flex_shrink_0()
                                                .px(px(6.0))
                                                .py(px(1.0))
                                                .rounded(px(5.0))
                                                .bg(p.destructive.opacity(0.15))
                                                .text_size(px(10.5))
                                                .font_family("Consolas")
                                                .text_color(p.destructive)
                                                .child(format!("-{}", deleted_count)),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .flex()
                                            .p(px(2.0))
                                            .rounded(px(7.0))
                                            .bg(p.background)
                                            .border_1()
                                            .border_color(p.border)
                                            .child(
                                                div()
                                                    .id("re-mode-visual")
                                                    .px(px(8.0))
                                                    .py(px(4.0))
                                                    .rounded(px(5.0))
                                                    .text_xs()
                                                    .whitespace_nowrap()
                                                    .cursor_pointer()
                                                    .when(!yaml_mode, |b| b.bg(p.card).font_medium().text_color(p.primary))
                                                    .when(yaml_mode, |b| b.text_color(p.muted_foreground))
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        if this.rule_yaml_mode {
                                                            let yaml = this.rule_yaml_input.read(cx).value().to_string();
                                                            if yaml == this.rule_yaml_snapshot {
                                                                this.rule_yaml_mode = false;
                                                                cx.notify();
                                                                return;
                                                            }
                                                            let base = this.state.read(cx).visual_base_rules.clone();
                                                            match parse_yaml_to_visual_rules(&yaml, &base) {
                                                                Ok(parsed) => {
                                                                    this.state.update(cx, |s, cx| {
                                                                        s.visual_rules = parsed;
                                                                        s.sync_rule_editor_dirty();
                                                                        cx.notify();
                                                                    });
                                                                    this.editing_rule_id = None;
                                                                    this.closing_edit_rule_id = None;
                                                                    this.edit_anim_gen = this.edit_anim_gen.wrapping_add(1);
                                                                    this.rule_list_key = None;
                                                                    this.rule_yaml_mode = false;
                                                                }
                                                                Err(e) => {
                                                                    this.state.update(cx, |s, cx| {
                                                                        s.push_toast(e, ToastKind::Error, cx);
                                                                    });
                                                                }
                                                            }
                                                            cx.notify();
                                                        }
                                                    }))
                                                    .child(cx.t("profiles", "visualMode")),
                                            )
                                            .child(
                                                div()
                                                    .id("re-mode-yaml")
                                                    .px(px(8.0))
                                                    .py(px(4.0))
                                                    .rounded(px(5.0))
                                                    .text_xs()
                                                    .whitespace_nowrap()
                                                    .cursor_pointer()
                                                    .when(yaml_mode, |b| b.bg(p.card).font_medium().text_color(p.primary))
                                                    .when(!yaml_mode, |b| b.text_color(p.muted_foreground))
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        if !this.rule_yaml_mode {
                                                            let yaml = serialize_rules_to_yaml(&this.state.read(cx).visual_rules);
                                                            this.rule_yaml_input.update(cx, |inp, cx| {
                                                                inp.set_value(yaml, window, cx);
                                                            });
                                                            this.rule_yaml_snapshot = this.rule_yaml_input.read(cx).value().to_string();
                                                            this.editing_rule_id = None;
                                                            this.closing_edit_rule_id = None;
                                                            this.edit_anim_gen = this.edit_anim_gen.wrapping_add(1);
                                                            this.rule_yaml_mode = true;
                                                            cx.notify();
                                                        }
                                                    }))
                                                    .child(cx.t("profiles", "yamlMode")),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .id("re-close-x")
                                            .p(px(6.0))
                                            .rounded(px(6.0))
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                let dirty = this.is_rule_editor_dirty(cx);
                                                if dirty && !this.rule_discard_confirm {
                                                    this.rule_discard_confirm = true;
                                                    cx.notify();
                                                } else {
                                                    this.rule_discard_confirm = false;
                                                    this.state.update(cx, |s, cx| {
                                                        s.close_active_modal(cx);
                                                    });
                                                }
                                            }))
                                            .child(lucide_icon("x", px(16.0), p.muted_foreground)),
                                    ),
                            ),
                    )
                    .when_some(rule_editor_error, |dlg, err_msg| {
                        dlg.child(
                            div()
                                .px(px(12.0))
                                .py(px(8.0))
                                .rounded(px(8.0))
                                .bg(p.destructive.opacity(0.1))
                                .border_1()
                                .border_color(p.destructive.opacity(0.35))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .text_xs()
                                        .text_color(p.destructive)
                                        .child(err_msg),
                                )
                                .child(
                                    div()
                                        .id("re-err-dismiss")
                                        .p(px(4.0))
                                        .rounded(px(4.0))
                                        .cursor_pointer()
                                        .on_click(move |_, _, cx| {
                                            st_err_clear.update(cx, |s, cx| {
                                                s.rule_editor_error = None;
                                                cx.notify();
                                            });
                                        })
                                        .child(lucide_icon("x", px(13.0), p.destructive)),
                                ),
                        )
                    })
                    // Main body: Responsive Visual (two-pane wide / stacked narrow) OR YAML Editor
                    .child(
                        div()
                            .flex_1()
                            .min_h(px(0.0))
                            .flex()
                            .when(yaml_mode, |body| {
                                body.child(div().flex_1().h_full().child(Editor::new(&self.rule_yaml_input).h_full()))
                            })
                            .when(!yaml_mode, |body| {
                                let targets_menu = targets.clone();
                                let selected_target_menu = selected_target.clone();
                                let p_h1 = p.clone();
                                let p_h2 = p.clone();
                                let p_tog = p.clone();
                                body
                                    .when(is_narrow, |b| b.flex_col().gap(px(8.0)))
                                    .when(!is_narrow, |b| b.flex_row().gap(px(14.0)))
                                    // Create Rule Panel (left column on wide screens, collapsible bar on narrow screens)
                                    .child(
                                        div()
                                            .id("re-left-create-panel")
                                            .when(!is_narrow, |el| el.w(left_panel_w).flex_shrink_0().self_start().p(px(14.0)))
                                            .when(is_narrow, |el| el.w_full().flex_shrink_0().p(px(10.0)))
                                            .rounded(px(10.0))
                                            .bg(p.background)
                                            .border_1()
                                            .border_color(p.border)
                                            .flex()
                                            .flex_col()
                                            .gap(px(10.0))
                                            .when(is_narrow, |col| {
                                                col.child(
                                                    div()
                                                        .id("re-toggle-create-narrow")
                                                        .flex()
                                                        .items_center()
                                                        .justify_between()
                                                        .cursor_pointer()
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.rule_create_expanded_narrow = !this.rule_create_expanded_narrow;
                                                            cx.notify();
                                                        }))
                                                        .child(
                                                            div()
                                                                .flex()
                                                                .items_center()
                                                                .gap(px(6.0))
                                                                .text_xs()
                                                                .font_medium()
                                                                .text_color(p_tog.foreground)
                                                                .child(lucide_icon("plus", px(13.0), p_tog.primary))
                                                                .child(cx.t("profiles", "addRule")),
                                                        )
                                                        .child(lucide_icon(
                                                            if create_expanded { "chevron-up" } else { "chevron-down" },
                                                            px(14.0),
                                                            p_tog.muted_foreground,
                                                        )),
                                                )
                                            })
                                            .when(create_expanded, |col| {
                                                col
                                                    // Rule Type selector (all 33 types)
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .flex_col()
                                                            .gap(px(4.0))
                                                            .child(
                                                                div()
                                                                    .text_xs()
                                                                    .text_color(p.muted_foreground)
                                                                    .child(cx.t("profiles", "ruleType")),
                                                            )
                                                            .child(
                                                                Button::new("re-type-select")
                                                                    .w_full()
                                                                    .h(px(32.0))
                                                                    .px(px(10.0))
                                                                    .text_xs()
                                                                    .font_family("Consolas")
                                                                    .outline()
                                                                    .dropdown_caret(true)
                                                                    .label(def.name)
                                                                    .dropdown_menu(move |mut menu, _, _| {
                                                                        menu = menu
                                                                            .min_w(px(220.0))
                                                                            .max_h(px(260.0))
                                                                            .scrollable(true);
                                                                        for (i, d) in RULE_DEFINITIONS.iter().enumerate() {
                                                                            let view_c = view_type.clone();
                                                                            menu = menu.item(
                                                                                PopupMenuItem::new(d.name)
                                                                                    .checked(i == cur_type_idx)
                                                                                    .on_click(move |_, _, cx| {
                                                                                        view_c.update(cx, |this, cx| {
                                                                                            this.rule_type_idx = i;
                                                                                            if !supports_no_resolve(d.name) {
                                                                                                this.rule_no_resolve = false;
                                                                                            }
                                                                                            if !supports_src(d.name) {
                                                                                                this.rule_src = false;
                                                                                            }
                                                                                            cx.notify();
                                                                                        });
                                                                                    }),
                                                                            );
                                                                        }
                                                                        menu
                                                                    }),
                                                            ),
                                                    )
                                                    // Payload input
                                                    .when(def.name != "MATCH", |col| {
                                                        col.child(
                                                            div()
                                                                .flex()
                                                                .flex_col()
                                                                .gap(px(4.0))
                                                                .child(
                                                                    div()
                                                                        .text_xs()
                                                                        .text_color(p.muted_foreground)
                                                                        .child(format!("{} ({})", cx.t("profiles", "payload"), def.example)),
                                                                )
                                                                .child(
                                                                    Input::new(&self.rule_payload_input)
                                                                        .text_xs()
                                                                        .py(px(4.0))
                                                                        .min_h(px(32.0))
                                                                        .flex_shrink_0(),
                                                                ),
                                                        )
                                                    })
                                                    // Target selector dropdown (real proxy groups + builtins, with SVG flags)
                                                    .child({
                                                        let emoji_btn = emoji_rc.clone();
                                                        let emoji_menu = emoji_rc.clone();
                                                        div()
                                                            .flex()
                                                            .flex_col()
                                                            .gap(px(4.0))
                                                            .child(
                                                                div()
                                                                    .text_xs()
                                                                    .text_color(p.muted_foreground)
                                                                    .child(cx.t("profiles", "proxyTarget")),
                                                            )
                                                            .child(
                                                                Button::new("re-target-select")
                                                                    .w_full()
                                                                    .h(px(32.0))
                                                                    .px(px(10.0))
                                                                    .text_xs()
                                                                    .outline()
                                                                    .dropdown_caret(true)
                                                                    .child(
                                                                        div()
                                                                            .flex_1()
                                                                            .min_w(px(0.0))
                                                                            .overflow_hidden()
                                                                            .child(render_emoji_text(&selected_target, &emoji_btn, 13.0)),
                                                                    )
                                                                    .dropdown_menu(move |mut menu, _, _| {
                                                                        menu = menu
                                                                            .min_w(px(220.0))
                                                                            .max_h(px(260.0))
                                                                            .scrollable(true);
                                                                        for (i, t) in targets_menu.iter().enumerate() {
                                                                            let view_c = view_target.clone();
                                                                            let t_disp = t.clone();
                                                                            let em = emoji_menu.clone();
                                                                            menu = menu.item(
                                                                                PopupMenuItem::element(move |_, _| {
                                                                                    div()
                                                                                        .flex()
                                                                                        .items_center()
                                                                                        .min_w(px(0.0))
                                                                                        .text_xs()
                                                                                        .child(render_emoji_text(&t_disp, &em, 13.0))
                                                                                })
                                                                                .checked(*t == selected_target_menu)
                                                                                .on_click(move |_, _, cx| {
                                                                                    view_c.update(cx, |this, cx| {
                                                                                        this.rule_target_idx = i;
                                                                                        cx.notify();
                                                                                    });
                                                                                }),
                                                                            );
                                                                        }
                                                                        menu
                                                                    }),
                                                            )
                                                    })
                                                    // no-resolve / src switches
                                                    .when(supports_no_resolve(def.name) || supports_src(def.name), |col| {
                                                        let nr = self.rule_no_resolve;
                                                        let sr = self.rule_src;
                                                        col.child(
                                                            div()
                                                                .flex()
                                                                .flex_wrap()
                                                                .gap(px(6.0))
                                                                .when(supports_no_resolve(def.name), |r| {
                                                                    r.child(
                                                                        div()
                                                                            .id("re-no-resolve")
                                                                            .px(px(9.0))
                                                                            .py(px(4.0))
                                                                            .rounded(px(6.0))
                                                                            .bg(if nr { p.primary.opacity(0.15) } else { p.card })
                                                                            .border_1()
                                                                            .border_color(if nr { p.primary } else { p.border })
                                                                            .text_size(px(11.0))
                                                                            .text_color(if nr { p.primary } else { p.muted_foreground })
                                                                            .cursor_pointer()
                                                                            .on_click(cx.listener(|this, _, _, cx| {
                                                                                this.rule_no_resolve = !this.rule_no_resolve;
                                                                                cx.notify();
                                                                            }))
                                                                            .child(cx.t("profiles", "noResolve")),
                                                                    )
                                                                })
                                                                .when(supports_src(def.name), |r| {
                                                                    r.child(
                                                                        div()
                                                                            .id("re-src")
                                                                            .px(px(9.0))
                                                                            .py(px(4.0))
                                                                            .rounded(px(6.0))
                                                                            .bg(if sr { p.primary.opacity(0.15) } else { p.card })
                                                                            .border_1()
                                                                            .border_color(if sr { p.primary } else { p.border })
                                                                            .text_size(px(11.0))
                                                                            .text_color(if sr { p.primary } else { p.muted_foreground })
                                                                            .cursor_pointer()
                                                                            .on_click(cx.listener(|this, _, _, cx| {
                                                                                this.rule_src = !this.rule_src;
                                                                                cx.notify();
                                                                            }))
                                                                            .child(cx.t("profiles", "src")),
                                                                    )
                                                                }),
                                                        )
                                                    })
                                                    // Prepend & Append buttons
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .gap(px(8.0))
                                                            .pt(px(8.0))
                                                            .border_t_1()
                                                            .border_color(p.border.opacity(0.6))
                                                            .child(
                                                                div()
                                                                    .id("re-add-prepend")
                                                                    .flex_1()
                                                                    .h(px(32.0))
                                                                    .rounded(px(7.0))
                                                                    .bg(p.primary)
                                                                    .hover(move |st| st.bg(p_h1.primary.opacity(0.88)))
                                                                    .flex()
                                                                    .items_center()
                                                                    .justify_center()
                                                                    .text_xs()
                                                                    .font_medium()
                                                                    .text_color(p.primary_foreground)
                                                                    .cursor_pointer()
                                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                                        this.insert_new_visual_rule("top", window, cx);
                                                                    }))
                                                                    .child(cx.t("profiles", "addRulePrepend")),
                                                            )
                                                            .child(
                                                                div()
                                                                    .id("re-add-append")
                                                                    .flex_1()
                                                                    .h(px(32.0))
                                                                    .rounded(px(7.0))
                                                                    .bg(p.muted)
                                                                    .border_1()
                                                                    .border_color(p.border)
                                                                    .hover(move |st| st.bg(crate::theme::mix_hsla(p_h2.foreground, 0.08, p_h2.muted)))
                                                                    .flex()
                                                                    .items_center()
                                                                    .justify_center()
                                                                    .text_xs()
                                                                    .font_medium()
                                                                    .text_color(p.foreground)
                                                                    .cursor_pointer()
                                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                                        this.insert_new_visual_rule("bottom", window, cx);
                                                                    }))
                                                                    .child(cx.t("profiles", "addRuleAppend")),
                                                            ),
                                                    )
                                            }),
                                    )
                                    // Rule List Panel (full width on narrow screens, flex_1 on wide screens)
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w(px(0.0))
                                            .min_h(px(0.0))
                                            .flex()
                                            .flex_col()
                                            .gap(px(8.0))
                                            .child(
                                                Input::new(&self.rule_search_input)
                                                    .text_xs()
                                                    .py(px(4.0))
                                                    .min_h(px(32.0))
                                                    .flex_shrink_0(),
                                            )
                                            .child({
                                                let rules_rc = Rc::new(rules.clone());
                                                let idx_rc = Rc::new(filtered_indices);
                                                let targets_rc = Rc::new(targets.clone());
                                                let st_list = self.state.clone();
                                                let page_entity = cx.entity().clone();
                                                let page_weak = page_entity.downgrade();
                                                let invalid_tip = cx.t("profiles", "ruleValidationError");
                                                let cancel_lbl = cx.t("profiles", "cancel");
                                                let save_lbl = cx.t("common", "save");
                                                let no_resolve_lbl = cx.t("profiles", "noResolve");
                                                let src_lbl = cx.t("profiles", "src");
                                                let i18n_snap = cx.i18n().clone();
                                                let p_r = p.clone();
                                                let editing_id_snap = self.editing_rule_id.clone();
                                                let edit_open_t_snap = self.edit_open_t;
                                                let closing_id_snap = self.closing_edit_rule_id.clone();
                                                let closing_t_snap = self.closing_edit_t;
                                                let edit_type_snap = self.edit_rule_type.clone();
                                                let edit_proxy_snap = self.edit_rule_proxy.clone();
                                                let edit_nr_snap = self.edit_rule_no_resolve;
                                                let edit_src_snap = self.edit_rule_src;
                                                let edit_payload_input = self.edit_rule_payload_input.clone();
                                                let drag_source_snap = self.rule_drag_source_idx;
                                                let emoji_list = emoji_rc.clone();

                                                div()
                                                    .id("re-rules-list-container")
                                                    .relative()
                                                    .flex_1()
                                                    .min_h(px(0.0))
                                                    .w_full()
                                                    .overflow_hidden()
                                                    .on_drag_move::<DraggedRule>(cx.listener(
                                                        |this, event: &DragMoveEvent<DraggedRule>, _, cx| {
                                                            let drag_idx = event.drag(cx).index;
                                                            if this.rule_drag_source_idx != Some(drag_idx) {
                                                                this.rule_drag_source_idx = Some(drag_idx);
                                                                cx.notify();
                                                            }
                                                            let y = event.event.position.y;
                                                            let top = event.bounds.top();
                                                            let bottom = event.bounds.bottom();
                                                            const EDGE: f32 = 52.0;
                                                            let speed = if y < top + px(EDGE) {
                                                                let ratio = ((top + px(EDGE) - y) / px(EDGE)).clamp(0.2, 1.5);
                                                                -14.0 * ratio
                                                            } else if y > bottom - px(EDGE) {
                                                                let ratio = ((y - (bottom - px(EDGE))) / px(EDGE)).clamp(0.2, 1.5);
                                                                14.0 * ratio
                                                            } else {
                                                                0.0
                                                            };
                                                            this.rule_drag_scroll_speed = speed;
                                                            if speed != 0.0 {
                                                                this.step_rule_drag_scroll(cx);
                                                                this.ensure_rule_drag_scroll_loop(cx);
                                                            }
                                                        },
                                                    ))
                                                    .child(
                                                        list(self.rule_list_state.clone(), move |pos, _, _| {
                                                            let Some(&orig_idx) = idx_rc.get(pos) else {
                                                                return div().into_any_element();
                                                            };
                                                            let Some(r) = rules_rc.get(orig_idx) else {
                                                                return div().into_any_element();
                                                            };
                                                            let p_c = p_r.clone();
                                                            let is_editing = editing_id_snap.as_deref() == Some(r.id.as_str());
                                                            let is_closing_edit = !is_editing
                                                                && closing_id_snap.as_deref() == Some(r.id.as_str());

                                                            if is_closing_edit {
                                                                let t = closing_t_snap.clamp(0.0, 1.0);
                                                                let em_row = emoji_list.clone();
                                                                return div()
                                                                    .id(("re-row-close", orig_idx))
                                                                    .w_full()
                                                                    .pb(px(5.0))
                                                                    .child(
                                                                        div()
                                                                            .w_full()
                                                                            .h(px(36.0 + 74.0 * t))
                                                                            .overflow_hidden()
                                                                            .px(px(10.0))
                                                                            .py(px(6.0 + 4.0 * t))
                                                                            .rounded(px(8.0))
                                                                            .border_1()
                                                                            .border_color(crate::theme::mix_hsla(
                                                                                p_c.primary,
                                                                                0.65 * t,
                                                                                p_c.border,
                                                                            ))
                                                                            .bg(crate::theme::mix_hsla(
                                                                                p_c.primary,
                                                                                0.06 * t,
                                                                                p_c.background,
                                                                            ))
                                                                            .flex()
                                                                            .items_center()
                                                                            .justify_between()
                                                                            .gap(px(6.0))
                                                                            .opacity(0.65 + 0.35 * (1.0 - t))
                                                                            .child(
                                                                                div()
                                                                                    .flex_1()
                                                                                    .min_w(px(0.0))
                                                                                    .flex()
                                                                                    .items_center()
                                                                                    .gap(px(6.0))
                                                                                    .child(
                                                                                        div()
                                                                                            .flex_shrink_0()
                                                                                            .px(px(5.0))
                                                                                            .py(px(1.0))
                                                                                            .rounded(px(4.0))
                                                                                            .bg(p_c.muted)
                                                                                            .text_size(px(10.0))
                                                                                            .font_family("Consolas")
                                                                                            .text_color(p_c.foreground)
                                                                                            .child(r.rule_type.clone()),
                                                                                    )
                                                                                    .child(
                                                                                        div()
                                                                                            .flex_1()
                                                                                            .min_w(px(0.0))
                                                                                            .text_xs()
                                                                                            .font_family("Consolas")
                                                                                            .text_color(p_c.foreground)
                                                                                            .overflow_hidden()
                                                                                            .whitespace_nowrap()
                                                                                            .child(if r.payload.is_empty() {
                                                                                                "—".to_string()
                                                                                            } else {
                                                                                                r.payload.clone()
                                                                                            }),
                                                                                    )
                                                                                    .child(
                                                                                        div()
                                                                                            .flex_shrink_0()
                                                                                            .px(px(5.0))
                                                                                            .py(px(1.0))
                                                                                            .rounded(px(4.0))
                                                                                            .bg(p_c.primary.opacity(0.14))
                                                                                            .text_size(px(10.5))
                                                                                            .text_color(p_c.primary)
                                                                                            .child(render_emoji_text(&r.proxy, &em_row, 11.5)),
                                                                                    ),
                                                                            ),
                                                                    )
                                                                    .into_any_element();
                                                            }

                                                            if is_editing {
                                                                // Inline Row Editor (matches original RuleEditRow.tsx) with smooth open reveal
                                                                let edit_id = r.id.clone();
                                                                let edit_type_cur = edit_type_snap.clone();
                                                                let edit_proxy_cur = edit_proxy_snap.clone();
                                                                let is_match = edit_type_cur.eq_ignore_ascii_case("MATCH");
                                                                let show_nr = supports_no_resolve(&edit_type_cur);
                                                                let show_src = supports_src(&edit_type_cur);
                                                                let view_t = page_entity.clone();
                                                                let view_p = page_entity.clone();
                                                                let view_nr = page_entity.clone();
                                                                let view_sr = page_entity.clone();
                                                                let view_cancel = page_entity.clone();
                                                                let view_save = page_entity.clone();
                                                                let targets_ed = targets_rc.clone();
                                                                let edit_type_menu = edit_type_cur.clone();
                                                                let edit_proxy_menu = edit_proxy_cur.clone();
                                                                let emoji_ed_btn = emoji_list.clone();
                                                                let emoji_ed_menu = emoji_list.clone();
                                                                let p_save = p_c.clone();
                                                                let p_can = p_c.clone();
                                                                let open_t = edit_open_t_snap.clamp(0.0, 1.0);

                                                                return div()
                                                                    .id(("re-row-edit", orig_idx))
                                                                    .w_full()
                                                                    .pb(px(6.0))
                                                                    .child(
                                                                        div()
                                                                            .w_full()
                                                                            .when(open_t < 0.995, |el| {
                                                                                el.max_h(px(36.0 + 118.0 * open_t))
                                                                                    .overflow_hidden()
                                                                                    .opacity(0.35 + 0.65 * open_t)
                                                                            })
                                                                            .p(px(10.0))
                                                                            .rounded(px(8.0))
                                                                            .border_2()
                                                                            .border_color(p_c.primary.opacity(0.65))
                                                                            .bg(p_c.primary.opacity(0.06))
                                                                            .flex()
                                                                            .flex_col()
                                                                            .gap(px(8.0))
                                                                            // Row 1: Type + Payload + Proxy Target
                                                                            .child(
                                                                                div()
                                                                                    .flex()
                                                                                    .flex_wrap()
                                                                                    .items_center()
                                                                                    .gap(px(6.0))
                                                                                    .child(
                                                                                        Button::new(("re-ed-type", orig_idx))
                                                                                            .w(px(142.0))
                                                                                            .flex_shrink_0()
                                                                                            .h(px(30.0))
                                                                                            .px(px(8.0))
                                                                                            .text_xs()
                                                                                            .font_family("Consolas")
                                                                                            .outline()
                                                                                            .dropdown_caret(true)
                                                                                            .label(edit_type_cur.clone())
                                                                                            .dropdown_menu(move |mut menu, _, _| {
                                                                                                menu = menu
                                                                                                    .min_w(px(200.0))
                                                                                                    .max_h(px(240.0))
                                                                                                    .scrollable(true);
                                                                                                for d in RULE_DEFINITIONS.iter() {
                                                                                                    let v = view_t.clone();
                                                                                                    let name = d.name;
                                                                                                    menu = menu.item(
                                                                                                        PopupMenuItem::new(name)
                                                                                                            .checked(edit_type_menu.eq_ignore_ascii_case(name))
                                                                                                            .on_click(move |_, _, cx| {
                                                                                                                v.update(cx, |this, cx| {
                                                                                                                    this.edit_rule_type = name.to_string();
                                                                                                                    if !supports_no_resolve(name) {
                                                                                                                        this.edit_rule_no_resolve = false;
                                                                                                                    }
                                                                                                                    if !supports_src(name) {
                                                                                                                        this.edit_rule_src = false;
                                                                                                                    }
                                                                                                                    this.splice_rule_row(pos);
                                                                                                                    cx.notify();
                                                                                                                });
                                                                                                            }),
                                                                                                    );
                                                                                                }
                                                                                                menu
                                                                                            }),
                                                                                    )
                                                                                    .when(!is_match, |row| {
                                                                                        row.child(
                                                                                            div()
                                                                                                .flex_1()
                                                                                                .min_w(px(130.0))
                                                                                                .child(
                                                                                                    Input::new(&edit_payload_input)
                                                                                                        .text_xs()
                                                                                                        .py(px(3.0))
                                                                                                        .min_h(px(30.0)),
                                                                                                ),
                                                                                        )
                                                                                    })
                                                                                    .child(
                                                                                        Button::new(("re-ed-target", orig_idx))
                                                                                            .w(px(154.0))
                                                                                            .flex_shrink_0()
                                                                                            .h(px(30.0))
                                                                                            .px(px(8.0))
                                                                                            .text_xs()
                                                                                            .outline()
                                                                                            .dropdown_caret(true)
                                                                                            .child(
                                                                                                div()
                                                                                                    .flex_1()
                                                                                                    .min_w(px(0.0))
                                                                                                    .overflow_hidden()
                                                                                                    .child(render_emoji_text(&edit_proxy_cur, &emoji_ed_btn, 12.5)),
                                                                                            )
                                                                                            .dropdown_menu(move |mut menu, _, _| {
                                                                                                menu = menu
                                                                                                    .min_w(px(210.0))
                                                                                                    .max_h(px(240.0))
                                                                                                    .scrollable(true);
                                                                                                for t in targets_ed.iter() {
                                                                                                    let v = view_p.clone();
                                                                                                    let t_val = t.clone();
                                                                                                    let t_disp = t.clone();
                                                                                                    let em = emoji_ed_menu.clone();
                                                                                                    menu = menu.item(
                                                                                                        PopupMenuItem::element(move |_, _| {
                                                                                                            div()
                                                                                                                .flex()
                                                                                                                .items_center()
                                                                                                                .min_w(px(0.0))
                                                                                                                .text_xs()
                                                                                                                .child(render_emoji_text(&t_disp, &em, 13.0))
                                                                                                        })
                                                                                                        .checked(t_val == edit_proxy_menu)
                                                                                                        .on_click(move |_, _, cx| {
                                                                                                            let chosen = t_val.clone();
                                                                                                            v.update(cx, |this, cx| {
                                                                                                                this.edit_rule_proxy = chosen;
                                                                                                                cx.notify();
                                                                                                            });
                                                                                                        }),
                                                                                                    );
                                                                                                }
                                                                                                menu
                                                                                            }),
                                                                                    ),
                                                                            )
                                                                            // Row 2: Params switches + Cancel / Save
                                                                            .child(
                                                                                div()
                                                                                    .flex()
                                                                                    .flex_wrap()
                                                                                    .items_center()
                                                                                    .justify_between()
                                                                                    .gap(px(8.0))
                                                                                    .pt(px(6.0))
                                                                                    .border_t_1()
                                                                                    .border_color(p_c.border.opacity(0.45))
                                                                                    .child(
                                                                                        div()
                                                                                            .flex()
                                                                                            .flex_wrap()
                                                                                            .items_center()
                                                                                            .gap(px(6.0))
                                                                                            .when(show_nr, |bar| {
                                                                                                bar.child(
                                                                                                    div()
                                                                                                        .id(("re-ed-nr", orig_idx))
                                                                                                        .px(px(8.0))
                                                                                                        .py(px(3.0))
                                                                                                        .rounded(px(5.0))
                                                                                                        .bg(if edit_nr_snap { p_c.primary.opacity(0.16) } else { p_c.card })
                                                                                                        .border_1()
                                                                                                        .border_color(if edit_nr_snap { p_c.primary } else { p_c.border })
                                                                                                        .text_size(px(10.5))
                                                                                                        .text_color(if edit_nr_snap { p_c.primary } else { p_c.muted_foreground })
                                                                                                        .cursor_pointer()
                                                                                                        .on_click(move |_, _, cx| {
                                                                                                            view_nr.update(cx, |this, cx| {
                                                                                                                this.edit_rule_no_resolve = !this.edit_rule_no_resolve;
                                                                                                                cx.notify();
                                                                                                            });
                                                                                                        })
                                                                                                        .child(no_resolve_lbl.clone()),
                                                                                                )
                                                                                            })
                                                                                            .when(show_src, |bar| {
                                                                                                bar.child(
                                                                                                    div()
                                                                                                        .id(("re-ed-src", orig_idx))
                                                                                                        .px(px(8.0))
                                                                                                        .py(px(3.0))
                                                                                                        .rounded(px(5.0))
                                                                                                        .bg(if edit_src_snap { p_c.primary.opacity(0.16) } else { p_c.card })
                                                                                                        .border_1()
                                                                                                        .border_color(if edit_src_snap { p_c.primary } else { p_c.border })
                                                                                                        .text_size(px(10.5))
                                                                                                        .text_color(if edit_src_snap { p_c.primary } else { p_c.muted_foreground })
                                                                                                        .cursor_pointer()
                                                                                                        .on_click(move |_, _, cx| {
                                                                                                            view_sr.update(cx, |this, cx| {
                                                                                                                this.edit_rule_src = !this.edit_rule_src;
                                                                                                                cx.notify();
                                                                                                            });
                                                                                                        })
                                                                                                        .child(src_lbl.clone()),
                                                                                                )
                                                                                            }),
                                                                                    )
                                                                                    .child(
                                                                                        div()
                                                                                            .flex()
                                                                                            .items_center()
                                                                                            .gap(px(6.0))
                                                                                            .child(
                                                                                                div()
                                                                                                    .id(("re-ed-cancel", orig_idx))
                                                                                                    .px(px(10.0))
                                                                                                    .py(px(4.0))
                                                                                                    .rounded(px(6.0))
                                                                                                    .bg(p_can.muted)
                                                                                                    .text_xs()
                                                                                                    .text_color(p_can.foreground)
                                                                                                    .cursor_pointer()
                                                                                                    .on_click(move |_, window, cx| {
                                                                                                        view_cancel.update(cx, |this, cx| {
                                                                                                            this.cancel_inline_rule_edit(pos, window, cx);
                                                                                                        });
                                                                                                    })
                                                                                                    .child(cancel_lbl.clone()),
                                                                                            )
                                                                                            .child(
                                                                                                div()
                                                                                                    .id(("re-ed-save", orig_idx))
                                                                                                    .px(px(12.0))
                                                                                                    .py(px(4.0))
                                                                                                    .rounded(px(6.0))
                                                                                                    .bg(p_save.primary)
                                                                                                    .text_xs()
                                                                                                    .font_medium()
                                                                                                    .text_color(p_save.primary_foreground)
                                                                                                    .cursor_pointer()
                                                                                                    .on_click(move |_, window, cx| {
                                                                                                        let id_c = edit_id.clone();
                                                                                                        view_save.update(cx, |this, cx| {
                                                                                                            this.apply_inline_rule_edit(&id_c, window, cx);
                                                                                                        });
                                                                                                    })
                                                                                                    .child(save_lbl.clone()),
                                                                                            ),
                                                                                    ),
                                                                            ),
                                                                    )
                                                                    .into_any_element();
                                                            }

                                                            // Normal Rule Row (click to inline-edit, drag to reorder with clean rounded drop target)
                                                            let prev_orig_idx = pos.checked_sub(1).and_then(|i| idx_rc.get(i).copied());
                                                            let next_orig_idx = idx_rc.get(pos + 1).copied();
                                                            let st_up = st_list.clone();
                                                            let st_dn = st_list.clone();
                                                            let st_del = st_list.clone();
                                                            let st_en = st_list.clone();
                                                            let st_drop = st_list.clone();
                                                            let page_ed = page_weak.clone();
                                                            let page_del = page_weak.clone();
                                                            let page_drop = page_weak.clone();
                                                            let rule_id_ed = r.id.clone();
                                                            let rule_id_del = r.id.clone();
                                                            let is_del = r.is_deleted;
                                                            let is_cust = r.is_custom;
                                                            let is_enabled = r.enabled;
                                                            let is_drag_source = drag_source_snap == Some(orig_idx);
                                                            let extra_params = r.additional_params.clone();
                                                            let val_err = r.validation_error.as_deref().map(|e| {
                                                                crate::error_i18n::localize_error_message(e, &i18n_snap)
                                                            });
                                                            let inv_tip_c = invalid_tip.clone();
                                                            let full_rule_str = convert_visual_rule_to_string(r);
                                                            let drag_label = SharedString::from(full_rule_str.clone());
                                                            let payload_long = r.payload.len() > 26;
                                                            let payload_tip = SharedString::from(r.payload.clone());
                                                            let drop_border = p_c.primary;
                                                            let drop_bg = crate::theme::mix_hsla(p_c.primary, 0.16, p_c.card);
                                                            let row_hover_border = p_c.primary.opacity(0.45);
                                                            let row_hover_bg = crate::theme::mix_hsla(p_c.muted, 0.35, p_c.background);

                                                            div()
                                                                .id(("re-row", orig_idx))
                                                                .w_full()
                                                                .pb(px(5.0))
                                                                .child(
                                                                    div()
                                                                        .id(("re-card", orig_idx))
                                                                        .w_full()
                                                                        .min_h(px(36.0))
                                                                        .px(px(8.0))
                                                                        .py(px(5.0))
                                                                        .rounded(px(8.0))
                                                                        .bg(if is_del {
                                                                            p_c.destructive.opacity(0.06)
                                                                        } else if is_cust && val_err.is_none() && is_enabled {
                                                                            p_c.success.opacity(0.07)
                                                                        } else {
                                                                            p_c.background
                                                                        })
                                                                        .border_1()
                                                                        .border_color(if is_del {
                                                                            p_c.destructive.opacity(0.3)
                                                                        } else if is_cust && val_err.is_none() && is_enabled {
                                                                            p_c.success.opacity(0.3)
                                                                        } else {
                                                                            p_c.border
                                                                        })
                                                                        .when(is_drag_source, |el| el.opacity(0.35))
                                                                        .when(!is_del, |el| {
                                                                            el.cursor_pointer()
                                                                                .hover(move |st| {
                                                                                    st.border_color(row_hover_border).bg(row_hover_bg)
                                                                                })
                                                                                .on_click(move |_, window, cx| {
                                                                                    let _ = page_ed.update(cx, |page, cx| {
                                                                                        page.begin_inline_rule_edit(&rule_id_ed, pos, window, cx);
                                                                                    });
                                                                                })
                                                                                .on_drag(
                                                                                    DraggedRule {
                                                                                        index: orig_idx,
                                                                                        label: drag_label,
                                                                                    },
                                                                                    |drag, _, _, cx| {
                                                                                        cx.new(|_| DraggedRulePreview(drag.label.clone()))
                                                                                    },
                                                                                )
                                                                        })
                                                                        .drag_over::<DraggedRule>(move |style, _, _, _| {
                                                                            style.border_color(drop_border).bg(drop_bg)
                                                                        })
                                                                        .on_drop::<DraggedRule>(move |drag, _, cx| {
                                                                            let _ = page_drop.update(cx, |page, _| {
                                                                                page.rule_drag_source_idx = None;
                                                                                page.rule_drag_scroll_speed = 0.0;
                                                                            });
                                                                            let from = drag.index;
                                                                            let to = orig_idx;
                                                                            let insert_idx = if from < to { to.saturating_sub(1) } else { to };
                                                                            if from == insert_idx {
                                                                                return;
                                                                            }
                                                                            st_drop.update(cx, |s, cx| {
                                                                                let len = s.visual_rules.len();
                                                                                if from < len && insert_idx < len {
                                                                                    let mut moved = s.visual_rules.remove(from);
                                                                                    moved.is_moved = true;
                                                                                    if moved.source_rule.is_none() {
                                                                                        let match_idx = s
                                                                                            .visual_rules
                                                                                            .iter()
                                                                                            .rposition(|r| r.rule_type.eq_ignore_ascii_case("MATCH"))
                                                                                            .unwrap_or(s.visual_rules.len());
                                                                                        if insert_idx >= match_idx {
                                                                                            moved.position = Some("bottom".to_string());
                                                                                        } else {
                                                                                            moved.position = Some("top".to_string());
                                                                                        }
                                                                                    }
                                                                                    s.visual_rules.insert(insert_idx, moved);
                                                                                    s.sync_rule_editor_dirty();
                                                                                    cx.notify();
                                                                                }
                                                                            });
                                                                        })
                                                                        .flex()
                                                                        .items_center()
                                                                        .justify_between()
                                                                        .gap(px(6.0))
                                                                        .child(
                                                                            div()
                                                                                .flex_1()
                                                                                .min_w(px(0.0))
                                                                                .when((!is_enabled || val_err.is_some()) && !is_del, |el| el.opacity(0.55))
                                                                                .flex()
                                                                                .items_center()
                                                                                .gap(px(5.0))
                                                                                .child(
                                                                                    div()
                                                                                        .flex_shrink_0()
                                                                                        .cursor_grab()
                                                                                        .text_size(px(11.0))
                                                                                        .text_color(p_c.muted_foreground.opacity(0.55))
                                                                                        .child("⋮⋮"),
                                                                                )
                                                                                .child(
                                                                                    div()
                                                                                        .flex_shrink_0()
                                                                                        .px(px(5.0))
                                                                                        .py(px(1.0))
                                                                                        .rounded(px(4.0))
                                                                                        .bg(if is_cust && val_err.is_none() && is_enabled {
                                                                                            p_c.success.opacity(0.16)
                                                                                        } else {
                                                                                            p_c.muted
                                                                                        })
                                                                                        .text_size(px(10.0))
                                                                                        .font_family("Consolas")
                                                                                        .text_color(if is_cust && val_err.is_none() && is_enabled {
                                                                                            p_c.success
                                                                                        } else {
                                                                                            p_c.foreground
                                                                                        })
                                                                                        .child(r.rule_type.clone()),
                                                                                )
                                                                                .child(
                                                                                    div()
                                                                                        .id(("re-pl", orig_idx))
                                                                                        .flex_1()
                                                                                        .min_w(px(0.0))
                                                                                        .text_xs()
                                                                                        .font_family("Consolas")
                                                                                        .text_color(if is_del {
                                                                                            p_c.muted_foreground.opacity(0.5)
                                                                                        } else {
                                                                                            p_c.foreground
                                                                                        })
                                                                                        .overflow_hidden()
                                                                                        .whitespace_nowrap()
                                                                                        .when(payload_long, |el| el.tooltip(app_tooltip(payload_tip)))
                                                                                        .child(if r.payload.is_empty() {
                                                                                            "—".to_string()
                                                                                        } else {
                                                                                            r.payload.clone()
                                                                                        }),
                                                                                )
                                                                                .when_some(val_err, |row, err_txt| {
                                                                                    let tip = format!("{inv_tip_c} ({err_txt})");
                                                                                    row.child(
                                                                                        div()
                                                                                            .id(("re-err", orig_idx))
                                                                                            .flex_shrink_0()
                                                                                            .px(px(5.0))
                                                                                            .py(px(1.0))
                                                                                            .rounded(px(4.0))
                                                                                            .bg(p_c.destructive.opacity(0.18))
                                                                                            .text_size(px(10.0))
                                                                                            .text_color(p_c.destructive)
                                                                                            .tooltip(app_tooltip(tip))
                                                                                            .child("!"),
                                                                                    )
                                                                                })
                                                                                .children(extra_params.into_iter().filter(|p| !p.is_empty()).map(|param| {
                                                                                    div()
                                                                                        .flex_shrink_0()
                                                                                        .px(px(4.0))
                                                                                        .py(px(1.0))
                                                                                        .rounded(px(4.0))
                                                                                        .bg(p_c.muted.opacity(0.85))
                                                                                        .text_size(px(9.5))
                                                                                        .font_family("Consolas")
                                                                                        .text_color(p_c.muted_foreground)
                                                                                        .child(param)
                                                                                }))
                                                                                .child(
                                                                                    div()
                                                                                        .flex_shrink_0()
                                                                                        .max_w(px(110.0))
                                                                                        .overflow_hidden()
                                                                                        .whitespace_nowrap()
                                                                                        .px(px(5.0))
                                                                                        .py(px(1.0))
                                                                                        .rounded(px(4.0))
                                                                                        .bg(if r.proxy.eq_ignore_ascii_case("DIRECT") {
                                                                                            p_c.muted
                                                                                        } else if r.proxy.eq_ignore_ascii_case("REJECT")
                                                                                            || r.proxy.eq_ignore_ascii_case("REJECT-DROP")
                                                                                        {
                                                                                            p_c.destructive.opacity(0.15)
                                                                                        } else {
                                                                                            p_c.primary.opacity(0.14)
                                                                                        })
                                                                                        .text_size(px(10.5))
                                                                                        .text_color(if r.proxy.eq_ignore_ascii_case("DIRECT") {
                                                                                            p_c.muted_foreground
                                                                                        } else if r.proxy.eq_ignore_ascii_case("REJECT")
                                                                                            || r.proxy.eq_ignore_ascii_case("REJECT-DROP")
                                                                                        {
                                                                                            p_c.destructive
                                                                                        } else {
                                                                                            p_c.primary
                                                                                        })
                                                                                        .child(render_emoji_text(&r.proxy, &emoji_list, 11.5)),
                                                                                ),
                                                                        )
                                                                        .child(
                                                                            div()
                                                                                .flex_shrink_0()
                                                                                .flex()
                                                                                .items_center()
                                                                                .gap(px(2.0))
                                                                                .child({
                                                                                    let p_h = p_c.clone();
                                                                                    div()
                                                                                        .id(("re-tog", orig_idx))
                                                                                        .p(px(4.0))
                                                                                        .rounded(px(4.0))
                                                                                        .cursor_pointer()
                                                                                        .hover(move |st| st.bg(p_h.muted))
                                                                                        .on_click(move |_, _, cx| {
                                                                                            cx.stop_propagation();
                                                                                            st_en.update(cx, |s, cx| {
                                                                                                if let Some(item) = s.visual_rules.get_mut(orig_idx) {
                                                                                                    item.enabled = !item.enabled;
                                                                                                    s.sync_rule_editor_dirty();
                                                                                                    cx.notify();
                                                                                                }
                                                                                            });
                                                                                        })
                                                                                        .child(lucide_icon(
                                                                                            if is_enabled { "eye" } else { "eye-off" },
                                                                                            px(12.0),
                                                                                            if is_enabled { p_c.muted_foreground } else { p_c.warning },
                                                                                        ))
                                                                                })
                                                                                .when_some(prev_orig_idx, |row, target_idx| {
                                                                                    let p_h = p_c.clone();
                                                                                    row.child(
                                                                                        div()
                                                                                            .id(("re-up", orig_idx))
                                                                                            .p(px(4.0))
                                                                                            .rounded(px(4.0))
                                                                                            .cursor_pointer()
                                                                                            .hover(move |st| st.bg(p_h.muted))
                                                                                            .on_click(move |_, _, cx| {
                                                                                                cx.stop_propagation();
                                                                                                st_up.update(cx, |s, cx| {
                                                                                                    if orig_idx < s.visual_rules.len() && target_idx < s.visual_rules.len() {
                                                                                                        s.visual_rules.swap(orig_idx, target_idx);
                                                                                                        s.visual_rules[target_idx].is_moved = true;
                                                                                                        if orig_idx.abs_diff(target_idx) > 1 {
                                                                                                            s.visual_rules[orig_idx].is_moved = true;
                                                                                                        }
                                                                                                        s.sync_rule_editor_dirty();
                                                                                                        cx.notify();
                                                                                                    }
                                                                                                });
                                                                                            })
                                                                                            .child(lucide_icon("arrow-up", px(12.0), p_c.muted_foreground)),
                                                                                    )
                                                                                })
                                                                                .when_some(next_orig_idx, |row, target_idx| {
                                                                                    let p_h = p_c.clone();
                                                                                    row.child(
                                                                                        div()
                                                                                            .id(("re-dn", orig_idx))
                                                                                            .p(px(4.0))
                                                                                            .rounded(px(4.0))
                                                                                            .cursor_pointer()
                                                                                            .hover(move |st| st.bg(p_h.muted))
                                                                                            .on_click(move |_, _, cx| {
                                                                                                cx.stop_propagation();
                                                                                                st_dn.update(cx, |s, cx| {
                                                                                                    if orig_idx < s.visual_rules.len() && target_idx < s.visual_rules.len() {
                                                                                                        s.visual_rules.swap(orig_idx, target_idx);
                                                                                                        s.visual_rules[target_idx].is_moved = true;
                                                                                                        if orig_idx.abs_diff(target_idx) > 1 {
                                                                                                            s.visual_rules[orig_idx].is_moved = true;
                                                                                                        }
                                                                                                        s.sync_rule_editor_dirty();
                                                                                                        cx.notify();
                                                                                                    }
                                                                                                });
                                                                                            })
                                                                                            .child(lucide_icon("arrow-down", px(12.0), p_c.muted_foreground)),
                                                                                    )
                                                                                })
                                                                                .child({
                                                                                    let p_h = p_c.clone();
                                                                                    div()
                                                                                        .id(("re-del", orig_idx))
                                                                                        .p(px(4.0))
                                                                                        .rounded(px(4.0))
                                                                                        .cursor_pointer()
                                                                                        .hover(move |st| st.bg(p_h.muted))
                                                                                        .on_click(move |_, window, cx| {
                                                                                            cx.stop_propagation();
                                                                                            let mut removed_or_deleted = false;
                                                                                            st_del.update(cx, |s, cx| {
                                                                                                if let Some(p_idx) = s.visual_rules.iter().position(|x| x.id == rule_id_del) {
                                                                                                    if s.visual_rules[p_idx].is_custom && s.visual_rules[p_idx].source_rule.is_none() {
                                                                                                        s.visual_rules.remove(p_idx);
                                                                                                        removed_or_deleted = true;
                                                                                                    } else {
                                                                                                        s.visual_rules[p_idx].is_deleted = !s.visual_rules[p_idx].is_deleted;
                                                                                                        removed_or_deleted = s.visual_rules[p_idx].is_deleted;
                                                                                                    }
                                                                                                    s.sync_rule_editor_dirty();
                                                                                                    cx.notify();
                                                                                                }
                                                                                            });
                                                                                            if removed_or_deleted {
                                                                                                let _ = page_del.update(cx, |page, cx| {
                                                                                                    if page.editing_rule_id.as_deref() == Some(rule_id_del.as_str()) {
                                                                                                        page.cancel_inline_rule_edit(pos, window, cx);
                                                                                                    }
                                                                                                });
                                                                                            }
                                                                                        })
                                                                                        .child(lucide_icon(
                                                                                            if is_del { "undo-2" } else { "trash" },
                                                                                            px(12.0),
                                                                                            if is_del { p_c.primary } else { p_c.destructive },
                                                                                        ))
                                                                                }),
                                                                        ),
                                                                )
                                                                .into_any_element()
                                                        })
                                                        .size_full()
                                                        .pr(px(12.0)),
                                                    )
                                                    .vertical_scrollbar(&self.rule_list_state)
                                            }),
                                    )
                            }),
                    )
                    // Footer (wraps cleanly on narrow screens)
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .pt(px(8.0))
                            .border_t_1()
                            .border_color(p.border)
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(p.muted_foreground)
                                    .child(format!(
                                        "{} {}",
                                        rules.iter().filter(|r| !r.is_deleted).count(),
                                        cx.t("common", "rules").to_lowercase()
                                    )),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(8.0))
                                    .when(discard_confirm, |bar| {
                                        bar.child(
                                            div()
                                                .text_xs()
                                                .font_medium()
                                                .text_color(p.warning)
                                                .child(cx.t("profiles", "discardUnsavedChanges")),
                                        )
                                        .child(
                                            div()
                                                .id("re-keep-editing")
                                                .px(px(12.0))
                                                .py(px(7.0))
                                                .rounded(px(8.0))
                                                .bg(p.muted)
                                                .text_xs()
                                                .text_color(p.foreground)
                                                .cursor_pointer()
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.rule_discard_confirm = false;
                                                    cx.notify();
                                                }))
                                                .child(cx.t("profiles", "keepEditing")),
                                        )
                                        .child(
                                            div()
                                                .id("re-confirm-discard")
                                                .px(px(12.0))
                                                .py(px(7.0))
                                                .rounded(px(8.0))
                                                .bg(p.destructive)
                                                .text_xs()
                                                .font_medium()
                                                .text_color(p.destructive_foreground)
                                                .cursor_pointer()
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.rule_discard_confirm = false;
                                                    this.state.update(cx, |s, cx| {
                                                        s.close_active_modal(cx);
                                                    });
                                                }))
                                                .child(cx.t("profiles", "discard")),
                                        )
                                    })
                                    .when(!discard_confirm, |bar| {
                                        bar.child(
                                            div()
                                                .id("re-cancel")
                                                .px(px(14.0))
                                                .py(px(7.0))
                                                .rounded(px(8.0))
                                                .bg(p.muted)
                                                .text_xs()
                                                .text_color(p.foreground)
                                                .cursor_pointer()
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    if this.is_rule_editor_dirty(cx) {
                                                        this.rule_discard_confirm = true;
                                                        cx.notify();
                                                    } else {
                                                        this.state.update(cx, |s, cx| {
                                                            s.close_active_modal(cx);
                                                        });
                                                    }
                                                }))
                                                .child(cx.t("profiles", "cancel")),
                                        )
                                    })
                                    .child(
                                        div()
                                            .id("re-save")
                                            .px(px(16.0))
                                            .py(px(7.0))
                                            .rounded(px(8.0))
                                            .bg(p.primary)
                                            .text_xs()
                                            .font_medium()
                                            .text_color(p.primary_foreground)
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.rule_discard_confirm = false;
                                                let has_error_or_quarantine = {
                                                    let s = this.state.read(cx);
                                                    s.rule_editor_error.is_some()
                                                        || s.visual_rules.iter().any(|r| r.validation_error.is_some())
                                                };
                                                if !this.is_rule_editor_dirty(cx) && !has_error_or_quarantine {
                                                    st_save.update(cx, |s, cx| s.close_active_modal(cx));
                                                    return;
                                                }
                                                if this.rule_yaml_mode {
                                                    let yaml = this.rule_yaml_input.read(cx).value().to_string();
                                                    if yaml == this.rule_yaml_snapshot {
                                                        st_save.update(cx, |s, cx| s.save_profile_visual_rules(cx));
                                                        return;
                                                    }
                                                    let base = this.state.read(cx).visual_base_rules.clone();
                                                    match parse_yaml_to_visual_rules(&yaml, &base) {
                                                        Ok(parsed) => {
                                                            st_save.update(cx, |s, cx| {
                                                                s.visual_rules = parsed;
                                                                s.save_profile_visual_rules(cx);
                                                            });
                                                        }
                                                        Err(e) => {
                                                            st_save.update(cx, |s, cx| {
                                                                s.push_toast(e, ToastKind::Error, cx);
                                                            });
                                                        }
                                                    }
                                                } else {
                                                    st_save.update(cx, |s, cx| s.save_profile_visual_rules(cx));
                                                }
                                            }))
                                            .child(cx.t("profiles", "saveAndApply")),
                                    ),
                            ),
                    ),
            )
    }

    fn splice_rule_row(&mut self, pos: usize) {
        if pos < self.rule_list_state.item_count() {
            self.rule_list_state.splice(pos..pos + 1, 1);
        }
    }

    fn step_rule_drag_scroll(&mut self, cx: &mut Context<Self>) -> bool {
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

    fn ensure_rule_drag_scroll_loop(&mut self, cx: &mut Context<Self>) {
        if self.rule_drag_scroll_running {
            return;
        }
        self.rule_drag_scroll_running = true;
        cx.spawn(async move |this, cx| {
            loop {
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
            }
        })
        .detach();
    }

    fn insert_new_visual_rule(&mut self, position: &str, window: &mut Window, cx: &mut Context<Self>) {
        let def = RULE_DEFINITIONS[self.rule_type_idx % RULE_DEFINITIONS.len()];
        let payload = if def.name == "MATCH" {
            String::new()
        } else {
            self.rule_payload_input.read(cx).value().trim().to_string()
        };
        if let Err(err) = validate_rule_payload(def.name, &payload) {
            self.state.update(cx, |s, cx| s.push_toast(err, ToastKind::Error, cx));
            return;
        }
        let targets = self.state.read(cx).rule_editor_targets.clone();
        let proxy = targets
            .get(self.rule_target_idx % targets.len().max(1))
            .cloned()
            .unwrap_or_else(|| "DIRECT".to_string());
        if let Err(err) = validate_rule_proxy(&proxy) {
            self.state.update(cx, |s, cx| s.push_toast(err, ToastKind::Error, cx));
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
            if position == "top" {
                s.visual_rules.insert(0, item);
            } else {
                let match_idx = s
                    .visual_rules
                    .iter()
                    .rposition(|r| r.rule_type.eq_ignore_ascii_case("MATCH"))
                    .unwrap_or(s.visual_rules.len());
                s.visual_rules.insert(match_idx, item);
            }
            s.sync_rule_editor_dirty();
            cx.notify();
        });
        self.rule_payload_input.update(cx, |inp, cx| inp.set_value("", window, cx));
    }

    fn is_rule_editor_dirty(&self, cx: &App) -> bool {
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
                    self.edit_rule_payload_input.read(cx).value().trim().to_string()
                };
                let orig_no_resolve = r
                    .additional_params
                    .iter()
                    .any(|p| p.eq_ignore_ascii_case("no-resolve"))
                    && supports_no_resolve(&r.rule_type);
                let orig_src = r
                    .additional_params
                    .iter()
                    .any(|p| p.eq_ignore_ascii_case("src"))
                    && supports_src(&r.rule_type);
                let cur_no_resolve =
                    self.edit_rule_no_resolve && supports_no_resolve(&self.edit_rule_type);
                let cur_src = self.edit_rule_src && supports_src(&self.edit_rule_type);
                if !r.rule_type.eq_ignore_ascii_case(self.edit_rule_type.trim())
                    || r.payload.trim() != cur_payload
                    || r.proxy.trim() != self.edit_rule_proxy.trim()
                    || orig_no_resolve != cur_no_resolve
                    || orig_src != cur_src
                {
                    return true;
                }
            }
        }
        false
    }

    fn find_filtered_rule_pos(&self, rule_id: &str, cx: &App) -> Option<usize> {
        let search_q = self.rule_search_input.read(cx).value().trim().to_ascii_lowercase();
        self.state
            .read(cx)
            .visual_rules
            .iter()
            .filter(|item| {
                search_q.is_empty()
                    || convert_visual_rule_to_string(item)
                        .to_ascii_lowercase()
                        .contains(&search_q)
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

    fn begin_inline_rule_edit(
        &mut self,
        rule_id: &str,
        list_pos: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
        let prev_id = self
            .editing_rule_id
            .clone()
            .filter(|id| id.as_str() != rule_id);
        // Preserve existing rule proxy target even if it comes from a proxy-provider or external group
        self.state.update(cx, |s, _| {
            if !r.proxy.trim().is_empty() && !s.rule_editor_targets.iter().any(|t| t == &r.proxy) {
                s.rule_editor_targets.push(r.proxy.clone());
            }
        });
        self.edit_rule_type = r.rule_type.clone();
        self.edit_rule_proxy = r.proxy.clone();
        self.edit_rule_no_resolve = r.additional_params.iter().any(|p| p.eq_ignore_ascii_case("no-resolve"));
        self.edit_rule_src = r.additional_params.iter().any(|p| p.eq_ignore_ascii_case("src"));
        let is_match = r.rule_type.eq_ignore_ascii_case("MATCH");
        self.edit_rule_payload_input.update(cx, |inp, cx| inp.set_value(r.payload, window, cx));
        let opened_id = r.id.clone();
        self.editing_rule_id = Some(opened_id.clone());
        self.animate_inline_rule_transition(Some(opened_id), prev_id, cx);
        self.rule_list_state.scroll_to_reveal_item(list_pos);
        if !is_match {
            let handle = self.edit_rule_payload_input.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
        }
    }

    fn cancel_inline_rule_edit(&mut self, list_pos: usize, window: &mut Window, cx: &mut Context<Self>) {
        let closing_id = self.editing_rule_id.take();
        self.edit_rule_no_resolve = false;
        self.edit_rule_src = false;
        self.edit_rule_payload_input.update(cx, |inp, cx| inp.set_value("", window, cx));
        if closing_id.is_some() {
            self.animate_inline_rule_transition(None, closing_id, cx);
        } else {
            self.splice_rule_row(list_pos);
            cx.notify();
        }
    }

    fn apply_inline_rule_edit(&mut self, rule_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let rule_type_name = self.edit_rule_type.trim().to_string();
        let is_known_type = RULE_DEFINITIONS
            .iter()
            .any(|d| d.name.eq_ignore_ascii_case(&rule_type_name));
        let is_match = rule_type_name.eq_ignore_ascii_case("MATCH");
        let payload = if is_match {
            String::new()
        } else {
            self.edit_rule_payload_input.read(cx).value().trim().to_string()
        };
        if is_known_type {
            if let Err(err) = validate_rule_payload(&rule_type_name, &payload) {
                self.state.update(cx, |s, cx| s.push_toast(err, ToastKind::Error, cx));
                return;
            }
        }
        let proxy = self.edit_rule_proxy.trim().to_string();
        if let Err(err) = validate_rule_proxy(&proxy) {
            self.state.update(cx, |s, cx| s.push_toast(err, ToastKind::Error, cx));
            return;
        }
        let mut additional_params = Vec::new();
        if self.edit_rule_no_resolve && supports_no_resolve(&rule_type_name) {
            additional_params.push("no-resolve".to_string());
        }
        if self.edit_rule_src && supports_src(&rule_type_name) {
            additional_params.push("src".to_string());
        }

        self.state.update(cx, |s, cx| {
            if let Some(item) = s.visual_rules.iter_mut().find(|r| r.id == rule_id) {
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
                let new_no_resolve = self.edit_rule_no_resolve && supports_no_resolve(&rule_type_name);
                let new_src = self.edit_rule_src && supports_src(&rule_type_name);
                let changed = !item.rule_type.eq_ignore_ascii_case(&rule_type_name)
                    || item.payload.trim() != payload
                    || item.proxy.trim() != proxy
                    || orig_no_resolve != new_no_resolve
                    || orig_src != new_src
                    || item.is_deleted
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
        self.edit_rule_payload_input.update(cx, |inp, cx| inp.set_value("", window, cx));
        self.animate_inline_rule_transition(None, closing_id.or_else(|| Some(rule_id.to_string())), cx);
    }

    fn render_config_diff_dialog(&mut self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let (raw, rendered) = {
            let s = self.state.read(cx);
            (
                s.profiles_ui.diff_raw.clone(),
                s.profiles_ui.diff_rendered.clone(),
            )
        };
        let fp = diff_fingerprint(&raw, &rendered);
        if self.config_diff_key != fp {
            let (unified, paired) = super::compute_normalized_diff(&raw, &rendered);
            self.config_diff_key = fp;
            self.config_diff_lines = Rc::new(unified);
            self.config_diff_paired = Rc::new(paired);
        }
        let side_by_side = self.config_diff_side_by_side;
        let cached = self.config_diff_lines.clone();
        let cached_paired = self.config_diff_paired.clone();
        let count = cached.len();
        let p_d = p.clone();
        let st_close = self.state.clone();
        let st_copy = self.state.clone();
        let st_line_copy = self.state.clone();
        let copied_msg = cx.t("connections", "copied");
        let rendered_copy = rendered.clone();

        modal_backdrop("diff-backdrop", self.state.read(cx).closing_dialog,
                div()
                    .w((window.viewport_size().width * 0.96).min(px(1152.0)))
                    .max_w_full()
                    .h(window.viewport_size().height * 0.92)
                    .max_h_full()
                    .overflow_hidden()
                    .p(px(if window.viewport_size().width < px(640.) { 16. } else { 20. }))
                    .rounded(px(12.0))
                    .bg(p.card)
                    .border_1()
                    .border_color(p.border)
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(p.foreground)
                                    .child(cx.t("networksettings", "configPreviewDiff")),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .id("diff-copy")
                                            .px(px(10.0))
                                            .py(px(5.0))
                                            .rounded(px(7.0))
                                            .bg(p.muted)
                                            .text_xs()
                                            .text_color(p.foreground)
                                            .cursor_pointer()
                                            .on_click(move |_, _, cx| {
                                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                                    rendered_copy.clone(),
                                                ));
                                                let copied = cx.t("connections", "copied");
                                                st_copy.update(cx, |s, cx| {
                                                    s.push_toast(copied, ToastKind::Info, cx);
                                                });
                                            })
                                            .child(cx.t("connections", "copy")),
                                    )
                                    .child(
                                        div()
                                            .id("diff-sbs")
                                            .px(px(10.0))
                                            .py(px(5.0))
                                            .rounded(px(7.0))
                                            .bg(if side_by_side { p.primary.opacity(0.15) } else { p.muted })
                                            .text_xs()
                                            .text_color(if side_by_side { p.primary } else { p.foreground })
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.config_diff_side_by_side = !this.config_diff_side_by_side;
                                                cx.notify();
                                            }))
                                            .child(cx.t("profiles", "sideBySide")),
                                    )
                                    .child(
                                        div()
                                            .id("diff-close-x")
                                            .flex_shrink_0()
                                            .p(px(6.0))
                                            .rounded(px(6.0))
                                            .cursor_pointer()
                                            .hover(move |st| st.bg(p.muted))
                                            .on_click(move |_, _, cx| {
                                                st_close.update(cx, |s, cx| {
                                                    s.close_active_modal(cx);
                                                });
                                            })
                                            .child(lucide_icon("x", px(16.0), p.muted_foreground)),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h(px(0.0))
                            .p(px(8.0))
                            .rounded(px(8.0))
                            .bg(p.background)
                            .border_1()
                            .border_color(p.border)
                            .overflow_hidden()
                            .when(!side_by_side, |box_el| {
                                let p_u = p_d.clone();
                                let c_u = cached.clone();
                                let st_cp = st_line_copy.clone();
                                let cp_msg = copied_msg.clone();
                                box_el
                                    .child(
                                        uniform_list("prof-config-diff-list", count, move |range, _, _| {
                                            range
                                                .filter_map(|i| c_u.get(i).map(|row| (i, row)))
                                                .map(|(i, (tag, txt))| {
                                                    let (bg, fg, prefix) = match tag {
                                                        ChangeTag::Insert => {
                                                            (p_u.success.opacity(0.14), p_u.success, "+ ")
                                                        }
                                                        ChangeTag::Delete => (
                                                            p_u.destructive.opacity(0.14),
                                                            p_u.destructive,
                                                            "- ",
                                                        ),
                                                        ChangeTag::Equal => (
                                                            gpui::transparent_black(),
                                                            p_u.muted_foreground,
                                                            "  ",
                                                        ),
                                                    };
                                                    let long = txt.len() > 80;
                                                    let tip = txt.clone();
                                                    let line_cp = txt.clone();
                                                    let st_row = st_cp.clone();
                                                    let msg_row = cp_msg.clone();
                                                    let hover_bg = p_u.muted.opacity(0.45);
                                                    div()
                                                        .id(("cd-dl", i))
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
                                                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(line_cp.to_string()));
                                                            let m = msg_row.clone();
                                                            st_row.update(cx, |s, cx| s.push_toast(m, ToastKind::Info, cx));
                                                        })
                                                        .when(long, |el| el.tooltip(app_tooltip(tip)))
                                                        .child(format!("{}{}", prefix, txt))
                                                })
                                                .collect()
                                        })
                                        .track_scroll(&self.config_diff_scroll)
                                        .size_full()
                                        .pr(px(10.0)),
                                    )
                                    .vertical_scrollbar(&self.config_diff_scroll)
                            })
                            .when(side_by_side, |box_el| {
                                let paired = cached_paired.clone();
                                let p_cnt = paired.len();
                                let st_cp = st_line_copy.clone();
                                let cp_msg = copied_msg.clone();
                                box_el
                                    .child(
                                        uniform_list("prof-config-diff-sbs", p_cnt, move |range, _, _| {
                                            range
                                                .filter_map(|i| paired.get(i).map(|row| (i, row)))
                                                .map(|(i, (left, right))| {
                                                    let cell = |side: &'static str, opt: &super::DiffCell| {
                                                        let (bg, fg, txt, tip) = match opt {
                                                            Some((ChangeTag::Delete, t)) => (p_d.destructive.opacity(0.14), p_d.destructive, format!("- {t}"), Some(t.clone())),
                                                            Some((ChangeTag::Insert, t)) => (p_d.success.opacity(0.14), p_d.success, format!("+ {t}"), Some(t.clone())),
                                                            Some((ChangeTag::Equal, t)) => (gpui::transparent_black(), p_d.muted_foreground, format!("  {t}"), Some(t.clone())),
                                                            None => (p_d.muted.opacity(0.18), p_d.muted_foreground, String::new(), None),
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
                                                                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(raw_t.to_string()));
                                                                    let m = msg_row.clone();
                                                                    st_row.update(cx, |s, cx| s.push_toast(m, ToastKind::Info, cx));
                                                                })
                                                            })
                                                            .when(long, |el| {
                                                                if let Some(t) = tip {
                                                                    el.tooltip(app_tooltip(t))
                                                                } else {
                                                                    el
                                                                }
                                                            })
                                                            .child(txt)
                                                    };
                                                    div()
                                                        .w_full()
                                                        .h(px(20.0))
                                                        .flex()
                                                        .gap(px(4.0))
                                                        .child(cell("cd-sbs-l", left))
                                                        .child(cell("cd-sbs-r", right))
                                                })
                                                .collect()
                                        })
                                        .track_scroll(&self.config_diff_scroll)
                                        .size_full()
                                        .pr(px(10.0)),
                                    )
                                    .vertical_scrollbar(&self.config_diff_scroll)
                            }),
                    ),
            )
    }
}

fn render_delete_dialog(
    state_entity: Entity<AppState>,
    id: String,
    name: String,
    cx: &mut App,
) -> impl IntoElement {
    let p = cx.palette().clone();
    let st_cancel = state_entity.clone();
    let st_confirm = state_entity.clone();

    modal_backdrop("del-prof-backdrop", state_entity.read(cx).closing_dialog,
            div()
                .w(px(448.0))
                .max_w_full()
                .overflow_hidden()
                .p(px(24.0))
                .rounded(px(12.0))
                .bg(p.card)
                .border_1()
                .border_color(p.border)
                .shadow_lg()
                .flex()
                .flex_col()
                .gap(px(16.0))
                .child(
                    div()
                        .text_sm()
                        .font_semibold()
                        .text_color(p.foreground)
                        .child(cx.t("profiles", "deleteProfile")),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(p.muted_foreground)
                        .child(crate::components::flag_text(&format!(
                            "{} ({})",
                            cx.t("profiles", "areYouSureYouWantToDeleteThisProfile"),
                            name
                        ))),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("del-cancel")
                                .px(px(14.0))
                                .py(px(7.0))
                                .rounded(px(8.0))
                                .bg(p.muted)
                                .text_xs()
                                .text_color(p.foreground)
                                .cursor_pointer()
                                .on_click(move |_, _, cx| {
                                    st_cancel.update(cx, |s, cx| {
                                        s.close_active_modal(cx);
                                    });
                                })
                                .child(cx.t("profiles", "cancel")),
                        )
                        .child(
                            div()
                                .id("del-confirm")
                                .px(px(14.0))
                                .py(px(7.0))
                                .rounded(px(8.0))
                                .bg(p.destructive)
                                .text_xs()
                                .font_medium()
                                .text_color(p.destructive_foreground)
                                .cursor_pointer()
                                .on_click(move |_, _, cx| {
                                    st_confirm.update(cx, |s, cx| s.delete_profile(id.clone(), cx));
                                })
                                .child(cx.t("profiles", "delete")),
                        ),
                ),
        )
}
