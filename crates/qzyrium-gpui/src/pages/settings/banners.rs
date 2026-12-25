use super::{persist_capture_settings, SettingsPageView};
use crate::components::form::{setting_toggle_row, warning_callout};
use crate::components::toolbar::toolbar_btn;
use crate::components::{card_frame, lucide_icon, page_heading};
use crate::i18n::ActiveI18n;
use crate::state::AppState;
use crate::theme::{ActiveQzyriumPalette, QzyriumPalette};
use gpui::{
    div, prelude::FluentBuilder as _, px, Animation, AnimationExt as _, AnyElement, App,
    ClickEvent, Context, Div, Entity, InteractiveElement, IntoElement, ParentElement, Pixels,
    SharedString, Stateful, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::StyledExt;
use serde_json::json;

impl SettingsPageView {
    pub(super) fn general_toggle_row(
        &self,
        p: &QzyriumPalette,
        id: &'static str,
        field: &'static str,
        title: String,
        desc: String,
        on: bool,
    ) -> impl IntoElement {
        let state = self.state.clone();
        setting_toggle_row(p, id, title, desc, on, move |cx| {
            state.update(cx, |s, cx| {
                s.save_settings_patch(json!({ "general": { field: !on } }), cx);
            });
        })
    }

    pub(super) fn kernel_toggle_row(
        &self,
        p: &QzyriumPalette,
        id: &'static str,
        field: &'static str,
        title: String,
        desc: String,
        on: bool,
    ) -> impl IntoElement {
        let state = self.state.clone();
        setting_toggle_row(p, id, title, desc, on, move |cx| {
            let patch = match field.strip_prefix("tun.") {
                Some(tun_field) => json!({ "kernel": { "tun": { tun_field: !on } } }),
                None => json!({ "kernel": { field: !on } }),
            };
            state.update(cx, |s, cx| persist_capture_settings(s, patch, cx));
        })
    }

    pub(super) fn render_group_card<E: IntoElement>(
        &mut self,
        key: &'static str,
        title: String,
        cx: &mut Context<Self>,
        content: impl FnOnce(&mut Self, &mut Context<Self>) -> E,
    ) -> Div {
        let p = cx.palette().clone();
        let collapsible = !matches!(key, "interface" | "startup");
        let open = !collapsible || self.expanded_groups.contains(key);
        let icon = match key {
            "interface" => "palette",
            "startup" => "power",
            "subscriptions" | "logStorage" => "file-text",
            "connection" => "activity",
            "service_checks" => "globe",
            "shortcuts" => "keyboard",
            "updates" => "refresh-cw",
            _ => "gauge",
        };
        let header = div()
            .id(SharedString::from(format!("set-grp-{key}")))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(lucide_icon(icon, px(16.0), p.primary))
                            .child(
                                div()
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(p.foreground)
                                    .child(title),
                            ),
                    ),
            )
            .when(collapsible, |header| {
                let p_gh = p.clone();
                header
                    .rounded(px(8.0))
                    .mx(px(-6.0))
                    .px(px(6.0))
                    .py(px(4.0))
                    .cursor_pointer()
                    .hover(move |style| {
                        style
                            .bg(crate::theme::mix_hsla(p_gh.muted, 0.45, p_gh.card))
                            .text_color(p_gh.foreground)
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.expanded_groups.remove(key) {
                            this.expanded_groups.insert(key);
                        } else if key == "shortcuts" {
                            this.recording_shortcut = None;
                        }
                        cx.notify();
                    }))
                    .child(lucide_icon(
                        if open {
                            "chevron-down"
                        } else {
                            "chevron-right"
                        },
                        px(16.0),
                        p.muted_foreground,
                    ))
            });
        let card = card_frame(&p)
            .flex_shrink_0()
            .px(px(18.0))
            .py(px(16.0))
            .child(header);
        if !open {
            return card;
        }
        let body = div().relative().mt(px(10.0)).child(content(self, cx));
        if collapsible && !crate::components::reduced_motion() {
            card.child(
                body.with_animation(
                    SharedString::from(format!("settings-reveal-{key}")),
                    Animation::new(std::time::Duration::from_millis(200))
                        .with_easing(crate::components::ease_ui),
                    |el, t| el.top(px(-4.0 * (1.0 - t))).opacity(t),
                ),
            )
        } else {
            card.child(body)
        }
    }

    pub(super) fn render_advanced_box(
        &self,
        key: &'static str,
        title: String,
        cx: &Context<Self>,
        body: impl FnOnce(Div) -> Div,
    ) -> Div {
        let p = cx.palette().clone();
        let open = self.expanded_groups.contains(key);
        let toggle_id = SharedString::from(format!("toggle-{}", key.replace('_', "-")));
        div()
            .rounded(px(12.0))
            .bg(crate::components::tonal_well_bg(&p))
            .flex()
            .flex_col()
            .child(
                div()
                    .id(toggle_id)
                    .px(px(12.0))
                    .py(px(10.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.expanded_groups.remove(key) {
                            this.expanded_groups.insert(key);
                        } else if key == "shortcuts" {
                            this.recording_shortcut = None;
                        }
                        cx.notify();
                    }))
                    .child(
                        div()
                            .text_xs()
                            .font_semibold()
                            .text_color(p.foreground)
                            .child(title),
                    )
                    .child(lucide_icon(
                        if open {
                            "chevron-down"
                        } else {
                            "chevron-right"
                        },
                        px(14.0),
                        p.muted_foreground,
                    )),
            )
            .when(open, |box_el| {
                box_el.child(body(
                    div()
                        .px(px(12.0))
                        .pb(px(12.0))
                        .flex()
                        .flex_col()
                        .gap(px(10.0)),
                ))
            })
    }
}

