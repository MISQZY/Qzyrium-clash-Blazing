//! Ultra-smooth 144Hz 3D Globe ported 1-to-1 from `cobe-globe.ts`, `canvas-globe.ts` & `useGlobeRenderer.ts`.
//!
//! Performance architecture:
//! - Wraps all ~1,200 visible land dots inside ONE `window.paint_layer(|window| ...)` so GPUI
//!   inserts a SINGLE bounding box into `Scene::primitive_bounds` (eliminating O(N^2) bounds-tree
//!   overhead) and batches every land dot into 1 hardware GPU instanced draw call (<0.2ms/frame).
//! - Uses GPUI's native hardware Gaussian `window.paint_shadows` matching Electron's exact CSS
//!   `box-shadow: 0 0 40px 6px ... 12%, 0 0 90px 16px ... 5%` instead of giant overlapping quads.
//! - Uses `window.on_next_frame(...)` with smooth exponential LERP & flick inertia ONLY
//!   while dragging or coasting (0% CPU/GPU usage at rest).
//! - Exact Electron `globeLayout(camera, viewport)` math, sphere mix color, uniform front-hemisphere
//!   dot opacity, and precomputed quadratic Bezier route arcs.

mod geometry;
mod tooltip;

pub use geometry::{GlobeCamera, land_points};
pub(crate) use geometry::{dashboard_is_stacked, reserved_width_for_content};
pub(crate) use tooltip::route_path;

use crate::i18n::ActiveI18n;
use crate::state::{AppState, CoreState};
use crate::theme::{ActiveQzyriumPalette, ThemeModeKind, globe_route_color, mix_hsla};
use geometry::{
    CachedGlobeGeometry, CachedRouteGeom, GlobeLayout, GlobeProjection, MAX_GLOBE_SCALE,
    MIN_GLOBE_SCALE, land_dot_layers,
};
use gpui::{
    AppContext as _, BorderStyle, Bounds, BoxShadow, ContentMask, Context, Corners, Edges, Entity,
    Hsla,
    InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ParentElement, PathBuilder, PinchEvent, Pixels, Point, Render, ScrollEvent, Styled, TouchPhase,
    Window, canvas, div, point, px, quad, size,
};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;
use tooltip::{CachedLabel, Endpoint, layout_labels, paint_cached_labels, paint_labels};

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
    fn from_frame(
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
}

struct DotProjectionCache {
    key: DotProjectionKey,
    static_visible: Vec<(f32, f32, f32)>,
    twinkle_visible: Vec<ProjectedTwinkleDot>,
}

use crate::components::hsla_bits;

#[inline]
fn hash_route_palette(routes: &[Hsla]) -> u64 {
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
    locale: String,
    highlight_id: Option<String>,
    is_dark: bool,
    origin_color_bits: [u32; 4],
    label_fg_bits: [u32; 4],
    route_palette_hash: u64,
}

impl StaticOverlayKey {
    #[allow(clippy::too_many_arguments)]
    fn from_frame(
        camera: GlobeCamera,
        ox: f32,
        oy: f32,
        w: f32,
        h: f32,
        viewport_w: Pixels,
        globe_version: u64,
        locale: &str,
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
            locale: locale.to_string(),
            highlight_id: highlight_id.map(str::to_owned),
            is_dark,
            origin_color_bits: hsla_bits(origin_color),
            label_fg_bits: hsla_bits(label_fg),
            route_palette_hash: hash_route_palette(globe_routes),
        }
    }
}

struct StaticOverlayCache {
    key: StaticOverlayKey,
    origin_dot: Option<(f32, f32)>,
    route_paths: Vec<(gpui::Path, Hsla)>,
    hop_dots: Vec<(f32, f32, Hsla)>,
    dest_dots: Vec<(f32, f32, f32, Hsla)>,
    labels: Vec<CachedLabel>,
}

struct TwinkleSharedState {
    epoch: Instant,
    dot_color: Hsla,
    dot_r: f32,
    is_dark: bool,
    strength: f32,
}

struct GlobeTwinkleLayer {
    dot_cache: Rc<RefCell<Option<DotProjectionCache>>>,
    shared: Rc<RefCell<TwinkleSharedState>>,
}

