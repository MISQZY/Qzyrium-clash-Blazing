//! ProfilesPage ported 1-to-1 from `QzyriumVPN/src/renderer/src/pages/ProfilesPage.tsx`
//! including List/Cards views, real Update All, SubscriptionInfo/UsageBar, ProfileInfoDialog (Settings),
//! AddProfileDialog (Remote + Local YAML + Advanced), ProfileFileEditorDialog (with live diff),
//! ProfileEditorDialog (Visual 33-type + YAML non-destructive rule overrides), and DeleteProfileDialog.

mod add_dialog;
mod card;
mod diff_dialog;
mod file_editor;
mod info_dialog;
mod qr_dialog;
mod rule_editor;
mod rule_editor_form;
mod rule_editor_ops;
mod rule_editor_rows;

use crate::components::dialog::{
    dialog_action_btn, dialog_cancel_btn, dialog_card, dialog_close_btn, dialog_footer,
    dialog_header, dialog_title_block, DialogBtnTone,
};
use crate::components::diff_viewer::DiffCache;
use crate::components::toolbar::icon_btn;
use crate::components::{
    app_tooltip, card_frame, content_viewport_size, empty_state, lucide_icon, modal_backdrop,
    page_heading, page_spacing_for, tour_target_probe,
};
use crate::i18n::ActiveI18n;
use crate::state::AppState;
use crate::theme::{mono_font, ActiveQzyriumPalette};
use gpui::{
    div, prelude::FluentBuilder as _, px, App, AppContext, Context, Entity, InteractiveElement,
    IntoElement, ListAlignment, ListState, MouseButton, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Window,
};
use gpui_component::input::{EditorState, InputEvent, InputState};
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::StyledExt;
use qzyrium_core::settings::DEFAULT_SUBSCRIPTION_USER_AGENT;
use serde_json::json;

type RuleFilterCache = (u64, String, std::rc::Rc<Vec<usize>>, usize, usize);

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
            .font_family(mono_font(cx))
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
    file_diff_cache: DiffCache,
    config_diff_cache: DiffCache,
    config_diff_side_by_side: bool,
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
    file_editor_input_sub: Subscription,
    file_editor_loaded_id: Option<String>,
    file_editor_snapshot: String,
    file_editor_dirty_rev: u64,
    file_editor_synced_rev: u64,
    file_editor_discard_confirm: bool,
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
    rule_filter_cache: Option<RuleFilterCache>,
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
    // QR code export dialog state
    qr_as_deeplink: bool,
    qr_cache: Option<(
        (String, String),
        Result<qzyrium_core::qr::QrMatrix, qzyrium_core::qr::QrError>,
    )>,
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
        let file_editor_input_sub =
            cx.subscribe(&file_editor_input, |this, _, event: &InputEvent, _cx| {
                if matches!(event, InputEvent::Change) {
                    this.file_editor_dirty_rev = this.file_editor_dirty_rev.wrapping_add(1);
                }
            });
        let info_name_input = cx.new(|cx| InputState::new(window, cx));
        let info_url_input = cx.new(|cx| InputState::new(window, cx));
        let info_interval_input = cx.new(|cx| InputState::new(window, cx).placeholder("1440"));
        let info_ua_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(DEFAULT_SUBSCRIPTION_USER_AGENT));
        let rule_yaml_input = cx.new(|cx| EditorState::new(window, cx).language("yaml"));
        let rule_payload_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(payload_ph.clone()));
        let edit_rule_payload_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(payload_ph));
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
        let sub_rule_payload_enter = cx.subscribe_in(
            &rule_payload_input,
            window,
            |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. })
                    && this
                        .state
                        .read(cx)
                        .profiles_ui
                        .rule_editor_profile_id
                        .is_some()
                    && !this.rule_yaml_mode
                {
                    this.insert_new_visual_rule("top", window, cx);
                }
            },
        );
        let sub_add_url_enter = cx.subscribe(&add_url_input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. })
                && this.state.read(cx).profiles_ui.add_dialog_open
                && !this.add_mode_local
            {
                this.submit_add_profile(cx);
            }
        });
        let sub_info_name_enter = cx.subscribe_in(
            &info_name_input,
            window,
            |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. })
                    && this.state.read(cx).profiles_ui.info_dialog_id.is_some()
                {
                    this.submit_profile_settings(window, cx);
                }
            },
        );
        let sub_info_interval_change =
            cx.subscribe(&info_interval_input, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            });

        Self {
            state,
            open_menu_id: None,
            open_announce_id: None,
            file_diff_cache: DiffCache::new(),
            config_diff_cache: DiffCache::new(),
            config_diff_side_by_side: false,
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
            file_editor_input_sub,
            file_editor_loaded_id: None,
            file_editor_snapshot: String::new(),
            file_editor_dirty_rev: 0,
            file_editor_synced_rev: 0,
            file_editor_discard_confirm: false,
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
            rule_filter_cache: None,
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
            qr_as_deeplink: false,
            qr_cache: None,
            _subs: vec![
                sub,
                sub_rule_search,
                sub_edit_enter,
                sub_rule_payload_enter,
                sub_add_url_enter,
                sub_info_name_enter,
                sub_info_interval_change,
            ],
        }
    }

    pub(super) fn is_file_editor_dirty(&self, cx: &App) -> bool {
        self.file_editor_input.read(cx).value().as_str() != self.file_editor_snapshot.as_str()
    }

    pub fn handle_escape_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let (rule_open, file_open) = {
            let s = self.state.read(cx);
            (
                s.profiles_ui.rule_editor_profile_id.is_some(),
                s.profiles_ui.editor_dialog_id.is_some(),
            )
        };
        if rule_open {
            if self.editing_rule_id.is_some() {
                self.cancel_inline_rule_edit(0, window, cx);
            } else if self.is_rule_editor_dirty(cx) && !self.rule_discard_confirm {
                self.rule_discard_confirm = true;
                cx.notify();
            } else {
                self.rule_discard_confirm = false;
                self.state.update(cx, |s, cx| s.close_active_modal(cx));
            }
            return true;
        }
        if file_open {
            if self.is_file_editor_dirty(cx) && !self.file_editor_discard_confirm {
                self.file_editor_discard_confirm = true;
                cx.notify();
            } else {
                self.file_editor_discard_confirm = false;
                self.state.update(cx, |s, cx| s.close_active_modal(cx));
            }
            return true;
        }
        if self.open_menu_id.take().is_some() {
            cx.notify();
            return true;
        }
        false
    }
}

