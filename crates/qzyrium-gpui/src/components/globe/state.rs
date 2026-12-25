use super::geometry::{CachedRouteGeom, GlobeCamera};
use super::tooltip::CachedLabel;
use crate::components::{cubic_bezier, ease_ui};
use gpui::{
    canvas, div, point, px, quad, size, BorderStyle, Bounds, ContentMask, Context, Corners, Edges,
    Hsla, IntoElement, Pixels, Render, Styled, Window,
};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct DotProjectionKey {
    phi_bits: u32,
    theta_bits: u32,
    scale_bits: u32,
    ox_bits: u32,
    oy_bits: u32,
    w_bits: u32,
    h_bits: u32,
    viewport_w_bits: u32,
    twinkle_active: bool,
}

impl DotProjectionKey {
    #[inline]
    pub(super) fn from_frame(
        camera: GlobeCamera,
        ox: f32,
        oy: f32,
        w: f32,
        h: f32,
        viewport_w: Pixels,
        twinkle_active: bool,
    ) -> Self {
        Self {
            phi_bits: camera.phi.to_bits(),
            theta_bits: camera.theta.to_bits(),
            scale_bits: camera.scale.to_bits(),
            ox_bits: ox.to_bits(),
            oy_bits: oy.to_bits(),
            w_bits: w.to_bits(),
            h_bits: h.to_bits(),
            viewport_w_bits: f32::from(viewport_w).to_bits(),
            twinkle_active,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct ProjectedTwinkleDot {
    pub(super) sx: f32,
    pub(super) sy: f32,
    pub(super) ea: f32,
    pub(super) phase: f32,
    pub(super) speed: f32,
    pub(super) is_spark: bool,
    pub(super) is_warm: bool,
}

pub(super) struct DotProjectionCache {
    pub(super) key: DotProjectionKey,
    pub(super) static_visible: Vec<(f32, f32, f32)>,
    pub(super) twinkle_visible: Vec<ProjectedTwinkleDot>,
}

use crate::components::hsla_bits;

#[inline]
pub(super) fn hash_route_palette(routes: &[Hsla]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for &c in routes {
        for b in hsla_bits(c) {
            hash ^= b as u64;
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    }
    hash
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct StaticOverlayKey {
    proj_bits: [u32; 8],
    globe_version: u64,
    locale: gpui::SharedString,
    highlight_id: Option<String>,
    is_dark: bool,
    origin_color_bits: [u32; 4],
    label_fg_bits: [u32; 4],
    route_palette_hash: u64,
}

impl StaticOverlayKey {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn from_frame(
        camera: GlobeCamera,
        ox: f32,
        oy: f32,
        w: f32,
        h: f32,
        viewport_w: Pixels,
        globe_version: u64,
        locale: impl Into<gpui::SharedString>,
        highlight_id: Option<&str>,
        is_dark: bool,
        origin_color: Hsla,
        label_fg: Hsla,
        globe_routes: &[Hsla],
    ) -> Self {
        Self {
            proj_bits: [
                camera.phi.to_bits(),
                camera.theta.to_bits(),
                camera.scale.to_bits(),
                ox.to_bits(),
                oy.to_bits(),
                w.to_bits(),
                h.to_bits(),
                f32::from(viewport_w).to_bits(),
            ],
            globe_version,
            locale: locale.into(),
            highlight_id: highlight_id.map(str::to_owned),
            is_dark,
            origin_color_bits: hsla_bits(origin_color),
            label_fg_bits: hsla_bits(label_fg),
            route_palette_hash: hash_route_palette(globe_routes),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct ProjectedEndpointPulse {
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) r_core: f32,
    pub(super) color: Hsla,
    pub(super) active: bool,
}

#[derive(Default)]
pub(super) struct EndpointPulseSharedState {
    pub(super) endpoints: Vec<ProjectedEndpointPulse>,
    pub(super) enabled: bool,
    pub(super) wave_k: Option<f32>,
}

pub(super) fn push_dedup_pulse_endpoint(
    out: &mut Vec<ProjectedEndpointPulse>,
    ep: ProjectedEndpointPulse,
) {
    if let Some(existing) = out
        .iter_mut()
        .find(|e| (e.x - ep.x).abs() < 2.0 && (e.y - ep.y).abs() < 2.0)
    {
        if ep.active && !existing.active {
            *existing = ep;
        } else if ep.r_core > existing.r_core {
            existing.r_core = ep.r_core;
        }
    } else {
        out.push(ep);
    }
}

pub(super) struct StaticOverlayCache {
    pub(super) key: StaticOverlayKey,
    pub(super) origin_dot: Option<(f32, f32)>,
    pub(super) route_paths: Vec<(gpui::Path, Hsla)>,
    pub(super) hop_dots: Vec<(f32, f32, Hsla)>,
    pub(super) dest_dots: Vec<(f32, f32, f32, Hsla)>,
    pub(super) pulse_endpoints: Vec<ProjectedEndpointPulse>,
    pub(super) labels: Vec<CachedLabel>,
}

pub(super) struct TwinkleSharedState {
    pub(super) epoch: Instant,
    pub(super) dot_color: Hsla,
    pub(super) warm_spark_color: Option<Hsla>,
    pub(super) dot_r: f32,
    pub(super) is_dark: bool,
    pub(super) strength: f32,
}

pub(super) struct GlobeTwinkleLayer {
    pub(super) dot_cache: Rc<RefCell<Option<DotProjectionCache>>>,
    pub(super) shared: Rc<RefCell<TwinkleSharedState>>,
}

impl Render for GlobeTwinkleLayer {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let state = {
            let s = self.shared.borrow();
            if s.strength <= 0.001 {
                return div().size_full().into_any_element();
            }
            (
                s.epoch,
                s.dot_color,
                s.warm_spark_color,
                s.dot_r,
                s.is_dark,
                s.strength,
            )
        };
        let dot_cache = Rc::clone(&self.dot_cache);
        let shared = Rc::clone(&self.shared);
        canvas(
            |_bounds, _window, _cx| {},
            move |bounds: Bounds<Pixels>, _, window, _cx| {
                let (epoch, dot_color, warm_spark_color, fallback_r, is_dark, strength) = state;
                let dot_r = shared.borrow().dot_r.max(fallback_r);
                let twinkle_time = Instant::now().duration_since(epoch).as_secs_f32();
                let transparent = Hsla::transparent_black();
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    window.paint_layer(|window| {
                        let cache_ref = dot_cache.borrow();
                        let Some(cached) = cache_ref.as_ref() else {
                            return;
                        };
                        for td in &cached.twinkle_visible {
                            let wave = 0.5 + 0.5 * (twinkle_time * td.speed + td.phase).sin();
                            let effective_dot_color = match warm_spark_color {
                                Some(warm) if td.is_warm => warm,
                                _ => dot_color,
                            };
                            let (col, r, halo) = twinkle_dot_visual(
                                effective_dot_color,
                                dot_r,
                                wave,
                                td.is_spark,
                                is_dark,
                                strength,
                            );
                            if let Some((halo_col, halo_r)) = halo {
                                let hd = halo_r * 2.0;
                                window.paint_quad(quad(
                                    Bounds::new(
                                        point(px(td.sx - halo_r), px(td.sy - halo_r)),
                                        size(px(hd), px(hd)),
                                    ),
                                    Corners::all(px(halo_r)),
                                    halo_col.opacity(td.ea),
                                    Edges::default(),
                                    transparent,
                                    BorderStyle::default(),
                                ));
                            }
                            let d = r * 2.0;
                            window.paint_quad(quad(
                                Bounds::new(
                                    point(px(td.sx - r), px(td.sy - r)),
                                    size(px(d), px(d)),
                                ),
                                Corners::all(px(r)),
                                col.opacity(td.ea),
                                Edges::default(),
                                transparent,
                                BorderStyle::default(),
                            ));
                        }
                    });
                });
            },
        )
        .size_full()
        .into_any_element()
    }
}

pub(super) struct GlobeEndpointPulseLayer {
    pub(super) shared: Rc<RefCell<EndpointPulseSharedState>>,
}

impl Render for GlobeEndpointPulseLayer {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let shared = Rc::clone(&self.shared);
        canvas(
            |_bounds, _window, _cx| {},
            move |bounds: Bounds<Pixels>, _, window, _cx| {
                let s = shared.borrow();
                if !s.enabled || s.endpoints.is_empty() {
                    return;
                }
                let Some(k) = s.wave_k else {
                    return;
                };
                let transparent = Hsla::transparent_black();
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    window.paint_layer(|window| {
                        for ep in &s.endpoints {
                            let expand = if ep.active { 11.5 } else { 8.5 };
                            let r = ep.r_core + 0.5 + expand * k;
                            let base_alpha = if ep.active { 0.85 } else { 0.62 };
                            let alpha = (base_alpha * (1.0 - k)).clamp(0.0, 1.0);
                            if alpha <= 0.01 {
                                continue;
                            }
                            let d = r * 2.0;
                            let stroke = if ep.active { 1.5 } else { 1.2 };
                            window.paint_quad(quad(
                                Bounds::new(point(px(ep.x - r), px(ep.y - r)), size(px(d), px(d))),
                                Corners::all(px(r)),
                                transparent,
                                Edges::all(px(stroke)),
                                ep.color.opacity(alpha),
                                BorderStyle::Solid,
                            ));
                        }
                    });
                });
            },
        )
        .size_full()
        .into_any_element()
    }
}

pub(super) const fn endpoint_pulse_timings(power_saver: bool) -> (u64, u64, u64) {
    if power_saver {
        // (active_ms, pause_ms, frame_ms): ~15 FPS wave, 2.7s 0-FPS rest pause
        (1500, 2700, 66)
    } else {
        // ~28 FPS gentle wave, 1.7s 0-FPS rest pause
        (1500, 1700, 36)
    }
}

pub(super) fn endpoint_pulse_eased(t: f32) -> f32 {
    cubic_bezier(t.clamp(0.0, 1.0), 0.0, 0.0, 0.58, 1.0)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn should_run_endpoint_pulse_ticker(
    active: bool,
    running: bool,
    has_routes: bool,
    lite_dashboard: bool,
    low_memory: bool,
    reduced_motion: bool,
    modal_covered: bool,
) -> bool {
    active
        && running
        && has_routes
        && !lite_dashboard
        && !low_memory
        && !reduced_motion
        && !modal_covered
}

#[inline(always)]
pub(super) fn paint_circle_quad(window: &mut Window, cx: f32, cy: f32, r: f32, color: Hsla) {
    let d = r * 2.0;
    window.paint_quad(quad(
        Bounds::new(point(px(cx - r), px(cy - r)), size(px(d), px(d))),
        Corners::all(px(r)),
        color,
        Edges::default(),
        Hsla::transparent_black(),
        BorderStyle::default(),
    ));
}

pub(super) const REVEAL_SECONDS: f32 = 2.5;
pub(super) const DRAG_STALE_SECS: f32 = 0.08;
pub(super) const EDGE_FADE_TRIGGER_PX: f32 = 24.0;
pub(super) const TWINKLE_FRAME_INTERVAL: std::time::Duration =
    std::time::Duration::from_millis(120);
pub(super) const TWINKLE_POWER_SAVER_INTERVAL: std::time::Duration =
    std::time::Duration::from_millis(240);

pub(super) fn twinkle_frame_interval(power_saver: bool) -> std::time::Duration {
    if power_saver {
        TWINKLE_POWER_SAVER_INTERVAL
    } else {
        TWINKLE_FRAME_INTERVAL
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn should_run_twinkle_ticker(
    active: bool,
    running: bool,
    globe_twinkle: bool,
    lite_dashboard: bool,
    low_memory: bool,
    reduced_motion: bool,
    modal_covered: bool,
    high_fps_playing: bool,
) -> bool {
    active
        && running
        && globe_twinkle
        && !lite_dashboard
        && !low_memory
        && !reduced_motion
        && !modal_covered
        && !high_fps_playing
}

pub(super) fn quiet_base_dot_color(dot_color: Hsla, is_dark: bool, strength: f32) -> Hsla {
    if strength <= 0.001 {
        return dot_color;
    }
    if is_dark {
        Hsla {
            h: dot_color.h,
            s: dot_color.s,
            l: (dot_color.l - 0.05 * strength).clamp(0.0, 1.0),
            a: (dot_color.a * (1.0 - 0.26 * strength)).clamp(0.08, 1.0),
        }
    } else {
        Hsla {
            h: dot_color.h,
            s: dot_color.s,
            l: (dot_color.l + 0.04 * strength).clamp(0.0, 0.96),
            a: (dot_color.a * (1.0 - 0.22 * strength)).clamp(0.10, 1.0),
        }
    }
}

pub(super) fn twinkle_dot_visual(
    dot_color: Hsla,
    dot_r: f32,
    wave: f32,
    is_spark: bool,
    is_dark: bool,
    strength: f32,
) -> (Hsla, f32, Option<(Hsla, f32)>) {
    if strength <= 0.001 {
        return (dot_color, dot_r, None);
    }
    let base = quiet_base_dot_color(dot_color, is_dark, strength);
    let w = wave.clamp(0.0, 1.0);
    let smooth = w * w * (3.0 - 2.0 * w);
    if !is_spark {
        let col = if is_dark {
            let peak_l = (dot_color.l + 0.08 * strength).clamp(0.0, 0.95);
            let peak_a = (dot_color.a * (1.0 + 0.14 * strength)).clamp(0.10, 1.0);
            Hsla {
                h: base.h,
                s: base.s,
                l: base.l + (peak_l - base.l) * smooth,
                a: base.a + (peak_a - base.a) * smooth,
            }
        } else {
            let peak_l = (dot_color.l - 0.07 * strength).clamp(0.08, 0.92);
            let peak_a = (dot_color.a * (1.0 + 0.18 * strength)).clamp(0.12, 1.0);
            Hsla {
                h: base.h,
                s: base.s,
                l: base.l + (peak_l - base.l) * smooth,
                a: base.a + (peak_a - base.a) * smooth,
            }
        };
        return (col, dot_r, None);
    }

    let glint = smooth * smooth * strength;
    let col = if is_dark {
        Hsla {
            h: base.h,
            s: base.s,
            l: (base.l + (0.94 - base.l).max(0.0) * 0.56 * glint).clamp(0.0, 0.96),
            a: (base.a + (1.0 - base.a) * 0.88 * glint).clamp(0.10, 1.0),
        }
    } else {
        Hsla {
            h: base.h,
            s: (base.s + 0.16 * glint).min(1.0),
            l: (base.l - 0.16 * glint).clamp(0.08, 0.92),
            a: (base.a + (1.0 - base.a) * 0.90 * glint).clamp(0.12, 1.0),
        }
    };
    let r = dot_r * (1.0 + 0.20 * glint);
    let halo_t = ((glint - 0.20) / 0.80).clamp(0.0, 1.0);
    let halo = (halo_t > 0.01).then(|| {
        let halo_r = r * (1.55 + 0.55 * halo_t);
        let halo_col = Hsla {
            h: dot_color.h,
            s: dot_color.s,
            l: if is_dark {
                (dot_color.l + 0.10).min(0.90)
            } else {
                dot_color.l
            },
            a: (if is_dark { 0.22 } else { 0.15 }) * halo_t * halo_t,
        };
        (halo_col, halo_r)
    });
    (col, r, halo)
}

#[inline]
pub(super) fn edge_fade_strength(clearance: f32) -> f32 {
    ((EDGE_FADE_TRIGGER_PX - clearance) / EDGE_FADE_TRIGGER_PX).clamp(0.0, 1.0)
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub(super) fn dot_edge_alpha(
    sx: f32,
    sy: f32,
    ox: f32,
    oy: f32,
    w: f32,
    h: f32,
    fade_px: f32,
    [left_s, top_s, right_s, bottom_s]: [f32; 4],
) -> f32 {
    let mut alpha = 1.0_f32;
    let edges = [
        (left_s, sx - ox),
        (top_s, sy - oy),
        (right_s, (ox + w) - sx),
        (bottom_s, (oy + h) - sy),
    ];
    for (s, dist) in edges {
        if s > 0.01 {
            let f = (dist / fade_px).clamp(0.0, 1.0);
            alpha = alpha.min(1.0 - (1.0 - f) * s);
        }
    }
    alpha
}

#[inline]
pub(super) fn pinch_zoom_factor(delta: f32) -> Option<f32> {
    if !delta.is_finite() || delta.abs() <= 1e-5 {
        return None;
    }
    Some((1.0 + delta).clamp(0.5, 2.0))
}

#[inline]
pub(super) fn drag_velocity_step(
    prev_vel: f32,
    delta_angle: f32,
    elapsed: f32,
    max_vel: f32,
) -> f32 {
    let dt = elapsed.max(0.004);
    let inst = (delta_angle / dt).clamp(-max_vel, max_vel);
    if elapsed > DRAG_STALE_SECS {
        inst
    } else {
        prev_vel * 0.55 + inst * 0.45
    }
}

#[inline]
pub(super) fn release_velocity(vel: f32, idle_secs: f32) -> f32 {
    if !vel.is_finite() || idle_secs > DRAG_STALE_SECS {
        0.0
    } else {
        vel * (-idle_secs.max(0.0) * 12.0).exp()
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct RouteAnimationFrame {
    pub(super) draw: f32,
    pub(super) alpha: f32,
    pub(super) fade: f32,
    pub(super) dest_alpha: f32,
    pub(super) hop_base: f32,
    pub(super) retracting: bool,
}

pub(super) fn route_animation_frame(
    r_age: f32,
    start_pos: f32,
    running: bool,
    is_active: bool,
    active_age: f32,
) -> RouteAnimationFrame {
    if running {
        let markers = ease_ui(r_age / 0.35);
        let t = (r_age - 0.35) / 1.6;
        let draw = ease_ui(if is_active { active_age.min(t) } else { t });
        let alpha = if is_active {
            0.2 + 0.75 * draw
        } else if t < 0.2 {
            0.8 * ease_ui(t / 0.2)
        } else {
            0.8 - 0.45 * ease_ui((t - 0.2) / 0.8)
        };
        let fade = cubic_bezier((r_age - 1.7) / 0.8, 0., 0., 0.58, 1.);
        RouteAnimationFrame {
            draw,
            alpha,
            fade,
            dest_alpha: markers,
            hop_base: markers,
            retracting: false,
        }
    } else {
        let start_markers = ease_ui(start_pos / 0.35);
        let start_t = ((start_pos - 0.35) / 1.6).clamp(0.0, 1.0);
        let start_draw = ease_ui(if is_active {
            active_age.min(start_t)
        } else {
            start_t
        });
        let start_alpha = if is_active {
            0.2 + 0.75 * start_draw
        } else if start_t < 0.2 {
            0.8 * ease_ui(start_t / 0.2)
        } else {
            0.8 - 0.45 * ease_ui((start_t - 0.2) / 0.8)
        };
        let start_fade = cubic_bezier(((start_pos - 1.7) / 0.8).clamp(0.0, 1.0), 0., 0., 0.58, 1.);

        let retract = if start_pos > 0.0 {
            (1.0 - (r_age / start_pos).clamp(0.0, 1.0)).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let fade = start_fade * (1.0 - ease_ui((retract / 0.25).clamp(0.0, 1.0)));
        let dest_alpha = start_markers * (1.0 - ease_ui((retract / 0.30).clamp(0.0, 1.0)));
        let draw = start_draw * (1.0 - ease_ui(((retract - 0.04) / 0.82).clamp(0.0, 1.0)));
        let taper_ref = start_draw.clamp(0.0001, 0.20);
        let alpha = start_alpha * ease_ui((draw / taper_ref).clamp(0.0, 1.0));
        RouteAnimationFrame {
            draw,
            alpha,
            fade,
            dest_alpha,
            hop_base: start_markers,
            retracting: true,
        }
    }
}

pub(super) fn segment_draw_fraction(draw: f32, seg_idx: usize, seg_count: usize) -> f32 {
    if seg_count == 0 {
        return 0.0;
    }
    (draw * seg_count as f32 - seg_idx as f32).clamp(0.0, 1.0)
}

pub(super) fn hop_marker_alpha(
    frame: &RouteAnimationFrame,
    hop_idx: usize,
    seg_count: usize,
) -> f32 {
    if !frame.retracting {
        return frame.hop_base;
    }
    let u = (hop_idx + 1) as f32 / seg_count.max(1) as f32;
    frame.hop_base * ((frame.draw - (u - 0.08)) / 0.14).clamp(0.0, 1.0)
}

// Both directions sample the same timeline, including interrupted transitions.
pub(super) struct Reveal {
    since: Instant,
    pub(super) position: f32,
}

impl Reveal {
    pub(super) fn new(now: Instant) -> Self {
        Self {
            since: now,
            position: 0.,
        }
    }

    pub(super) fn sample(&self, now: Instant, running: bool) -> f32 {
        let elapsed = now.duration_since(self.since).as_secs_f32();
        (self.position + if running { elapsed } else { -elapsed }).clamp(0., REVEAL_SECONDS)
    }

    pub(super) fn reverse(&mut self, now: Instant, was_running: bool) {
        self.position = self.sample(now, was_running);
        self.since = now;
    }

    pub(super) fn frame(&mut self, now: Instant, running: bool, animate: bool) -> f32 {
        if !animate {
            self.position = if running { REVEAL_SECONDS } else { 0. };
            self.since = now;
        }
        self.sample(now, running)
    }
}

pub(super) fn sync_route_reveals(
    route_reveals: &mut HashMap<String, Reveal>,
    prev_routes: &[CachedRouteGeom],
    next_routes: &[CachedRouteGeom],
    now: Instant,
) {
    let next_ids: HashSet<&str> = next_routes.iter().map(|r| r.id.as_str()).collect();
    route_reveals.retain(|id, _| next_ids.contains(id.as_str()));
    for next in next_routes {
        let unchanged = prev_routes.iter().any(|prev| {
            prev.id == next.id && prev.dest_vec == next.dest_vec && prev.hop_vecs == next.hop_vecs
        });
        if !unchanged || !route_reveals.contains_key(&next.id) {
            route_reveals.insert(next.id.clone(), Reveal::new(now));
        }
    }
}

pub(super) fn effective_globe_intensity(
    power_intensity: f32,
    hover_preview: f32,
    running: bool,
) -> (f32, f32) {
    let p = power_intensity.clamp(0.0, 1.0);
    let h = hover_preview.clamp(0.0, 1.0);
    let dot_dim = if running { 0.14 * h * p } else { 0.0 };
    let glow_dim = if running { 0.22 * h * p } else { 0.0 };
    let dot = (p + 0.28 * h * (1.0 - p) - dot_dim).clamp(0.0, 1.0);
    let glow = (p + 0.32 * h * (1.0 - p) - glow_dim).clamp(0.0, 1.0);
    (dot, glow)
}
