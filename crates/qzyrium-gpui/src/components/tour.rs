//! TourMascot (theme-adaptive SVG) and TourOverlay ported from `TourMascot.tsx` & `TourOverlay.tsx`.

use crate::assets::register_dynamic_asset;
use crate::components::lucide_icon;
use crate::i18n::ActiveI18n;
use crate::state::AppState;
use crate::theme::{ActiveQzyriumPalette, hsla_to_hex};
use gpui::{
    App, Entity, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    Window, div, prelude::FluentBuilder as _, px, svg,
};
use gpui_component::StyledExt;

/// Render the Qzyrium mascot SVG with theme-adaptive colors substituted into `<defs>`.
pub fn render_tour_mascot(pose: &str, size_px: f32, cx: &App) -> impl IntoElement {
    let p = cx.palette();
    let fur_top = hsla_to_hex(p.mascot_fur_top);
    let fur_bottom = hsla_to_hex(p.mascot_fur_bottom);
    let paws = hsla_to_hex(p.mascot_paws);
    let edge = hsla_to_hex(p.mascot_edge);
    let visor = hsla_to_hex(p.mascot_visor);
    let eye_white = hsla_to_hex(p.mascot_eye_white);
    let glitch = hsla_to_hex(p.mascot_glitch);
    let primary = hsla_to_hex(p.primary);

    let head = "M31 88 21 80 32 75 25 19 67 43 79 35 78 42 100 35 111 40 126 33 124 43 180 23 169 75 182 81 172 89 186 94 169 101 178 108 161 114 165 125 144 127 Q99 150 55 129 L37 131 41 118 24 116 32 105 17 101Z";
    let body = "M65 128 58 144 65 145 53 162 60 161 48 187 58 184 52 205 Q97 219 152 205 L146 190 155 192 146 167 151 170 140 145 145 146 133 127Z";
    let tilt = match pose {
        "confused" => 9,
        "smirk" => -6,
        "navigate" => -4,
        "peace" => 5,
        _ => 0,
    };

    let svg_markup = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 220">
  <defs>
    <linearGradient id="fur" x1="0" y1="0" x2=".8" y2="1">
      <stop offset="0" stop-color="{fur_top}"/>
      <stop offset="1" stop-color="{fur_bottom}"/>
    </linearGradient>
    <linearGradient id="ear" x2="1" y2="1">
      <stop offset="0" stop-color="{glitch}"/>
      <stop offset=".55" stop-color="{primary}"/>
      <stop offset="1" stop-color="{fur_bottom}"/>
    </linearGradient>
  </defs>
  <ellipse cx="103" cy="213" rx="79" ry="5" fill="{primary}" opacity=".14"/>
  <path d="M148 198Q194 201 187 161L179 149 183 143 168 152 174 168Q184 190 150 183Z" fill="url(#fur)" stroke="{edge}" stroke-width="2"/>
  <path d="m177 161 9 3m-10 2 11 3" stroke="{glitch}" stroke-width="2"/>
  <path d="{body}" fill="url(#fur)" stroke="{edge}" stroke-width="2"/>
  <path d="M62 176Q54 180 53 201L50 207Q64 217 85 210L86 190 78 177 74 182 70 174Z" fill="{paws}" stroke="{edge}" stroke-width="1.6"/>
  <path d="M124 184 131 175 136 180 140 176Q152 184 150 202L154 207Q140 217 119 210Z" fill="{paws}" stroke="{edge}" stroke-width="1.6"/>
  <g transform="rotate({tilt} 100 98)">
    <path d="{head}" transform="translate(-1.8 1)" fill="none" stroke="{glitch}" stroke-width="2.3" opacity=".75"/>
    <path d="{head}" transform="translate(1.6 -.6)" fill="none" stroke="{primary}" stroke-width="2.2" opacity=".8"/>
    <path d="{head}" fill="url(#fur)" stroke="{edge}" stroke-width="1.6"/>
    <path d="m32 29 30 22-25 16zm139 4-34 20 27 15z" fill="url(#ear)"/>
    <path d="M47 86 87 96 Q79 118 61 109 49 103 47 86Z" fill="{visor}" stroke="{edge}" stroke-width="1.4"/>
    <path d="M112 96 153 84 Q150 110 131 110 118 108 112 96Z" fill="{visor}" stroke="{edge}" stroke-width="1.4"/>
    <circle cx="67" cy="99" r="6" fill="{eye_white}"/>
    <circle cx="132" cy="98" r="6" fill="{eye_white}"/>
    <circle cx="68" cy="99" r="3" fill="{primary}"/>
    <circle cx="131" cy="98" r="3" fill="{primary}"/>
  </g>
</svg>"##
    );

    let key = format!("dynamic/mascot/{}-{}.svg", pose, primary.trim_start_matches('#'));
    register_dynamic_asset(key.clone(), svg_markup.into_bytes());
    svg()
        .path(key)
        .size(px(size_px))
        .flex_shrink_0()
}

