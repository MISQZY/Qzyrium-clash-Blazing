pub mod dialog;
pub mod diff_viewer;
pub mod form;
pub mod globe;
pub mod power_button;
pub mod process_icon;
pub mod sidebar;
pub mod smooth_scroll;
pub mod sysproxy_tun_dialog;
pub mod titlebar;
pub mod toast;
pub mod toolbar;
pub mod tour;

use crate::theme::QzyriumPalette;
use gpui::{
    AnyElement, AnyView, App, Bounds, BoxShadow, ClipboardItem, Corners, Div, ElementId, Entity,
    Hsla, InteractiveElement, IntoElement, LineCap, LineJoin, ObjectFit, ParentElement,
    PathBuilder, PathStyle, Pixels, SharedString, Stateful, StatefulInteractiveElement,
    StrokeOptions, Styled, StyledImage, Window, canvas, div, img, point,
    prelude::FluentBuilder as _, px, size, svg,
};
use gpui_component::StyledExt as _;
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::tooltip::Tooltip;
use qzyrium_core::split_emoji_segments;
use std::collections::HashMap;
use std::path::PathBuf;

/// Right/bottom padding reserving space for `gpui-base`'s 16px overlay scrollbar.
pub const SCROLLBAR_GUTTER: f32 = 18.0;

/// Build a native `gpui_component::tooltip::Tooltip` closure suitable for `.tooltip(...)`.
pub fn app_tooltip(
    text: impl Into<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let label: SharedString = text.into();
    move |window, cx| {
        let max_width = (f32::from(window.viewport_size().width) - 48.).clamp(96., 320.);
        let label = label.clone();
        Tooltip::element(move |_, _| {
            div().flex().flex_col().min_w(px(0.)).max_w(px(max_width - 20.))
                .text_xs().line_height(px(17.)).whitespace_normal().gap(px(3.))
                .children(label.lines().map(|line| {
                    let row = div().max_w(px(max_width - 20.)).whitespace_normal();
                    if !has_flag(line) {
                        return row.child(line.to_owned());
                    }
                    row.flex().flex_wrap().items_center().gap_x(px(4.)).children(
                        line.split_whitespace().map(|word| {
                            if has_flag(word) {
                                flag_text(word)
                            } else {
                                div().max_w(px(max_width - 20.)).whitespace_normal().child(word.to_owned()).into_any_element()
                            }
                        })
                    )
                }))
        }).max_w(px(max_width)).py(px(5.)).build(window, cx)
    }
}

#[inline]
pub(crate) fn hsla_bits(c: Hsla) -> [u32; 4] {
    [c.h.to_bits(), c.s.to_bits(), c.l.to_bits(), c.a.to_bits()]
}

/// Render text with inline Twemoji SVG flag/emoji glyphs (matching Electron `EmojiText.tsx`).
pub fn render_emoji_text(
    text: &str,
    emoji_paths: &HashMap<String, PathBuf>,
    icon_px: f32,
) -> impl IntoElement {
    let mut row = div()
        .flex()
        .items_center()
        .min_w(px(0.0))
        .overflow_hidden()
        .whitespace_nowrap();
    if text.is_ascii() {
        return row.child(div().min_w(px(0.0)).truncate().child(text.to_string()));
    }
    let parts = split_emoji_segments(text);
    for (is_emoji, seg) in parts {
        if is_emoji {
            if let Some(path) = crate::assets::bundled_flag(&seg) {
                row = row.child(
                    img(path).size(px(icon_px)).flex_shrink_0().object_fit(ObjectFit::Contain),
                );
            } else if let Some(path) = emoji_paths.get(&seg) {
                row = row.child(
                    img(path.clone())
                        .size(px(icon_px))
                        .flex_shrink_0()
                        .object_fit(ObjectFit::Contain),
                );
            } else {
                row = row.child(
                    div()
                        .flex_shrink_0()
                        .child(qzyrium_core::converter::flag_code(&seg).unwrap_or(seg)),
                );
            }
        } else {
            row = row.child(div().min_w(px(0.)).truncate().child(seg));
        }
    }
    row
}

pub fn has_flag(text: &str) -> bool {
    text.chars().any(|c| matches!(c, '\u{1f1e6}'..='\u{1f1ff}' | '\u{1f3f3}' | '\u{1f3f4}'))
}

/// Preserve native paragraph layout when a label needs no embedded flag.
pub fn flag_text(text: &str) -> gpui::AnyElement {
    if !has_flag(text) {
        return text.to_owned().into_any_element();
    }
    render_emoji_text(text, &HashMap::new(), 13.0).into_any_element()
}

/// Multi-line wrapping variant of `flag_text` so messages/errors containing flags
/// wrap naturally instead of collapsing onto a single clipped line.
pub fn flag_text_wrap(text: &str) -> gpui::AnyElement {
    if !has_flag(text) {
        return text.to_owned().into_any_element();
    }
    div()
        .flex()
        .flex_col()
        .min_w(px(0.0))
        .max_w_full()
        .gap(px(2.0))
        .children(text.lines().map(|line| {
            if !has_flag(line) {
                return div()
                    .min_w(px(0.0))
                    .max_w_full()
                    .whitespace_normal()
                    .child(line.to_owned())
                    .into_any_element();
            }
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .min_w(px(0.0))
                .max_w_full()
                .gap_x(px(4.0))
                .children(line.split_whitespace().map(|word| {
                    if has_flag(word) {
                        div()
                            .max_w_full()
                            .min_w(px(0.0))
                            .child(flag_text(word))
                            .into_any_element()
                    } else {
                        div()
                            .min_w(px(0.0))
                            .max_w_full()
                            .whitespace_normal()
                            .child(word.to_owned())
                            .into_any_element()
                    }
                }))
                .into_any_element()
        }))
        .into_any_element()
}

/// Invisible overlay probe that records its parent element's exact window bounds
/// for the interactive onboarding Tour spotlight cutout. Zero cost when `active` is false.
pub fn tour_target_probe(name: &'static str, active: bool) -> impl IntoElement {
    div().absolute().inset_0().when(active, |el| {
        el.child(
            canvas(
                |bounds, _window, _cx| bounds,
                move |bounds, _, _window, _cx| {
                    crate::components::tour::record_tour_target(name, bounds);
                },
            )
            .size_full(),
        )
    })
}

