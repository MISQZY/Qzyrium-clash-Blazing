//! ProfilesPage, ProfileCard, SubscriptionUsageBar, AddProfileDialog, DeleteProfileDialog, ProfileInfoDialog, and ProfileFileEditorDialog.

use crate::components::lucide_icon;
use crate::format::format_bytes;
use crate::i18n::ActiveI18n;
use crate::state::AppState;
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use gpui_component::input::{Editor, EditorState, Input, InputState};
use qzyrium_core::AddProfileDto;

pub struct ProfilesPageView {
    pub state: Entity<AppState>,
    pub url_input: Entity<InputState>,
    pub name_input: Entity<InputState>,
    pub meta_name_input: Entity<InputState>,
    pub meta_url_input: Entity<InputState>,
    pub meta_interval_input: Entity<InputState>,
    pub yaml_input: Entity<EditorState>,
    last_editing_id: Option<String>,
    last_meta_id: Option<String>,
}

impl ProfilesPageView {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let url_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("https://example.com/sub.yaml")
        });
        let name_input = cx.new(|cx| InputState::new(window, cx).placeholder("My Profile"));
        let meta_name_input = cx.new(|cx| InputState::new(window, cx).placeholder("Profile Name"));
        let meta_url_input = cx.new(|cx| InputState::new(window, cx).placeholder("Subscription URL"));
        let meta_interval_input = cx.new(|cx| InputState::new(window, cx).placeholder("60 (minutes)"));
        let yaml_input = cx.new(|cx| EditorState::new(window, cx).language("yaml"));
        Self {
            state,
            url_input,
            name_input,
            meta_name_input,
            meta_url_input,
            meta_interval_input,
            yaml_input,
            last_editing_id: None,
            last_meta_id: None,
        }
    }

    pub fn render_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let s = self.state.read(cx);
        let profiles = s.profiles.clone();
        let active_id = s.active_profile_id.clone();
        let ui = s.profiles_ui.clone();

        // Sync YAML editor content when opening a profile file
        if ui.editing_profile_id != self.last_editing_id {
            self.last_editing_id = ui.editing_profile_id.clone();
            if ui.editing_profile_id.is_some() {
                let content = ui.editing_content.clone();
                self.yaml_input.update(cx, |inp, cx| {
                    inp.set_value(content, window, cx);
                });
            }
        }

        if ui.edit_meta_target_id != self.last_meta_id {
            self.last_meta_id = ui.edit_meta_target_id.clone();
            if let Some(ref tid) = ui.edit_meta_target_id {
                if let Some(prof) = profiles.iter().find(|p| &p.id == tid) {
                    let pname = prof.name.clone();
                    let purl = prof.url.clone().unwrap_or_default();
                    let pint = prof
                        .update_interval
                        .map(|v| v.to_string())
                        .unwrap_or_default();
                    self.meta_name_input
                        .update(cx, |i, cx| i.set_value(pname, window, cx));
                    self.meta_url_input
                        .update(cx, |i, cx| i.set_value(purl, window, cx));
                    self.meta_interval_input
                        .update(cx, |i, cx| i.set_value(pint, window, cx));
                }
            }
        }

        let add_open_ent = self.state.clone();
        let refresh_all_ent = self.state.clone();

        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .px(px(24.0))
            .py(px(16.0))
            // Header
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .text_xl()
                            .font_semibold()
                            .text_color(p.foreground)
                            .child(cx.t("common", "profiles")),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("profiles-refresh-btn")
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .px(px(12.0))
                                    .py(px(6.0))
                                    .rounded(px(8.0))
                                    .border_1()
                                    .border_color(p.border)
                                    .bg(p.card)
                                    .text_xs()
                                    .text_color(p.foreground)
                                    .cursor_pointer()
                                    .hover(move |st| st.bg(p.muted))
                                    .on_click(move |_, _, cx| {
                                        refresh_all_ent.update(cx, |s, cx| s.refresh_profiles(cx));
                                    })
                                    .child(lucide_icon("refresh-cw", px(14.0), p.muted_foreground))
                                    .child(cx.t("profiles", "updateAll")),
                            )
                            .child(
                                div()
                                    .id("profiles-add-btn")
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .px(px(12.0))
                                    .py(px(6.0))
                                    .rounded(px(8.0))
                                    .bg(p.primary)
                                    .text_xs()
                                    .font_medium()
                                    .text_color(p.primary_foreground)
                                    .cursor_pointer()
                                    .hover(move |st| st.bg(p.primary.opacity(0.9)))
                                    .on_click(move |_, _, cx| {
                                        add_open_ent.update(cx, |s, cx| {
                                            s.profiles_ui.add_dialog_open = true;
                                            cx.notify();
                                        });
                                    })
                                    .child(lucide_icon("plus", px(14.0), p.primary_foreground))
                                    .child(cx.t("profiles", "addProfile")),
                            ),
                    ),
            )
            // Profiles Grid
            .child(if profiles.is_empty() {
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(8.0))
                    .text_sm()
                    .text_color(p.muted_foreground)
                    .child(lucide_icon("file-text", px(32.0), p.muted_foreground.opacity(0.5)))
                    .child(cx.t("profiles", "noProfiles"))
                    .into_any_element()
            } else {
                div()
                    .id("profiles-scroll")
                    .flex_1()
                    .min_h(px(0.0))
                    .overflow_y_scroll()
                    .flex()
                    .flex_wrap()
                    .content_start()
                    .gap(px(12.0))
                    .pb(px(16.0))
                    .children(profiles.iter().enumerate().map(|(idx, prof)| {
                        let is_active = active_id.as_deref() == Some(prof.id.as_str());
                        let is_remote = prof.profile_type == "remote";
                        let is_updating = ui.updating_ids.contains(&prof.id);
                        let pid_act = prof.id.clone();
                        let pid_upd = prof.id.clone();
                        let pid_edit = prof.id.clone();
                        let pid_meta = prof.id.clone();
                        let pid_diff = prof.id.clone();
                        let pid_info = prof.id.clone();
                        let pid_del = prof.id.clone();

                        let act_ent = self.state.clone();
                        let upd_ent = self.state.clone();
                        let edit_ent = self.state.clone();
                        let meta_ent = self.state.clone();
                        let diff_ent = self.state.clone();
                        let info_ent = self.state.clone();
                        let del_ent = self.state.clone();

                        let quota = prof.extra.as_ref().and_then(|e| {
                            let total = e.total?;
                            if total == 0 {
                                return None;
                            }
                            let used = e.upload.unwrap_or(0) + e.download.unwrap_or(0);
                            let pct = ((used as f64 / total as f64) * 100.0).clamp(0.0, 100.0);
                            Some((used, total, pct))
                        });

                        div()
                            .id(("profile-card", idx))
                            .w(px(320.0))
                            .p(px(16.0))
                            .rounded(px(14.0))
                            .border_1()
                            .border_color(if is_active { p.primary } else { p.border })
                            .bg(if is_active {
                                p.primary.opacity(0.08)
                            } else {
                                p.card
                            })
                            .cursor_pointer()
                            .hover(move |st| st.border_color(p.primary.opacity(0.6)))
                            .on_click(move |_, _, cx| {
                                act_ent.update(cx, |s, cx| s.activate_profile(pid_act.clone(), cx));
                            })
                            .flex()
                            .flex_col()
                            .gap(px(10.0))
                            // Top row: Name + Type badge
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .flex_1()
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_sm()
                                            .font_semibold()
                                            .text_color(if is_active {
                                                p.primary
                                            } else {
                                                p.foreground
                                            })
                                            .child(prof.name.clone()),
                                    )
                                    .child(
                                        div()
                                            .px(px(8.0))
                                            .py(px(2.0))
                                            .rounded(px(6.0))
                                            .bg(p.muted)
                                            .text_size(px(10.0))
                                            .text_color(p.muted_foreground)
                                            .child(if is_remote { "Remote" } else { "Local" }),
                                    ),
                            )
                            // Quota bar
                            .when_some(quota, |el, (used, total, pct)| {
                                el.child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.0))
                                        .child(
                                            div()
                                                .flex()
                                                .justify_between()
                                                .text_size(px(11.0))
                                                .text_color(p.muted_foreground)
                                                .child(format!(
                                                    "{} / {}",
                                                    format_bytes(used),
                                                    format_bytes(total)
                                                ))
                                                .child(format!("{:.0}%", pct)),
                                        )
                                        .child(
                                            div()
                                                .h(px(5.0))
                                                .w_full()
                                                .rounded_full()
                                                .bg(p.muted)
                                                .overflow_hidden()
                                                .child(
                                                    div()
                                                        .h_full()
                                                        .w(gpui::relative((pct as f32) / 100.0))
                                                        .rounded_full()
                                                        .bg(p.primary),
                                                ),
                                        ),
                                )
                            })
                            // Action buttons row
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_end()
                                    .gap(px(6.0))
                                    .pt(px(4.0))
                                    .border_t_1()
                                    .border_color(p.border)
                                    .when(is_remote, |row| {
                                        row.child(
                                            div()
                                                .id(("prof-upd", idx))
                                                .p(px(6.0))
                                                .rounded(px(6.0))
                                                .hover(move |st| st.bg(p.muted))
                                                .on_click(move |_, _, cx| {
                                                    cx.stop_propagation();
                                                    upd_ent.update(cx, |s, cx| {
                                                        s.update_profile_by_id(pid_upd.clone(), cx)
                                                    });
                                                })
                                                .child(lucide_icon(
                                                    if is_updating {
                                                        "loader-circle"
                                                    } else {
                                                        "refresh-cw"
                                                    },
                                                    px(14.0),
                                                    p.muted_foreground,
                                                )),
                                        )
                                    })
                                    .child(
                                        div()
                                            .id(("prof-info", idx))
                                            .p(px(6.0))
                                            .rounded(px(6.0))
                                            .hover(move |st| st.bg(p.muted))
                                            .on_click(move |_, _, cx| {
                                                cx.stop_propagation();
                                                info_ent.update(cx, |s, cx| {
                                                    s.profiles_ui.info_target_id =
                                                        Some(pid_info.clone());
                                                    cx.notify();
                                                });
                                            })
                                            .child(lucide_icon("info", px(14.0), p.muted_foreground)),
                                    )
                                    .child(
                                        div()
                                            .id(("prof-meta", idx))
                                            .p(px(6.0))
                                            .rounded(px(6.0))
                                            .hover(move |st| st.bg(p.muted))
                                            .on_click(move |_, _, cx| {
                                                cx.stop_propagation();
                                                meta_ent.update(cx, |s, cx| {
                                                    s.profiles_ui.edit_meta_target_id =
                                                        Some(pid_meta.clone());
                                                    cx.notify();
                                                });
                                            })
                                            .child(lucide_icon(
                                                "pencil",
                                                px(14.0),
                                                p.muted_foreground,
                                            )),
                                    )
                                    .child(
                                        div()
                                            .id(("prof-diff", idx))
                                            .p(px(6.0))
                                            .rounded(px(6.0))
                                            .hover(move |st| st.bg(p.muted))
                                            .on_click(move |_, _, cx| {
                                                cx.stop_propagation();
                                                diff_ent.update(cx, |s, cx| {
                                                    s.open_profile_diff(pid_diff.clone(), cx);
                                                });
                                            })
                                            .child(lucide_icon(
                                                "git-compare",
                                                px(14.0),
                                                p.muted_foreground,
                                            )),
                                    )
                                    .child(
                                        div()
                                            .id(("prof-edit", idx))
                                            .p(px(6.0))
                                            .rounded(px(6.0))
                                            .hover(move |st| st.bg(p.muted))
                                            .on_click(move |_, _, cx| {
                                                cx.stop_propagation();
                                                edit_ent.update(cx, |s, cx| {
                                                    s.open_profile_editor(pid_edit.clone(), cx);
                                                });
                                            })
                                            .child(lucide_icon(
                                                "file-code",
                                                px(14.0),
                                                p.muted_foreground,
                                            )),
                                    )
                                    .child(
                                        div()
                                            .id(("prof-del", idx))
                                            .p(px(6.0))
                                            .rounded(px(6.0))
                                            .hover(move |st| st.bg(p.destructive.opacity(0.15)))
                                            .on_click(move |_, _, cx| {
                                                cx.stop_propagation();
                                                del_ent.update(cx, |s, cx| {
                                                    s.profiles_ui.delete_target_id =
                                                        Some(pid_del.clone());
                                                    cx.notify();
                                                });
                                            })
                                            .child(lucide_icon(
                                                "trash-2",
                                                px(14.0),
                                                p.destructive,
                                            )),
                                    ),
                            )
                    }))
                    .into_any_element()
            })
            // AddProfileDialog
            .when(ui.add_dialog_open, |el| {
                let close_ent = self.state.clone();
                let type_rem_ent = self.state.clone();
                let type_loc_ent = self.state.clone();
                let submit_ent = self.state.clone();
                let url_input = self.url_input.clone();
                let name_input = self.name_input.clone();
                let is_remote = ui.add_is_remote;

                el.child(
                    div()
                        .id("add-profile-backdrop")
                        .absolute()
                        .inset_0()
                        .bg(gpui::black().opacity(0.55))
                        .flex()
                        .items_center()
                        .justify_center()
                        .on_click(move |_, _, cx| {
                            close_ent.update(cx, |s, cx| {
                                s.profiles_ui.add_dialog_open = false;
                                cx.notify();
                            });
                        })
                        .child(
                            div()
                                .id("add-profile-card")
                                .w(px(440.0))
                                .p(px(20.0))
                                .rounded(px(16.0))
                                .bg(p.popover)
                                .border_1()
                                .border_color(p.border)
                                .shadow_lg()
                                .flex()
                                .flex_col()
                                .gap(px(14.0))
                                .on_click(|_, _, cx| cx.stop_propagation())
                                .child(
                                    div()
                                        .text_base()
                                        .font_semibold()
                                        .text_color(p.foreground)
                                        .child(cx.t("profiles", "addProfile")),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .id("add-type-remote")
                                                .flex_1()
                                                .py(px(6.0))
                                                .rounded(px(8.0))
                                                .border_1()
                                                .border_color(if is_remote {
                                                    p.primary
                                                } else {
                                                    p.border
                                                })
                                                .bg(if is_remote {
                                                    p.primary.opacity(0.12)
                                                } else {
                                                    p.card
                                                })
                                                .text_xs()
                                                .text_center()
                                                .cursor_pointer()
                                                .on_click(move |_, _, cx| {
                                                    type_rem_ent.update(cx, |s, cx| {
                                                        s.profiles_ui.add_is_remote = true;
                                                        cx.notify();
                                                    });
                                                })
                                                .child("Remote URL"),
                                        )
                                        .child(
                                            div()
                                                .id("add-type-local")
                                                .flex_1()
                                                .py(px(6.0))
                                                .rounded(px(8.0))
                                                .border_1()
                                                .border_color(if !is_remote {
                                                    p.primary
                                                } else {
                                                    p.border
                                                })
                                                .bg(if !is_remote {
                                                    p.primary.opacity(0.12)
                                                } else {
                                                    p.card
                                                })
                                                .text_xs()
                                                .text_center()
                                                .cursor_pointer()
                                                .on_click(move |_, _, cx| {
                                                    type_loc_ent.update(cx, |s, cx| {
                                                        s.profiles_ui.add_is_remote = false;
                                                        cx.notify();
                                                    });
                                                })
                                                .child("Local"),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(p.muted_foreground)
                                                .child("Name"),
                                        )
                                        .child(Input::new(&self.name_input)),
                                )
                                .when(is_remote, |col| {
                                    col.child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(6.0))
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(p.muted_foreground)
                                                    .child("Subscription URL"),
                                            )
                                            .child(Input::new(&self.url_input)),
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
                                                .border_1()
                                                .border_color(p.border)
                                                .text_xs()
                                                .cursor_pointer()
                                                .on_click({
                                                    let c = self.state.clone();
                                                    move |_, _, cx| {
                                                        c.update(cx, |s, cx| {
                                                            s.profiles_ui.add_dialog_open = false;
                                                            cx.notify();
                                                        });
                                                    }
                                                })
                                                .child(cx.t("app", "cancel")),
                                        )
                                        .child(
                                            div()
                                                .id("add-prof-submit")
                                                .px(px(14.0))
                                                .py(px(7.0))
                                                .rounded(px(8.0))
                                                .bg(p.primary)
                                                .text_xs()
                                                .font_medium()
                                                .text_color(p.primary_foreground)
                                                .cursor_pointer()
                                                .on_click(move |_, _, cx| {
                                                    let url_val =
                                                        url_input.read(cx).value().to_string();
                                                    let name_val =
                                                        name_input.read(cx).value().to_string();
                                                    let dto = AddProfileDto {
                                                        name: if name_val.trim().is_empty() {
                                                            None
                                                        } else {
                                                            Some(name_val)
                                                        },
                                                        url: if is_remote {
                                                            Some(url_val)
                                                        } else {
                                                            None
                                                        },
                                                        profile_type: if is_remote {
                                                            "remote".into()
                                                        } else {
                                                            "local".into()
                                                        },
                                                        content: if is_remote {
                                                            None
                                                        } else {
                                                            Some("proxies: []\nrules:\n  - MATCH,DIRECT\n".into())
                                                        },
                                                    };
                                                    submit_ent.update(cx, |s, cx| {
                                                        s.profiles_ui.add_dialog_open = false;
                                                        s.add_profile(dto, cx);
                                                    });
                                                })
                                                .child(cx.t("profiles", "addProfile")),
                                        ),
                                ),
                        ),
                )
            })
            // DeleteProfileDialog
            .when_some(ui.delete_target_id.clone(), |el, del_id| {
                let close_ent = self.state.clone();
                let confirm_ent = self.state.clone();
                el.child(
                    div()
                        .id("del-prof-backdrop")
                        .absolute()
                        .inset_0()
                        .bg(gpui::black().opacity(0.55))
                        .flex()
                        .items_center()
                        .justify_center()
                        .on_click(move |_, _, cx| {
                            close_ent.update(cx, |s, cx| {
                                s.profiles_ui.delete_target_id = None;
                                cx.notify();
                            });
                        })
                        .child(
                            div()
                                .id("del-prof-card")
                                .w(px(380.0))
                                .p(px(20.0))
                                .rounded(px(16.0))
                                .bg(p.popover)
                                .border_1()
                                .border_color(p.border)
                                .shadow_lg()
                                .flex()
                                .flex_col()
                                .gap(px(14.0))
                                .on_click(|_, _, cx| cx.stop_propagation())
                                .child(
                                    div()
                                        .text_base()
                                        .font_semibold()
                                        .text_color(p.foreground)
                                        .child(cx.t("profiles", "deleteProfile")),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(p.muted_foreground)
                                        .child(cx.t("profiles", "deleteConfirm")),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .justify_end()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .id("del-prof-cancel")
                                                .px(px(14.0))
                                                .py(px(7.0))
                                                .rounded(px(8.0))
                                                .border_1()
                                                .border_color(p.border)
                                                .text_xs()
                                                .cursor_pointer()
                                                .on_click({
                                                    let c = self.state.clone();
                                                    move |_, _, cx| {
                                                        c.update(cx, |s, cx| {
                                                            s.profiles_ui.delete_target_id = None;
                                                            cx.notify();
                                                        });
                                                    }
                                                })
                                                .child(cx.t("app", "cancel")),
                                        )
                                        .child(
                                            div()
                                                .id("del-prof-confirm")
                                                .px(px(14.0))
                                                .py(px(7.0))
                                                .rounded(px(8.0))
                                                .bg(p.destructive)
                                                .text_xs()
                                                .font_medium()
                                                .text_color(p.destructive_foreground)
                                                .cursor_pointer()
                                                .on_click(move |_, _, cx| {
                                                    confirm_ent.update(cx, |s, cx| {
                                                        s.delete_profile_by_id(del_id.clone(), cx);
                                                    });
                                                })
                                                .child(cx.t("profiles", "delete")),
                                        ),
                                ),
                        ),
                )
            })
            // ProfileFileEditorDialog (YAML)
            .when_some(ui.editing_profile_id.clone(), |el, edit_id| {
                let close_ent = self.state.clone();
                let save_ent = self.state.clone();
                let yaml_inp = self.yaml_input.clone();
                el.child(
                    div()
                        .id("edit-prof-backdrop")
                        .absolute()
                        .inset_0()
                        .bg(gpui::black().opacity(0.6))
                        .flex()
                        .items_center()
                        .justify_center()
                        .on_click(move |_, _, cx| {
                            close_ent.update(cx, |s, cx| {
                                s.profiles_ui.editing_profile_id = None;
                                cx.notify();
                            });
                        })
                        .child(
                            div()
                                .id("edit-prof-card")
                                .w(px(720.0))
                                .h(px(540.0))
                                .p(px(20.0))
                                .rounded(px(16.0))
                                .bg(p.popover)
                                .border_1()
                                .border_color(p.border)
                                .shadow_lg()
                                .flex()
                                .flex_col()
                                .gap(px(12.0))
                                .on_click(|_, _, cx| cx.stop_propagation())
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .text_base()
                                                .font_semibold()
                                                .text_color(p.foreground)
                                                .child("Edit Profile YAML"),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .gap(px(8.0))
                                                .child(
                                                    div()
                                                        .id("edit-prof-save")
                                                        .px(px(14.0))
                                                        .py(px(6.0))
                                                        .rounded(px(8.0))
                                                        .bg(p.primary)
                                                        .text_xs()
                                                        .font_medium()
                                                        .text_color(p.primary_foreground)
                                                        .cursor_pointer()
                                                        .on_click(move |_, _, cx| {
                                                            let text = yaml_inp
                                                                .read(cx)
                                                                .value()
                                                                .to_string();
                                                            save_ent.update(cx, |s, cx| {
                                                                s.save_profile_editor(
                                                                    edit_id.clone(),
                                                                    text,
                                                                    cx,
                                                                );
                                                            });
                                                        })
                                                        .child(cx.t("common", "save")),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_h(px(0.0))
                                        .child(Editor::new(&self.yaml_input).h_full()),
                                ),
                        ),
                )
            })
            // ProfileInfoDialog
            .when_some(
                ui.info_target_id
                    .as_deref()
                    .and_then(|id| profiles.iter().find(|pr| pr.id == id).cloned()),
                |el, prof| {
                    let close_ent = self.state.clone();
                    let extra = prof.extra.unwrap_or_default();
                    let up = format_bytes(extra.upload.unwrap_or(0));
                    let down = format_bytes(extra.download.unwrap_or(0));
                    let total = extra
                        .total
                        .map(format_bytes)
                        .unwrap_or_else(|| "Unlimited".into());
                    let kv = |k: &str, v: String| {
                        div()
                            .flex()
                            .justify_between()
                            .py(px(6.0))
                            .border_b_1()
                            .border_color(p.border)
                            .child(div().text_xs().text_color(p.muted_foreground).child(k.to_string()))
                            .child(div().text_xs().font_medium().text_color(p.foreground).child(v))
                    };
                    el.child(
                        div()
                            .id("prof-info-backdrop")
                            .absolute()
                            .inset_0()
                            .bg(gpui::black().opacity(0.55))
                            .flex()
                            .items_center()
                            .justify_center()
                            .on_click(move |_, _, cx| {
                                close_ent.update(cx, |s, cx| {
                                    s.profiles_ui.info_target_id = None;
                                    cx.notify();
                                });
                            })
                            .child(
                                div()
                                    .id("prof-info-card")
                                    .w(px(460.0))
                                    .p(px(20.0))
                                    .rounded(px(16.0))
                                    .bg(p.popover)
                                    .border_1()
                                    .border_color(p.border)
                                    .shadow_lg()
                                    .flex()
                                    .flex_col()
                                    .gap(px(8.0))
                                    .on_click(|_, _, cx| cx.stop_propagation())
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .pb(px(4.0))
                                            .child(
                                                div()
                                                    .text_base()
                                                    .font_semibold()
                                                    .text_color(p.foreground)
                                                    .child(prof.name.clone()),
                                            )
                                            .child(
                                                div()
                                                    .id("prof-info-close")
                                                    .p(px(4.0))
                                                    .cursor_pointer()
                                                    .on_click({
                                                        let c = self.state.clone();
                                                        move |_, _, cx| {
                                                            c.update(cx, |s, cx| {
                                                                s.profiles_ui.info_target_id = None;
                                                                cx.notify();
                                                            });
                                                        }
                                                    })
                                                    .child(lucide_icon(
                                                        "x",
                                                        px(16.0),
                                                        p.muted_foreground,
                                                    )),
                                            ),
                                    )
                                    .child(kv("ID", prof.id))
                                    .child(kv("Type", prof.profile_type))
                                    .child(kv("URL", prof.url.unwrap_or_else(|| "—".into())))
                                    .child(kv("Upload", up))
                                    .child(kv("Download", down))
                                    .child(kv("Total Quota", total)),
                            ),
                    )
                },
            )
            // ProfileEditorDialog (Metadata)
            .when_some(
                ui.edit_meta_target_id
                    .as_deref()
                    .and_then(|id| profiles.iter().find(|pr| pr.id == id).cloned()),
                |el, prof| {
                    let close_ent = self.state.clone();
                    let save_ent = self.state.clone();
                    let m_name = self.meta_name_input.clone();
                    let m_url = self.meta_url_input.clone();
                    let m_int = self.meta_interval_input.clone();
                    el.child(
                        div()
                            .id("prof-meta-backdrop")
                            .absolute()
                            .inset_0()
                            .bg(gpui::black().opacity(0.55))
                            .flex()
                            .items_center()
                            .justify_center()
                            .on_click(move |_, _, cx| {
                                close_ent.update(cx, |s, cx| {
                                    s.profiles_ui.edit_meta_target_id = None;
                                    cx.notify();
                                });
                            })
                            .child(
                                div()
                                    .id("prof-meta-card")
                                    .w(px(460.0))
                                    .p(px(20.0))
                                    .rounded(px(16.0))
                                    .bg(p.popover)
                                    .border_1()
                                    .border_color(p.border)
                                    .shadow_lg()
                                    .flex()
                                    .flex_col()
                                    .gap(px(12.0))
                                    .on_click(|_, _, cx| cx.stop_propagation())
                                    .child(
                                        div()
                                            .text_base()
                                            .font_semibold()
                                            .text_color(p.foreground)
                                            .child("Edit Profile Settings"),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(4.0))
                                            .child(div().text_xs().text_color(p.muted_foreground).child("Name"))
                                            .child(Input::new(&self.meta_name_input)),
                                    )
                                    .when(prof.profile_type == "remote", |col| {
                                        col.child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(4.0))
                                                .child(div().text_xs().text_color(p.muted_foreground).child("URL"))
                                                .child(Input::new(&self.meta_url_input)),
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
                                                        .child("Update Interval (minutes)"),
                                                )
                                                .child(Input::new(&self.meta_interval_input)),
                                        )
                                    })
                                    .child(
                                        div()
                                            .flex()
                                            .justify_end()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .id("prof-meta-save")
                                                    .px(px(14.0))
                                                    .py(px(7.0))
                                                    .rounded(px(8.0))
                                                    .bg(p.primary)
                                                    .text_xs()
                                                    .font_medium()
                                                    .text_color(p.primary_foreground)
                                                    .cursor_pointer()
                                                    .on_click(move |_, _, cx| {
                                                        let mut updated = prof.clone();
                                                        let n = m_name.read(cx).value().trim().to_string();
                                                        if !n.is_empty() {
                                                            updated.name = n;
                                                        }
                                                        let u = m_url.read(cx).value().trim().to_string();
                                                        if !u.is_empty() {
                                                            updated.url = Some(u);
                                                        }
                                                        if let Ok(mins) = m_int.read(cx).value().trim().parse::<u32>() {
                                                            updated.update_interval = Some(mins);
                                                        }
                                                        save_ent.update(cx, |s, cx| {
                                                            s.save_profile_metadata(updated, cx);
                                                        });
                                                    })
                                                    .child(cx.t("common", "save")),
                                            ),
                                    ),
                            ),
                    )
                },
            )
            // ProfileConfigDiffDialog (Profile YAML vs Rendered Active Config)
            .when_some(ui.diff_profile_id.clone(), |el, _| {
                let close_ent = self.state.clone();
                let diff = similar::TextDiff::from_lines(&ui.diff_original, &ui.diff_rendered);
                let lines: Vec<_> = diff
                    .iter_all_changes()
                    .take(250)
                    .map(|c| {
                        let tag = match c.tag() {
                            similar::ChangeTag::Delete => '-',
                            similar::ChangeTag::Insert => '+',
                            similar::ChangeTag::Equal => ' ',
                        };
                        (tag, c.to_string_lossy().trim_end_matches('\n').to_string())
                    })
                    .collect();

                el.child(
                    div()
                        .id("prof-diff-backdrop")
                        .absolute()
                        .inset_0()
                        .bg(gpui::black().opacity(0.6))
                        .flex()
                        .items_center()
                        .justify_center()
                        .on_click(move |_, _, cx| {
                            close_ent.update(cx, |s, cx| {
                                s.profiles_ui.diff_profile_id = None;
                                cx.notify();
                            });
                        })
                        .child(
                            div()
                                .id("prof-diff-card")
                                .w(px(760.0))
                                .h(px(560.0))
                                .p(px(20.0))
                                .rounded(px(16.0))
                                .bg(p.popover)
                                .border_1()
                                .border_color(p.border)
                                .shadow_lg()
                                .flex()
                                .flex_col()
                                .gap(px(12.0))
                                .on_click(|_, _, cx| cx.stop_propagation())
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .text_base()
                                                .font_semibold()
                                                .text_color(p.foreground)
                                                .child("Config Diff (Raw Profile → Active Mihomo Config)"),
                                        )
                                        .child(
                                            div()
                                                .id("prof-diff-close")
                                                .p(px(4.0))
                                                .cursor_pointer()
                                                .on_click({
                                                    let c = self.state.clone();
                                                    move |_, _, cx| {
                                                        c.update(cx, |s, cx| {
                                                            s.profiles_ui.diff_profile_id = None;
                                                            cx.notify();
                                                        });
                                                    }
                                                })
                                                .child(lucide_icon(
                                                    "x",
                                                    px(16.0),
                                                    p.muted_foreground,
                                                )),
                                        ),
                                )
                                .child(
                                    div()
                                        .id("prof-diff-scroll")
                                        .flex_1()
                                        .min_h(px(0.0))
                                        .overflow_y_scroll()
                                        .rounded(px(10.0))
                                        .border_1()
                                        .border_color(p.border)
                                        .bg(p.background)
                                        .p(px(10.0))
                                        .flex()
                                        .flex_col()
                                        .children(lines.into_iter().map(|(tag, text)| {
                                            let (bg, fg) = match tag {
                                                '+' => (p.success.opacity(0.14), p.success),
                                                '-' => (p.destructive.opacity(0.14), p.destructive),
                                                _ => (gpui::transparent_black(), p.muted_foreground),
                                            };
                                            div()
                                                .px(px(6.0))
                                                .py(px(1.0))
                                                .bg(bg)
                                                .text_size(px(11.0))
                                                .text_color(fg)
                                                .whitespace_nowrap()
                                                .child(format!("{} {}", tag, text))
                                        })),
                                ),
                        ),
                )
            })
    }
}
