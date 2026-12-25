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
mod render;
mod state;
#[cfg(test)]
mod tests;
mod tooltip;

pub(crate) use geometry::{dashboard_is_stacked, reserved_width_for_content};
pub use geometry::{land_points, GlobeCamera};
pub(crate) use tooltip::route_path;

use crate::i18n::ActiveI18n;
use crate::state::{AppState, CoreState};
use crate::theme::{globe_route_color, mix_hsla, ActiveQzyriumPalette, ThemeModeKind};
use geometry::{
    land_dot_layers, CachedGlobeGeometry, GlobeLayout, GlobeProjection, MAX_GLOBE_SCALE,
    MIN_GLOBE_SCALE,
};
use gpui::{
    canvas, div, point, px, quad, size, AppContext as _, BorderStyle, Bounds, BoxShadow,
    ContentMask, Context, Corners, Edges, Entity, Hsla, InteractiveElement, IntoElement,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, PathBuilder,
    PinchEvent, Pixels, Point, Render, ScrollEvent, Styled, TouchPhase, Window,
};
use state::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;
use tooltip::{layout_labels, paint_cached_labels, paint_labels, Endpoint};

pub struct GlobeView {
    pub target_camera: GlobeCamera,
    pub rendered_camera: GlobeCamera,
    vel_phi: f32,
    vel_theta: f32,
    last_frame_at: Option<Instant>,
    pub running: bool,
    suspended: bool,
    window_minimized: bool,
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
    endpoint_pulse_ticker: Option<gpui::Task<()>>,
    endpoint_pulse_shared: Rc<RefCell<EndpointPulseSharedState>>,
    endpoint_pulse_layer: Entity<GlobeEndpointPulseLayer>,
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
            window_minimized,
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
                s.window_minimized,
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
                    this.stop_endpoint_pulse_ticker();
                }
                cx.notify();
            }
        });

        let subscription = cx.observe(&state, |this, st, cx| {
            let s = st.read(cx);
            if s.is_view_inactive() || s.active_tab != crate::state::NavTab::Dashboard {
                this.power_hovered = false;
                this.hover_preview = 0.0;
                this.hover_preview_last = None;
                this.twinkle_ticker = None;
                this.stop_endpoint_pulse_ticker();
            }
            if s.view_suspended {
                let changed = !this.suspended;
                this.suspended = true;
                this.window_minimized = s.window_minimized;
                this.twinkle_ticker = None;
                this.stop_endpoint_pulse_ticker();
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
                    let mut ep_shared = this.endpoint_pulse_shared.borrow_mut();
                    ep_shared.endpoints.clear();
                    ep_shared.enabled = false;
                    ep_shared.wave_k = None;
                }
                return;
            }
            let unsuspended = this.suspended;
            this.suspended = false;
            let minimized_changed = this.window_minimized != s.window_minimized;
            this.window_minimized = s.window_minimized;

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
                || s.window_minimized
            {
                this.twinkle_ticker = None;
            }
            if next_lite
                || next_low_mem
                || next_modal_covered
                || !next_running
                || s.window_minimized
            {
                this.stop_endpoint_pulse_ticker();
            }

            let version_changed = this.last_globe_version != next_ver;
            let locale_changed = this.last_locale.as_ref() != cx.locale();
            let running_changed = this.running != next_running;
            let highlight_changed = this.highlight_route_id.as_deref() != next_highlight;

            if !unsuspended
                && !minimized_changed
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
            warm_spark_color: None,
            dot_r: 1.5,
            is_dark: true,
            strength: 0.0,
        }));
        let twinkle_layer = {
            let dot_cache = Rc::clone(&dot_cache);
            let shared = Rc::clone(&twinkle_shared);
            cx.new(|_| GlobeTwinkleLayer { dot_cache, shared })
        };
        let endpoint_pulse_shared = Rc::new(RefCell::new(EndpointPulseSharedState::default()));
        let endpoint_pulse_layer = {
            let shared = Rc::clone(&endpoint_pulse_shared);
            cx.new(|_| GlobeEndpointPulseLayer { shared })
        };
        Self {
            target_camera: cam,
            rendered_camera: cam,
            vel_phi: 0.0,
            vel_theta: 0.0,
            last_frame_at: None,
            running,
            suspended,
            window_minimized,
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
            endpoint_pulse_ticker: None,
            endpoint_pulse_shared,
            endpoint_pulse_layer,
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
        self.twinkle_ticker = Some(cx.spawn(async move |_this, cx| loop {
            let interval = twinkle_frame_interval(super::power_saver_active());
            cx.background_executor().timer(interval).await;
            if layer.update(cx, |_, cx| cx.notify()).is_err() {
                return;
            }
        }));
    }

    fn stop_endpoint_pulse_ticker(&mut self) {
        self.endpoint_pulse_ticker = None;
        self.endpoint_pulse_shared.borrow_mut().wave_k = None;
    }

    fn sync_endpoint_pulse_ticker(&mut self, should_tick: bool, cx: &mut Context<Self>) {
        if !should_tick {
            let had_wave = self.endpoint_pulse_shared.borrow().wave_k.is_some();
            self.stop_endpoint_pulse_ticker();
            if had_wave {
                self.endpoint_pulse_layer.update(cx, |_, cx| cx.notify());
            }
            return;
        }
        if self.endpoint_pulse_ticker.is_some() {
            return;
        }
        let layer = self.endpoint_pulse_layer.downgrade();
        let shared = Rc::clone(&self.endpoint_pulse_shared);
        self.endpoint_pulse_ticker = Some(cx.spawn(async move |_this, cx| loop {
            let (active_ms, pause_ms, frame_ms) =
                endpoint_pulse_timings(super::power_saver_active());
            let frame_dur = std::time::Duration::from_millis(frame_ms);
            let pause_dur = std::time::Duration::from_millis(pause_ms);
            let started = Instant::now();
            loop {
                let elapsed = started.elapsed().as_millis() as u64;
                if elapsed >= active_ms {
                    break;
                }
                let k = endpoint_pulse_eased(elapsed as f32 / active_ms as f32);
                shared.borrow_mut().wave_k = Some(k);
                if layer.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
                cx.background_executor().timer(frame_dur).await;
            }
            shared.borrow_mut().wave_k = None;
            if layer.update(cx, |_, cx| cx.notify()).is_err() {
                return;
            }
            cx.background_executor().timer(pause_dur).await;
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