impl Render for ProfilesPageView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content_w = content_viewport_size(self.state.read(cx), window).width;
        let compact = content_w < px(640.0);
        let animate = window.is_window_active() && !crate::components::reduced_motion();
        let (padding, gap) = page_spacing_for(content_w);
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
        let qr_id = s.profiles_ui.qr_dialog_id.clone();
        let tour_open = s.tour_open;

        // Apply SmartClipboard prefill into AddProfileDialog; reset all inputs when dialog closes
        if add_open {
            self.add_was_open = true;
            if let Some(ref u) = prefill_url {
                if self.add_prefill_applied != *u {
                    self.add_prefill_applied = u.clone();
                    self.add_mode_local = false;
                    self.add_url_input
                        .update(cx, |inp, cx| inp.set_value(u.clone(), window, cx));
                    if let Some(ref n) = prefill_name {
                        self.add_name_input
                            .update(cx, |inp, cx| inp.set_value(n.clone(), window, cx));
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
            self.add_name_input
                .update(cx, |inp, cx| inp.set_value("", window, cx));
            self.add_url_input
                .update(cx, |inp, cx| inp.set_value("", window, cx));
            self.add_yaml_input
                .update(cx, |inp, cx| inp.set_value("", window, cx));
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
            self.rule_payload_input
                .update(cx, |inp, cx| inp.set_value("", window, cx));
            self.edit_rule_payload_input
                .update(cx, |inp, cx| inp.set_value("", window, cx));
            self.rule_search_input
                .update(cx, |inp, cx| inp.set_value("", window, cx));
            if rule_editor_id.is_none() {
                self.rule_yaml_input = cx.new(|cx| EditorState::new(window, cx).language("yaml"));
            }
        }
        if !cx.has_active_drag()
            && (self.rule_drag_source_idx.is_some() || self.rule_drag_scroll_speed != 0.0)
        {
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
            self.file_editor_discard_confirm = false;
            self.file_editor_dirty_rev = self.file_editor_dirty_rev.wrapping_add(1);
            self.file_editor_synced_rev = self.file_editor_dirty_rev.wrapping_sub(1);
            if editor_id.is_some() {
                let content = self.state.read(cx).profiles_ui.editor_original.clone();
                self.file_editor_input
                    .update(cx, |inp, cx| inp.set_value(content, window, cx));
                self.file_editor_snapshot = self.file_editor_input.read(cx).value().to_string();
            } else {
                // Drop the closed document, including its undo history.
                self.file_editor_input = cx.new(|cx| EditorState::new(window, cx).language("yaml"));
                self.file_editor_input_sub = cx.subscribe(
                    &self.file_editor_input,
                    |this, _, event: &InputEvent, _cx| {
                        if matches!(event, InputEvent::Change) {
                            this.file_editor_dirty_rev = this.file_editor_dirty_rev.wrapping_add(1);
                        }
                    },
                );
                self.file_editor_snapshot.clear();
                self.file_diff_cache.clear();
            }
        }

        if diff_id.is_none() && !self.config_diff_cache.is_empty() {
            self.config_diff_cache.clear();
            self.config_diff_side_by_side = false;
        }
        if qr_id.is_none() && self.qr_cache.is_some() {
            self.qr_cache = None;
        }

        // Sync Profile Settings modal fields once per opened profile
        if info_id != self.info_loaded_id {
            self.info_loaded_id = info_id.clone();
            if let Some(ref pid) = info_id {
                if let Some(prof) = items.iter().find(|x| x.id == *pid) {
                    self.info_name_input
                        .update(cx, |inp, cx| inp.set_value(prof.name.clone(), window, cx));
                    self.info_url_input.update(cx, |inp, cx| {
                        inp.set_value(prof.url.clone().unwrap_or_default(), window, cx)
                    });
                    self.info_interval_input.update(cx, |inp, cx| {
                        inp.set_value(
                            prof.update_interval
                                .map(|m| m.to_string())
                                .unwrap_or_default(),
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
                                icon_btn(
                                    &p,
                                    "profiles-view-toggle",
                                    if is_cards {
                                        "layout-list"
                                    } else {
                                        "layout-grid"
                                    },
                                    32.0,
                                )
                                .tooltip(app_tooltip(if is_cards {
                                    cx.t("profiles", "viewModeListTooltip")
                                } else {
                                    cx.t("profiles", "viewModeCardsTooltip")
                                }))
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
                                }),
                            )
                            // Primary Add Subscription CTA button
                            .child(
                                div()
                                    .id("profiles-add-btn")
                                    .relative()
                                    .flex_shrink_0()
                                    .whitespace_nowrap()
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
                                    .hover(move |st| st.bg(p.primary.opacity(0.9)))
                                    .active(move |st| st.bg(p.primary.opacity(0.8)))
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
            .child(if items.is_empty() {
                let st_empty_add = self.state.clone();
                let empty_add_lbl = cx.t("profiles", "addSubscription");
                let empty_cta = div()
                    .id("profiles-empty-add-btn")
                    .h(px(32.0))
                    .px(px(14.0))
                    .rounded(px(10.0))
                    .bg(p.primary)
                    .text_color(p.primary_foreground)
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .text_xs()
                    .font_medium()
                    .cursor_pointer()
                    .hover(move |st| st.bg(p.primary.opacity(0.9)))
                    .active(move |st| st.bg(p.primary.opacity(0.8)))
                    .on_click(move |_, _, cx| {
                        st_empty_add.update(cx, |s, cx| {
                            s.profiles_ui.add_error = None;
                            s.profiles_ui.add_dialog_open = true;
                            cx.notify();
                        });
                    })
                    .child(lucide_icon("plus", px(14.0), p.primary_foreground))
                    .child(empty_add_lbl)
                    .into_any_element();
                card_frame(&p)
                    .id(if is_cards {
                        "profiles-scroll-cards"
                    } else {
                        "profiles-scroll-list"
                    })
                    .flex_1()
                    .min_h(px(0.0))
                    .when(is_cards, |col| col.h_full())
                    .child(empty_state(
                        &p,
                        "globe",
                        false,
                        cx.t("profiles", "noSubscriptionsLoaded"),
                        Some(cx.t(
                            "profiles",
                            "clickAddSubscriptionToImportYourClashMihomoProviderURLOrLocalYAML",
                        )),
                        Some(empty_cta),
                    ))
                    .into_any_element()
            } else {
                let item_count = items.len();
                let rendered_cards: Vec<_> = items
                    .iter()
                    .enumerate()
                    .map(|(idx, prof)| {
                        let is_active = active_id.as_deref() == Some(prof.id.as_str());
                        let open_menu_up = !is_cards && idx > 0 && idx + 2 >= item_count;
                        self.render_profile_card(
                            prof,
                            is_active,
                            activating_id.as_deref() == Some(prof.id.as_str()),
                            updating_ids.contains(&prof.id),
                            is_cards,
                            compact,
                            animate,
                            open_menu_up,
                            if is_active { runtime_delta } else { 0 },
                            cx,
                        )
                    })
                    .collect();
                let seasonal_top_pad = p.seasonal_effect.is_some();
                if is_cards {
                    div()
                        .flex_1()
                        .min_h(px(0.0))
                        .h_full()
                        .flex()
                        .flex_row()
                        .items_stretch()
                        .gap(px(16.0))
                        .when(seasonal_top_pad, |el| el.pt(px(8.0)))
                        .pb(px(crate::components::SCROLLBAR_GUTTER))
                        .children(rendered_cards)
                        .overflow_x_scrollbar()
                        .id("profiles-scroll-cards")
                        .into_any_element()
                } else {
                    div()
                        .w_full()
                        .flex_1()
                        .min_h(px(0.0))
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .when(seasonal_top_pad, |el| el.pt(px(8.0)))
                        .pr(px(crate::components::SCROLLBAR_GUTTER))
                        .children(rendered_cards)
                        .overflow_y_scrollbar()
                        .id("profiles-scroll-list")
                        .into_any_element()
                }
            })
            // Modals
            .when(add_open, |el| el.child(self.render_add_profile_dialog(cx)))
            .when_some(delete_id, |el, id| {
                let target_name = items
                    .iter()
                    .find(|x| x.id == id)
                    .map(|x| x.name.clone())
                    .unwrap_or_default();
                el.child(render_delete_dialog(
                    self.state.clone(),
                    id,
                    target_name,
                    cx,
                ))
            })
            .when_some(editor_id, |el, id| {
                el.child(self.render_file_editor_dialog(id, window, cx))
            })
            .when_some(info_id, |el, id| {
                if let Some(prof) = items.iter().find(|x| x.id == id).cloned() {
                    el.child(self.render_profile_settings_dialog(prof, window, cx))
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
            .when_some(qr_id, |el, id| {
                if let Some(prof) = items.iter().find(|x| x.id == id).cloned() {
                    el.child(self.render_qr_dialog(prof, cx))
                } else {
                    el
                }
            })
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

    let st_close = state_entity.clone();
    modal_backdrop(
        "del-prof-backdrop",
        state_entity.read(cx).closing_dialog,
        dialog_card(&p, px(448.0), 12.0, px(24.0), px(16.0))
            .child(dialog_header(
                dialog_title_block(&p, cx.t("profiles", "deleteProfile"), None),
                dialog_close_btn(&p, "del-prof-x", move |cx| {
                    st_close.update(cx, |s, cx| s.close_active_modal(cx));
                }),
            ))
            .child(div().text_xs().text_color(p.muted_foreground).child(
                crate::components::flag_text_wrap(&format!(
                    "{} ({})",
                    cx.t("profiles", "areYouSureYouWantToDeleteThisProfile"),
                    name
                )),
            ))
            .child(dialog_footer(
                None,
                [
                    dialog_cancel_btn(&p, "del-cancel", cx.t("profiles", "cancel"), st_cancel)
                        .into_any_element(),
                    dialog_action_btn(
                        &p,
                        "del-confirm",
                        cx.t("profiles", "delete"),
                        DialogBtnTone::Destructive,
                        move |_, _, cx| {
                            st_confirm.update(cx, |s, cx| s.delete_profile(id.clone(), cx));
                        },
                    )
                    .into_any_element(),
                ],
            )),
    )
}
