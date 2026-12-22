use crate::components::{animate_enter, lucide_icon};
use crate::i18n::ActiveI18n;
use crate::state::{AppState, CoreState, TRAFFIC_HISTORY_CAPACITY};
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    AnyView, App, AppContext as _, BorderStyle, Bounds, Context, Corners, Edges, Entity, Hsla,
    IntoElement, LineCap, LineJoin, ParentElement, PathBuilder, PathStyle, Pixels, Render,
    StrokeOptions, Styled, Subscription, Window, canvas, div, point, prelude::FluentBuilder as _,
    px, quad, size,
};
use gpui_component::StyledExt;
use qzyrium_core::TrafficSample;

struct ScaleMotion {
    value: f32,
    start: f32,
    target: f32,
    changed: std::time::Instant,
}

impl ScaleMotion {
    fn new(target: f32) -> Self {
        Self {
            value: target,
            start: target,
            target,
            changed: std::time::Instant::now(),
        }
    }

    fn sample(&mut self, target: f32, duration_ms: f32, animate: bool) -> (f32, bool) {
        if !animate || target <= 0.0 || self.value <= 0.0 {
            self.value = target;
            self.start = target;
            self.target = target;
            return (target, false);
        }
        if (self.target - target).abs() > 0.5 {
            self.start = self.value;
            self.target = target;
            self.changed = std::time::Instant::now();
        }
        let t = (self.changed.elapsed().as_secs_f32() * 1000.0 / duration_ms).clamp(0.0, 1.0);
        if (self.start - target).abs() <= 0.5 || t >= 1.0 {
            self.value = target;
            return (target, false);
        }
        self.value = self.start + (target - self.start) * crate::components::ease_ui(t);
        (self.value, true)
    }
}

/// Compute a tight dynamic Y-axis ceiling with ~10% headroom above the observed peak.
/// Returns `0` when idle (`raw_max == 0`) so the axis does not display an artificial floor.
pub(super) fn dynamic_speed_ceiling(raw_max: u64) -> u64 {
    if raw_max == 0 {
        return 0;
    }
    const KIB: u64 = 1024;
    const TIB: u64 = KIB * KIB * KIB * KIB;
    let mut unit: u64 = 1;
    while unit < TIB && (raw_max as f64 / unit as f64) >= 1024.0 {
        unit = unit.saturating_mul(KIB);
    }
    let mut target = (raw_max as f64 / unit as f64) * 1.10;
    if target >= 1024.0 && unit < TIB {
        unit = unit.saturating_mul(KIB);
        target = (raw_max as f64 / unit as f64) * 1.10;
    }
    let ceiled = if unit == 1 && target < 10.0 {
        target.ceil().max(raw_max as f64 + 1.0)
    } else {
        let step = if target < 3.0 {
            0.2
        } else if target < 10.0 {
            0.5
        } else if target < 20.0 {
            1.0
        } else if target < 50.0 {
            2.0
        } else if target < 100.0 {
            5.0
        } else if target < 250.0 {
            10.0
        } else if target < 500.0 {
            25.0
        } else {
            50.0
        };
        (target / step).ceil() * step
    };
    ((ceiled * unit as f64).round() as u64).max(raw_max)
}

/// Format a compact speed label for the Y axis (`"0"` for zero, integers >= 10 or exact `.0`).
pub(super) fn format_axis_speed(bytes_per_sec: u64, locale: &str) -> String {
    if bytes_per_sec == 0 {
        return "0".to_string();
    }
    let is_ru = locale.starts_with("ru");
    let units = if is_ru {
        ["Б/с", "КБ/с", "МБ/с", "ГБ/с", "ТБ/с"]
    } else {
        ["B/s", "KB/s", "MB/s", "GB/s", "TB/s"]
    };
    let index = (((bytes_per_sec as f64).log2() / 10.0).floor() as i64)
        .clamp(0, (units.len() - 1) as i64) as usize;
    if index == 0 {
        return format!("{bytes_per_sec} {}", units[0]);
    }
    let val = (bytes_per_sec as f64) / 1024_f64.powi(index as i32);
    let rounded_tenths = (val * 10.0).round() / 10.0;
    if val >= 10.0 || (rounded_tenths.fract()).abs() < 1e-6 {
        format!("{:.0} {}", rounded_tenths, units[index])
    } else {
        let mut num = format!("{:.1}", rounded_tenths);
        if is_ru {
            num = num.replace('.', ",");
        }
        format!("{num} {}", units[index])
    }
}