/// GPU-painted circular spinner matching Electron `.latency-loader` (`12px` ring + spinning arc).
pub fn render_latency_spinner(color: Hsla, size_px: f32, phase_rad: f32) -> impl IntoElement {
    let track = color.opacity(0.2);
    canvas(
        |_bounds, _window, _cx| {},
        move |bounds: Bounds<Pixels>, _, window, _cx| {
            let cx_f: f32 = f32::from(bounds.origin.x) + f32::from(bounds.size.width) * 0.5;
            let cy_f: f32 = f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;

            let stroke_w = (size_px * 0.125).clamp(1.5, 2.0);
            let r = ((size_px - stroke_w) * 0.5).max(2.0);

            // Track ring (full 360°)
            let mut track_pb = PathBuilder::stroke(px(stroke_w));
            let segs = 24usize;
            for i in 0..=segs {
                let a = (i as f32 / segs as f32) * std::f32::consts::TAU;
                let pt = point(px(cx_f + r * a.cos()), px(cy_f + r * a.sin()));
                if i == 0 {
                    track_pb.move_to(pt);
                } else {
                    track_pb.line_to(pt);
                }
            }
            if let Ok(path) = track_pb.build() {
                window.paint_path(path, track);
            }

            // Active spinning arc (115°)
            let arc_len = std::f32::consts::FRAC_PI_2;
            let arc_segs = 12usize;
            let mut arc_pb = PathBuilder::stroke(px(stroke_w));
            for i in 0..=arc_segs {
                let a = phase_rad + (i as f32 / arc_segs as f32) * arc_len;
                let pt = point(px(cx_f + r * a.cos()), px(cy_f + r * a.sin()));
                if i == 0 {
                    arc_pb.move_to(pt);
                } else {
                    arc_pb.line_to(pt);
                }
            }
            if let Ok(path) = arc_pb.build() {
                window.paint_path(path, color);
            }
        },
    )
    .size(px(size_px))
    .flex_shrink_0()
}

pub(crate) const DIALOG_DURATION: Duration = Duration::from_millis(180);

fn dialog_opacity(t: f32, closing: bool) -> (f32, f32) {
    let progress = if closing {
        1.0 - ease_out(t)
    } else {
        ease_ui(t)
    };
    // Keep the panel nearly opaque while opening so GPUI's per-child opacity
    // does not bleed bright background content through the modal frame.
    let panel = if closing {
        progress
    } else {
        0.90 + 0.10 * progress
    };
    (panel, progress)
}

pub fn modal_backdrop(
    id: &'static str,
    closing_id: Option<&str>,
    panel: impl IntoElement + Styled + 'static,
) -> Stateful<gpui::Div> {
    modal_backdrop_at(id, closing_id, 0.0, panel)
}

/// Root-level modal backdrop that starts below the 37px TitleBar so window controls stay accessible.
pub fn root_modal_backdrop(
    id: &'static str,
    closing_id: Option<&str>,
    panel: impl IntoElement + Styled + 'static,
) -> Stateful<gpui::Div> {
    modal_backdrop_at(id, closing_id, 37.0, panel)
}

fn modal_backdrop_at(
    id: &'static str,
    closing_id: Option<&str>,
    top_inset: f32,
    panel: impl IntoElement + Styled + 'static,
) -> Stateful<gpui::Div> {
    let closing = closing_id == Some(id);
    div()
        .id(id)
        .absolute()
        .top(px(top_inset))
        .left_0()
        .right_0()
        .bottom_0()
        .overflow_hidden()
        .occlude()
        .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .p(px(16.0))
        .flex()
        .items_center()
        .justify_center()
        .child(modal_dim(closing))
        .child(if reduced_motion() {
            panel.into_any_element()
        } else {
            panel
                .with_animation(
                    if closing { "panel-out" } else { "panel-in" },
                    Animation::new(DIALOG_DURATION),
                    move |el, t| {
                        let (panel_alpha, progress) = dialog_opacity(t, closing);
                        el.relative()
                            .top(px(8.0 * (1.0 - progress)))
                            .opacity(panel_alpha)
                    },
                )
                .into_any_element()
        })
        .when(closing, |el| el.child(div().absolute().inset_0().occlude()))
}

