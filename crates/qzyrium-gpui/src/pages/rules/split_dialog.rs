use super::RulesPageView;
use crate::components::dialog::{
    DialogBtnTone, dialog_action_btn, dialog_cancel_btn, dialog_card, dialog_close_btn,
    dialog_footer, dialog_header, dialog_title_block,
};
use crate::components::form::{SelectConfig, emoji_select_pairs};
use crate::components::{
    app_tooltip, badge_pill_el, lucide_icon, modal_backdrop, proxy_target_colors,
};
use gpui_component::scroll::ScrollableElement as _;
use crate::i18n::ActiveI18n;
use crate::state::ToastKind;
use crate::state::rules::validate_rule_pair;
use crate::theme::{ActiveQzyriumPalette, QzyriumPalette};
use gpui::{
    Context, Div, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use gpui_component::input::Input;
use std::collections::BTreeSet;

impl RulesPageView {
    fn split_route_options(&self, cx: &Context<Self>) -> Vec<String> {
        let s = self.state.read(cx);
        let mut route_options = vec!["DIRECT".to_string(), "REJECT".to_string()];
        for g in s.selectable_proxy_groups() {
            if !route_options.iter().any(|existing| existing == &g.name) {
                route_options.push(g.name.clone());
            }
        }
        route_options
    }

    pub(super) fn add_split_entry_from_input(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let val = self.split_app_input.read(cx).value().trim().to_string();
        if val.is_empty() {
            return;
        }
        let route_options = self.split_route_options(cx);
        let selected_route = route_options
            .get(self.split_route_idx % route_options.len().max(1))
            .cloned()
            .unwrap_or_else(|| "DIRECT".to_string());
        let rt = if val.contains('\\') || val.contains('/') {
            "PROCESS-PATH".to_string()
        } else {
            "PROCESS-NAME".to_string()
        };
        if let Err(err) = validate_rule_pair(&rt, &val, &selected_route) {
            self.state
                .update(cx, |s, cx| s.push_toast(err, ToastKind::Error, cx));
            return;
        }
        if !self.split_entries.iter().any(|e| {
            e.rule_type == rt && e.payload.eq_ignore_ascii_case(&val)
        }) {
            self.split_entries
                .push(crate::state::rules::SplitTunnelEntry {
                    id: None,
                    rule_type: rt,
                    payload: val,
                    proxy: selected_route,
                });
        }
        self.split_app_input
            .update(cx, |inp, cx| inp.set_value("", window, cx));
        cx.notify();
    }

    pub(super) fn render_split_tunneling_dialog(
        &mut self,
        _window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let route_options = self.split_route_options(cx);
        let s = self.state.read(cx);
        let selected_route = route_options
            .get(self.split_route_idx % route_options.len().max(1))
            .cloned()
            .unwrap_or_else(|| "DIRECT".to_string());

        // Active running processes from live connections for 1-click quick-add chips
        let active_procs: Vec<String> = s
            .connections_ui
            .items
            .iter()
            .map(|c| c.process.as_str())
            .filter(|n| !n.is_empty())
            .collect::<BTreeSet<&str>>()
            .into_iter()
            .take(12)
            .map(str::to_owned)
            .collect();
        let is_saving = s.split_tunnel_saving;

        let st_close = self.state.clone();
        let closing_dialog = self.state.read(cx).closing_dialog;

        modal_backdrop(
            "split-tunnel-backdrop",
            closing_dialog,
            dialog_card(&p, px(560.0), 14.0, px(20.0), px(14.0))
                .max_h_full()
                .child(dialog_header(
                    dialog_title_block(
                        &p,
                        cx.t("rules", "splitTunnelingTitle"),
                        Some(cx.t("rules", "splitTunnelingDescription")),
                    ),
                    dialog_close_btn(&p, "split-x", move |cx| {
                        st_close.update(cx, |s, cx| s.close_active_modal(cx));
                    }),
                ))
                .child(
                    div()
                        .id("split-body-scroll")
                        .flex_1()
                        .min_w(px(0.0))
                        .min_h(px(0.0))
                        .pr(px(crate::components::SCROLLBAR_GUTTER))
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .overflow_y_scrollbar()
                        .child(self.render_split_add_section(&p, &route_options, cx))
                        .when(!active_procs.is_empty(), |col| {
                            col.child(self.render_split_active_procs(
                                &p,
                                active_procs,
                                &selected_route,
                                cx,
                            ))
                        })
                        .child(self.render_split_entries_list(&p, cx)),
                )
                .child(dialog_footer(
                    None,
                    [
                        dialog_cancel_btn(
                            &p,
                            "split-cancel",
                            cx.t("rules", "cancel"),
                            self.state.clone(),
                        )
                        .into_any_element(),
                        dialog_action_btn(
                            &p,
                            "split-save",
                            cx.t("rules", "save"),
                            DialogBtnTone::Primary,
                            cx.listener(|this, _, _, cx| {
                                if this.state.read(cx).split_tunnel_saving {
                                    return;
                                }
                                let Some(pid) = this
                                    .split_profile_id
                                    .clone()
                                    .or_else(|| this.state.read(cx).profiles_ui.active_id.clone())
                                else {
                                    return;
                                };
                                let to_save = this.split_entries.clone();
                                this.state.update(cx, |s, cx| {
                                    s.save_split_tunneling_rules(pid, to_save, cx);
                                });
                            }),
                        )
                        .when(is_saving, |b| b.opacity(0.6))
                        .into_any_element(),
                    ],
                )),
        )
    }

    fn render_split_add_section(
        &self,
        p: &QzyriumPalette,
        route_options: &[String],
        cx: &mut Context<Self>,
    ) -> Div {
        let cur_idx = self.split_route_idx % route_options.len().max(1);
        let route_items: Vec<(usize, String)> = route_options
            .iter()
            .enumerate()
            .map(|(i, r)| (i, r.clone()))
            .collect();
        let emoji_paths = self.state.read(cx).emoji_paths.clone();
        let view_sel = cx.entity().clone();
        let add_hover_bg = p.primary.opacity(0.88);

        // Add custom app row with inline route selector
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .flex_1()
                    .min_w(px(180.0))
                    .child(Input::new(&self.split_app_input)),
            )
            .child(emoji_select_pairs(
                "split-route-select",
                cur_idx,
                route_items,
                emoji_paths,
                SelectConfig {
                    width: Some(px(172.0)),
                    height: px(32.0),
                    menu_min_w: px(200.0),
                    menu_max_h: px(260.0),
                    ..Default::default()
                },
                move |idx, cx| {
                    view_sel.update(cx, |this, cx| {
                        this.split_route_idx = idx;
                        cx.notify();
                    });
                },
            ))
            .child(
                div()
                    .id("split-add-btn")
                    .flex_shrink_0()
                    .h(px(32.0))
                    .px(px(14.0))
                    .rounded(px(8.0))
                    .bg(p.primary)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .font_medium()
                    .whitespace_nowrap()
                    .text_color(p.primary_foreground)
                    .cursor_pointer()
                    .hover(move |st| st.bg(add_hover_bg))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.add_split_entry_from_input(window, cx);
                    }))
                    .child(cx.t("rules", "add")),
            )
    }

    fn render_split_active_procs(
        &self,
        p: &QzyriumPalette,
        active_procs: Vec<String>,
        selected_route: &str,
        cx: &mut Context<Self>,
    ) -> Div {
        let p = p.clone();
        let sel_r = selected_route.to_string();

        // Active Processes quick-add chips
        div()
            .flex()
            .flex_col()
            .gap(px(5.0))
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(p.muted_foreground)
                    .child(cx.t("rules", "activeProcesses")),
            )
            .child({
                let mono = crate::theme::mono_font(cx);
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(5.0))
                    .children(active_procs.into_iter().map(|proc_name| {
                        let pn = proc_name.clone();
                        let r_c = sel_r.clone();
                        div()
                            .id(SharedString::from(format!("split-chip-{}", proc_name)))
                            .px(px(8.0))
                            .py(px(3.0))
                            .rounded(px(6.0))
                            .bg(p.muted)
                            .text_size(px(11.0))
                            .font_family(mono.clone())
                            .text_color(p.foreground)
                            .cursor_pointer()
                            .hover(move |st| st.bg(p.primary.opacity(0.16)).text_color(p.primary))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Err(err) = validate_rule_pair("PROCESS-NAME", &pn, &r_c) {
                                    this.state.update(cx, |s, cx| {
                                        s.push_toast(err, ToastKind::Error, cx)
                                    });
                                    return;
                                }
                                if !this.split_entries.iter().any(|e| {
                                    e.rule_type == "PROCESS-NAME"
                                        && e.payload.eq_ignore_ascii_case(&pn)
                                }) {
                                    this.split_entries.push(
                                        crate::state::rules::SplitTunnelEntry {
                                            id: None,
                                            rule_type: "PROCESS-NAME".into(),
                                            payload: pn.clone(),
                                            proxy: r_c.clone(),
                                        },
                                    );
                                    cx.notify();
                                }
                            }))
                            .child(format!("+ {}", proc_name))
                    }))
            })
    }

    fn render_split_entries_list(
        &self,
        p: &QzyriumPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let entries = self.split_entries.clone();
        let mono = crate::theme::mono_font(cx);

        // Configured Apps list
        let list = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .when(entries.is_empty(), |c| {
                c.items_center()
                    .justify_center()
                    .py(px(24.0))
                    .child(
                        div()
                            .text_xs()
                            .text_color(p.muted_foreground)
                            .child(cx.t("rules", "noConfiguredApps")),
                    )
            })
            .children(entries.into_iter().enumerate().map(|(idx, entry)| {
                let rt = entry.rule_type;
                let app = entry.payload;
                let route = entry.proxy;
                div()
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded(px(8.0))
                    .bg(p.background)
                    .border_1()
                    .border_color(p.border)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .overflow_hidden()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_size(px(10.0))
                                    .font_family(mono.clone())
                                    .text_color(p.muted_foreground)
                                    .child(rt),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .truncate()
                                    .text_xs()
                                    .font_family(mono.clone())
                                    .text_color(p.foreground)
                                    .child(app.clone()),
                            ),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                badge_pill_el(
                                    p,
                                    crate::components::flag_text(&route),
                                    proxy_target_colors(p, &route).into(),
                                    false,
                                )
                                .flex_shrink_1()
                                .max_w(px(160.0))
                                .overflow_hidden()
                                .px(px(7.0))
                                .py(px(2.0))
                                .rounded(px(5.0))
                                .text_size(px(11.0)),
                            )
                            .child({
                                let rm_tip = cx.t_args("rules", "removeApp", &[("app", &app)]);
                                let rm_hover = p.destructive.opacity(0.14);
                                div()
                                    .id(("split-rm", idx))
                                    .p(px(4.0))
                                    .rounded(px(4.0))
                                    .cursor_pointer()
                                    .tooltip(app_tooltip(rm_tip))
                                    .hover(move |st| st.bg(rm_hover))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if idx < this.split_entries.len() {
                                            this.split_entries.remove(idx);
                                            cx.notify();
                                        }
                                    }))
                                    .child(lucide_icon("trash", px(13.0), p.destructive))
                            }),
                    )
            }));

        div()
            .id("split-configured-wrap")
            .w_full()
            .min_w(px(0.0))
            .min_h(px(0.0))
            .child(list)
    }
}