/// Map a right-aligned sliding window of throughput samples into canvas coordinates.
pub(super) fn series_points(
    values: &[u64],
    capacity: usize,
    scale_max: u64,
    x0: f32,
    y0: f32,
    w: f32,
    h: f32,
) -> Vec<(f32, f32)> {
    if values.is_empty() {
        return Vec::new();
    }
    let slots = capacity.max(2);
    let visible = if values.len() > slots {
        &values[values.len() - slots..]
    } else {
        values
    };
    let dx = w / (slots - 1) as f32;
    let offset = slots - visible.len();
    let denom = scale_max.max(1) as f64;
    visible
        .iter()
        .enumerate()
        .map(|(i, &val)| {
            let x = x0 + (offset + i) as f32 * dx;
            let frac = (val as f64 / denom).clamp(0.0, 1.0) as f32;
            let y = y0 + h * (1.0 - frac);
            (x, y)
        })
        .collect()
}

fn paint_series(
    pts: &[(f32, f32)],
    max_val: u64,
    color: Hsla,
    stroke_w: f32,
    fill_alpha: f32,
    y_bottom: f32,
    window: &mut Window,
) {
    if pts.is_empty() {
        return;
    }
    if pts.len() >= 2 {
        if max_val > 0 && fill_alpha > 0.0 {
            let first = pts[0];
            let last = pts[pts.len() - 1];
            let mut fill_pb = PathBuilder::fill();
            fill_pb.move_to(point(px(first.0), px(y_bottom)));
            for &(x, y) in pts {
                fill_pb.line_to(point(px(x), px(y)));
            }
            fill_pb.line_to(point(px(last.0), px(y_bottom)));
            fill_pb.line_to(point(px(first.0), px(y_bottom)));
            if let Ok(path) = fill_pb.build() {
                window.paint_path(path, color.opacity(fill_alpha));
            }
        }
        let mut stroke_pb = PathBuilder::default().with_style(PathStyle::Stroke(StrokeOptions {
            line_width: stroke_w,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Default::default()
        }));
        stroke_pb.move_to(point(px(pts[0].0), px(pts[0].1)));
        for &(x, y) in &pts[1..] {
            stroke_pb.line_to(point(px(x), px(y)));
        }
        if let Ok(path) = stroke_pb.build() {
            window.paint_path(path, color);
        }
    }
    if let Some(&(lx, ly)) = pts.last() {
        let r = 2.2;
        let d = r * 2.0;
        window.paint_quad(quad(
            Bounds::new(point(px(lx - r), px(ly - r)), size(px(d), px(d))),
            Corners::all(px(r)),
            color,
            Edges::default(),
            Hsla::transparent_black(),
            BorderStyle::default(),
        ));
    }
}

/// On-demand hover tooltip view displaying the live 60-second traffic graph.
/// Created only while hovered and automatically dropped (zero render cost) on hover-out.
pub struct TrafficChartTooltipView {
    state: Entity<AppState>,
    scale_motion: ScaleMotion,
    _subscription: Subscription,
}

impl TrafficChartTooltipView {
    pub fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        let initial_scale = {
            let s = state.read(cx);
            if s.core_status == CoreState::Running {
                let raw_max = s
                    .traffic_history
                    .iter()
                    .map(|sample| sample.down.max(sample.up))
                    .max()
                    .unwrap_or(0);
                dynamic_speed_ceiling(raw_max) as f32
            } else {
                0.0
            }
        };
        let subscription = cx.observe(&state, |_, _, cx| cx.notify());
        Self {
            state,
            scale_motion: ScaleMotion::new(initial_scale),
            _subscription: subscription,
        }
    }
}