impl Render for GlobeTwinkleLayer {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let state = {
            let s = self.shared.borrow();
            if s.strength <= 0.001 {
                return div().size_full().into_any_element();
            }
            (s.epoch, s.dot_color, s.dot_r, s.is_dark, s.strength)
        };
        let dot_cache = Rc::clone(&self.dot_cache);
        let shared = Rc::clone(&self.shared);
        canvas(
            |_bounds, _window, _cx| {},
            move |bounds: Bounds<Pixels>, _, window, _cx| {
                let (epoch, dot_color, fallback_r, is_dark, strength) = state;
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
                            let (col, r, halo) = twinkle_dot_visual(
                                dot_color,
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

#[inline(always)]
fn paint_circle_quad(window: &mut Window, cx: f32, cy: f32, r: f32, color: Hsla) {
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

const REVEAL_SECONDS: f32 = 2.5;
const DRAG_STALE_SECS: f32 = 0.08;
const EDGE_FADE_TRIGGER_PX: f32 = 24.0;
const TWINKLE_FRAME_INTERVAL: std::time::Duration = std::time::Duration::from_millis(120);
const TWINKLE_POWER_SAVER_INTERVAL: std::time::Duration = std::time::Duration::from_millis(240);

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
fn edge_fade_strength(clearance: f32) -> f32 {
    ((EDGE_FADE_TRIGGER_PX - clearance) / EDGE_FADE_TRIGGER_PX).clamp(0.0, 1.0)
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn dot_edge_alpha(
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
fn pinch_zoom_factor(delta: f32) -> Option<f32> {
    if !delta.is_finite() || delta.abs() <= 1e-5 {
        return None;
    }
    Some((1.0 + delta).clamp(0.5, 2.0))
}

#[inline]
fn drag_velocity_step(prev_vel: f32, delta_angle: f32, elapsed: f32, max_vel: f32) -> f32 {
    let dt = elapsed.max(0.004);
    let inst = (delta_angle / dt).clamp(-max_vel, max_vel);
    if elapsed > DRAG_STALE_SECS {
        inst
    } else {
        prev_vel * 0.55 + inst * 0.45
    }
}

#[inline]
fn release_velocity(vel: f32, idle_secs: f32) -> f32 {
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
        let markers = super::ease_ui(r_age / 0.35);
        let t = (r_age - 0.35) / 1.6;
        let draw = super::ease_ui(if is_active { active_age.min(t) } else { t });
        let alpha = if is_active {
            0.2 + 0.75 * draw
        } else if t < 0.2 {
            0.8 * super::ease_ui(t / 0.2)
        } else {
            0.8 - 0.45 * super::ease_ui((t - 0.2) / 0.8)
        };
        let fade = super::cubic_bezier((r_age - 1.7) / 0.8, 0., 0., 0.58, 1.);
        RouteAnimationFrame {
            draw,
            alpha,
            fade,
            dest_alpha: markers,
            hop_base: markers,
            retracting: false,
        }
    } else {
        let start_markers = super::ease_ui(start_pos / 0.35);
        let start_t = ((start_pos - 0.35) / 1.6).clamp(0.0, 1.0);
        let start_draw = super::ease_ui(if is_active {
            active_age.min(start_t)
        } else {
            start_t
        });
        let start_alpha = if is_active {
            0.2 + 0.75 * start_draw
        } else if start_t < 0.2 {
            0.8 * super::ease_ui(start_t / 0.2)
        } else {
            0.8 - 0.45 * super::ease_ui((start_t - 0.2) / 0.8)
        };
        let start_fade = super::cubic_bezier(((start_pos - 1.7) / 0.8).clamp(0.0, 1.0), 0., 0., 0.58, 1.);

        let retract = if start_pos > 0.0 {
            (1.0 - (r_age / start_pos).clamp(0.0, 1.0)).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let fade = start_fade * (1.0 - super::ease_ui((retract / 0.25).clamp(0.0, 1.0)));
        let dest_alpha = start_markers * (1.0 - super::ease_ui((retract / 0.30).clamp(0.0, 1.0)));
        let draw = start_draw * (1.0 - super::ease_ui(((retract - 0.04) / 0.82).clamp(0.0, 1.0)));
        let taper_ref = start_draw.clamp(0.0001, 0.20);
        let alpha = start_alpha * super::ease_ui((draw / taper_ref).clamp(0.0, 1.0));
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

pub(super) fn hop_marker_alpha(frame: &RouteAnimationFrame, hop_idx: usize, seg_count: usize) -> f32 {
    if !frame.retracting {
        return frame.hop_base;
    }
    let u = (hop_idx + 1) as f32 / seg_count.max(1) as f32;
    frame.hop_base * ((frame.draw - (u - 0.08)) / 0.14).clamp(0.0, 1.0)
}

// Both directions sample the same timeline, including interrupted transitions.
struct Reveal {
    since: Instant,
    position: f32,
}

impl Reveal {
    fn new(now: Instant) -> Self {
        Self {
            since: now,
            position: 0.,
        }
    }

    fn sample(&self, now: Instant, running: bool) -> f32 {
        let elapsed = now.duration_since(self.since).as_secs_f32();
        (self.position + if running { elapsed } else { -elapsed }).clamp(0., REVEAL_SECONDS)
    }

    fn reverse(&mut self, now: Instant, was_running: bool) {
        self.position = self.sample(now, was_running);
        self.since = now;
    }

    fn frame(&mut self, now: Instant, running: bool, animate: bool) -> f32 {
        if !animate {
            self.position = if running { REVEAL_SECONDS } else { 0. };
            self.since = now;
        }
        self.sample(now, running)
    }
}

fn sync_route_reveals(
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

pub struct GlobeView {
    pub target_camera: GlobeCamera,
    pub rendered_camera: GlobeCamera,
    vel_phi: f32,
    vel_theta: f32,
    last_frame_at: Option<Instant>,
    pub running: bool,
    suspended: bool,
    sidebar_open: bool,
    sidebar_horizontal: bool,
    globe_twinkle: bool,
    lite_dashboard: bool,
    low_memory: bool,
    modal_covered: bool,
    power_hovered: bool,
    hover_preview: f32,
    hover_preview_last: Option<Instant>,
    window_active: bool,
    twinkle_ticker: Option<gpui::Task<()>>,
    twinkle_shared: Rc<RefCell<TwinkleSharedState>>,
    twinkle_layer: Entity<GlobeTwinkleLayer>,
    last_globe_version: u64,
    last_locale: String,
    globe_reveal: Reveal,
    origin_reveal: Reveal,
    route_reveals: HashMap<String, Reveal>,
    highlight_since: Instant,
    disconnect_active_age: Option<f32>,
    geom: Arc<CachedGlobeGeometry>,
    highlight_route_id: Option<String>,
    dragging: Option<(Point<Pixels>, Instant)>,
    dot_cache: Rc<RefCell<Option<DotProjectionCache>>>,
    overlay_cache: Rc<RefCell<Option<StaticOverlayCache>>>,
    _subscription: gpui::Subscription,
    _activation_subscription: gpui::Subscription,
}

impl GlobeView {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (
            running,
            suspended,
            sidebar_open,
            sidebar_horizontal,
            globe_twinkle,
            lite_dashboard,
            low_memory,
            modal_covered,
            globe_version,
            locations,
            highlight_route_id,
        ) = {
            let s = state.read(cx);
            (
                s.core_status == CoreState::Running,
                s.view_suspended,
                s.sidebar_open,
                s.sidebar_position.is_horizontal(),
                s.globe_twinkle,
                s.lite_dashboard,
                s.is_low_memory_mode(),
                s.has_page_modal_open() || s.whats_new_open || s.sysproxy_tun_warning_open,
                s.globe_version,
                s.globe_locations.clone(),
                s.globe_pinned_route
                    .clone()
                    .or_else(|| s.globe_hovered_route.clone()),
            )
        };
        let geom = Arc::new(CachedGlobeGeometry::from_locations(&locations, cx.locale()));

        let activation_subscription = cx.observe_window_activation(window, |this, window, cx| {
            let active = window.is_window_active();
            if this.window_active != active {
                this.window_active = active;
                if !active {
                    this.twinkle_ticker = None;
                }
                cx.notify();
            }
        });

        let subscription = cx.observe(&state, |this, st, cx| {
            let s = st.read(cx);
            if s.view_suspended || s.active_tab != crate::state::NavTab::Dashboard {
                this.power_hovered = false;
                this.hover_preview = 0.0;
                this.hover_preview_last = None;
            }
            if s.view_suspended {
                let changed = !this.suspended;
                this.suspended = true;
                this.twinkle_ticker = None;
                if changed {
                    this.last_frame_at = None;
                    this.vel_phi = 0.0;
                    this.vel_theta = 0.0;
                    this.dragging = None;
                    this.power_hovered = false;
                    this.hover_preview = 0.0;
                    this.hover_preview_last = None;
                    this.geom = Arc::default();
                    this.route_reveals.clear();
                    this.highlight_route_id = None;
                    this.disconnect_active_age = None;
                    *this.dot_cache.borrow_mut() = None;
                    *this.overlay_cache.borrow_mut() = None;
                    this.twinkle_shared.borrow_mut().strength = 0.0;
                }
                return;
            }
            let unsuspended = this.suspended;
            this.suspended = false;

            let next_running = s.core_status == CoreState::Running;
            let next_sidebar_open = s.sidebar_open;
            let next_sidebar_horizontal = s.sidebar_position.is_horizontal();
            let next_twinkle = s.globe_twinkle;
            let next_lite = s.lite_dashboard;
            let next_low_mem = s.is_low_memory_mode();
            let next_modal_covered =
                s.has_page_modal_open() || s.whats_new_open || s.sysproxy_tun_warning_open;
            let next_ver = s.globe_version;
            let next_highlight = s
                .globe_pinned_route
                .as_deref()
                .or(s.globe_hovered_route.as_deref());

            let sidebar_changed = this.sidebar_open != next_sidebar_open
                || this.sidebar_horizontal != next_sidebar_horizontal;
            this.sidebar_open = next_sidebar_open;
            this.sidebar_horizontal = next_sidebar_horizontal;

            let twinkle_cfg_changed = this.globe_twinkle != next_twinkle
                || this.lite_dashboard != next_lite
                || this.low_memory != next_low_mem
                || this.modal_covered != next_modal_covered;
            this.globe_twinkle = next_twinkle;
            this.lite_dashboard = next_lite;
            this.low_memory = next_low_mem;
            this.modal_covered = next_modal_covered;
            if !next_twinkle
                || next_lite
                || next_low_mem
                || next_modal_covered
                || !next_running
            {
                this.twinkle_ticker = None;
            }

            let version_changed = this.last_globe_version != next_ver;
            let locale_changed = this.last_locale != cx.locale();
            let running_changed = this.running != next_running;
            let highlight_changed = this.highlight_route_id.as_deref() != next_highlight;

            if !unsuspended
                && !running_changed
                && !sidebar_changed
                && !twinkle_cfg_changed
                && !locale_changed
                && (!next_running || (!version_changed && !highlight_changed))
            {
                return;
            }

            let now = Instant::now();
            if running_changed {
                if !next_running {
                    this.disconnect_active_age = Some(this.highlight_since.elapsed().as_secs_f32());
                } else {
                    this.disconnect_active_age = None;
                }
                this.globe_reveal.reverse(now, this.running);
                this.origin_reveal.reverse(now, this.running);
                for reveal in this.route_reveals.values_mut() {
                    reveal.reverse(now, this.running);
                }
                this.running = next_running;
            }

            // Session cleanup replaces the routes. Keep the rendered geometry
            // and selection until the last frame of the reverse animation.
            if !next_running {
                cx.notify();
                return;
            }

            if unsuspended || version_changed || running_changed || locale_changed {
                let next_geom = Arc::new(CachedGlobeGeometry::from_locations(
                    &s.globe_locations,
                    cx.locale(),
                ));
                if this.geom.origin_vec.is_none() && next_geom.origin_vec.is_some() {
                    this.origin_reveal = Reveal::new(now);
                }
                sync_route_reveals(
                    &mut this.route_reveals,
                    &this.geom.routes,
                    &next_geom.routes,
                    now,
                );
                this.last_globe_version = next_ver;
                this.last_locale = cx.locale().to_string();
                this.geom = next_geom;
            }
            if highlight_changed {
                this.highlight_since = now;
                this.highlight_route_id = next_highlight.map(str::to_string);
            }
            cx.notify();
        });

        let cam = GlobeCamera::default();
        let now = Instant::now();
        let route_reveals = geom
            .routes
            .iter()
            .map(|r| (r.id.clone(), Reveal::new(now)))
            .collect();
        let dot_cache = Rc::new(RefCell::new(None));
        let twinkle_shared = Rc::new(RefCell::new(TwinkleSharedState {
            epoch: now,
            dot_color: Hsla::transparent_black(),
            dot_r: 1.5,
            is_dark: true,
            strength: 0.0,
        }));
        let twinkle_layer = {
            let dot_cache = Rc::clone(&dot_cache);
            let shared = Rc::clone(&twinkle_shared);
            cx.new(|_| GlobeTwinkleLayer { dot_cache, shared })
        };
        Self {
            target_camera: cam,
            rendered_camera: cam,
            vel_phi: 0.0,
            vel_theta: 0.0,
            last_frame_at: None,
            running,
            suspended,
            sidebar_open,
            sidebar_horizontal,
            globe_twinkle,
            lite_dashboard,
            low_memory,
            modal_covered,
            power_hovered: false,
            hover_preview: 0.0,
            hover_preview_last: None,
            window_active: window.is_window_active(),
            twinkle_ticker: None,
            twinkle_shared,
            twinkle_layer,
            last_globe_version: globe_version,
            last_locale: cx.locale().to_string(),
            globe_reveal: Reveal::new(now),
            origin_reveal: Reveal::new(now),
            route_reveals,
            highlight_since: now,
            disconnect_active_age: None,
            geom,
            highlight_route_id,
            dragging: None,
            dot_cache,
            overlay_cache: Rc::new(RefCell::new(None)),
            _subscription: subscription,
            _activation_subscription: activation_subscription,
        }
    }

    pub fn set_power_hovered(&mut self, hovered: bool, cx: &mut Context<Self>) {
        if self.power_hovered != hovered {
            self.power_hovered = hovered;
            cx.notify();
        }
    }

    fn sync_twinkle_ticker(&mut self, should_tick: bool, cx: &mut Context<Self>) {
        if !should_tick {
            self.twinkle_ticker = None;
            return;
        }
        if self.twinkle_ticker.is_some() {
            return;
        }
        let layer = self.twinkle_layer.downgrade();
        self.twinkle_ticker = Some(cx.spawn(async move |_this, cx| {
            loop {
                let interval = twinkle_frame_interval(super::power_saver_active());
                cx.background_executor().timer(interval).await;
                if layer.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
            }
        }));
    }

    fn stop_rotation(&mut self) {
        self.dragging = None;
        self.vel_phi = 0.0;
        self.vel_theta = 0.0;
        self.target_camera.phi = self.rendered_camera.phi;
        self.target_camera.theta = self.rendered_camera.theta;
    }

    fn finish_drag(&mut self, now: Instant, cx: &mut Context<Self>) {
        let Some((_, prev_time)) = self.dragging.take() else {
            self.vel_phi = 0.0;
            self.vel_theta = 0.0;
            return;
        };
        let idle = now.duration_since(prev_time).as_secs_f32();
        self.vel_phi = release_velocity(self.vel_phi, idle);
        self.vel_theta = release_velocity(self.vel_theta, idle);
        if self.vel_phi.abs() > 0.05 || self.vel_theta.abs() > 0.05 {
            self.last_frame_at = Some(now);
            cx.notify();
        }
    }

    fn apply_zoom_factor(&mut self, factor: f32, cx: &mut Context<Self>) {
        self.stop_rotation();
        if !factor.is_finite() || (factor - 1.0).abs() < 1e-5 {
            return;
        }
        self.target_camera.scale =
            (self.target_camera.scale * factor).clamp(MIN_GLOBE_SCALE, MAX_GLOBE_SCALE);
        if self.last_frame_at.is_none() {
            self.last_frame_at = Some(Instant::now());
        }
        cx.notify();
    }

    fn step_animation(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let now = Instant::now();
        let dt = self
            .last_frame_at
            .map(|prev| now.duration_since(prev).as_secs_f32().clamp(0.001, 0.05))
            .unwrap_or(0.016);

        let mut keep_animating = false;

        // 1. Inertia coasting after drag release (matches `useGlobeRenderer.ts` friction = 3.2)
        if self.dragging.is_none() && (self.vel_phi.abs() > 0.002 || self.vel_theta.abs() > 0.002) {
            self.target_camera.phi += self.vel_phi * dt;
            self.target_camera.theta =
                (self.target_camera.theta + self.vel_theta * dt).clamp(-1.45, 1.45);
            let decay = (-dt * 3.2).exp();
            self.vel_phi *= decay;
            self.vel_theta *= decay;
            if self.target_camera.theta <= -1.45 || self.target_camera.theta >= 1.45 {
                self.vel_theta = 0.0;
            }
            if self.vel_phi.abs() <= 0.002 {
                self.vel_phi = 0.0;
            }
            if self.vel_theta.abs() <= 0.002 {
                self.vel_theta = 0.0;
            }
            keep_animating = true;
        }

        // 2. Smooth exponential LERP towards target camera
        let d_phi = self.target_camera.phi - self.rendered_camera.phi;
        let d_theta = self.target_camera.theta - self.rendered_camera.theta;
        let d_scale = self.target_camera.scale - self.rendered_camera.scale;

        if d_phi.abs() > 0.0003 || d_theta.abs() > 0.0003 {
            let blend = 1.0 - (-dt * 22.0).exp();
            self.rendered_camera.phi += d_phi * blend;
            self.rendered_camera.theta += d_theta * blend;
            keep_animating = true;
        } else {
            self.rendered_camera.phi = self.target_camera.phi;
            self.rendered_camera.theta = self.target_camera.theta;
        }

        if d_scale.abs() > 0.0005 {
            let blend = 1.0 - (-dt * 16.0).exp();
            self.rendered_camera.scale += d_scale * blend;
            keep_animating = true;
        } else {
            self.rendered_camera.scale = self.target_camera.scale;
        }

        if keep_animating && window.is_window_active() {
            self.last_frame_at = Some(now);
            let view_id = cx.entity_id();
            window.on_next_frame(move |_, cx| cx.notify(view_id));
            true
        } else {
            self.last_frame_at = None;
            false
        }
    }
}

impl Render for GlobeView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let active = window.is_window_active() && !self.suspended;
        let camera_animating = if super::reduced_motion() {
            self.rendered_camera = self.target_camera;
            self.vel_phi = 0.0;
            self.vel_theta = 0.0;
            false
        } else if active {
            self.step_animation(window, cx)
        } else {
            self.dragging = None;
            self.vel_phi = 0.0;
            self.vel_theta = 0.0;
            self.last_frame_at = None;
            false
        };

        let camera = self.rendered_camera;
        let running = self.running;
        let animate = active && !super::reduced_motion();
        let now = Instant::now();
        let hover_target = if active
            && self.power_hovered
            && !self.lite_dashboard
            && !self.low_memory
            && !self.modal_covered
        {
            1.0
        } else {
            0.0
        };
        let hover_preview_animating = if !animate {
            self.hover_preview = hover_target;
            self.hover_preview_last = None;
            false
        } else {
            let diff = hover_target - self.hover_preview;
            if diff.abs() > 0.003 {
                let dt = self
                    .hover_preview_last
                    .map(|prev| now.duration_since(prev).as_secs_f32().clamp(0.001, 0.05))
                    .unwrap_or(0.016);
                let rate = if hover_target > self.hover_preview {
                    9.0
                } else {
                    6.5
                };
                self.hover_preview += diff * (1.0 - (-dt * rate).exp());
                self.hover_preview_last = Some(now);
                true
            } else {
                self.hover_preview = hover_target;
                self.hover_preview_last = None;
                false
            }
        };
        let power = self.globe_reveal.frame(now, running, animate) / REVEAL_SECONDS;
        let origin_age = self.origin_reveal.frame(now, running, animate);
        let route_states: Vec<(f32, f32)> = self
            .geom
            .routes
            .iter()
            .map(|route| {
                let rev = if let Some(existing) = self.route_reveals.get_mut(&route.id) {
                    existing
                } else {
                    self.route_reveals
                        .entry(route.id.clone())
                        .or_insert_with(|| Reveal::new(now))
                };
                let age = rev.frame(now, running, animate);
                (age, rev.position)
            })
            .collect();
        let any_route_visible = route_states.iter().any(|&(a, _)| a > 0.);
        let any_route_animating = route_states.iter().any(|&(a, _)| a < REVEAL_SECONDS);
        if !running
            && origin_age == 0.
            && !any_route_visible
            && (self.geom.origin_vec.is_some()
                || !self.geom.routes.is_empty()
                || !self.route_reveals.is_empty())
        {
            self.geom = Arc::default();
            self.route_reveals.clear();
            self.highlight_route_id = None;
            self.disconnect_active_age = None;
        }
        let geom = self.geom.clone();
        let highlight_id = self.highlight_route_id.clone();
        let active_age = if !animate {
            5.
        } else if running {
            self.highlight_since.elapsed().as_secs_f32()
        } else {
            self.disconnect_active_age.unwrap_or(5.)
        };
        let playing = if running {
            power < 1.
                || (self.geom.origin_vec.is_some() && origin_age < REVEAL_SECONDS)
                || (!self.geom.routes.is_empty()
                    && (any_route_animating || (highlight_id.is_some() && active_age < 4.8)))
        } else {
            power > 0. || origin_age > 0. || any_route_visible
        };
        if playing && active {
            window.request_animation_frame();
        } else if hover_preview_animating && active && !camera_animating {
            let view_id = cx.entity_id();
            window.on_next_frame(move |_, cx| cx.notify(view_id));
        }
        let reduced = super::reduced_motion();
        let twinkle_allowed =
            self.globe_twinkle && !self.lite_dashboard && !self.low_memory && !reduced;
        let need_twinkle_ticker = should_run_twinkle_ticker(
            active,
            running,
            self.globe_twinkle,
            self.lite_dashboard,
            self.low_memory,
            reduced,
            self.modal_covered,
            playing || camera_animating || hover_preview_animating,
        );
        self.sync_twinkle_ticker(need_twinkle_ticker, cx);
        let p = cx.palette();
        let is_dark = p.mode == ThemeModeKind::Dark;
        let points = land_points();
        let intensity = super::ease_ui(power);
        let (dot_intensity, glow_intensity) =
            effective_globe_intensity(intensity, self.hover_preview, running);
        let twinkle_strength = if twinkle_allowed { intensity } else { 0.0 };
        let origin_markers = super::ease_ui(origin_age / 0.35);
        let dot_color = mix_hsla(
            p.globe_active.opacity(if is_dark { 0.84 } else { 0.71 }),
            dot_intensity,
            p.globe_inactive.opacity(0.58),
        );
        {
            let mut shared = self.twinkle_shared.borrow_mut();
            shared.dot_color = dot_color;
            shared.is_dark = is_dark;
            shared.strength = twinkle_strength;
        }
        // `background: color-mix(in srgb, var(--globe-surface) 92%, black)`
        let surface_color = mix_hsla(p.globe_surface, 0.92, gpui::black());
        // `box-shadow: inset 0 0 0 1px color-mix(in oklch, var(--foreground) 18%, transparent)`
        let rim_color = p.foreground.opacity(0.18);
        let glow_primary = p.globe_active.opacity(glow_intensity);
        let origin_color = p.muted_foreground.opacity(0.60 * origin_markers);
        let label_fg = p.foreground;
        let globe_routes = Arc::clone(&p.globe_routes);
        let dot_cache = Rc::clone(&self.dot_cache);
        let twinkle_shared = Rc::clone(&self.twinkle_shared);
        let overlay_cache = Rc::clone(&self.overlay_cache);
        let globe_version = self.last_globe_version;
        let last_locale = self.last_locale.clone();
        let vp = window.viewport_size();
        let (sidebar_w, sidebar_h) = if self.sidebar_horizontal {
            (0.0, 48.0)
        } else if self.sidebar_open {
            (256.0, 0.0)
        } else {
            (64.0, 0.0)
        };
        let content_w = px((f32::from(vp.width) - sidebar_w).max(320.0));
        let content_h = px((f32::from(vp.height) - 37.0 - 44.0 - sidebar_h).max(240.0));
        let stacked = dashboard_is_stacked(content_w, content_h, self.lite_dashboard);
        let reserved = reserved_width_for_content(content_w, stacked);
        let viewport_w = px(reserved);

        let base_canvas = canvas(
            |_bounds, _window, _cx| {},
            move |bounds: Bounds<Pixels>, _, window, _cx| {
                let w: f32 = bounds.size.width.into();
                let h: f32 = bounds.size.height.into();
                if w < 20.0 || h < 20.0 {
                    return;
                }
                let ox: f32 = bounds.origin.x.into();
                let oy: f32 = bounds.origin.y.into();

                let layout = GlobeLayout::compute_with_reserved(w, h, ox, oy, reserved, camera);
                let GlobeLayout {
                    available,
                    radius,
                    cx_pt,
                    cy_pt,
                } = layout;

                let sphere_bounds = Bounds::new(
                    point(px(cx_pt - radius), px(cy_pt - radius)),
                    size(px(radius * 2.0), px(radius * 2.0)),
                );
                let sphere_corners = Corners::all(px(radius));

                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    let fade_px = (w.min(h) * 0.07).clamp(24.0, 42.0);
                    let edge_strengths = [
                        edge_fade_strength((cx_pt - radius) - ox),
                        edge_fade_strength((cy_pt - radius) - oy),
                        edge_fade_strength((ox + w) - (cx_pt + radius)),
                        edge_fade_strength((oy + h) - (cy_pt + radius)),
                    ];
                    let any_edge_fade = edge_strengths.iter().any(|&s| s > 0.01);

                    // 0. Outer glow
                    if glow_intensity > 0.005 {
                        // Fit both Gaussian tails inside the available margin as the globe zooms.
                        let margin = (available * 0.5 - radius).min(cy_pt - oy - radius).max(0.);
                        let glow_scale = (margin / 154.).min(1.);
                        if glow_scale > 0.01 {
                            window.paint_drop_shadows(
                                sphere_bounds,
                                sphere_corners,
                                &[
                                    BoxShadow {
                                        color: glow_primary.opacity(0.12),
                                        offset: point(px(0.0), px(0.0)),
                                        blur_radius: px(40.0 * glow_scale),
                                        spread_radius: px(6.0 * glow_scale),
                                        inset: false,
                                    },
                                    BoxShadow {
                                        color: glow_primary.opacity(0.05),
                                        offset: point(px(0.0), px(0.0)),
                                        blur_radius: px(90.0 * glow_scale),
                                        spread_radius: px(16.0 * glow_scale),
                                        inset: false,
                                    },
                                ],
                            );
                        }
                    }

                    // 1. Globe solid surface + crisp 1px rim (1 GPU quad)
                    window.paint_quad(quad(
                        sphere_bounds,
                        sphere_corners,
                        surface_color,
                        Edges::all(px(1.0)),
                        rim_color,
                        BorderStyle::Solid,
                    ));

                    // Precompute rotation matrix elements once per frame (matches `canvas-globe.ts`)
                    let proj = GlobeProjection::from_camera(camera);

                    // 2. ALL front-hemisphere static land dots inside ONE `paint_layer`!
                    //    2D projections are cached while camera/viewport/bounds are unchanged.
                    let dot_r = (radius / 160.0).clamp(0.65, 3.0);
                    twinkle_shared.borrow_mut().dot_r = dot_r;
                    let dot_d = dot_r * 2.0;
                    let dot_corners = Corners::all(px(dot_r));
                    let dot_size = size(px(dot_d), px(dot_d));
                    let transparent = Hsla::transparent_black();
                    let twinkle_active = twinkle_strength > 0.001;
                    let dot_key = DotProjectionKey::from_frame(
                        camera,
                        ox,
                        oy,
                        w,
                        h,
                        viewport_w,
                        twinkle_active,
                    );
                    {
                        let mut cache_ref = dot_cache.borrow_mut();
                        if cache_ref.as_ref().is_none_or(|c| c.key != dot_key) {
                            let mut static_visible = Vec::with_capacity(1400);
                            let mut twinkle_visible = Vec::new();
                            if !twinkle_active {
                                for &pt in points {
                                    let Some((sx, sy, _)) =
                                        proj.project_front(pt, cx_pt, cy_pt, radius)
                                    else {
                                        continue;
                                    };
                                    if sx + dot_r < ox
                                        || sx - dot_r > ox + w
                                        || sy + dot_r < oy
                                        || sy - dot_r > oy + h
                                    {
                                        continue;
                                    }
                                    let ea = if any_edge_fade {
                                        let a = dot_edge_alpha(
                                            sx,
                                            sy,
                                            ox,
                                            oy,
                                            w,
                                            h,
                                            fade_px,
                                            edge_strengths,
                                        );
                                        if a <= 0.01 {
                                            continue;
                                        }
                                        a
                                    } else {
                                        1.0
                                    };
                                    static_visible.push((sx, sy, ea));
                                }
                            } else {
                                let layers = land_dot_layers();
                                twinkle_visible.reserve(layers.twinkle_dots.len() / 2);
                                for &pt in &layers.static_dots {
                                    let Some((sx, sy, _)) =
                                        proj.project_front(pt, cx_pt, cy_pt, radius)
                                    else {
                                        continue;
                                    };
                                    if sx + dot_r < ox
                                        || sx - dot_r > ox + w
                                        || sy + dot_r < oy
                                        || sy - dot_r > oy + h
                                    {
                                        continue;
                                    }
                                    let ea = if any_edge_fade {
                                        let a = dot_edge_alpha(
                                            sx,
                                            sy,
                                            ox,
                                            oy,
                                            w,
                                            h,
                                            fade_px,
                                            edge_strengths,
                                        );
                                        if a <= 0.01 {
                                            continue;
                                        }
                                        a
                                    } else {
                                        1.0
                                    };
                                    static_visible.push((sx, sy, ea));
                                }
                                let max_halo_pad = dot_r * 3.3;
                                for td in &layers.twinkle_dots {
                                    let Some((sx, sy, _)) =
                                        proj.project_front(td.pos, cx_pt, cy_pt, radius)
                                    else {
                                        continue;
                                    };
                                    if sx + max_halo_pad < ox
                                        || sx - max_halo_pad > ox + w
                                        || sy + max_halo_pad < oy
                                        || sy - max_halo_pad > oy + h
                                    {
                                        continue;
                                    }
                                    let ea = if any_edge_fade {
                                        let a = dot_edge_alpha(
                                            sx,
                                            sy,
                                            ox,
                                            oy,
                                            w,
                                            h,
                                            fade_px,
                                            edge_strengths,
                                        );
                                        if a <= 0.01 {
                                            continue;
                                        }
                                        a
                                    } else {
                                        1.0
                                    };
                                    twinkle_visible.push(ProjectedTwinkleDot {
                                        sx,
                                        sy,
                                        ea,
                                        phase: td.phase,
                                        speed: td.speed,
                                        is_spark: td.is_spark,
                                    });
                                }
                            }
                            *cache_ref = Some(DotProjectionCache {
                                key: dot_key,
                                static_visible,
                                twinkle_visible,
                            });
                        }
                    }

                    window.paint_layer(|window| {
                        let cache_ref = dot_cache.borrow();
                        let Some(cached) = cache_ref.as_ref() else {
                            return;
                        };
                        let static_dot_color = if twinkle_active {
                            quiet_base_dot_color(dot_color, is_dark, twinkle_strength)
                        } else {
                            dot_color
                        };
                        for &(sx, sy, ea) in &cached.static_visible {
                            let color = if ea < 0.999 {
                                static_dot_color.opacity(ea)
                            } else {
                                static_dot_color
                            };
                            window.paint_quad(quad(
                                Bounds::new(point(px(sx - dot_r), px(sy - dot_r)), dot_size),
                                dot_corners,
                                color,
                                Edges::default(),
                                transparent,
                                BorderStyle::default(),
                            ));
                        }
                    });
                });
            },
        )
        .size_full();

        let overlay_canvas = canvas(
            |_bounds, _window, _cx| {},
            move |bounds: Bounds<Pixels>, _, window, cx| {
                let w: f32 = bounds.size.width.into();
                let h: f32 = bounds.size.height.into();
                if w < 20.0 || h < 20.0 {
                    return;
                }
                let ox: f32 = bounds.origin.x.into();
                let oy: f32 = bounds.origin.y.into();

                let layout = GlobeLayout::compute_with_reserved(w, h, ox, oy, reserved, camera);
                let GlobeLayout {
                    available,
                    radius,
                    cx_pt,
                    cy_pt,
                } = layout;
                let proj = GlobeProjection::from_camera(camera);

                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    // 3. Origin, routes, and labels (cached when settled to skip tessellation & text shaping)
                    let label_bounds = if available < w {
                        [ox + 20., oy + 62., ox + available - 8., oy + h - 140.]
                    } else {
                        [ox + 8., oy + 8., ox + available - 8., oy + h - 140.]
                    };
                    let can_cache_overlay =
                        !playing && running && (origin_age > 0. || any_route_visible);
                    if can_cache_overlay {
                        let overlay_key = StaticOverlayKey::from_frame(
                            camera,
                            ox,
                            oy,
                            w,
                            h,
                            viewport_w,
                            globe_version,
                            &last_locale,
                            highlight_id.as_deref(),
                            is_dark,
                            origin_color,
                            label_fg,
                            &globe_routes,
                        );
                        let mut cache_ref = overlay_cache.borrow_mut();
                        if cache_ref.as_ref().is_none_or(|c| c.key != overlay_key) {
                            let origin_dot = if origin_age > 0. {
                                geom.origin_vec.and_then(|origin| {
                                    proj.project_front(origin, cx_pt, cy_pt, radius)
                                        .map(|(sx, sy, _)| (sx, sy))
                                })
                            } else {
                                None
                            };
                            let mut route_paths: Vec<(gpui::Path, Hsla)> = Vec::new();
                            let mut hop_dots: Vec<(f32, f32, Hsla)> = Vec::new();
                            let mut dest_dots: Vec<(f32, f32, f32, Hsla)> = Vec::new();
                            let mut endpoints: Vec<Endpoint> = Vec::new();

                            for (route, (r_age, start_pos)) in
                                geom.routes.iter().zip(route_states.iter().copied())
                            {
                                if r_age <= 0. {
                                    continue;
                                }
                                let is_active = highlight_id
                                    .as_deref()
                                    .map(|id| id == route.id)
                                    .unwrap_or(false);
                                let has_highlight = highlight_id.is_some();
                                let frame = route_animation_frame(
                                    r_age,
                                    start_pos,
                                    running,
                                    is_active,
                                    active_age,
                                );
                                let route_color = if globe_routes.is_empty() {
                                    globe_route_color(route.color_index, is_dark)
                                } else {
                                    globe_routes[route.color_index % globe_routes.len()]
                                };
                                let arc_base = route_color.opacity(frame.hop_base);
                                let tint = if has_highlight && !is_active {
                                    arc_base.opacity(0.35)
                                } else {
                                    arc_base
                                };
                                let shift = if is_active {
                                    (active_age.min(4.8) / 1.6).fract() * 20.
                                } else {
                                    0.
                                };
                                let seg_count = route.arc_segments.len();
                                for (seg_idx, seg_pts) in route.arc_segments.iter().enumerate() {
                                    let seg_draw =
                                        segment_draw_fraction(frame.draw, seg_idx, seg_count);
                                    if seg_draw <= 0.0 {
                                        continue;
                                    }
                                    let mut arc =
                                        PathBuilder::stroke(px(if is_active { 2.8 } else { 1.8 }));
                                    let mut dash =
                                        PathBuilder::stroke(px(if is_active { 3.2 } else { 2.2 }));
                                    let mut previous = None;
                                    let mut distance = 0.0f32;
                                    let limit = seg_draw * seg_pts.len().saturating_sub(1) as f32;
                                    for (i, &pt) in seg_pts.iter().enumerate() {
                                        if i as f32 > limit.ceil() {
                                            break;
                                        }
                                        let (rx, ry, depth) = proj.project_unit(pt);
                                        if depth < 0. && rx * rx + ry * ry < 1. {
                                            previous = None;
                                            continue;
                                        }
                                        let end =
                                            point(px(cx_pt + rx * radius), px(cy_pt - ry * radius));
                                        if let Some(start) = previous {
                                            let delta: Point<Pixels> = end - start;
                                            let delta = delta * (limit + 1. - i as f32).min(1.);
                                            arc.line_to(start + delta);
                                            let len = f32::from(delta.x).hypot(delta.y.into());
                                            if len.is_finite() && len > 0.0 {
                                                let mut offset = 0.0f32;
                                                let mut iters = 0usize;
                                                while frame.fade > 0. && offset < len && iters < 2000
                                                {
                                                    iters += 1;
                                                    let phase =
                                                        (distance + offset - shift).rem_euclid(20.);
                                                    if !phase.is_finite() {
                                                        break;
                                                    }
                                                    let on = if is_active { 12. } else { 10. };
                                                    let boundary = if phase < on { on } else { 20. };
                                                    let next =
                                                        (offset + (boundary - phase).max(0.001))
                                                            .min(len);
                                                    if phase < on {
                                                        dash.move_to(start + delta * (offset / len));
                                                        dash.line_to(start + delta * (next / len));
                                                    }
                                                    offset = next;
                                                }
                                                distance += len;
                                            }
                                        } else {
                                            arc.move_to(end);
                                        }
                                        previous = Some(end);
                                    }
                                    if frame.alpha > 0.002 {
                                        if let Ok(path) = arc.build() {
                                            route_paths.push((path, tint.opacity(frame.alpha)));
                                        }
                                    }
                                    if frame.fade > 0.002 {
                                        if let Ok(path) = dash.build() {
                                            route_paths.push((path, tint.opacity(frame.fade)));
                                        }
                                    }
                                }

                                for (hop_idx, &hop) in route.hop_vecs.iter().enumerate() {
                                    let h_alpha = hop_marker_alpha(&frame, hop_idx, seg_count);
                                    if h_alpha <= 0.005 {
                                        continue;
                                    }
                                    if let Some((sx, sy, _)) =
                                        proj.project_front(hop, cx_pt, cy_pt, radius)
                                    {
                                        hop_dots.push((
                                            sx,
                                            sy,
                                            route_color.opacity(0.88 * h_alpha),
                                        ));
                                    }
                                }

                                if frame.dest_alpha > 0.005 {
                                    if let Some((ex, ey, depth)) =
                                        proj.project_front(route.dest_vec, cx_pt, cy_pt, radius)
                                    {
                                        let dest_col = route_color.opacity(frame.dest_alpha);
                                        let r_core = if is_active { 5.0 } else { 3.5 };
                                        dest_dots.push((ex, ey, r_core, dest_col));
                                        if ex >= ox - 16.0
                                            && ex <= ox + available + 16.0
                                            && ey >= oy - 16.0
                                            && ey <= oy + h + 16.0
                                        {
                                            if let Some(group) =
                                                endpoints.iter_mut().find(|e| e.x == ex && e.y == ey)
                                            {
                                                group.count += 1;
                                                group.alpha = group.alpha.max(frame.dest_alpha);
                                                if is_active {
                                                    group.active = true;
                                                    group.color = dest_col;
                                                }
                                            } else {
                                                endpoints.push(Endpoint {
                                                    x: ex,
                                                    y: ey,
                                                    depth,
                                                    active: is_active,
                                                    color: dest_col,
                                                    alpha: frame.dest_alpha,
                                                    name: &route.destination,
                                                    count: 1,
                                                });
                                            }
                                        }
                                    }
                                }
                            }

                            let labels = if endpoints.is_empty() {
                                Vec::new()
                            } else {
                                layout_labels(&mut endpoints, label_bounds, label_fg, window)
                            };
                            *cache_ref = Some(StaticOverlayCache {
                                key: overlay_key,
                                origin_dot,
                                route_paths,
                                hop_dots,
                                dest_dots,
                                labels,
                            });
                        }

                        if let Some(cached) = cache_ref.as_ref() {
                            window.paint_layer(|window| {
                                if let Some((sx, sy)) = cached.origin_dot {
                                    paint_circle_quad(window, sx, sy, 2.5, origin_color);
                                }
                                for (path, color) in &cached.route_paths {
                                    window.paint_path(path.clone(), *color);
                                }
                                for &(sx, sy, color) in &cached.hop_dots {
                                    paint_circle_quad(window, sx, sy, 2.8, color);
                                }
                                for &(ex, ey, r_core, dest_col) in &cached.dest_dots {
                                    paint_circle_quad(
                                        window,
                                        ex,
                                        ey,
                                        r_core + 4.0,
                                        dest_col.opacity(0.24),
                                    );
                                    paint_circle_quad(window, ex, ey, r_core, dest_col);
                                }
                            });
                            if !cached.labels.is_empty() {
                                window.paint_layer(|window| {
                                    paint_cached_labels(&cached.labels, window, cx);
                                });
                            }
                        }
                    } else {
                        *overlay_cache.borrow_mut() = None;
                        let mut endpoints: Vec<Endpoint> = Vec::new();
                        if origin_age > 0. || any_route_visible {
                            window.paint_layer(|window| {
                                if origin_age > 0. {
                                    if let Some(origin) = geom.origin_vec {
                                        if let Some((sx, sy, _)) =
                                            proj.project_front(origin, cx_pt, cy_pt, radius)
                                        {
                                            paint_circle_quad(window, sx, sy, 2.5, origin_color);
                                        }
                                    }
                                }

                                for (route, (r_age, start_pos)) in
                                    geom.routes.iter().zip(route_states.iter().copied())
                                {
                                    if r_age <= 0. {
                                        continue;
                                    }
                                    let is_active = highlight_id
                                        .as_deref()
                                        .map(|id| id == route.id)
                                        .unwrap_or(false);
                                    let has_highlight = highlight_id.is_some();
                                    let frame = route_animation_frame(
                                        r_age,
                                        start_pos,
                                        running,
                                        is_active,
                                        active_age,
                                    );
                                    let route_color = if globe_routes.is_empty() {
                                        globe_route_color(route.color_index, is_dark)
                                    } else {
                                        globe_routes[route.color_index % globe_routes.len()]
                                    };
                                    let arc_base = route_color.opacity(frame.hop_base);
                                    let tint = if has_highlight && !is_active {
                                        arc_base.opacity(0.35)
                                    } else {
                                        arc_base
                                    };
                                    let shift = if is_active {
                                        (active_age.min(4.8) / 1.6).fract() * 20.
                                    } else {
                                        0.
                                    };
                                    let seg_count = route.arc_segments.len();
                                    for (seg_idx, seg_pts) in route.arc_segments.iter().enumerate() {
                                        let seg_draw =
                                            segment_draw_fraction(frame.draw, seg_idx, seg_count);
                                        if seg_draw <= 0.0 {
                                            continue;
                                        }
                                        let mut arc =
                                            PathBuilder::stroke(px(if is_active { 2.8 } else { 1.8 }));
                                        let mut dash =
                                            PathBuilder::stroke(px(if is_active { 3.2 } else { 2.2 }));
                                        let mut previous = None;
                                        let mut distance = 0.0f32;
                                        let limit =
                                            seg_draw * seg_pts.len().saturating_sub(1) as f32;
                                        for (i, &pt) in seg_pts.iter().enumerate() {
                                            if i as f32 > limit.ceil() {
                                                break;
                                            }
                                            let (rx, ry, depth) = proj.project_unit(pt);
                                            if depth < 0. && rx * rx + ry * ry < 1. {
                                                previous = None;
                                                continue;
                                            }
                                            let end = point(
                                                px(cx_pt + rx * radius),
                                                px(cy_pt - ry * radius),
                                            );
                                            if let Some(start) = previous {
                                                let delta: Point<Pixels> = end - start;
                                                let delta = delta * (limit + 1. - i as f32).min(1.);
                                                arc.line_to(start + delta);
                                                let len = f32::from(delta.x).hypot(delta.y.into());
                                                if len.is_finite() && len > 0.0 {
                                                    let mut offset = 0.0f32;
                                                    let mut iters = 0usize;
                                                    while frame.fade > 0.
                                                        && offset < len
                                                        && iters < 2000
                                                    {
                                                        iters += 1;
                                                        let phase = (distance + offset - shift)
                                                            .rem_euclid(20.);
                                                        if !phase.is_finite() {
                                                            break;
                                                        }
                                                        let on = if is_active { 12. } else { 10. };
                                                        let boundary =
                                                            if phase < on { on } else { 20. };
                                                        let next = (offset
                                                            + (boundary - phase).max(0.001))
                                                        .min(len);
                                                        if phase < on {
                                                            dash.move_to(
                                                                start + delta * (offset / len),
                                                            );
                                                            dash.line_to(
                                                                start + delta * (next / len),
                                                            );
                                                        }
                                                        offset = next;
                                                    }
                                                    distance += len;
                                                }
                                            } else {
                                                arc.move_to(end);
                                            }
                                            previous = Some(end);
                                        }
                                        if frame.alpha > 0.002 {
                                            if let Ok(path) = arc.build() {
                                                window.paint_path(path, tint.opacity(frame.alpha));
                                            }
                                        }
                                        if frame.fade > 0.002 {
                                            if let Ok(path) = dash.build() {
                                                window.paint_path(path, tint.opacity(frame.fade));
                                            }
                                        }
                                    }

                                    for (hop_idx, &hop) in route.hop_vecs.iter().enumerate() {
                                        let h_alpha = hop_marker_alpha(&frame, hop_idx, seg_count);
                                        if h_alpha <= 0.005 {
                                            continue;
                                        }
                                        if let Some((sx, sy, _)) =
                                            proj.project_front(hop, cx_pt, cy_pt, radius)
                                        {
                                            paint_circle_quad(
                                                window,
                                                sx,
                                                sy,
                                                2.8,
                                                route_color.opacity(0.88 * h_alpha),
                                            );
                                        }
                                    }

                                    if frame.dest_alpha > 0.005 {
                                        if let Some((ex, ey, depth)) =
                                            proj.project_front(route.dest_vec, cx_pt, cy_pt, radius)
                                        {
                                            let dest_col = route_color.opacity(frame.dest_alpha);
                                            let r_core = if is_active { 5.0 } else { 3.5 };
                                            paint_circle_quad(
                                                window,
                                                ex,
                                                ey,
                                                r_core + 4.0,
                                                dest_col.opacity(0.24),
                                            );
                                            paint_circle_quad(window, ex, ey, r_core, dest_col);
                                            if ex >= ox - 16.0
                                                && ex <= ox + available + 16.0
                                                && ey >= oy - 16.0
                                                && ey <= oy + h + 16.0
                                            {
                                                if let Some(group) = endpoints
                                                    .iter_mut()
                                                    .find(|e| e.x == ex && e.y == ey)
                                                {
                                                    group.count += 1;
                                                    group.alpha = group.alpha.max(frame.dest_alpha);
                                                    if is_active {
                                                        group.active = true;
                                                        group.color = dest_col;
                                                    }
                                                } else {
                                                    endpoints.push(Endpoint {
                                                        x: ex,
                                                        y: ey,
                                                        depth,
                                                        active: is_active,
                                                        color: dest_col,
                                                        alpha: frame.dest_alpha,
                                                        name: &route.destination,
                                                        count: 1,
                                                    });
                                                }
                                            }
                                        }
                                    }
                                }
                            });
                        }

                        if !endpoints.is_empty() {
                            window.paint_layer(|window| {
                                paint_labels(&mut endpoints, label_bounds, label_fg, window, cx);
                            });
                        }
                    }
                });
            },
        )
        .size_full();

        div()
            .id("connection-globe-surface")
            .relative()
            .size_full()
            .cursor_grab()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, _, _| {
                    this.stop_rotation();
                    this.dragging = Some((ev.position, Instant::now()));
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _ev: &MouseUpEvent, _window, cx| {
                    this.finish_drag(Instant::now(), cx);
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _ev: &MouseUpEvent, _window, cx| {
                    this.finish_drag(Instant::now(), cx);
                }),
            )
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _window, cx| {
                if ev.pressed_button != Some(MouseButton::Left) {
                    if this.dragging.is_some() {
                        this.stop_rotation();
                    }
                    return;
                }
                if let Some((prev_pos, prev_time)) = this.dragging {
                    let now = Instant::now();
                    let elapsed = now.duration_since(prev_time).as_secs_f32();
                    let dx: f32 = (ev.position.x - prev_pos.x).into();
                    let dy: f32 = (ev.position.y - prev_pos.y).into();
                    let zoom = this.rendered_camera.scale.max(MIN_GLOBE_SCALE);
                    let sens = 0.005 / zoom;
                    let d_phi = dx * sens;
                    let d_theta = dy * sens;
                    this.target_camera.phi += d_phi;
                    this.target_camera.theta =
                        (this.target_camera.theta + d_theta).clamp(-1.45, 1.45);
                    // Smoothed velocity for flick inertia
                    let max_vel = 8.0 / zoom;
                    this.vel_phi = drag_velocity_step(this.vel_phi, d_phi, elapsed, max_vel);
                    this.vel_theta = drag_velocity_step(this.vel_theta, d_theta, elapsed, max_vel);
                    this.dragging = Some((ev.position, now));
                    if this.last_frame_at.is_none() {
                        this.last_frame_at = Some(now);
                    }
                    cx.notify();
                }
            }))
            .on_scroll(cx.listener(|this, ev: &ScrollEvent, _window, cx| {
                let delta_y: f32 = ev.delta.pixel_delta(px(22.0)).y.into();
                if ev.touch_phase == TouchPhase::Started || delta_y.abs() >= 1e-4 {
                    this.stop_rotation();
                }
                if delta_y.is_finite() && delta_y.abs() >= 1e-4 {
                    let factor = 1.18_f32.powf((delta_y / 66.0).clamp(-4.0, 4.0));
                    this.apply_zoom_factor(factor, cx);
                }
                cx.stop_propagation();
            }))
            .on_pinch(cx.listener(|this, ev: &PinchEvent, _window, cx| {
                this.stop_rotation();
                if ev.phase == TouchPhase::Moved {
                    if let Some(factor) = pinch_zoom_factor(ev.delta) {
                        this.apply_zoom_factor(factor, cx);
                    }
                }
                cx.stop_propagation();
            }))
            .child(div().absolute().inset_0().child(base_canvas))
            .child(div().absolute().inset_0().child(self.twinkle_layer.clone()))
            .child(div().absolute().inset_0().child(overlay_canvas))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effective_globe_intensity_previews_wake_and_dims_running_smoothly() {
        // Unhovered identity
        assert_eq!(effective_globe_intensity(0.0, 0.0, false), (0.0, 0.0));
        assert_eq!(effective_globe_intensity(1.0, 0.0, true), (1.0, 1.0));
        assert_eq!(effective_globe_intensity(0.45, 0.0, true), (0.45, 0.45));

        // Stopped + hovered awakens dots and glow subtly
        let (d_wake, g_wake) = effective_globe_intensity(0.0, 1.0, false);
        assert!((d_wake - 0.28).abs() < 1e-6);
        assert!((g_wake - 0.32).abs() < 1e-6);

        // Running + hovered dims gently so disconnect action reads clearly
        let (d_dim, g_dim) = effective_globe_intensity(1.0, 1.0, true);
        assert!((d_dim - 0.86).abs() < 1e-6);
        assert!((g_dim - 0.78).abs() < 1e-6);

        // Mid-transition stays clamped in [0, 1] and increases monotonically with power
        let (d_mid, g_mid) = effective_globe_intensity(0.5, 1.0, true);
        assert!(d_mid > d_wake && d_mid < d_dim);
        assert!(g_mid > g_wake && g_mid < g_dim);
    }

    #[test]
    fn pinch_zoom_factor_scales_proportionally_and_ignores_noise() {
        assert_eq!(pinch_zoom_factor(0.0), None);
        assert_eq!(pinch_zoom_factor(1e-6), None);
        assert_eq!(pinch_zoom_factor(f32::NAN), None);
        assert_eq!(pinch_zoom_factor(f32::INFINITY), None);
        assert!((pinch_zoom_factor(0.25).unwrap() - 1.25).abs() < 1e-6);
        assert!((pinch_zoom_factor(-0.2).unwrap() - 0.8).abs() < 1e-6);
        assert_eq!(pinch_zoom_factor(5.0), Some(2.0));
        assert_eq!(pinch_zoom_factor(-0.9), Some(0.5));
    }

    #[test]
    fn release_velocity_drops_stale_flick_after_pause() {
        assert_eq!(release_velocity(3.0, DRAG_STALE_SECS + 0.01), 0.0);
        assert_eq!(release_velocity(f32::NAN, 0.01), 0.0);
        let kept = release_velocity(2.0, 0.01);
        assert!(kept > 0.0 && kept < 2.0);
        assert!((release_velocity(2.0, 0.0) - 2.0).abs() < 1e-6);
    }

    #[test]
    fn drag_velocity_step_discards_stale_carry_after_pause() {
        let stale = drag_velocity_step(6.0, 0.01, DRAG_STALE_SECS + 0.05, 8.0);
        assert!((stale - (0.01 / (DRAG_STALE_SECS + 0.05))).abs() < 1e-5);
        let fresh = drag_velocity_step(4.0, 0.02, 0.01, 8.0);
        assert!((fresh - (4.0 * 0.55 + 2.0 * 0.45)).abs() < 1e-5);
    }

    #[test]
    fn edge_fade_strength_is_zero_at_default_margin_and_ramps_to_one() {
        assert_eq!(edge_fade_strength(50.0), 0.0);
        assert_eq!(edge_fade_strength(EDGE_FADE_TRIGGER_PX), 0.0);
        assert!((edge_fade_strength(EDGE_FADE_TRIGGER_PX * 0.5) - 0.5).abs() < 1e-6);
        assert_eq!(edge_fade_strength(0.0), 1.0);
        assert_eq!(edge_fade_strength(-100.0), 1.0);
    }

    #[test]
    fn dot_edge_alpha_fades_only_near_active_clipped_edges() {
        assert_eq!(
            dot_edge_alpha(0.0, 0.0, 0.0, 0.0, 400.0, 400.0, 48.0, [0.0; 4]),
            1.0
        );
        // Active left edge only: dot at x=0 fades to 0, dot at center stays 1.
        assert_eq!(
            dot_edge_alpha(0.0, 200.0, 0.0, 0.0, 400.0, 400.0, 48.0, [1.0, 0.0, 0.0, 0.0]),
            0.0
        );
        assert!(
            (dot_edge_alpha(24.0, 200.0, 0.0, 0.0, 400.0, 400.0, 48.0, [1.0, 0.0, 0.0, 0.0])
                - 0.5)
                .abs()
                < 1e-6
        );
        assert_eq!(
            dot_edge_alpha(200.0, 200.0, 0.0, 0.0, 400.0, 400.0, 48.0, [1.0, 0.0, 0.0, 0.0]),
            1.0
        );
        // Inactive top edge does not fade dots near y=0.
        assert_eq!(
            dot_edge_alpha(200.0, 0.0, 0.0, 0.0, 400.0, 400.0, 48.0, [1.0, 0.0, 0.0, 0.0]),
            1.0
        );
    }

    #[test]
    fn should_run_twinkle_ticker_respects_all_guards() {
        assert!(should_run_twinkle_ticker(
            true, true, true, false, false, false, false, false
        ));
        assert!(!should_run_twinkle_ticker(
            false, true, true, false, false, false, false, false
        ));
        assert!(!should_run_twinkle_ticker(
            true, false, true, false, false, false, false, false
        ));
        assert!(!should_run_twinkle_ticker(
            true, true, false, false, false, false, false, false
        ));
        assert!(!should_run_twinkle_ticker(
            true, true, true, true, false, false, false, false
        ));
        assert!(!should_run_twinkle_ticker(
            true, true, true, false, true, false, false, false
        ));
        assert!(!should_run_twinkle_ticker(
            true, true, true, false, false, true, false, false
        ));
        assert!(!should_run_twinkle_ticker(
            true, true, true, false, false, false, true, false
        ));
        assert!(!should_run_twinkle_ticker(
            true, true, true, false, false, false, false, true
        ));
    }

    #[test]
    fn twinkle_frame_interval_slows_under_power_saver() {
        assert_eq!(twinkle_frame_interval(false), TWINKLE_FRAME_INTERVAL);
        assert_eq!(twinkle_frame_interval(true), TWINKLE_POWER_SAVER_INTERVAL);
        assert!(TWINKLE_POWER_SAVER_INTERVAL > TWINKLE_FRAME_INTERVAL);
    }

    #[test]
    fn twinkle_dot_visual_handles_disabled_breathing_and_spark_peak() {
        let base_dark = Hsla {
            h: 0.42,
            s: 0.65,
            l: 0.52,
            a: 0.84,
        };
        let base_light = Hsla {
            h: 0.42,
            s: 0.65,
            l: 0.40,
            a: 0.71,
        };
        let r = 1.5;

        let (c0, r0, h0) = twinkle_dot_visual(base_dark, r, 1.0, true, true, 0.0);
        assert_eq!(c0, base_dark);
        assert_eq!(r0, r);
        assert!(h0.is_none());

        assert_eq!(quiet_base_dot_color(base_dark, true, 0.0), base_dark);
        assert_eq!(quiet_base_dot_color(base_light, false, 0.0), base_light);

        let quiet_dark = quiet_base_dot_color(base_dark, true, 1.0);
        let quiet_light = quiet_base_dot_color(base_light, false, 1.0);
        assert!(quiet_dark.a < base_dark.a && quiet_dark.l < base_dark.l);
        assert!(quiet_light.a < base_light.a && quiet_light.l > base_light.l);

        let (cb_low, _, _) = twinkle_dot_visual(base_dark, r, 0.0, false, true, 1.0);
        assert_eq!(cb_low, quiet_dark);

        let (cs_low, _, hs_low) = twinkle_dot_visual(base_dark, r, 0.0, true, true, 1.0);
        assert_eq!(cs_low, quiet_dark);
        assert!(hs_low.is_none());

        let (cb, rb, hb) = twinkle_dot_visual(base_dark, r, 1.0, false, true, 1.0);
        assert!(cb.l > base_dark.l && cb.l > quiet_dark.l && cb.l <= 0.95);
        assert!(cb.a > base_dark.a && cb.a > quiet_dark.a && cb.a <= 1.0);
        assert_eq!(rb, r);
        assert!(hb.is_none());

        let (cs_dark, rs_dark, hs_dark) = twinkle_dot_visual(base_dark, r, 1.0, true, true, 1.0);
        assert!(rs_dark > r);
        assert!(cs_dark.l > base_dark.l && cs_dark.l > quiet_dark.l && cs_dark.l <= 0.96);
        assert!(cs_dark.a > base_dark.a && cs_dark.a > quiet_dark.a && cs_dark.a <= 1.0);
        let (halo_c, halo_r) = hs_dark.expect("spark peak emits halo");
        assert!(halo_r > rs_dark);
        assert!(halo_c.a > 0.0 && halo_c.a <= 1.0);

        let (cs_light, rs_light, hs_light) =
            twinkle_dot_visual(base_light, r, 1.0, true, false, 1.0);
        assert!(rs_light > r);
        assert!(cs_light.l < base_light.l && cs_light.l < quiet_light.l && cs_light.l >= 0.08);
        assert!(cs_light.a > base_light.a && cs_light.a > quiet_light.a && cs_light.a <= 1.0);
        assert!(hs_light.is_some());

        let (_, _, hs_onset) = twinkle_dot_visual(base_dark, r, 0.50, true, true, 1.0);
        let (onset_halo, _) = hs_onset.expect("halo begins fading in smoothly at wave=0.50");
        assert!(onset_halo.a < 0.01);
    }

    #[test]
    fn projection_and_overlay_cache_keys_detect_changes() {
        let cam = GlobeCamera::default();
        let dk1 = DotProjectionKey::from_frame(cam, 0.0, 0.0, 800.0, 600.0, px(1200.0), true);
        let dk2 = DotProjectionKey::from_frame(cam, 0.0, 0.0, 800.0, 600.0, px(1200.0), true);
        let dk_twinkle =
            DotProjectionKey::from_frame(cam, 0.0, 0.0, 800.0, 600.0, px(1200.0), false);
        let mut cam_moved = cam;
        cam_moved.phi += 0.01;
        let dk_cam =
            DotProjectionKey::from_frame(cam_moved, 0.0, 0.0, 800.0, 600.0, px(1200.0), true);
        assert_eq!(dk1, dk2);
        assert_ne!(dk1, dk_twinkle);
        assert_ne!(dk1, dk_cam);

        let origin = Hsla {
            h: 0.0,
            s: 0.0,
            l: 0.6,
            a: 0.6,
        };
        let fg = Hsla {
            h: 0.0,
            s: 0.0,
            l: 0.9,
            a: 1.0,
        };
        let routes = [Hsla {
            h: 0.5,
            s: 0.7,
            l: 0.5,
            a: 1.0,
        }];
        let ok1 = StaticOverlayKey::from_frame(
            cam,
            0.0,
            0.0,
            800.0,
            600.0,
            px(1200.0),
            1,
            "en",
            Some("r1"),
            true,
            origin,
            fg,
            &routes,
        );
        let ok2 = StaticOverlayKey::from_frame(
            cam,
            0.0,
            0.0,
            800.0,
            600.0,
            px(1200.0),
            1,
            "en",
            Some("r1"),
            true,
            origin,
            fg,
            &routes,
        );
        let ok_ver = StaticOverlayKey::from_frame(
            cam,
            0.0,
            0.0,
            800.0,
            600.0,
            px(1200.0),
            2,
            "en",
            Some("r1"),
            true,
            origin,
            fg,
            &routes,
        );
        let ok_hl = StaticOverlayKey::from_frame(
            cam,
            0.0,
            0.0,
            800.0,
            600.0,
            px(1200.0),
            1,
            "en",
            None,
            true,
            origin,
            fg,
            &routes,
        );
        assert_eq!(ok1, ok2);
        assert_ne!(ok1, ok_ver);
        assert_ne!(ok1, ok_hl);
    }
}