pub fn modal_dim(closing: bool) -> impl IntoElement {
    let dim = div().absolute().inset_0().bg(gpui::black().opacity(0.7));
    if reduced_motion() {
        return dim.into_any_element();
    }
    dim.with_animation(
        if closing { "dim-out" } else { "dim-in" },
        Animation::new(DIALOG_DURATION),
        move |el, t| el.opacity(dialog_opacity(t, closing).1),
    )
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dialog_opacity_animates_open_and_close_cleanly() {
        assert_eq!(dialog_opacity(0., false), (0.90, 0.));
        assert_eq!(dialog_opacity(1., false), (1., 1.));
        let (mid_panel, mid_overlay) = dialog_opacity(0.5, false);
        assert!((0.90..=1.0).contains(&mid_panel));
        assert!(mid_overlay > 0.5);
        assert_eq!(dialog_opacity(0., true), (1., 1.));
        assert_eq!(dialog_opacity(1., true), (0., 0.));
    }

    #[test]
    fn checkbox_stroke_points_draws_progressively() {
        assert_eq!(checkbox_stroke_points(0.0), None);
        let (a, b, c) = checkbox_stroke_points(0.17).expect("first leg");
        assert_eq!(a, [0.25, 0.52]);
        assert!((b[0] - 0.34).abs() < 1e-4 && (b[1] - 0.605).abs() < 1e-4);
        assert_eq!(c, None);
        let (a, b, c) = checkbox_stroke_points(1.0).expect("full mark");
        assert_eq!(a, [0.25, 0.52]);
        assert_eq!(b, [0.43, 0.69]);
        assert_eq!(c, Some([0.76, 0.34]));
    }

    #[test]
    fn linux_animation_and_power_parsers_handle_valid_and_invalid_inputs() {
        assert!(parse_gtk_animations_disabled(
            "[Settings]\ngtk-enable-animations=0\n"
        ));
        assert!(parse_gtk_animations_disabled(
            "# comment\n  GTK-Enable-Animations = false \n"
        ));
        assert!(!parse_gtk_animations_disabled(
            "; gtk-enable-animations=0\ngtk-enable-animations=1\n"
        ));
        assert!(!parse_gtk_animations_disabled("gtk-enable-animations=true\n"));
        assert!(!parse_gtk_animations_disabled(""));

        assert!(parse_kde_animations_disabled(
            "[KDE]\nAnimationDurationFactor=0\n"
        ));
        assert!(parse_kde_animations_disabled(
            "animationdurationfactor = 0.0\n"
        ));
        assert!(parse_kde_animations_disabled(
            "AnimationDurationFactor=-1\n"
        ));
        assert!(!parse_kde_animations_disabled(
            "# AnimationDurationFactor=0\nAnimationDurationFactor=0.5\n"
        ));
        assert!(!parse_kde_animations_disabled(
            "AnimationDurationFactor=abc\n"
        ));

        assert!(parse_linux_platform_profile_low_power("low-power\n"));
        assert!(parse_linux_platform_profile_low_power("  LOW-POWER  "));
        assert!(!parse_linux_platform_profile_low_power("balanced\n"));
        assert!(!parse_linux_platform_profile_low_power("performance\n"));
        assert!(!parse_linux_platform_profile_low_power(""));

        assert!(is_linux_battery_low_discharging("Discharging\n", "20\n"));
        assert!(is_linux_battery_low_discharging("discharging", "5"));
        assert!(!is_linux_battery_low_discharging("Discharging", "21"));
        assert!(!is_linux_battery_low_discharging("Charging", "10"));
        assert!(!is_linux_battery_low_discharging("Full", "100"));
        assert!(!is_linux_battery_low_discharging("Discharging", "invalid"));
    }
}

/// Render any Lucide SVG icon from `gpui-kit-assets` (`icons/<name>.svg`).
pub fn lucide_icon(name: &str, size: Pixels, color: Hsla) -> impl IntoElement {
    svg()
        .path(format!("icons/{}.svg", name))
        .size(size)
        .flex_shrink_0()
        .text_color(color)
}

/// Clean borderless switch matching Android `DesktopSwitch` (`36x20px` pill, `16px` thumb).
pub fn render_switch_visual(checked: bool, p: &QzyriumPalette) -> impl IntoElement {
    SwitchVisual {
        checked,
        track: [tonal_control_bg(p), p.primary],
        thumb: [p.muted_foreground, p.primary_foreground],
    }
}

#[derive(IntoElement)]
struct SwitchVisual {
    checked: bool,
    track: [Hsla; 2],
    thumb: [Hsla; 2],
}

impl RenderOnce for SwitchVisual {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // Parent controls have distinct element IDs. Keep progress local to each switch.
        let target = if self.checked { 1.0 } else { 0.0 };
        let now = Instant::now();
        let state = window.use_keyed_state("switch-motion", cx, |_, _| (target, target, now));
        let (from, to, start) = *state.read(cx);
        let t = (now.duration_since(start).as_secs_f32() / 0.15).min(1.);
        let progress = if reduced_motion() {
            target
        } else {
            from + (to - from) * cubic_bezier(t, 0.4, 0., 0.2, 1.)
        };
        if to != target {
            state.update(cx, |v, _| *v = (progress, target, now));
        }
        if progress != target {
            window.request_animation_frame();
        }
        div()
            .w(px(36.))
            .h(px(20.))
            .rounded_full()
            .flex_shrink_0()
            .bg(crate::theme::mix_hsla(
                self.track[1],
                progress,
                self.track[0],
            ))
            .flex()
            .items_center()
            .child(
                div()
                    .size(px(16.))
                    .rounded_full()
                    .bg(crate::theme::mix_hsla(
                        self.thumb[1],
                        progress,
                        self.thumb[0],
                    ))
                    .ml(px(2. + 16. * progress)),
            )
    }
}

/// Theme-matched animated checkbox (`16×16px` rounded square with rounded vector checkmark).
pub fn render_checkbox_visual(checked: bool, p: &QzyriumPalette) -> impl IntoElement {
    render_checkbox_visual_sized(checked, 16.0, p)
}

type StrokePt = [f32; 2];
type CheckboxStroke = (StrokePt, StrokePt, Option<StrokePt>);

fn checkbox_stroke_points(draw: f32) -> Option<CheckboxStroke> {
    if draw <= 0.01 {
        return None;
    }
    let p0 = [0.25_f32, 0.52];
    let p1 = [0.43_f32, 0.69];
    let p2 = [0.76_f32, 0.34];
    let split = 0.34_f32;
    if draw <= split {
        let u = (draw / split).clamp(0.0, 1.0);
        Some((
            p0,
            [p0[0] + (p1[0] - p0[0]) * u, p0[1] + (p1[1] - p0[1]) * u],
            None,
        ))
    } else {
        let u = ((draw - split) / (1.0 - split)).clamp(0.0, 1.0);
        Some((
            p0,
            p1,
            Some([p1[0] + (p2[0] - p1[0]) * u, p1[1] + (p2[1] - p1[1]) * u]),
        ))
    }
}

/// Theme-matched animated checkbox with configurable square edge length in pixels.
pub fn render_checkbox_visual_sized(
    checked: bool,
    box_px: f32,
    p: &QzyriumPalette,
) -> impl IntoElement {
    let border_alpha = if p.mode == crate::theme::ThemeModeKind::Dark {
        0.26
    } else {
        0.22
    };
    CheckboxVisual {
        checked,
        box_px,
        bg: [tonal_well_bg(p), p.primary],
        border: [p.foreground.opacity(border_alpha), p.primary],
        check: p.primary_foreground,
    }
}

#[derive(IntoElement)]
struct CheckboxVisual {
    checked: bool,
    box_px: f32,
    bg: [Hsla; 2],
    border: [Hsla; 2],
    check: Hsla,
}

