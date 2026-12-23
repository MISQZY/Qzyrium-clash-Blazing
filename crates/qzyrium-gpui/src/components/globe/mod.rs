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
mod state;
#[cfg(test)]
mod tests;
mod tooltip;

pub use geometry::{GlobeCamera, land_points};
pub(crate) use geometry::{dashboard_is_stacked, reserved_width_for_content};
pub(crate) use tooltip::route_path;

use crate::i18n::ActiveI18n;
use crate::state::{AppState, CoreState};
use crate::theme::{ActiveQzyriumPalette, ThemeModeKind, globe_route_color, mix_hsla};
use geometry::{
    CachedGlobeGeometry, GlobeLayout, GlobeProjection, MAX_GLOBE_SCALE,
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
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;
use state::*;
use tooltip::{Endpoint, layout_labels, paint_cached_labels, paint_labels};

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
    last_locale: gpui::SharedString,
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
            let locale_changed = this.last_locale.as_ref() != cx.locale();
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
                this.last_locale = gpui::SharedString::from(cx.locale().to_string());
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
            last_locale: gpui::SharedString::from(cx.locale().to_string()),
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
                            last_locale.clone(),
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