impl Render for TrafficChartTooltipView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let (running, allowed, samples): (bool, bool, Vec<TrafficSample>) = {
            let s = self.state.read(cx);
            let running = s.core_status == CoreState::Running;
            let allowed = s.traffic_chart_allowed();
            let samples = if running && allowed {
                s.traffic_history.iter().cloned().collect()
            } else {
                Vec::new()
            };
            (running, allowed, samples)
        };
        if !running || !allowed {
            return div().into_any_element();
        }

        let locale = cx.locale().to_string();
        let down_color = p.success;
        let up_color = p.info;
        let grid_color = p.border.opacity(0.60);
        let axis_color = p.border.opacity(0.95);
        let axis_text_color = p.muted_foreground.opacity(0.85);

        let max_down = samples.iter().map(|s| s.down).max().unwrap_or(0);
        let max_up = samples.iter().map(|s| s.up).max().unwrap_or(0);
        let scale_max = dynamic_speed_ceiling(max_down.max(max_up));
        let animate_scale = window.is_window_active() && !crate::components::reduced_motion();
        let (animated_scale, scale_animating) =
            self.scale_motion
                .sample(scale_max as f32, 220.0, animate_scale);
        if scale_animating {
            window.request_animation_frame();
        }
        let plot_scale_max = (animated_scale.round() as u64).max(1);
        let has_data = running && !samples.is_empty();
        let (y_top_label, y_mid_label) = if has_data && scale_max > 0 {
            (
                format_axis_speed(scale_max, &locale),
                format_axis_speed(scale_max / 2, &locale),
            )
        } else {
            ("—".to_string(), String::new())
        };

        let chart_h = 104.0_f32;
        let down_values: Vec<u64> = samples.iter().map(|s| s.down).collect();
        let up_values: Vec<u64> = samples.iter().map(|s| s.up).collect();

        let card = div()
            .m(px(12.0))
            .w(px(284.0))
            .p(px(10.0))
            .rounded(px(14.0))
            .bg(p.popover)
            .border_1()
            .border_color(crate::components::card_border_color(&p))
            .shadow_lg()
            .font_family(crate::theme::DISPLAY_FONT_FAMILY)
            .text_color(p.popover_foreground)
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(6.0))
                    .child(lucide_icon(
                        "activity",
                        px(13.0),
                        if running {
                            p.primary
                        } else {
                            p.muted_foreground
                        },
                    ))
                    .child(
                        div()
                            .text_xs()
                            .font_medium()
                            .text_color(p.popover_foreground)
                            .child(cx.t("dashboard", "trafficChart")),
                    ),
            )
            // Centered line-style legend
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(14.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(5.0))
                            .child(
                                div()
                                    .w(px(10.0))
                                    .h(px(2.5))
                                    .rounded_full()
                                    .flex_shrink_0()
                                    .bg(down_color),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .line_height(px(14.0))
                                    .text_color(p.muted_foreground)
                                    .child(cx.t("dashboard", "download")),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(5.0))
                            .child(
                                div()
                                    .w(px(10.0))
                                    .h(px(2.5))
                                    .rounded_full()
                                    .flex_shrink_0()
                                    .bg(up_color),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .line_height(px(14.0))
                                    .text_color(p.muted_foreground)
                                    .child(cx.t("dashboard", "upload")),
                            ),
                    ),
            )
            // Coordinate plot with left Y-axis ticks and bottom X-axis time labels
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_start()
                    .gap(px(5.0))
                    .child(
                        div()
                            .h(px(chart_h))
                            .flex_shrink_0()
                            .flex()
                            .flex_col()
                            .justify_between()
                            .items_end()
                            .text_size(px(10.0))
                            .line_height(px(11.0))
                            .text_color(axis_text_color)
                            .child(div().whitespace_nowrap().child(y_top_label))
                            .child(div().whitespace_nowrap().child(y_mid_label))
                            .child(div().whitespace_nowrap().child("0")),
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
                                    .relative()
                                    .w_full()
                                    .h(px(chart_h))
                                    .child(
                                        canvas(
                                            |_bounds, _window, _cx| {},
                                            move |bounds: Bounds<Pixels>, _, window, _cx| {
                                                let ox: f32 = bounds.origin.x.into();
                                                let oy: f32 = bounds.origin.y.into();
                                                let bw: f32 = bounds.size.width.into();
                                                let bh: f32 = bounds.size.height.into();
                                                if bw < 8.0 || bh < 8.0 {
                                                    return;
                                                }
                                                let pad_x = 2.0_f32;
                                                let pad_y = 5.5_f32;
                                                let x0 = ox + pad_x;
                                                let y0 = oy + pad_y;
                                                let w = (bw - 2.0 * pad_x).max(1.0);
                                                let h = (bh - 2.0 * pad_y).max(1.0);
                                                let x_mid = x0 + w * 0.5;
                                                let y_mid = y0 + h * 0.5;
                                                let y_bottom = y0 + h;

                                                window.paint_layer(|window| {
                                                    for y in [y0, y_mid] {
                                                        let mut grid = PathBuilder::stroke(px(1.0))
                                                            .dash_array(&[px(3.0), px(3.0)]);
                                                        grid.move_to(point(px(x0), px(y)));
                                                        grid.line_to(point(px(x0 + w), px(y)));
                                                        if let Ok(path) = grid.build() {
                                                            window.paint_path(path, grid_color);
                                                        }
                                                    }
                                                    let mut vgrid = PathBuilder::stroke(px(1.0))
                                                        .dash_array(&[px(3.0), px(3.0)]);
                                                    vgrid.move_to(point(px(x_mid), px(y0)));
                                                    vgrid.line_to(point(px(x_mid), px(y_bottom)));
                                                    if let Ok(path) = vgrid.build() {
                                                        window.paint_path(
                                                            path,
                                                            grid_color.opacity(0.65),
                                                        );
                                                    }
                                                    let mut y_axis = PathBuilder::stroke(px(1.0));
                                                    y_axis.move_to(point(px(x0), px(y0)));
                                                    y_axis.line_to(point(px(x0), px(y_bottom)));
                                                    if let Ok(path) = y_axis.build() {
                                                        window.paint_path(path, axis_color);
                                                    }
                                                    let mut x_axis = PathBuilder::stroke(px(1.0));
                                                    x_axis.move_to(point(px(x0), px(y_bottom)));
                                                    x_axis.line_to(point(px(x0 + w), px(y_bottom)));
                                                    if let Ok(path) = x_axis.build() {
                                                        window.paint_path(path, axis_color);
                                                    }

                                                    if has_data {
                                                        let up_pts = series_points(
                                                            &up_values,
                                                            TRAFFIC_HISTORY_CAPACITY,
                                                            plot_scale_max,
                                                            x0,
                                                            y0,
                                                            w,
                                                            h,
                                                        );
                                                        let down_pts = series_points(
                                                            &down_values,
                                                            TRAFFIC_HISTORY_CAPACITY,
                                                            plot_scale_max,
                                                            x0,
                                                            y0,
                                                            w,
                                                            h,
                                                        );
                                                        paint_series(
                                                            &up_pts,
                                                            max_up,
                                                            up_color,
                                                            1.5,
                                                            0.10,
                                                            y_bottom,
                                                            window,
                                                        );
                                                        paint_series(
                                                            &down_pts,
                                                            max_down,
                                                            down_color,
                                                            1.8,
                                                            0.16,
                                                            y_bottom,
                                                            window,
                                                        );
                                                    }
                                                });
                                            },
                                        )
                                        .size_full(),
                                    )
                                    .when(!has_data, |plot| {
                                        plot.child(
                                            div()
                                                .absolute()
                                                .inset_0()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_size(px(11.0))
                                                .text_color(p.muted_foreground.opacity(0.75))
                                                .child(cx.t("dashboard", "trafficChartIdle")),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .text_size(px(10.0))
                                    .line_height(px(12.0))
                                    .text_color(axis_text_color)
                                    .child(cx.t("dashboard", "trafficAxisStart"))
                                    .child(cx.t("dashboard", "trafficAxisNow")),
                            ),
                    ),
            );

        div()
            .child(animate_enter("traffic-chart-tip-in", 4.0, 140, card))
            .into_any_element()
    }
}