impl RenderOnce for CheckboxVisual {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let target = if self.checked { 1.0 } else { 0.0 };
        let now = Instant::now();
        let state = window.use_keyed_state("checkbox-motion", cx, |_, _| (target, target, now));
        let (from, to, start) = *state.read(cx);
        let t = (now.duration_since(start).as_secs_f32() / 0.14).min(1.);
        let progress = if reduced_motion() {
            target
        } else {
            from + (to - from) * cubic_bezier(t, 0.4, 0., 0.2, 1.)
        };
        if to != target {
            state.update(cx, |v, _| *v = (progress, target, now));
        }
        if progress != target {
            window.request_animation_frame();
        }
        let radius = if self.box_px <= 14.5 { 4.0 } else { 5.0 };
        let draw = ((progress - 0.12) / 0.88).clamp(0.0, 1.0);
        let alpha = (progress * 1.4).clamp(0.0, 1.0);
        let check_color = self.check;
        div()
            .size(px(self.box_px))
            .rounded(px(radius))
            .flex_shrink_0()
            .border_1()
            .border_color(crate::theme::mix_hsla(
                self.border[1],
                progress,
                self.border[0],
            ))
            .bg(crate::theme::mix_hsla(self.bg[1], progress, self.bg[0]))
            .flex()
            .items_center()
            .justify_center()
            .when(progress > 0.05, |el| {
                el.child(
                    canvas(
                        |_, _, _| {},
                        move |bounds: Bounds<Pixels>, _, window, _| {
                            let Some((a, b, c)) = checkbox_stroke_points(draw) else {
                                return;
                            };
                            let ox: f32 = bounds.origin.x.into();
                            let oy: f32 = bounds.origin.y.into();
                            let s: f32 = bounds.size.width.min(bounds.size.height).into();
                            let line_width = (s * 0.145).clamp(1.8, 2.3);
                            let mut pb = PathBuilder::default().with_style(PathStyle::Stroke(
                                StrokeOptions {
                                    line_width,
                                    line_cap: LineCap::Round,
                                    line_join: LineJoin::Round,
                                    ..Default::default()
                                },
                            ));
                            pb.move_to(point(px(ox + s * a[0]), px(oy + s * a[1])));
                            pb.line_to(point(px(ox + s * b[0]), px(oy + s * b[1])));
                            if let Some(end) = c {
                                pb.line_to(point(px(ox + s * end[0]), px(oy + s * end[1])));
                            }
                            if let Ok(path) = pb.build() {
                                window.paint_path(path, check_color.opacity(alpha));
                            }
                        },
                    )
                    .size_full(),
                )
            })
    }
}

/// Paint subtle top-right & bottom-left emerald ambient radial glows matching
/// Electron `.app-main::before` / `.app-main::after` (`--glow-secondary`).
/// Uses GPUI's native hardware Gaussian `paint_shadows` inside `paint_layer`
/// (2 primitives total instead of 12 giant overlapping quads -> zero overdraw).
pub fn render_ambient_glows(glow_color: Hsla) -> impl IntoElement {
    canvas(
        |_bounds, _window, _cx| {},
        move |bounds: Bounds<Pixels>, _, window, _cx| {
            let w: f32 = bounds.size.width.into();
            let h: f32 = bounds.size.height.into();
            if w < 80.0 || h < 80.0 {
                return;
            }
            let ox: f32 = bounds.origin.x.into();
            let oy: f32 = bounds.origin.y.into();

            let gw = (w * 0.72).clamp(320.0, 960.0);
            let gh = 340.0_f32;
            let rad = (gh * 0.5).min(gw * 0.5);

            window.paint_layer(|window| {
                // Top-right soft diagonal ambient glow (matching Electron `.app-main::before`:
                // `radial-gradient(ellipse 70% 100% at 100% 0%, var(--glow-secondary) 0%, transparent 75%)`)
                let tr_bounds = Bounds::new(
                    point(px(ox + w - gw * 0.52), px(oy - gh * 0.52)),
                    size(px(gw * 1.04), px(gh * 1.04)),
                );
                window.paint_drop_shadows(
                    tr_bounds,
                    Corners::all(px(rad)),
                    &[BoxShadow {
                        color: glow_color,
                        offset: point(px(0.0), px(0.0)),
                        blur_radius: px(160.0),
                        spread_radius: px(0.0),
                        inset: false,
                    }],
                );

                // Bottom-left soft diagonal ambient glow (matching Electron `.app-main::after`:
                // `radial-gradient(ellipse 70% 100% at 0% 100%, var(--glow-secondary) 0%, transparent 75%)`)
                let bl_bounds = Bounds::new(
                    point(px(ox - gw * 0.52), px(oy + h - gh * 0.52)),
                    size(px(gw * 1.04), px(gh * 1.04)),
                );
                window.paint_drop_shadows(
                    bl_bounds,
                    Corners::all(px(rad)),
                    &[BoxShadow {
                        color: glow_color,
                        offset: point(px(0.0), px(0.0)),
                        blur_radius: px(160.0),
                        spread_radius: px(0.0),
                        inset: false,
                    }],
                );
            });
        },
    )
    .absolute()
    .inset_0()
}
use gpui::{Animation, AnimationExt, RenderOnce, Transformation, percentage};
use std::time::{Duration, Instant};

#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
fn parse_gtk_animations_disabled(contents: &str) -> bool {
    contents.lines().any(|raw| {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            return false;
        }
        let Some((key, value)) = line.split_once('=') else {
            return false;
        };
        if !key.trim().eq_ignore_ascii_case("gtk-enable-animations") {
            return false;
        }
        let v = value.trim();
        v == "0" || v.eq_ignore_ascii_case("false")
    })
}

#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
fn parse_kde_animations_disabled(contents: &str) -> bool {
    contents.lines().any(|raw| {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            return false;
        }
        let Some((key, value)) = line.split_once('=') else {
            return false;
        };
        if !key.trim().eq_ignore_ascii_case("AnimationDurationFactor") {
            return false;
        }
        value
            .trim()
            .parse::<f32>()
            .ok()
            .is_some_and(|factor| factor.is_finite() && factor <= 0.0)
    })
}