pub fn render_whats_new_dialog(
    state_entity: Entity<AppState>,
    _window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let p = cx.palette().clone();
    if !state_entity.read(cx).whats_new_open {
        return div().hidden().into_any_element();
    }
    let close_ent = state_entity.clone();
    div()
        .id("whats-new-backdrop")
        .absolute()
        .inset_0()
        .bg(gpui::black().opacity(0.55))
        .flex()
        .items_center()
        .justify_center()
        .on_click(move |_, _, cx| {
            close_ent.update(cx, |s, cx| {
                s.whats_new_open = false;
                cx.notify();
            });
        })
        .child(
            div()
                .id("whats-new-card")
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
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_base()
                                .font_semibold()
                                .text_color(p.foreground)
                                .child("What's New in Qzyrium GPUI"),
                        )
                        .child(
                            div()
                                .id("whats-new-close")
                                .p(px(4.0))
                                .cursor_pointer()
                                .on_click({
                                    let c = state_entity.clone();
                                    move |_, _, cx| {
                                        c.update(cx, |s, cx| {
                                            s.whats_new_open = false;
                                            cx.notify();
                                        });
                                    }
                                })
                                .child(lucide_icon("x", px(16.0), p.muted_foreground)),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(p.muted_foreground)
                        .child("• Native GPU-accelerated GPUI interface with zero WebView overhead"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(p.muted_foreground)
                        .child("• Interactive 3D Globe with live proxy route arcs and OKLCH themes"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(p.muted_foreground)
                        .child("• Virtualized Connections & Logs, YAML & Diff editors, Service Checks"),
                ),
        )
        .into_any_element()
}

pub fn render_smart_clipboard_banner(
    state_entity: Entity<AppState>,
    _window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let p = cx.palette().clone();
    let Some(url) = state_entity.read(cx).clipboard_import_url.clone() else {
        return div().hidden().into_any_element();
    };
    let import_ent = state_entity.clone();
    let dismiss_ent = state_entity.clone();
    let url_c = url.clone();

    div()
        .mx(px(16.0))
        .mt(px(12.0))
        .px(px(14.0))
        .py(px(10.0))
        .rounded(px(10.0))
        .bg(p.primary.opacity(0.10))
        .border_1()
        .border_color(p.primary.opacity(0.35))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .text_xs()
                .text_color(p.foreground)
                .overflow_hidden()
                .whitespace_nowrap()
                .child(format!("Subscription link detected in clipboard: {}", url)),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .id("clip-import-btn")
                        .px(px(10.0))
                        .py(px(4.0))
                        .rounded(px(6.0))
                        .bg(p.primary)
                        .text_xs()
                        .font_medium()
                        .text_color(p.primary_foreground)
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            import_ent.update(cx, |s, cx| {
                                s.clipboard_import_url = None;
                                s.add_profile(
                                    qzyrium_core::AddProfileDto {
                                        name: None,
                                        url: Some(url_c.clone()),
                                        profile_type: "remote".into(),
                                        content: None,
                                    },
                                    cx,
                                );
                            });
                        })
                        .child("Import"),
                )
                .child(
                    div()
                        .id("clip-dismiss-btn")
                        .p(px(4.0))
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            dismiss_ent.update(cx, |s, cx| {
                                s.clipboard_import_url = None;
                                cx.notify();
                            });
                        })
                        .child(lucide_icon("x", px(14.0), p.muted_foreground)),
                ),
        )
        .into_any_element()
}