pub(super) fn subpage_shell(
    scroll_id: &'static str,
    pad: Pixels,
    content: impl FnOnce(Stateful<Div>) -> Stateful<Div>,
    footer: Option<Div>,
) -> Div {
    let inner = content(
        div()
            .w_full()
            .max_w(px(1120.0))
            .mx_auto()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .id((scroll_id, 1usize)),
    );
    let body = div()
        .id(scroll_id)
        .w_full()
        .flex_1()
        .min_h(px(0.0))
        .p(pad)
        .pr(pad + px(6.0))
        .flex()
        .flex_col()
        .child(inner);
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(body.overflow_y_scrollbar())
        .when_some(footer, |page, bar| page.child(bar))
}

pub(super) fn admin_elevation_banner(
    p: &QzyriumPalette,
    state: Entity<AppState>,
    id: &'static str,
    cx: &App,
) -> Div {
    #[cfg(windows)]
    let (banner_text, restart_btn) = {
        let warn_hover = p.warning.opacity(0.86);
        let btn = div()
            .id(id)
            .flex_shrink_0()
            .px(px(10.0))
            .py(px(5.0))
            .rounded(px(6.0))
            .bg(p.warning)
            .text_xs()
            .font_medium()
            .whitespace_nowrap()
            .text_color(p.warning_foreground)
            .cursor_pointer()
            .hover(move |st| st.bg(warn_hover))
            .on_click(move |_, _, cx| {
                state.update(cx, |s, cx| s.restart_as_admin(cx));
            })
            .child(cx.t("common", "restartAsAdministrator"));
        (cx.t("networksettings", "tunRequiresAdmin"), Some(btn))
    };
    #[cfg(not(windows))]
    let (banner_text, restart_btn): (String, Option<Stateful<Div>>) = {
        let _ = (state, id);
        (cx.t("networksettings", "tunRequiresPrivilegesUnix"), None)
    };

    div()
        .flex_shrink_0()
        .w_full()
        .px(px(12.0))
        .py(px(10.0))
        .rounded(px(10.0))
        .bg(crate::theme::mix_hsla(p.warning, 0.15, p.card))
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .child(
            div()
                .flex_1()
                .min_w(px(220.0))
                .flex()
                .items_center()
                .gap(px(8.0))
                .text_xs()
                .text_color(p.warning)
                .child(div().flex_shrink_0().child(lucide_icon(
                    "shield-alert",
                    px(15.0),
                    p.warning,
                )))
                .child(div().flex_1().min_w(px(0.0)).child(banner_text)),
        )
        .when_some(restart_btn, |el, btn| el.child(btn))
}

fn subpage_header_inner(
    p: &QzyriumPalette,
    title: String,
    extra_action: Option<AnyElement>,
    back_label: String,
    on_back: impl Fn(&mut App) + 'static,
) -> Div {
    let back_btn = toolbar_btn(p, "subpage-back-btn", Some("arrow-left"), back_label)
        .on_click(move |_, _, cx| on_back(cx));
    div()
        .flex_shrink_0()
        .flex()
        .items_center()
        .flex_wrap()
        .justify_between()
        .gap(px(14.0))
        .child(page_heading(title, p))
        .child(match extra_action {
            Some(act) => div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .child(act)
                .child(back_btn)
                .into_any_element(),
            None => back_btn.into_any_element(),
        })
}