#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
fn parse_linux_platform_profile_low_power(contents: &str) -> bool {
    contents.trim().eq_ignore_ascii_case("low-power")
}

#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
fn is_linux_battery_low_discharging(status: &str, capacity: &str) -> bool {
    status.trim().eq_ignore_ascii_case("discharging")
        && capacity.trim().parse::<u32>().ok().is_some_and(|c| c <= 20)
}

pub fn reduced_motion() -> bool {
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{
            SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
        };
        static REDUCED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *REDUCED.get_or_init(|| {
            let mut enabled = 1i32;
            // SPI_GETCLIENTAREAANIMATION writes one Win32 BOOL.
            unsafe {
                SystemParametersInfoW(
                    SPI_GETCLIENTAREAANIMATION,
                    0,
                    Some(std::ptr::addr_of_mut!(enabled).cast()),
                    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
                )
            }
            .is_ok()
                && enabled == 0
        })
    }
    #[cfg(target_os = "linux")]
    {
        static REDUCED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *REDUCED.get_or_init(|| {
            if let Ok(val) = std::env::var("GTK_ENABLE_ANIMATIONS") {
                let v = val.trim();
                if v == "0" || v.eq_ignore_ascii_case("false") {
                    return true;
                }
            }
            let config_root = std::env::var_os("XDG_CONFIG_HOME")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .or_else(|| {
                    std::env::var_os("HOME")
                        .filter(|v| !v.is_empty())
                        .map(|h| PathBuf::from(h).join(".config"))
                });
            let Some(root) = config_root else {
                return false;
            };
            for rel in ["gtk-4.0/settings.ini", "gtk-3.0/settings.ini"] {
                if let Ok(text) = std::fs::read_to_string(root.join(rel)) {
                    if parse_gtk_animations_disabled(&text) {
                        return true;
                    }
                }
            }
            if let Ok(text) = std::fs::read_to_string(root.join("kdeglobals")) {
                if parse_kde_animations_disabled(&text) {
                    return true;
                }
            }
            false
        })
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    false
}