pub(super) fn traffic_chart_tooltip(
    state: Entity<AppState>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |_, cx| {
        let st = state.clone();
        cx.new(|cx| TrafficChartTooltipView::new(st, cx)).into()
    }
}

#[cfg(test)]
mod tests {
    use super::{ScaleMotion, dynamic_speed_ceiling, format_axis_speed, series_points};

    #[test]
    fn dynamic_speed_ceiling_tracks_peak_tightly() {
        assert_eq!(dynamic_speed_ceiling(0), 0);
        assert_eq!(dynamic_speed_ceiling(80), 90);
        assert_eq!(dynamic_speed_ceiling(500), 550);
        assert_eq!(dynamic_speed_ceiling(1024), 1229);
        assert_eq!(dynamic_speed_ceiling(120 * 1024), 140 * 1024);
        assert_eq!(dynamic_speed_ceiling(520 * 1024), 600 * 1024);
        assert_eq!(
            dynamic_speed_ceiling(980 * 1024),
            (1.2 * 1024.0 * 1024.0_f64).round() as u64
        );
        assert_eq!(dynamic_speed_ceiling(11 * 1024 * 1024), 13 * 1024 * 1024);
        assert_eq!(dynamic_speed_ceiling(u64::MAX), u64::MAX);

        for raw in [
            80u64,
            500,
            1024,
            3 * 1024,
            45 * 1024,
            120 * 1024,
            520 * 1024,
            980 * 1024,
            11 * 1024 * 1024,
            250 * 1024 * 1024,
        ] {
            let ceil = dynamic_speed_ceiling(raw);
            assert!(ceil >= raw, "ceil {ceil} < raw {raw}");
            let fill = raw as f64 / ceil as f64;
            assert!(
                (0.75..=0.95).contains(&fill),
                "raw={raw}, ceil={ceil}, fill={fill:.3} out of expected [0.75, 0.95]"
            );
        }
    }