pub(crate) fn subpage_header(
    p: &QzyriumPalette,
    title: String,
    back_label: String,
    on_back: impl Fn(&mut App) + 'static,
) -> impl IntoElement {
    subpage_header_inner(p, title, None, back_label, on_back)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn subpage_header_with_reset(
    p: &QzyriumPalette,
    title: String,
    reset_id: &'static str,
    reset_label: String,
    confirming: bool,
    cancel_label: String,
    on_request_reset: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_cancel_reset: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_confirm_reset: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    back_label: String,
    on_back: impl Fn(&mut App) + 'static,
) -> impl IntoElement {
    let reset_el = if confirming {
        div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(
                toolbar_btn(
                    p,
                    SharedString::from(format!("{reset_id}-cancel")),
                    None,
                    cancel_label,
                )
                .on_click(on_cancel_reset),
            )
            .child(
                div()
                    .id(SharedString::from(format!("{reset_id}-confirm")))
                    .h(px(30.0))
                    .px(px(10.0))
                    .rounded(px(10.0))
                    .bg(crate::theme::mix_hsla(p.destructive, 0.14, p.card))
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .text_xs()
                    .font_medium()
                    .text_color(p.destructive)
                    .cursor_pointer()
                    .hover({
                        let hover_bg = crate::theme::mix_hsla(p.destructive, 0.22, p.card);
                        move |st| st.bg(hover_bg)
                    })
                    .on_click(on_confirm_reset)
                    .child(lucide_icon("triangle-alert", px(13.0), p.destructive))
                    .child(reset_label),
            )
            .into_any_element()
    } else {
        toolbar_btn(p, reset_id, Some("rotate-ccw"), reset_label)
            .on_click(on_request_reset)
            .into_any_element()
    };
    subpage_header_inner(p, title, Some(reset_el), back_label, on_back)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn subpage_footer_bar(
    p: &QzyriumPalette,
    pad: Pixels,
    notice: Option<String>,
    reset_id: &'static str,
    reset_label: String,
    on_reset: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    save_id: &'static str,
    save_label: String,
    on_save: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    let fg = p.foreground;
    let prim_hover = p.primary.opacity(0.9);
    let reset_btn = div()
        .id(reset_id)
        .flex_shrink_0()
        .whitespace_nowrap()
        .px(px(12.0))
        .py(px(7.0))
        .rounded(px(8.0))
        .bg(p.muted)
        .text_xs()
        .text_color(p.muted_foreground)
        .cursor_pointer()
        .hover(move |st| st.text_color(fg))
        .on_click(on_reset)
        .child(reset_label);
    let save_btn = div()
        .id(save_id)
        .flex_shrink_0()
        .px(px(16.0))
        .py(px(7.0))
        .rounded(px(10.0))
        .bg(p.primary)
        .text_xs()
        .font_medium()
        .whitespace_nowrap()
        .text_color(p.primary_foreground)
        .cursor_pointer()
        .hover(move |st| st.bg(prim_hover))
        .on_click(on_save)
        .child(save_label);
    let bar = div()
        .flex_shrink_0()
        .px(pad)
        .py(px(10.0))
        .border_t_1()
        .border_color(crate::components::divider_color(p))
        .bg(p.card)
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(10.0));
    if let Some(text) = notice {
        bar.child(warning_callout(p, text, true)).child(
            div()
                .min_w(px(0.0))
                .max_w_full()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_end()
                .gap(px(8.0))
                .child(reset_btn)
                .child(save_btn),
        )
    } else {
        bar.child(reset_btn).child(save_btn)
    }
}

pub(super) fn inline_save_btn(
    p: &QzyriumPalette,
    id: &'static str,
    label: String,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let hover_bg = p.primary.opacity(0.9);
    div()
        .id(id)
        .flex_shrink_0()
        .whitespace_nowrap()
        .px(px(12.0))
        .py(px(7.0))
        .rounded(px(7.0))
        .bg(p.primary)
        .text_xs()
        .font_medium()
        .text_color(p.primary_foreground)
        .cursor_pointer()
        .hover(move |st| st.bg(hover_bg))
        .on_click(on_click)
        .child(label)
}