/// Returns `true` when OS battery/energy saver mode is active (cached for 10s).
pub fn power_saver_active() -> bool {
    #[cfg(windows)]
    {
        use std::sync::{Mutex, OnceLock};
        use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

        static CACHE: OnceLock<Mutex<(Instant, bool)>> = OnceLock::new();
        const TTL: Duration = Duration::from_secs(10);

        let now = Instant::now();
        let cache = CACHE.get_or_init(|| {
            let mut status = SYSTEM_POWER_STATUS::default();
            let saver = unsafe { GetSystemPowerStatus(&mut status) }.is_ok()
                && status.SystemStatusFlag != 0;
            Mutex::new((now, saver))
        });
        let Ok(mut guard) = cache.lock() else {
            return false;
        };
        if now.duration_since(guard.0) >= TTL {
            let mut status = SYSTEM_POWER_STATUS::default();
            let saver = unsafe { GetSystemPowerStatus(&mut status) }.is_ok()
                && status.SystemStatusFlag != 0;
            *guard = (now, saver);
        }
        guard.1
    }
    #[cfg(target_os = "linux")]
    {
        use std::sync::{Mutex, OnceLock};

        fn probe_linux_power_saver() -> bool {
            if let Ok(profile) = std::fs::read_to_string("/sys/firmware/acpi/platform_profile") {
                if parse_linux_platform_profile_low_power(&profile) {
                    return true;
                }
            }
            let Ok(entries) = std::fs::read_dir("/sys/class/power_supply") else {
                return false;
            };
            for entry in entries.flatten() {
                let name = entry.file_name();
                if !name.to_string_lossy().starts_with("BAT") {
                    continue;
                }
                let path = entry.path();
                let Ok(status) = std::fs::read_to_string(path.join("status")) else {
                    continue;
                };
                let Ok(capacity) = std::fs::read_to_string(path.join("capacity")) else {
                    continue;
                };
                if is_linux_battery_low_discharging(&status, &capacity) {
                    return true;
                }
            }
            false
        }

        static CACHE: OnceLock<Mutex<(Instant, bool)>> = OnceLock::new();
        const TTL: Duration = Duration::from_secs(10);

        let now = Instant::now();
        let cache = CACHE.get_or_init(|| Mutex::new((now, probe_linux_power_saver())));
        let Ok(mut guard) = cache.lock() else {
            return false;
        };
        if now.duration_since(guard.0) >= TTL {
            *guard = (now, probe_linux_power_saver());
        }
        guard.1
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    false
}

pub fn cubic_bezier(t: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    if t <= 0. || t >= 1. {
        return t.clamp(0., 1.);
    }
    let curve = |u: f32, a: f32, b: f32| {
        let v = 1. - u;
        u * (3. * v * (v * a + u * b) + u * u)
    };
    // CSS time is the x coordinate, so invert it before evaluating y.
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..16 {
        let mid = (lo + hi) * 0.5;
        if curve(mid, x1, x2) < t {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    curve((lo + hi) * 0.5, y1, y2)
}

pub fn ease_ui(t: f32) -> f32 {
    cubic_bezier(t, 0.22, 1., 0.36, 1.)
}

/// One-shot fade + subtle vertical slide entrance respecting `reduced_motion()`.
/// Positive `offset_y` slides up from below; negative `offset_y` reveals downward.
pub fn animate_enter(
    id: impl Into<ElementId>,
    offset_y: f32,
    ms: u64,
    el: Div,
) -> AnyElement {
    if reduced_motion() {
        return el.into_any_element();
    }
    el.relative()
        .with_animation(
            id,
            Animation::new(Duration::from_millis(ms)).with_easing(ease_ui),
            move |el, t| el.top(px(offset_y * (1.0 - t))).opacity(0.88 + 0.12 * t),
        )
        .into_any_element()
}

/// Standard CSS `ease-out` curve (`cubic-bezier(0, 0, 0.58, 1)`).
pub fn ease_out(t: f32) -> f32 {
    cubic_bezier(t, 0.0, 0.0, 0.58, 1.0)
}

/// Standard CSS `ease-in-out` curve (`cubic-bezier(0.42, 0, 0.58, 1)`).
pub fn ease_in_out(t: f32) -> f32 {
    cubic_bezier(t, 0.42, 0.0, 0.58, 1.0)
}

/// Smooth breathing opacity pulse (`0.25..=0.95`) repeating every `period_secs`.
pub fn pulse_alpha(elapsed_secs: f32, period_secs: f32) -> f32 {
    if period_secs <= 0.0 {
        return 1.0;
    }
    let half = period_secs * 0.5;
    let phase = 1.0 - (elapsed_secs.rem_euclid(period_secs) / half - 1.0).abs();
    0.25 + 0.70 * ease_in_out(phase)
}

/// Copy `text` to the system clipboard and push an informational toast notification.
pub fn copy_with_toast(
    state: &Entity<crate::state::AppState>,
    text: impl Into<String>,
    toast_msg: impl Into<String>,
    cx: &mut App,
) {
    cx.write_to_clipboard(ClipboardItem::new_string(text.into()));
    let msg = toast_msg.into();
    state.update(cx, |s, cx| {
        s.push_toast(msg, crate::state::ToastKind::Info, cx);
    });
}

/// Copy `text` to the system clipboard, mark `feedback_key` as freshly copied for 1.5s,
/// and push an informational toast notification.
pub fn copy_with_feedback(
    state: &Entity<crate::state::AppState>,
    feedback_key: impl Into<String>,
    text: impl Into<String>,
    toast_msg: impl Into<String>,
    cx: &mut App,
) {
    cx.write_to_clipboard(ClipboardItem::new_string(text.into()));
    let key = feedback_key.into();
    let msg = toast_msg.into();
    state.update(cx, |s, cx| {
        s.mark_copied(key, cx);
        s.push_toast(msg, crate::state::ToastKind::Info, cx);
    });
}

/// Centered empty-state placeholder with optional circular icon badge, subtitle, and action CTA.
pub fn empty_state(
    p: &QzyriumPalette,
    icon: &str,
    icon_badge: bool,
    title: impl Into<String>,
    subtitle: Option<String>,
    action: Option<AnyElement>,
) -> Div {
    div()
        .flex_1()
        .min_w(px(0.0))
        .min_h(px(0.0))
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .p(px(32.0))
        .gap(px(10.0))
        .child(if icon_badge {
            div()
                .size(px(48.0))
                .rounded_full()
                .bg(p.card)
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .child(lucide_icon(icon, px(22.0), p.muted_foreground))
                .into_any_element()
        } else {
            lucide_icon(icon, px(32.0), p.muted_foreground).into_any_element()
        })
        .child(
            div()
                .text_sm()
                .font_semibold()
                .text_center()
                .text_color(p.foreground)
                .child(title.into()),
        )
        .when_some(subtitle.filter(|s| !s.is_empty()), |el, sub| {
            el.child(
                div()
                    .text_xs()
                    .text_center()
                    .text_color(p.muted_foreground)
                    .child(sub),
            )
        })
        .when_some(action, |el, act| el.child(div().mt(px(4.0)).child(act)))
}

/// Subtle circular `?` icon that shows an explanatory tooltip on hover.
pub fn info_tooltip_icon(
    p: &QzyriumPalette,
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
) -> Stateful<Div> {
    let fg_hover = p.foreground;
    div()
        .id(id)
        .flex_shrink_0()
        .p(px(2.0))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(move |st| st.bg(fg_hover.opacity(0.08)))
        .tooltip(app_tooltip(text))
        .child(lucide_icon(
            "circle-question-mark",
            px(13.0),
            p.muted_foreground.opacity(0.65),
        ))
}

/// Wrap `inner` in an occluding fixed-height vertical scroll container only when `should_scroll` is true.
pub fn maybe_scroll_box(
    wrap_id: impl Into<ElementId>,
    scroll_id: impl Into<ElementId>,
    should_scroll: bool,
    height: Pixels,
    inner: Div,
) -> AnyElement {
    if should_scroll {
        div()
            .id(wrap_id)
            .w_full()
            .min_w(px(0.0))
            .min_h(px(0.0))
            .h(height)
            .occlude()
            .child(
                inner
                    .min_w(px(0.0))
                    .min_h(px(0.0))
                    .h(height)
                    .pr(px(SCROLLBAR_GUTTER))
                    .overflow_y_scrollbar()
                    .id(scroll_id),
            )
            .into_any_element()
    } else {
        inner.into_any_element()
    }
}

/// Render either a continuously spinning icon or a static Lucide icon depending on `spinning`.
/// When `active` is false (e.g. window unfocused), renders the static icon to avoid idle GPU frames.
pub fn spinning_icon(
    id: impl Into<ElementId>,
    name: &str,
    spinning: bool,
    size: Pixels,
    color: Hsla,
    active: bool,
) -> AnyElement {
    if spinning {
        rotating_icon(id, name, size, color, active).into_any_element()
    } else {
        lucide_icon(name, size, color).into_any_element()
    }
}

/// Semantic visual tone for compact inline badges.
#[derive(Clone, Copy, PartialEq)]
pub enum BadgeTone {
    Muted,
    MutedSubtle,
    Primary,
    Success,
    Warning,
    Destructive,
    Custom(Hsla, Hsla),
}

impl From<(Hsla, Hsla)> for BadgeTone {
    fn from((bg, fg): (Hsla, Hsla)) -> Self {
        Self::Custom(bg, fg)
    }
}

/// Compact borderless inline pill badge accepting any `IntoElement` child.
pub fn badge_pill_el(
    p: &QzyriumPalette,
    child: impl IntoElement,
    tone: BadgeTone,
    monospace: bool,
) -> Div {
    let (bg, fg) = match tone {
        BadgeTone::Muted => (tonal_control_bg(p), p.foreground),
        BadgeTone::MutedSubtle => (tonal_control_bg(p), p.muted_foreground),
        BadgeTone::Primary => (p.primary.opacity(0.14), p.primary),
        BadgeTone::Success => (p.success.opacity(0.14), p.success),
        BadgeTone::Warning => (p.warning.opacity(0.14), p.warning),
        BadgeTone::Destructive => (p.destructive.opacity(0.14), p.destructive),
        BadgeTone::Custom(bg, fg) => (bg, fg),
    };
    div()
        .flex_shrink_0()
        .px(px(7.0))
        .py(px(2.0))
        .rounded(px(6.0))
        .bg(bg)
        .text_size(px(10.0))
        .whitespace_nowrap()
        .text_color(fg)
        .when(monospace, |el| {
            el.font_family(crate::theme::default_mono_font_family())
        })
        .child(child)
}

/// Compact inline pill badge with semantic tone and optional monospace font.
pub fn badge_pill(
    p: &QzyriumPalette,
    label: impl Into<String>,
    tone: BadgeTone,
    monospace: bool,
) -> Div {
    badge_pill_el(p, label.into(), tone, monospace)
}

/// Subtle hairline border for cards/dialogs that never crushes already-translucent dark borders.
pub fn card_border_color(p: &QzyriumPalette) -> Hsla {
    if p.border.a < 0.5 {
        p.border
    } else if p.mode == crate::theme::ThemeModeKind::Dark {
        p.border.opacity(0.55)
    } else {
        p.border.opacity(0.72)
    }
}

/// Quiet hairline divider between rows and sections with consistent visibility across dark and light themes.
pub fn divider_color(p: &QzyriumPalette) -> Hsla {
    if p.mode == crate::theme::ThemeModeKind::Dark {
        p.foreground.opacity(0.09)
    } else {
        p.foreground.opacity(0.08)
    }
}

/// Interactive tonal surface fill (select triggers, action pills, secondary buttons, switches)
/// guaranteed to separate clearly from `p.card` on dark, OLED, and light themes.
pub fn tonal_control_bg(p: &QzyriumPalette) -> Hsla {
    let is_dark = p.mode == crate::theme::ThemeModeKind::Dark;
    let base = crate::theme::mix_hsla(p.secondary, 0.70, p.card);
    crate::theme::mix_hsla(p.foreground, if is_dark { 0.075 } else { 0.055 }, base)
}

/// Hover fill for interactive tonal controls.
pub fn tonal_control_hover_bg(p: &QzyriumPalette) -> Hsla {
    let is_dark = p.mode == crate::theme::ThemeModeKind::Dark;
    let base = crate::theme::mix_hsla(p.secondary, 0.70, p.card);
    crate::theme::mix_hsla(p.foreground, if is_dark { 0.135 } else { 0.115 }, base)
}

/// Active/pressed fill for interactive tonal controls.
pub fn tonal_control_active_bg(p: &QzyriumPalette) -> Hsla {
    let is_dark = p.mode == crate::theme::ThemeModeKind::Dark;
    let base = crate::theme::mix_hsla(p.secondary, 0.70, p.card);
    crate::theme::mix_hsla(p.foreground, if is_dark { 0.185 } else { 0.16 }, base)
}

/// Soft nested surface well inside cards/dialogs (details sections, service check rows, info banners).
pub fn tonal_well_bg(p: &QzyriumPalette) -> Hsla {
    let is_dark = p.mode == crate::theme::ThemeModeKind::Dark;
    crate::theme::mix_hsla(p.foreground, if is_dark { 0.055 } else { 0.050 }, p.card)
}

/// Recessed track background for segmented controls that stays distinct on both `p.background` and `p.card`.
pub fn tonal_track_bg(p: &QzyriumPalette) -> Hsla {
    let is_dark = p.mode == crate::theme::ThemeModeKind::Dark;
    crate::theme::mix_hsla(p.foreground, if is_dark { 0.025 } else { 0.095 }, p.card)
}

/// Elevated active pill background inside segmented controls.
pub fn tonal_thumb_bg(p: &QzyriumPalette) -> Hsla {
    if p.mode == crate::theme::ThemeModeKind::Dark {
        crate::theme::mix_hsla(p.foreground, 0.11, p.card)
    } else {
        p.card
    }
}

/// Consistent hover tint for borderless circular icon buttons, popover items, and table rows.
pub fn ghost_hover_bg(p: &QzyriumPalette) -> Hsla {
    if p.mode == crate::theme::ThemeModeKind::Dark {
        p.foreground.opacity(0.10)
    } else {
        p.foreground.opacity(0.07)
    }
}

/// Clean tonal card container matching Android `QzyriumGroupedSurface` (subtle border, no shadow).
pub fn card_frame(p: &QzyriumPalette) -> Div {
    div()
        .rounded(px(14.0))
        .bg(p.card)
        .border_1()
        .border_color(card_border_color(p))
        .flex()
        .flex_col()
}

/// Non-shrinking surface card (`card_frame` + `flex_shrink_0`, uniform padding `pad`, and vertical `gap`).
pub fn surface_card(p: &QzyriumPalette, pad: f32, gap: f32) -> Div {
    card_frame(p).flex_shrink_0().p(px(pad)).gap(px(gap))
}

/// Semantic accent color for a subscription's quota health state.
pub fn quota_health_color(p: &QzyriumPalette, state: Option<qzyrium_core::QuotaHealth>) -> Hsla {
    match state {
        Some(qzyrium_core::QuotaHealth::Exhausted) => p.destructive,
        Some(qzyrium_core::QuotaHealth::Near) => p.warning,
        _ => p.primary,
    }
}

/// Sleek 4px rounded subscription quota progress bar matching Android `UsageProgressBar`.
pub fn quota_progress_bar(p: &QzyriumPalette, pct: f64, bar_color: Hsla) -> Div {
    div()
        .w_full()
        .h(px(4.0))
        .rounded_full()
        .bg(p.muted)
        .overflow_hidden()
        .child(
            div()
                .h_full()
                .w(gpui::relative((pct as f32 / 100.0).clamp(0.0, 1.0)))
                .rounded_full()
                .bg(bar_color),
        )
}

/// Semantic `(background, foreground)` colors for a Mihomo routing target (`DIRECT` / `REJECT` / proxy group).
pub fn proxy_target_colors(p: &QzyriumPalette, proxy: &str) -> (Hsla, Hsla) {
    if proxy.eq_ignore_ascii_case("DIRECT") {
        (p.muted, p.muted_foreground)
    } else if proxy.eq_ignore_ascii_case("REJECT") || proxy.eq_ignore_ascii_case("REJECT-DROP") {
        (p.destructive.opacity(0.15), p.destructive)
    } else {
        (p.primary.opacity(0.14), p.primary)
    }
}

/// Available page content size inside the titlebar (37px), workspace header (44px),
/// and active sidebar rail (`256px` open / `64px` collapsed vertical, `48px` horizontal).
pub fn content_viewport_size(
    state: &crate::state::AppState,
    window: &Window,
) -> gpui::Size<Pixels> {
    let vp = window.viewport_size();
    let (sidebar_w, sidebar_h) = if state.sidebar_position.is_horizontal() {
        (0.0, 48.0)
    } else if state.sidebar_open {
        (256.0, 0.0)
    } else {
        (64.0, 0.0)
    };
    let w = (f32::from(vp.width) - sidebar_w).max(320.0);
    let h = (f32::from(vp.height) - 37.0 - 44.0 - sidebar_h).max(240.0);
    gpui::size(px(w), px(h))
}

/// Content-width-aware `(padding, gap)` for page containers.
pub fn page_spacing_for(content_w: Pixels) -> (Pixels, Pixels) {
    if content_w <= px(720.) {
        (px(16.), px(14.))
    } else if content_w <= px(1180.) {
        (px(22.), px(18.))
    } else if content_w <= px(1660.) {
        (px(26.), px(20.))
    } else {
        (px(30.), px(22.))
    }
}

pub fn page_spacing(window: &Window) -> (Pixels, Pixels) {
    page_spacing_for(window.viewport_size().width)
}

/// Render a label whose container width stays locked to the widest variant string
/// across state transitions, preventing button width jitter on any locale or font.
pub fn stable_label<S: Into<String>>(
    active: impl Into<String>,
    variants: impl IntoIterator<Item = S>,
) -> Div {
    let active: String = active.into();
    let mut sizer = div()
        .invisible()
        .flex()
        .flex_col()
        .child(div().whitespace_nowrap().child(active.clone()));
    for variant in variants {
        let variant: String = variant.into();
        if variant != active {
            sizer = sizer.child(div().h(px(0.0)).whitespace_nowrap().child(variant));
        }
    }
    div()
        .relative()
        .flex_shrink_0()
        .child(sizer)
        .child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .whitespace_nowrap()
                .child(active),
        )
}

/// Reserves the width of the widest element in `variants` while displaying `active` centered inside.
pub fn stable_slot(
    active: AnyElement,
    variants: impl IntoIterator<Item = AnyElement>,
) -> Div {
    let mut sizer = div().flex().flex_col();
    for variant in variants {
        sizer = sizer.child(
            div()
                .invisible()
                .h(px(0.0))
                .whitespace_nowrap()
                .child(variant),
        );
    }
    sizer
        .flex_shrink_0()
        .child(div().flex().items_center().justify_center().child(active))
}

pub fn page_heading(label: impl Into<SharedString>, p: &QzyriumPalette) -> impl IntoElement {
    let label = label.into();
    let heading = div()
        .relative()
        .text_size(px(20.))
        .line_height(px(28.))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(p.foreground)
        .child(label.clone());
    if reduced_motion() {
        return heading.into_any_element();
    }
    heading
        .with_animation(
            label,
            Animation::new(Duration::from_millis(140)).with_easing(ease_ui),
            |el, t| el.top(px(3.0 * (1.0 - t))).opacity(0.45 + 0.55 * t),
        )
        .into_any_element()
}

pub fn rotating_icon(
    id: impl Into<ElementId>,
    name: &str,
    size: Pixels,
    color: Hsla,
    active: bool,
) -> impl IntoElement {
    directed_rotating_icon(id, name, size, color, false, active)
}

pub(crate) fn directed_rotating_icon(
    id: impl Into<ElementId>,
    name: &str,
    size: Pixels,
    color: Hsla,
    reverse: bool,
    active: bool,
) -> impl IntoElement {
    let icon = svg()
        .path(format!("icons/{name}.svg"))
        .size(size)
        .flex_shrink_0()
        .text_color(color);
    if !active || reduced_motion() {
        return icon.into_any_element();
    }
    icon.with_animation(
        id,
        Animation::new(Duration::from_secs(1)).repeat(),
        move |el, t| {
            let turn = if reverse { 1. - t } else { t };
            el.with_transformation(Transformation::rotate(percentage(turn)))
        },
    )
    .into_any_element()
}

/// Spring-animated horizontal reveal wrapper used for hover-only trailing row actions.
pub fn hover_reveal_spring<E: IntoElement + Styled + 'static>(
    id: SharedString,
    target_w: f32,
    target_ml: f32,
    is_hovered: bool,
    inner: E,
) -> AnyElement {
    let base = div()
        .flex_shrink_0()
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_start();
    if reduced_motion() {
        return if is_hovered {
            base.w(px(target_w))
                .ml(px(target_ml))
                .child(inner.w(px(target_w)).flex_shrink_0())
                .into_any_element()
        } else {
            base.w(px(0.0)).into_any_element()
        };
    }
    let target = if is_hovered { 1.0_f32 } else { 0.0_f32 };
    // Critically damped spring (~180ms settle, zero bounce, velocity-preserving on mid-flight hover changes).
    let spring = gpui::SpringAnimation::new(gpui::SpringConfig::new(500.0, 45.0, 1.0))
        .to(target)
        .with_epsilon(0.004);
    base.with_spring(id, spring, move |el, value| {
        let t = value.clamp(0.0, 1.0);
        if t <= 0.002 {
            el.w(px(0.0)).ml(px(0.0)).opacity(0.0)
        } else {
            el.w(px(target_w * t))
                .ml(px(target_ml * t))
                .opacity(t)
                .child(inner.w(px(target_w)).flex_shrink_0())
        }
    })
    .into_any_element()
}