pub fn render_tour_overlay(
    state_entity: Entity<AppState>,
    _window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let p = cx.palette().clone();
    let s = state_entity.read(cx);
    if !s.tour_open {
        return div().hidden().into_any_element();
    }

    let step = s.tour_step;
    let steps = [
        ("smirk", "Welcome to Qzyrium", "Manage Mihomo cores, subscriptions, and traffic routes from one native GPUI interface."),
        ("power", "One-Click Connection", "Use the circular power button on the Home page to start or stop the VPN core."),
        ("navigate", "Live 3D Globe & Routes", "Inspect active proxy routes on the interactive 3D globe or switch to Lite Mode in Settings."),
        ("guard", "Rules & Split Tunneling", "Create custom domain/IP/process rules or edit profile YAML directly with syntax highlighting."),
    ];
    let (pose, title, desc) = steps[step.min(steps.len() - 1)];

    let close_ent = state_entity.clone();
    let prev_ent = state_entity.clone();
    let next_ent = state_entity.clone();

    div()
        .id("tour-overlay-backdrop")
        .absolute()
        .inset_0()
        .bg(gpui::black().opacity(0.65))
        .flex()
        .items_center()
        .justify_center()
        .on_click(move |_, _, cx| {
            close_ent.update(cx, |s, cx| {
                s.tour_open = false;
                cx.notify();
            });
        })
        .child(
            div()
                .id("tour-card")
                .w(px(380.0))
                .p(px(20.0))
                .rounded(px(18.0))
                .bg(p.popover)
                .border_1()
                .border_color(p.border)
                .shadow_lg()
                .flex()
                .flex_col()
                .gap(px(16.0))
                .on_click(|_, _, cx| cx.stop_propagation())
                // Progress bars
                .child(
                    div()
                        .flex()
                        .gap(px(5.0))
                        .children((0..steps.len()).map(|i| {
                            div()
                                .flex_1()
                                .h(px(3.0))
                                .rounded(px(2.0))
                                .bg(if i <= step { p.primary } else { p.muted })
                        })),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(14.0))
                        .child(render_tour_mascot(pose, 64.0, cx))
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .text_base()
                                        .font_semibold()
                                        .text_color(p.popover_foreground)
                                        .child(title),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(p.muted_foreground)
                                        .child(desc),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .id("tour-skip")
                                .px(px(10.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .text_xs()
                                .text_color(p.muted_foreground)
                                .cursor_pointer()
                                .hover(move |st| st.bg(p.muted))
                                .on_click({
                                    let c = state_entity.clone();
                                    move |_, _, cx| {
                                        c.update(cx, |s, cx| {
                                            s.tour_open = false;
                                            cx.notify();
                                        });
                                    }
                                })
                                .child(cx.t("app", "cancel")),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(8.0))
                                .when(step > 0, |row| {
                                    row.child(
                                        div()
                                            .id("tour-prev")
                                            .px(px(12.0))
                                            .py(px(6.0))
                                            .rounded(px(8.0))
                                            .border_1()
                                            .border_color(p.border)
                                            .text_xs()
                                            .cursor_pointer()
                                            .on_click(move |_, _, cx| {
                                                prev_ent.update(cx, |s, cx| {
                                                    s.tour_step = s.tour_step.saturating_sub(1);
                                                    cx.notify();
                                                });
                                            })
                                            .child("Back"),
                                    )
                                })
                                .child(
                                    div()
                                        .id("tour-next")
                                        .px(px(14.0))
                                        .py(px(6.0))
                                        .rounded(px(8.0))
                                        .bg(p.primary)
                                        .text_xs()
                                        .font_medium()
                                        .text_color(p.primary_foreground)
                                        .cursor_pointer()
                                        .on_click(move |_, _, cx| {
                                            next_ent.update(cx, |s, cx| {
                                                if s.tour_step + 1 >= steps.len() {
                                                    s.tour_open = false;
                                                    s.tour_step = 0;
                                                } else {
                                                    s.tour_step += 1;
                                                }
                                                cx.notify();
                                            });
                                        })
                                        .child(if step + 1 >= steps.len() {
                                            "Done"
                                        } else {
                                            "Next"
                                        }),
                                ),
                        ),
                ),
        )
        .into_any_element()
}