    #[test]
    fn format_axis_speed_formats_compact_ru_and_en() {
        assert_eq!(format_axis_speed(0, "ru"), "0");
        assert_eq!(format_axis_speed(0, "en"), "0");
        assert_eq!(format_axis_speed(90, "ru"), "90 Б/с");
        assert_eq!(format_axis_speed(90, "en"), "90 B/s");
        assert_eq!(format_axis_speed(1024, "ru"), "1 КБ/с");
        assert_eq!(format_axis_speed(1024, "en"), "1 KB/s");
        assert_eq!(format_axis_speed(1229, "ru"), "1,2 КБ/с");
        assert_eq!(format_axis_speed(1229, "en"), "1.2 KB/s");
        assert_eq!(format_axis_speed(140 * 1024, "ru"), "140 КБ/с");
        assert_eq!(format_axis_speed(140 * 1024, "en"), "140 KB/s");
        assert_eq!(format_axis_speed(13 * 1024 * 1024, "ru"), "13 МБ/с");
        assert_eq!(format_axis_speed(13 * 1024 * 1024, "en"), "13 MB/s");
    }

    #[test]
    fn scale_motion_snaps_across_idle_and_smoothly_transitions_nonzero() {
        let mut m = ScaleMotion::new(0.0);
        assert_eq!(m.sample(1024.0, 220.0, true), (1024.0, false));
        let (mid, active) = m.sample(4096.0, 220.0, true);
        assert!(active);
        assert!((1024.0..=4096.0).contains(&mid));
        assert_eq!(m.sample(8192.0, 220.0, false), (8192.0, false));
        assert_eq!(m.sample(0.0, 220.0, true), (0.0, false));
    }

    #[test]
    fn series_points_right_aligns_and_clamps() {
        assert!(series_points(&[], 60, 1024, 0.0, 0.0, 100.0, 50.0).is_empty());

        let single = series_points(&[512], 5, 1024, 10.0, 20.0, 100.0, 40.0);
        assert_eq!(single.len(), 1);
        assert!((single[0].0 - 110.0).abs() < 1e-4);
        assert!((single[0].1 - 40.0).abs() < 1e-4);

        let partial = series_points(&[0, 512, 2048], 5, 1024, 0.0, 0.0, 100.0, 40.0);
        assert_eq!(partial.len(), 3);
        assert!((partial[0].0 - 50.0).abs() < 1e-4);
        assert!((partial[0].1 - 40.0).abs() < 1e-4);
        assert!((partial[1].0 - 75.0).abs() < 1e-4);
        assert!((partial[1].1 - 20.0).abs() < 1e-4);
        assert!((partial[2].0 - 100.0).abs() < 1e-4);
        assert!((partial[2].1 - 0.0).abs() < 1e-4);

        let overflow = series_points(&[100, 200, 300, 400], 3, 400, 0.0, 0.0, 100.0, 40.0);
        assert_eq!(overflow.len(), 3);
        assert!((overflow[0].0 - 0.0).abs() < 1e-4);
        assert!((overflow[0].1 - 20.0).abs() < 1e-4);
        assert!((overflow[2].0 - 100.0).abs() < 1e-4);
        assert!((overflow[2].1 - 0.0).abs() < 1e-4);
    }
}
