//! Lightweight, click-through seasonal ambient UI overlays (VSync sub-pixel SVG particle fields,
//! bioluminescent fireflies, draped garlands, and cached card edge accents).
//!
//! `SeasonalOverlayView` runs as an independent GPUI entity mounted strictly inside the content
//! area (never over the sidebar or window titlebar), driven by `window.on_next_frame` VSync for
//! silky 60–144Hz sub-pixel motion inside a single `paint_layer`.
//! Stops ticking immediately (0% CPU) when inactive, minimized, hidden, in low-memory mode, or
//! when OS reduced-motion is enabled.

use crate::components::tour::{render_tour_mascot, MascotPose};
use crate::components::{ease_ui, ghost_hover_bg, lucide_icon, power_saver_active, reduced_motion};
use crate::i18n::ActiveI18n;
use crate::state::AppState;
use crate::theme::{mix_hsla, ActiveQzyriumPalette, QzyriumPalette, ThemeModeKind};
use gpui::{
    canvas, div, point, px, quad, radians, size, Animation, AnimationExt as _, AnyElement, App,
    BorderStyle, Bounds, BoxShadow, Context, Corners, Edges, Entity, Hsla, InteractiveElement,
    IntoElement, ParentElement, PathBuilder, Pixels, Render, SharedString,
    StatefulInteractiveElement, Styled, TransformationMatrix, Window,
};
use qzyrium_core::{seasonal_theme_by_id, SeasonalEffect};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const PARTICLE_COUNT_FULL: usize = 30;
const PARTICLE_COUNT_SAVING: usize = 18;
const FRAME_INTERVAL_SAVING: Duration = Duration::from_millis(33);
const MAX_SNOWDRIFT_STEPS: usize = 48;
const CARD_CACHE_SLOTS: usize = 128;

const SNOWFLAKE_SVGS: [SharedString; 3] = [
    SharedString::new_static("seasonal/snowflake-1.svg"),
    SharedString::new_static("seasonal/snowflake-2.svg"),
    SharedString::new_static("seasonal/snowflake-3.svg"),
];

const HEART_SVGS: [SharedString; 3] = [
    SharedString::new_static("seasonal/heart-1.svg"),
    SharedString::new_static("seasonal/heart-2.svg"),
    SharedString::new_static("seasonal/heart-petal.svg"),
];

const SAKURA_SVGS: [SharedString; 3] = [
    SharedString::new_static("seasonal/sakura-1.svg"),
    SharedString::new_static("seasonal/sakura-2.svg"),
    SharedString::new_static("seasonal/sakura-3.svg"),
];

const LEAF_SVGS: [SharedString; 3] = [
    SharedString::new_static("seasonal/leaf-maple.svg"),
    SharedString::new_static("seasonal/leaf-birch.svg"),
    SharedString::new_static("seasonal/leaf-oak.svg"),
];

const SPOOKY_SVGS: [SharedString; 3] = [
    SharedString::new_static("seasonal/spooky-bat.svg"),
    SharedString::new_static("seasonal/spooky-spark.svg"),
    SharedString::new_static("seasonal/spooky-moon.svg"),
];

/// Discrete integer pixel size buckets so GPUI caches only a few rasterized SVG alpha masks in
/// its GPU sprite atlas (zero per-frame SVG re-rasterization).
const SIZE_BUCKETS_FAR: [f32; 2] = [8.0, 9.0];
const SIZE_BUCKETS_MID: [f32; 2] = [10.0, 12.0];
const SIZE_BUCKETS_NEAR: [f32; 2] = [13.0, 15.0];

#[derive(Clone, Copy)]
struct ParticleSpec {
    x_norm: f32,
    y_norm: f32,
    size_px: f32,
    svg_idx: usize,
    speed_y_px: f32,
    drift_x_px: f32,
    sway_amp_px: f32,
    sway_freq: f32,
    spin_rad_per_sec: f32,
    spin_phase: f32,
    twinkle_freq: f32,
    phase: f32,
    alpha: f32,
    tint_mix: f32,
}

#[inline]
fn hash_u32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    x
}

#[inline]
fn hash_f32(seed: u32) -> f32 {
    (hash_u32(seed) & 0x00ff_ffff) as f32 / 16_777_215.0
}

fn build_particles() -> [ParticleSpec; PARTICLE_COUNT_FULL] {
    let mut out = [ParticleSpec {
        x_norm: 0.0,
        y_norm: 0.0,
        size_px: 8.0,
        svg_idx: 0,
        speed_y_px: 12.0,
        drift_x_px: 2.5,
        sway_amp_px: 6.0,
        sway_freq: 0.4,
        spin_rad_per_sec: 0.15,
        spin_phase: 0.0,
        twinkle_freq: 0.65,
        phase: 0.0,
        alpha: 0.15,
        tint_mix: 0.16,
    }; PARTICLE_COUNT_FULL];
    for (i, slot) in out.iter_mut().enumerate() {
        let base = (i as u32).wrapping_mul(19).wrapping_add(0x9e37_79b9);
        let r0 = hash_f32(base ^ 1);
        let r1 = hash_f32(base ^ 2);
        let r2 = hash_f32(base ^ 3);
        let r3 = hash_f32(base ^ 4);
        let r4 = hash_f32(base ^ 5);
        let r5 = hash_f32(base ^ 6);
        let r6 = hash_f32(base ^ 7);
        let r7 = hash_f32(base ^ 8);

        let spin_dir = if (i & 1) == 0 { 1.0 } else { -1.0 };

        // 3 depth strata on the background behind cards: far (0..12), mid (12..23), near (23..30)
        let (size_px, svg_idx, speed_y_px, drift_x_px, sway_amp_px, alpha, spin_speed) = if i < 12 {
            (
                SIZE_BUCKETS_FAR[i % SIZE_BUCKETS_FAR.len()],
                2,
                12.0 + r3 * 7.0,
                2.5 + r4 * 3.5,
                6.0 + r5 * 6.0,
                0.15 + r6 * 0.09,
                0.15 + r2 * 0.20,
            )
        } else if i < 23 {
            (
                SIZE_BUCKETS_MID[i % SIZE_BUCKETS_MID.len()],
                i % 3,
                18.0 + r3 * 9.0,
                4.0 + r4 * 5.0,
                10.0 + r5 * 9.0,
                0.22 + r6 * 0.11,
                0.20 + r2 * 0.24,
            )
        } else {
            (
                SIZE_BUCKETS_NEAR[i % SIZE_BUCKETS_NEAR.len()],
                i % 2,
                24.0 + r3 * 10.0,
                6.0 + r4 * 6.0,
                14.0 + r5 * 11.0,
                0.28 + r6 * 0.12,
                0.24 + r2 * 0.28,
            )
        };

        *slot = ParticleSpec {
            x_norm: r0,
            y_norm: r1,
            size_px,
            svg_idx,
            speed_y_px,
            drift_x_px,
            sway_amp_px,
            sway_freq: 0.40 + r5 * 0.50,
            spin_rad_per_sec: spin_dir * spin_speed,
            spin_phase: r6 * std::f32::consts::TAU,
            twinkle_freq: 0.65 + r7 * 1.0,
            phase: r7 * std::f32::consts::TAU,
            alpha,
            tint_mix: 0.16 + r4 * 0.24,
        };
    }
    out
}

#[inline]
fn particles() -> &'static [ParticleSpec; PARTICLE_COUNT_FULL] {
    static PARTICLES: OnceLock<[ParticleSpec; PARTICLE_COUNT_FULL]> = OnceLock::new();
    PARTICLES.get_or_init(build_particles)
}

pub(crate) fn should_run_snow_ticker(
    effect: Option<SeasonalEffect>,
    window_active: bool,
    view_inactive: bool,
    low_memory: bool,
    reduced: bool,
) -> bool {
    effect.is_some() && window_active && !view_inactive && !low_memory && !reduced
}

#[inline]
fn gaussian(u: f32, center: f32, sigma: f32) -> f32 {
    let d = (u - center) / sigma;
    (-0.5 * d * d).exp()
}

#[inline]
fn smoothstep(t: f32) -> f32 {
    let c = t.clamp(0.0, 1.0);
    c * c * (3.0 - 2.0 * c)
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct SnowdriftGeomKey {
    ox_bits: u32,
    oy_bits: u32,
    w_bits: u32,
    inset_bits: u32,
    clipped: bool,
}

impl SnowdriftGeomKey {
    #[inline]
    fn slot(self) -> usize {
        let mut h = self.ox_bits.wrapping_mul(0x9e37_79b1);
        h ^= self.oy_bits.wrapping_mul(0x85eb_ca77);
        h ^= self.w_bits.wrapping_mul(0xc2b2_ae3d);
        h ^= self.inset_bits.wrapping_mul(0x27d4_eb2f);
        if self.clipped {
            h ^= 0x1656_67b1;
        }
        (hash_u32(h) as usize) & (CARD_CACHE_SLOTS - 1)
    }
}

struct SnowdriftGeomEntry {
    key: SnowdriftGeomKey,
    halo_bounds: Bounds<Pixels>,
    back_path: Option<gpui::Path>,
    front_path: Option<gpui::Path>,
    highlight_path: Option<gpui::Path>,
    glints: [(f32, f32, f32); 3],
    has_glints: bool,
    icicle_path: Option<gpui::Path>,
}

struct CobwebGeomEntry {
    key: SnowdriftGeomKey,
    path: Option<gpui::Path>,
}

thread_local! {
    static SNOWDRIFT_CACHE: RefCell<Box<[Option<SnowdriftGeomEntry>]>> = RefCell::new(
        (0..CARD_CACHE_SLOTS).map(|_| None).collect::<Vec<_>>().into_boxed_slice()
    );
    static COBWEB_CACHE: RefCell<Box<[Option<CobwebGeomEntry>]>> = RefCell::new(
        (0..CARD_CACHE_SLOTS).map(|_| None).collect::<Vec<_>>().into_boxed_slice()
    );
}

fn build_snowdrift_geometry(
    ox: f32,
    oy: f32,
    w: f32,
    corner_inset: f32,
    clipped: bool,
    key: SnowdriftGeomKey,
) -> SnowdriftGeomEntry {
    // Deterministic per-card variation based on rounded card dimensions & position
    let seed = hash_u32(
        ((w / 18.0).round() as u32)
            .wrapping_mul(374_761_393)
            .wrapping_add(((oy / 32.0).round() as i32 as u32).wrapping_mul(668_265_263))
            .wrapping_add(((ox / 32.0).round() as i32 as u32).wrapping_mul(127_412_617)),
    );
    let r_l = hash_f32(seed ^ 1);
    let r_r = hash_f32(seed ^ 2);
    let r_m = hash_f32(seed ^ 3);
    let r_lh = hash_f32(seed ^ 4);
    let r_rh = hash_f32(seed ^ 5);

    let left_x = ox + corner_inset;
    let right_x = ox + w - corner_inset;
    let span = (right_x - left_x).max(16.0);
    let steps = ((span / 8.0).round() as usize).clamp(18, MAX_SNOWDRIFT_STEPS);

    // Asymmetrical pillow centers: left shoulder, right shoulder, optional mid-mound
    let c_left = 0.16 + r_l * 0.10;
    let c_right = 0.74 + r_r * 0.10;
    let c_mid = 0.43 + r_m * 0.14;
    let has_mid = span >= 220.0;

    let s_left = 0.11 + r_lh * 0.035;
    let s_right = 0.105 + r_rh * 0.035;
    let s_mid = 0.10;

    let h_left = 4.6 + r_lh * 2.0;
    let h_right = 4.1 + r_rh * 2.0;
    let h_mid = if has_mid { 2.7 + r_m * 1.4 } else { 0.0 };

    // Fixed stack arrays — zero heap allocations even on scroll cache misses
    let mut xs = [0.0_f32; MAX_SNOWDRIFT_STEPS + 1];
    let mut back_edge = [0.0_f32; MAX_SNOWDRIFT_STEPS + 1];
    let mut front_edge = [0.0_f32; MAX_SNOWDRIFT_STEPS + 1];

    // Baseline where the snowdrift rests flush against the border
    let base_y = if clipped { oy } else { oy + 8.0 };
    let inv_steps = 1.0 / steps as f32;

    for i in 0..=steps {
        let u = i as f32 * inv_steps;
        let x = left_x + span * u;
        let env = smoothstep(u / 0.11) * smoothstep((1.0 - u) / 0.11);

        let back_mound = h_left * 1.12 * gaussian(u, c_left + 0.035, s_left * 1.24)
            + h_right * 1.12 * gaussian(u, c_right - 0.035, s_right * 1.24)
            + if has_mid {
                h_mid * 1.08 * gaussian(u, c_mid + 0.02, s_mid * 1.25)
            } else {
                0.0
            };

        let front_mound = h_left * gaussian(u, c_left, s_left)
            + h_right * gaussian(u, c_right, s_right)
            + if has_mid {
                h_mid * gaussian(u, c_mid, s_mid)
            } else {
                0.0
            };

        let dusting = 1.15 * env;

        xs[i] = x;
        if clipped {
            let back_d = (back_mound * 0.75 * env + dusting * 0.8).clamp(0.0, 6.8);
            let front_d = (front_mound * 0.68 * env + dusting).clamp(0.0, 6.0);
            back_edge[i] = base_y + back_d;
            front_edge[i] = base_y + front_d;
        } else {
            let back_r = (back_mound * env + dusting * 0.75).clamp(0.0, 7.6);
            let front_r = (front_mound * env + dusting).clamp(0.0, 6.8);
            back_edge[i] = base_y - back_r;
            front_edge[i] = base_y - front_r;
        }
    }

    let halo_bounds = Bounds::new(
        point(px(left_x + span * 0.05), px(base_y - 2.0)),
        size(px(span * 0.90), px(2.5)),
    );

    let mut back_pb = PathBuilder::fill();
    back_pb.move_to(point(px(xs[0]), px(base_y)));
    for i in 0..=steps {
        back_pb.line_to(point(px(xs[i]), px(back_edge[i])));
    }
    back_pb.line_to(point(px(xs[steps]), px(base_y)));
    back_pb.close();
    let back_path = back_pb.build().ok();

    let mut front_pb = PathBuilder::fill();
    front_pb.move_to(point(px(xs[0]), px(base_y)));
    for i in 0..=steps {
        front_pb.line_to(point(px(xs[i]), px(front_edge[i])));
    }
    front_pb.line_to(point(px(xs[steps]), px(base_y)));
    front_pb.close();
    let front_path = front_pb.build().ok();

    let (highlight_path, glints, has_glints, icicle_path) = if !clipped {
        let mut hi_pb = PathBuilder::stroke(px(1.0));
        hi_pb.move_to(point(px(xs[0]), px(front_edge[0] + 0.6)));
        for i in 1..=steps {
            hi_pb.line_to(point(px(xs[i]), px(front_edge[i] + 0.6)));
        }
        let hi_path = hi_pb.build().ok();

        let glint_positions = if has_mid {
            [c_left, c_mid, c_right]
        } else {
            [c_left, c_left + 0.06, c_right]
        };
        let mut glint_arr = [(0.0_f32, 0.0_f32, 0.0_f32); 3];
        for (idx, &gu) in glint_positions.iter().enumerate() {
            let si = ((gu * steps as f32).round() as usize).clamp(1, steps - 1);
            let gr = if idx == 1 { 0.85 } else { 1.05 };
            glint_arr[idx] = (xs[si], (front_edge[si] + base_y) * 0.5, gr);
        }

        // Batch all 4 subtle micro-icicles into a single tessellated Path (1 draw call instead of 4)
        let ic_path = if span >= 220.0 {
            let icicle_specs = [
                (c_left - 0.04, 4.4 + r_lh * 1.4, 1.35),
                (c_left + 0.05, 3.0 + r_l * 1.1, 1.05),
                (c_right - 0.03, 4.2 + r_rh * 1.3, 1.3),
                (c_right + 0.04, 2.8 + r_r * 1.0, 1.0),
            ];
            let icicle_top = base_y + 1.3;
            let mut ic_pb = PathBuilder::fill();
            for &(iu, ilen, ihw) in &icicle_specs {
                let ix = left_x + span * iu.clamp(0.06, 0.94);
                ic_pb.move_to(point(px(ix - ihw), px(icicle_top)));
                ic_pb.line_to(point(px(ix + ihw), px(icicle_top)));
                ic_pb.line_to(point(px(ix), px(icicle_top + ilen)));
                ic_pb.close();
            }
            ic_pb.build().ok()
        } else {
            None
        };

        (hi_path, glint_arr, true, ic_path)
    } else {
        (None, [(0.0, 0.0, 0.0); 3], false, None)
    };

    SnowdriftGeomEntry {
        key,
        halo_bounds,
        back_path,
        front_path,
        highlight_path,
        glints,
        has_glints,
        icicle_path,
    }
}

/// Delicate upper-right corner cobweb strictly inside the card (below the 1px top border),
/// tessellated into a single batched stroked `gpui::Path`.
fn build_cobweb_geometry(
    ox: f32,
    oy: f32,
    w: f32,
    corner_inset: f32,
    key: SnowdriftGeomKey,
) -> CobwebGeomEntry {
    let mut pb = PathBuilder::stroke(px(0.85));
    // Anchor tucked just inside the upper-right rounded corner, below the 1px border
    let ax = ox + w - (corner_inset * 0.45).max(3.5);
    let ay = oy + 1.5;
    let max_r = (w * 0.14).clamp(18.0, 28.0);

    // 5 radial spokes fanning from straight-left (PI) to straight-down (PI/2)
    let angles: [f32; 5] = [
        std::f32::consts::PI * 0.98,
        std::f32::consts::PI * 0.86,
        std::f32::consts::PI * 0.74,
        std::f32::consts::PI * 0.62,
        std::f32::consts::PI * 0.51,
    ];
    for &a in &angles {
        pb.move_to(point(px(ax), px(ay)));
        pb.line_to(point(px(ax + a.cos() * max_r), px(ay + a.sin() * max_r)));
    }
    // 3 scalloped concentric web rings connecting spokes
    for &frac in &[0.36_f32, 0.66_f32, 0.94_f32] {
        let r = max_r * frac;
        for seg in 0..(angles.len() - 1) {
            let a0 = angles[seg];
            let a1 = angles[seg + 1];
            let am = (a0 + a1) * 0.5;
            let p0 = point(px(ax + a0.cos() * r), px(ay + a0.sin() * r));
            let pm = point(px(ax + am.cos() * r * 0.87), px(ay + am.sin() * r * 0.87));
            let p1 = point(px(ax + a1.cos() * r), px(ay + a1.sin() * r));
            pb.move_to(p0);
            pb.line_to(pm);
            pb.line_to(p1);
        }
    }

    CobwebGeomEntry {
        key,
        path: pb.build().ok(),
    }
}

/// Ambient seasonal card-edge accent resting cleanly along the top edge of a bordered card.
///
/// Respects GPUI's border paint order (border paints after children):
/// - `Snow`: soft pillowy multi-layer snowdrifts + batched micro-icicles (O(1) cached paths).
/// - `Hearts`: rose-gold edge shimmer + resting miniature hearts/petals.
/// - `Sakura`: pastel blossom edge shimmer + delicate settled sakura petals.
/// - `Fireflies`: warm emerald-amber top sheen + resting bioluminescent dew glints.
/// - `Leaves`: warm amber edge shimmer + resting autumn leaves.
/// - `Spooky`: candlelit violet-orange rim sheen + delicate cached upper-right corner cobweb.
///
/// Renders zero elements when the active palette has no `SeasonalEffect`.
pub fn card_seasonal_overlay(p: &QzyriumPalette, radius: f32, clipped: bool) -> AnyElement {
    let Some(effect) = p.seasonal_effect else {
        return div().into_any_element();
    };

    match effect {
        SeasonalEffect::Snow => render_snowdrift_cap(p, radius, clipped),
        SeasonalEffect::Spooky => render_spooky_card_cap(p, radius, clipped),
        SeasonalEffect::Fireflies => render_firefly_card_cap(p, radius, clipped),
        SeasonalEffect::Hearts | SeasonalEffect::Sakura | SeasonalEffect::Leaves => {
            render_botanical_card_cap(p, effect, radius, clipped)
        }
    }
}

/// Backward-compatible alias for [`card_seasonal_overlay`].
#[inline]
pub fn card_snowdrift_overlay(p: &QzyriumPalette, radius: f32, clipped: bool) -> AnyElement {
    card_seasonal_overlay(p, radius, clipped)
}

fn render_snowdrift_cap(p: &QzyriumPalette, radius: f32, clipped: bool) -> AnyElement {
    let is_dark = p.mode == ThemeModeKind::Dark;
    let frost_glow =
        mix_hsla(p.primary, 0.32, gpui::white()).opacity(if is_dark { 0.18 } else { 0.14 });
    let back_drift_color =
        mix_hsla(p.primary, 0.22, gpui::white()).opacity(if is_dark { 0.46 } else { 0.54 });
    let front_drift_color =
        mix_hsla(p.primary, 0.04, gpui::white()).opacity(if is_dark { 0.95 } else { 0.96 });
    let highlight_color = gpui::white().opacity(if is_dark { 0.88 } else { 0.94 });

    let top_offset = if clipped { 1.0 } else { -8.0 };
    let height_px = if clipped { 8.0 } else { 15.0 };
    let corner_inset = (radius * 0.65).clamp(5.0, 13.0);
    let icicle_color =
        mix_hsla(p.primary, 0.30, gpui::white()).opacity(if is_dark { 0.34 } else { 0.38 });

    div()
        .absolute()
        .top(px(top_offset))
        .left_0()
        .right_0()
        .h(px(height_px))
        .child(
            canvas(
                |_bounds, _window, _cx| {},
                move |bounds: Bounds<Pixels>, _, window, _cx| {
                    let w: f32 = bounds.size.width.into();
                    let h: f32 = bounds.size.height.into();
                    if w < 44.0 || h < 4.0 {
                        return;
                    }
                    let ox: f32 = bounds.origin.x.into();
                    let oy: f32 = bounds.origin.y.into();

                    let key = SnowdriftGeomKey {
                        ox_bits: ox.to_bits(),
                        oy_bits: oy.to_bits(),
                        w_bits: w.to_bits(),
                        inset_bits: corner_inset.to_bits(),
                        clipped,
                    };
                    let slot_idx = key.slot();

                    SNOWDRIFT_CACHE.with(|cell| {
                        let mut table = cell.borrow_mut();
                        let entry = match &table[slot_idx] {
                            Some(cached) if cached.key == key => cached,
                            _ => {
                                table[slot_idx] = Some(build_snowdrift_geometry(
                                    ox,
                                    oy,
                                    w,
                                    corner_inset,
                                    clipped,
                                    key,
                                ));
                                table[slot_idx].as_ref().expect("slot just populated")
                            }
                        };

                        window.paint_layer(|window| {
                            window.paint_drop_shadows(
                                entry.halo_bounds,
                                Corners::all(px(1.25)),
                                &[BoxShadow {
                                    color: frost_glow,
                                    offset: point(px(0.0), px(0.0)),
                                    blur_radius: px(10.0),
                                    spread_radius: px(0.0),
                                    inset: false,
                                }],
                            );

                            if let Some(path) = &entry.back_path {
                                window.paint_path(path.clone(), back_drift_color);
                            }
                            if let Some(path) = &entry.front_path {
                                window.paint_path(path.clone(), front_drift_color);
                            }
                            if let Some(path) = &entry.highlight_path {
                                window.paint_path(path.clone(), highlight_color);
                            }

                            if entry.has_glints {
                                let glint_color = gpui::white().opacity(0.90);
                                for &(gx, gy, gr) in &entry.glints {
                                    window.paint_quad(quad(
                                        Bounds::new(
                                            point(px(gx - gr), px(gy - gr)),
                                            size(px(gr * 2.0), px(gr * 2.0)),
                                        ),
                                        Corners::all(px(gr)),
                                        glint_color,
                                        Edges::default(),
                                        Hsla::transparent_black(),
                                        BorderStyle::Solid,
                                    ));
                                }
                            }

                            if let Some(path) = &entry.icicle_path {
                                window.paint_path(path.clone(), icicle_color);
                            }
                        });
                    });
                },
            )
            .size_full(),
        )
        .into_any_element()
}

fn render_spooky_card_cap(p: &QzyriumPalette, radius: f32, clipped: bool) -> AnyElement {
    let is_dark = p.mode == ThemeModeKind::Dark;
    let rim_glow = mix_hsla(p.primary, 0.42, p.info).opacity(if is_dark { 0.17 } else { 0.12 });
    let web_color = mix_hsla(p.foreground, 0.72, p.info).opacity(if is_dark { 0.24 } else { 0.20 });
    let ember_color = p.primary.opacity(0.75);
    let corner_inset = (radius * 0.65).clamp(5.0, 13.0);

    // Strictly below the 1px top border so GPUI's border never cuts through the cobweb.
    div()
        .absolute()
        .top(px(1.2))
        .left_0()
        .right_0()
        .h(px(30.0))
        .child(
            canvas(
                |_bounds, _window, _cx| {},
                move |bounds: Bounds<Pixels>, _, window, _cx| {
                    let w: f32 = bounds.size.width.into();
                    let h: f32 = bounds.size.height.into();
                    if w < 64.0 || h < 12.0 {
                        return;
                    }
                    let ox: f32 = bounds.origin.x.into();
                    let oy: f32 = bounds.origin.y.into();

                    let left_x = ox + corner_inset;
                    let span = (w - corner_inset * 2.0).max(16.0);

                    window.paint_layer(|window| {
                        // Subtle candlelit top rim shimmer
                        window.paint_drop_shadows(
                            Bounds::new(point(px(left_x), px(oy)), size(px(span), px(1.5))),
                            Corners::all(px(1.0)),
                            &[BoxShadow {
                                color: rim_glow,
                                offset: point(px(0.0), px(0.0)),
                                blur_radius: px(10.0),
                                spread_radius: px(0.0),
                                inset: false,
                            }],
                        );

                        // Cached delicate corner cobweb on medium & wide cards
                        if w >= 160.0 {
                            let key = SnowdriftGeomKey {
                                ox_bits: ox.to_bits(),
                                oy_bits: oy.to_bits(),
                                w_bits: w.to_bits(),
                                inset_bits: corner_inset.to_bits(),
                                clipped,
                            };
                            let slot_idx = key.slot();
                            COBWEB_CACHE.with(|cell| {
                                let mut table = cell.borrow_mut();
                                let entry = match &table[slot_idx] {
                                    Some(cached) if cached.key == key => cached,
                                    _ => {
                                        table[slot_idx] = Some(build_cobweb_geometry(
                                            ox,
                                            oy,
                                            w,
                                            corner_inset,
                                            key,
                                        ));
                                        table[slot_idx].as_ref().expect("slot just populated")
                                    }
                                };
                                if let Some(path) = &entry.path {
                                    window.paint_path(path.clone(), web_color);
                                }
                            });

                            // Tiny warm lantern ember glint near the left shoulder
                            let gx = left_x + span * 0.14;
                            let gy = oy + 1.5;
                            window.paint_quad(quad(
                                Bounds::new(
                                    point(px(gx - 1.2), px(gy - 1.2)),
                                    size(px(2.4), px(2.4)),
                                ),
                                Corners::all(px(1.2)),
                                ember_color,
                                Edges::default(),
                                Hsla::transparent_black(),
                                BorderStyle::Solid,
                            ));
                        }
                    });
                },
            )
            .size_full(),
        )
        .into_any_element()
}

fn render_firefly_card_cap(p: &QzyriumPalette, radius: f32, clipped: bool) -> AnyElement {
    let is_dark = p.mode == ThemeModeKind::Dark;
    let sheen_glow =
        mix_hsla(p.primary, 0.55, p.warning).opacity(if is_dark { 0.16 } else { 0.12 });
    let amber = p.warning;
    let teal = p.primary;
    let top_offset = if clipped { 1.2 } else { -6.0 };
    let height_px = if clipped { 10.0 } else { 12.0 };
    let corner_inset = (radius * 0.65).clamp(5.0, 13.0);

    div()
        .absolute()
        .top(px(top_offset))
        .left_0()
        .right_0()
        .h(px(height_px))
        .child(
            canvas(
                |_bounds, _window, _cx| {},
                move |bounds: Bounds<Pixels>, _, window, _cx| {
                    let w: f32 = bounds.size.width.into();
                    if w < 56.0 {
                        return;
                    }
                    let ox: f32 = bounds.origin.x.into();
                    let oy: f32 = bounds.origin.y.into();
                    let left_x = ox + corner_inset;
                    let span = (w - corner_inset * 2.0).max(16.0);
                    let base_y = if clipped { oy + 2.5 } else { oy + 5.2 };

                    let seed = hash_u32(
                        ((w / 24.0).round() as u32)
                            .wrapping_mul(374_761_393)
                            .wrapping_add(
                                ((oy / 36.0).round() as i32 as u32).wrapping_mul(668_265_263),
                            ),
                    );
                    let count = if span >= 260.0 { 3usize } else { 2usize };

                    window.paint_layer(|window| {
                        window.paint_drop_shadows(
                            Bounds::new(
                                point(px(left_x + span * 0.06), px(base_y - 1.0)),
                                size(px(span * 0.88), px(2.0)),
                            ),
                            Corners::all(px(1.0)),
                            &[BoxShadow {
                                color: sheen_glow,
                                offset: point(px(0.0), px(0.0)),
                                blur_radius: px(10.0),
                                spread_radius: px(0.0),
                                inset: false,
                            }],
                        );

                        for idx in 0..count {
                            let u = match (count, idx) {
                                (2, 0) => 0.16 + hash_f32(seed ^ 1) * 0.14,
                                (2, _) => 0.72 + hash_f32(seed ^ 2) * 0.14,
                                (_, 0) => 0.14 + hash_f32(seed ^ 1) * 0.10,
                                (_, 1) => 0.46 + hash_f32(seed ^ 2) * 0.12,
                                _ => 0.76 + hash_f32(seed ^ 3) * 0.12,
                            };
                            let fx = left_x + span * u;
                            let fy = if clipped {
                                base_y + 1.8
                            } else {
                                base_y - 2.2 - hash_f32(seed ^ (10 + idx as u32)) * 1.4
                            };
                            let col = if idx == 1 { teal } else { amber };

                            // Outer firefly aura
                            window.paint_quad(quad(
                                Bounds::new(
                                    point(px(fx - 4.5), px(fy - 4.5)),
                                    size(px(9.0), px(9.0)),
                                ),
                                Corners::all(px(4.5)),
                                col.opacity(0.18),
                                Edges::default(),
                                Hsla::transparent_black(),
                                BorderStyle::Solid,
                            ));
                            // Bright core
                            window.paint_quad(quad(
                                Bounds::new(
                                    point(px(fx - 1.4), px(fy - 1.4)),
                                    size(px(2.8), px(2.8)),
                                ),
                                Corners::all(px(1.4)),
                                mix_hsla(gpui::white(), 0.55, col).opacity(0.92),
                                Edges::default(),
                                Hsla::transparent_black(),
                                BorderStyle::Solid,
                            ));
                        }
                    });
                },
            )
            .size_full(),
        )
        .into_any_element()
}

/// Resting petals / hearts / autumn leaves perched delicately along the top edge of bordered cards
/// using the already-cached GPU SVG sprite atlas (zero path tessellation, zero heap allocations).
fn render_botanical_card_cap(
    p: &QzyriumPalette,
    effect: SeasonalEffect,
    radius: f32,
    clipped: bool,
) -> AnyElement {
    let is_dark = p.mode == ThemeModeKind::Dark;
    let rim_glow = match effect {
        SeasonalEffect::Hearts => {
            mix_hsla(p.primary, 0.30, p.warning).opacity(if is_dark { 0.17 } else { 0.12 })
        }
        SeasonalEffect::Sakura => {
            mix_hsla(p.primary, 0.25, gpui::white()).opacity(if is_dark { 0.17 } else { 0.13 })
        }
        SeasonalEffect::Leaves => {
            mix_hsla(p.primary, 0.35, p.warning).opacity(if is_dark { 0.18 } else { 0.13 })
        }
        _ => p.primary.opacity(0.14),
    };
    let palette_pair = match effect {
        SeasonalEffect::Hearts => (
            mix_hsla(p.primary, 0.15, gpui::white()),
            mix_hsla(p.destructive, 0.25, p.warning),
        ),
        SeasonalEffect::Sakura => (
            mix_hsla(p.primary, 0.18, gpui::white()),
            mix_hsla(p.primary, 0.42, gpui::white()),
        ),
        SeasonalEffect::Leaves => (p.primary, mix_hsla(p.destructive, 0.45, p.warning)),
        _ => (p.primary, p.warning),
    };

    let top_offset = if clipped { 1.2 } else { -8.0 };
    let height_px = 11.0;
    let corner_inset = (radius * 0.65).clamp(5.0, 13.0);

    div()
        .absolute()
        .top(px(top_offset))
        .left_0()
        .right_0()
        .h(px(height_px))
        .child(
            canvas(
                |_bounds, _window, _cx| {},
                move |bounds: Bounds<Pixels>, _, window, cx| {
                    let w: f32 = bounds.size.width.into();
                    if w < 56.0 {
                        return;
                    }
                    let ox: f32 = bounds.origin.x.into();
                    let oy: f32 = bounds.origin.y.into();
                    let scale = window.scale_factor();
                    let left_x = ox + corner_inset;
                    let span = (w - corner_inset * 2.0).max(16.0);
                    let base_y = if clipped { oy + 1.0 } else { oy + 7.4 };

                    let seed = hash_u32(
                        ((w / 20.0).round() as u32)
                            .wrapping_mul(374_761_393)
                            .wrapping_add(
                                ((oy / 32.0).round() as i32 as u32).wrapping_mul(668_265_263),
                            )
                            .wrapping_add(
                                ((ox / 32.0).round() as i32 as u32).wrapping_mul(127_412_617),
                            ),
                    );

                    let count = if span >= 300.0 {
                        4usize
                    } else if span >= 160.0 {
                        3usize
                    } else {
                        2usize
                    };

                    let sprites: &[SharedString; 3] = match effect {
                        SeasonalEffect::Hearts => &HEART_SVGS,
                        SeasonalEffect::Sakura => &SAKURA_SVGS,
                        SeasonalEffect::Leaves => &LEAF_SVGS,
                        _ => &SNOWFLAKE_SVGS,
                    };

                    window.paint_layer(|window| {
                        window.paint_drop_shadows(
                            Bounds::new(
                                point(px(left_x + span * 0.05), px(base_y - 1.5)),
                                size(px(span * 0.90), px(2.0)),
                            ),
                            Corners::all(px(1.0)),
                            &[BoxShadow {
                                color: rim_glow,
                                offset: point(px(0.0), px(0.0)),
                                blur_radius: px(10.0),
                                spread_radius: px(0.0),
                                inset: false,
                            }],
                        );

                        for idx in 0..count {
                            let r_u = hash_f32(seed ^ (idx as u32 + 1));
                            let r_rot = hash_f32(seed ^ (idx as u32 + 11));
                            let u = match (count, idx) {
                                (2, 0) => 0.14 + r_u * 0.12,
                                (2, _) => 0.74 + r_u * 0.12,
                                (3, 0) => 0.13 + r_u * 0.10,
                                (3, 1) => 0.45 + r_u * 0.12,
                                (3, _) => 0.77 + r_u * 0.10,
                                (_, 0) => 0.11 + r_u * 0.08,
                                (_, 1) => 0.34 + r_u * 0.09,
                                (_, 2) => 0.62 + r_u * 0.09,
                                _ => 0.81 + r_u * 0.08,
                            };

                            let sz = if (idx & 1) == 0 { 10.0_f32 } else { 8.0_f32 };
                            let half = sz * 0.5;
                            let cx_px = left_x + span * u;
                            let cy_px = if clipped {
                                base_y + half + 0.5
                            } else {
                                base_y - half + 0.6
                            };

                            let sprite_idx = match effect {
                                SeasonalEffect::Hearts => {
                                    if (idx & 1) == 0 {
                                        2
                                    } else {
                                        0
                                    }
                                }
                                SeasonalEffect::Sakura => idx % 2,
                                SeasonalEffect::Leaves => idx % 3,
                                _ => 0,
                            };
                            let color = if (idx & 1) == 0 {
                                palette_pair.0.opacity(0.84)
                            } else {
                                palette_pair.1.opacity(0.76)
                            };
                            let rot = (r_rot - 0.5) * 1.15;

                            let left_f = cx_px - half;
                            let top_f = cy_px - half;
                            let base_x = left_f.floor();
                            let base_y_px = top_f.floor();
                            let frac_x = left_f - base_x;
                            let frac_y = top_f - base_y_px;
                            let svg_bounds =
                                Bounds::new(point(px(base_x), px(base_y_px)), size(px(sz), px(sz)));
                            let center = svg_bounds.center();
                            let transform = TransformationMatrix::unit()
                                .translate(
                                    center.scale(scale)
                                        + point(px(frac_x), px(frac_y)).scale(scale),
                                )
                                .rotate(radians(rot))
                                .translate(center.scale(-scale));

                            let _ = window.paint_svg(
                                svg_bounds,
                                sprites[sprite_idx].clone(),
                                None,
                                transform,
                                color,
                                cx,
                            );
                        }
                    });
                },
            )
            .size_full(),
        )
        .into_any_element()
}

struct GarlandWireCache {
    ox_bits: u32,
    oy_bits: u32,
    w_bits: u32,
    path: Option<gpui::Path>,
}

pub struct SeasonalOverlayView {
    state: Entity<AppState>,
    garland_wire_cache: Rc<RefCell<Option<GarlandWireCache>>>,
    elapsed_secs: f32,
    last_frame_at: Option<Instant>,
    window_active: bool,
    last_effect: Option<SeasonalEffect>,
    last_paused: bool,
    power_saver_ticker: Option<gpui::Task<()>>,
    _state_sub: gpui::Subscription,
    _activation_sub: gpui::Subscription,
}

impl SeasonalOverlayView {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let activation_sub = cx.observe_window_activation(window, |this, window, cx| {
            let active = window.is_window_active();
            if this.window_active != active {
                this.window_active = active;
                if !active {
                    this.power_saver_ticker = None;
                    this.last_frame_at = None;
                }
                if this.last_effect.is_some() || cx.palette().seasonal_effect.is_some() {
                    cx.notify();
                }
            }
        });

        let state_sub = cx.observe(&state, |this, st, cx| {
            let effect = cx.palette().seasonal_effect;
            let paused = {
                let s = st.read(cx);
                s.is_view_inactive() || s.is_low_memory_mode()
            };
            if paused || effect.is_none() {
                this.power_saver_ticker = None;
                this.last_frame_at = None;
            }
            // Skip notifying when seasonal overlay is disabled and stayed disabled (0 re-renders
            // during 1Hz traffic/metrics updates when seasonal themes are off or out of season).
            let changed =
                effect != this.last_effect || (effect.is_some() && paused != this.last_paused);
            this.last_effect = effect;
            this.last_paused = paused;
            if changed {
                cx.notify();
            }
        });

        let initial_effect = cx.palette().seasonal_effect;
        let initial_paused = {
            let s = state.read(cx);
            s.is_view_inactive() || s.is_low_memory_mode()
        };

        Self {
            state,
            garland_wire_cache: Rc::new(RefCell::new(None)),
            elapsed_secs: 0.0,
            last_frame_at: None,
            window_active: window.is_window_active(),
            last_effect: initial_effect,
            last_paused: initial_paused,
            power_saver_ticker: None,
            _state_sub: state_sub,
            _activation_sub: activation_sub,
        }
    }

    fn sync_power_saver_ticker(&mut self, use_timer: bool, cx: &mut Context<Self>) {
        if !use_timer {
            self.power_saver_ticker = None;
            return;
        }
        if self.power_saver_ticker.is_some() {
            return;
        }
        let weak = cx.entity().downgrade();
        self.power_saver_ticker = Some(cx.spawn(async move |_this, cx| loop {
            cx.background_executor().timer(FRAME_INTERVAL_SAVING).await;
            if weak.update(cx, |_, cx| cx.notify()).is_err() {
                return;
            }
        }));
    }
}

impl Render for SeasonalOverlayView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Fast-path: borrow palette (zero heap String clones on 60–144Hz VSync ticks) and bail
        // immediately before touching state or OS motion/power queries when inactive.
        let (active_effect, is_dark, primary, warning, destructive, success, info, foreground) = {
            let p = cx.palette();
            let Some(eff) = p.seasonal_effect else {
                self.last_effect = None;
                self.sync_power_saver_ticker(false, cx);
                self.last_frame_at = None;
                *self.garland_wire_cache.borrow_mut() = None;
                return div().size_full().into_any_element();
            };
            (
                eff,
                p.mode == ThemeModeKind::Dark,
                p.primary,
                p.warning,
                p.destructive,
                p.success,
                p.info,
                p.foreground,
            )
        };
        self.last_effect = Some(active_effect);
        if active_effect != SeasonalEffect::Snow {
            *self.garland_wire_cache.borrow_mut() = None;
        }

        let (view_inactive, low_memory) = {
            let s = self.state.read(cx);
            (s.is_view_inactive(), s.is_low_memory_mode())
        };
        self.last_paused = view_inactive || low_memory;
        let window_active = window.is_window_active();
        self.window_active = window_active;

        let reduced = reduced_motion();
        let should_tick = should_run_snow_ticker(
            Some(active_effect),
            window_active,
            view_inactive,
            low_memory,
            reduced,
        );
        let saving = power_saver_active();

        if should_tick {
            let now = Instant::now();
            if let Some(prev) = self.last_frame_at {
                let dt = now.duration_since(prev).as_secs_f32().clamp(0.0, 0.05);
                self.elapsed_secs += dt;
            }
            self.last_frame_at = Some(now);

            if saving {
                self.sync_power_saver_ticker(true, cx);
            } else {
                self.sync_power_saver_ticker(false, cx);
                // Native VSync frame pacing (60/120/144Hz, zero OS timer jitter)
                let view_id = cx.entity_id();
                window.on_next_frame(move |_, cx| cx.notify(view_id));
            }
        } else {
            self.sync_power_saver_ticker(false, cx);
            self.last_frame_at = None;
        }

        let t = self.elapsed_secs;
        let count = if saving || low_memory {
            PARTICLE_COUNT_SAVING
        } else {
            PARTICLE_COUNT_FULL
        };
        let items = &particles()[..count];
        let garland_wire_cache = Rc::clone(&self.garland_wire_cache);

        let top_glow = match active_effect {
            SeasonalEffect::Snow => primary.opacity(if is_dark { 0.045 } else { 0.03 }),
            SeasonalEffect::Hearts => {
                mix_hsla(primary, 0.28, warning).opacity(if is_dark { 0.055 } else { 0.035 })
            }
            SeasonalEffect::Sakura => {
                mix_hsla(primary, 0.20, success).opacity(if is_dark { 0.05 } else { 0.035 })
            }
            SeasonalEffect::Fireflies => {
                mix_hsla(primary, 0.45, warning).opacity(if is_dark { 0.05 } else { 0.035 })
            }
            SeasonalEffect::Leaves => {
                mix_hsla(primary, 0.35, warning).opacity(if is_dark { 0.055 } else { 0.035 })
            }
            SeasonalEffect::Spooky => {
                mix_hsla(info, 0.45, primary).opacity(if is_dark { 0.06 } else { 0.04 })
            }
        };

        let wire_color = foreground.opacity(if is_dark { 0.14 } else { 0.12 });
        let garland_palette = (active_effect == SeasonalEffect::Snow).then_some([
            warning,
            primary,
            destructive,
            success,
        ]);

        let snow_white: Hsla = if is_dark {
            gpui::white()
        } else {
            mix_hsla(primary, 0.45, gpui::white())
        };

        div()
            .size_full()
            .overflow_hidden()
            .child(
                canvas(
                    |_bounds, _window, _cx| {},
                    move |bounds: Bounds<Pixels>, _, window, cx| {
                        let w: f32 = bounds.size.width.into();
                        let h: f32 = bounds.size.height.into();
                        if w < 40.0 || h < 40.0 {
                            return;
                        }
                        let ox: f32 = bounds.origin.x.into();
                        let oy: f32 = bounds.origin.y.into();
                        let scale = window.scale_factor();

                        let margin = 24.0_f32;
                        let span_w = w + margin * 2.0;
                        let span_h = h + margin * 2.0;

                        window.paint_layer(|window| {
                            // Soft atmospheric shimmer near the top of the content zone
                            let gw = (w * 0.62).clamp(220.0, 760.0);
                            let gh = 52.0_f32;
                            let top_bounds = Bounds::new(
                                point(px(ox + (w - gw) * 0.5), px(oy - gh * 0.78)),
                                size(px(gw), px(gh)),
                            );
                            window.paint_drop_shadows(
                                top_bounds,
                                Corners::all(px(gh * 0.5)),
                                &[BoxShadow {
                                    color: top_glow,
                                    offset: point(px(0.0), px(0.0)),
                                    blur_radius: px(84.0),
                                    spread_radius: px(0.0),
                                    inset: false,
                                }],
                            );

                            // Draped top festive garland (New Year only)
                            if let Some(ref palette) = garland_palette {
                                paint_festive_garland(
                                    window,
                                    ox,
                                    oy,
                                    w,
                                    t,
                                    wire_color,
                                    palette,
                                    &garland_wire_cache,
                                );
                            }

                            if active_effect == SeasonalEffect::Fireflies {
                                paint_fireflies(
                                    window, items, ox, oy, w, h, t, warning, primary, success,
                                );
                                return;
                            }

                            let sprites: &[SharedString; 3] = match active_effect {
                                SeasonalEffect::Snow => &SNOWFLAKE_SVGS,
                                SeasonalEffect::Hearts => &HEART_SVGS,
                                SeasonalEffect::Sakura => &SAKURA_SVGS,
                                SeasonalEffect::Leaves => &LEAF_SVGS,
                                SeasonalEffect::Spooky => &SPOOKY_SVGS,
                                SeasonalEffect::Fireflies => unreachable!(),
                            };

                            for (idx, item) in items.iter().enumerate() {
                                // Tailored motion physics per seasonal event
                                let (cx_px, cy_px, rot) = match active_effect {
                                    SeasonalEffect::Snow => {
                                        let y_raw = (item.y_norm * span_h + t * item.speed_y_px)
                                            .rem_euclid(span_h);
                                        let sway = (t * item.sway_freq + item.phase).sin()
                                            * item.sway_amp_px;
                                        let x_raw =
                                            (item.x_norm * span_w + t * item.drift_x_px + sway)
                                                .rem_euclid(span_w);
                                        (
                                            ox + x_raw - margin,
                                            oy + y_raw - margin,
                                            item.spin_phase + t * item.spin_rad_per_sec,
                                        )
                                    }
                                    SeasonalEffect::Hearts => {
                                        // Dreamy upward float (reverse gravity)
                                        let y_raw = (item.y_norm * span_h
                                            - t * item.speed_y_px * 0.78)
                                            .rem_euclid(span_h);
                                        let sway = (t * item.sway_freq * 0.9 + item.phase).sin()
                                            * (item.sway_amp_px * 1.25);
                                        let x_raw = (item.x_norm * span_w
                                            + t * item.drift_x_px * 0.45
                                            + sway)
                                            .rem_euclid(span_w);
                                        // Keep hearts upright with gentle romantic sway; petals spin softly
                                        let rot = if item.svg_idx == 2 {
                                            item.spin_phase + t * item.spin_rad_per_sec * 0.8
                                        } else {
                                            (t * item.sway_freq + item.phase).sin() * 0.24
                                        };
                                        (ox + x_raw - margin, oy + y_raw - margin, rot)
                                    }
                                    SeasonalEffect::Sakura => {
                                        // Diagonal spring breeze drift with graceful petal tumble
                                        let y_raw = (item.y_norm * span_h
                                            + t * item.speed_y_px * 0.85)
                                            .rem_euclid(span_h);
                                        let sway = (t * item.sway_freq * 1.15 + item.phase).sin()
                                            * (item.sway_amp_px * 1.45);
                                        let x_raw = (item.x_norm * span_w
                                            + t * item.drift_x_px * 2.4
                                            + sway)
                                            .rem_euclid(span_w);
                                        let rot = item.spin_phase + t * item.spin_rad_per_sec * 1.3;
                                        (ox + x_raw - margin, oy + y_raw - margin, rot)
                                    }
                                    SeasonalEffect::Leaves => {
                                        // Autumn pendulum glide downward
                                        let y_raw = (item.y_norm * span_h
                                            + t * item.speed_y_px * 0.92)
                                            .rem_euclid(span_h);
                                        let sway = (t * item.sway_freq * 1.1 + item.phase).sin()
                                            * (item.sway_amp_px * 1.85);
                                        let x_raw = (item.x_norm * span_w
                                            + t * item.drift_x_px * 1.35
                                            + sway)
                                            .rem_euclid(span_w);
                                        let rot = item.spin_phase
                                            + (t * item.sway_freq + item.phase).cos() * 0.72
                                            + t * item.spin_rad_per_sec * 0.55;
                                        (ox + x_raw - margin, oy + y_raw - margin, rot)
                                    }
                                    SeasonalEffect::Spooky => {
                                        // Bats glide horizontally with wing-bob; sparks & moons drift upward
                                        if item.svg_idx == 0 {
                                            let dir = if (idx & 1) == 0 { 1.0 } else { -1.0 };
                                            let x_raw = (item.x_norm * span_w
                                                + dir * t * (item.speed_y_px * 1.15))
                                                .rem_euclid(span_w);
                                            let bob = (t * 2.1 + item.phase).sin() * 10.0;
                                            let y_raw = (item.y_norm * span_h
                                                - t * (item.drift_x_px * 0.55)
                                                + bob)
                                                .rem_euclid(span_h);
                                            let rot = (t * 2.1 + item.phase).cos() * 0.16;
                                            (ox + x_raw - margin, oy + y_raw - margin, rot)
                                        } else {
                                            let y_raw = (item.y_norm * span_h
                                                - t * item.speed_y_px * 0.55)
                                                .rem_euclid(span_h);
                                            let sway = (t * item.sway_freq + item.phase).sin()
                                                * item.sway_amp_px;
                                            let x_raw =
                                                (item.x_norm * span_w + sway).rem_euclid(span_w);
                                            let rot = if item.svg_idx == 2 {
                                                -0.25 + (t * 0.45 + item.phase).sin() * 0.15
                                            } else {
                                                item.spin_phase + t * item.spin_rad_per_sec * 0.65
                                            };
                                            (ox + x_raw - margin, oy + y_raw - margin, rot)
                                        }
                                    }
                                    SeasonalEffect::Fireflies => unreachable!(),
                                };

                                // Smooth fade near top and bottom edges of the content zone
                                let edge_fade = ((cy_px - oy + 8.0) / 44.0)
                                    .clamp(0.0, 1.0)
                                    .min(((oy + h - cy_px + 8.0) / 56.0).clamp(0.0, 1.0));
                                if edge_fade <= 0.01 {
                                    continue;
                                }

                                let twinkle =
                                    0.86 + 0.14 * (t * item.twinkle_freq + item.phase).sin();
                                let alpha = item.alpha * edge_fade * twinkle;
                                let base_color = match active_effect {
                                    SeasonalEffect::Snow => {
                                        mix_hsla(primary, item.tint_mix, snow_white)
                                    }
                                    SeasonalEffect::Hearts => match idx % 3 {
                                        0 => mix_hsla(primary, 0.22, gpui::white()),
                                        1 => mix_hsla(destructive, 0.25, primary),
                                        _ => mix_hsla(warning, 0.35, primary),
                                    },
                                    SeasonalEffect::Sakura => match idx % 3 {
                                        0 => mix_hsla(primary, 0.15, gpui::white()),
                                        1 => mix_hsla(primary, 0.42, gpui::white()),
                                        _ => mix_hsla(info, 0.35, primary),
                                    },
                                    SeasonalEffect::Leaves => match idx % 4 {
                                        0 => primary,
                                        1 => warning,
                                        2 => mix_hsla(destructive, 0.45, warning),
                                        _ => mix_hsla(destructive, 0.70, primary),
                                    },
                                    SeasonalEffect::Spooky => match item.svg_idx {
                                        0 => mix_hsla(info, 0.55, primary),
                                        1 => warning,
                                        _ => mix_hsla(primary, 0.35, warning),
                                    },
                                    SeasonalEffect::Fireflies => unreachable!(),
                                };
                                let color = base_color.opacity(alpha);

                                let sz = item.size_px;
                                let half = sz * 0.5;
                                let left_f = cx_px - half;
                                let top_f = cy_px - half;
                                let base_x = left_f.floor();
                                let base_y = top_f.floor();
                                let frac_x = left_f - base_x;
                                let frac_y = top_f - base_y;

                                let svg_bounds = Bounds::new(
                                    point(px(base_x), px(base_y)),
                                    size(px(sz), px(sz)),
                                );
                                let center = svg_bounds.center();
                                let transform = TransformationMatrix::unit()
                                    .translate(
                                        center.scale(scale)
                                            + point(px(frac_x), px(frac_y)).scale(scale),
                                    )
                                    .rotate(radians(rot))
                                    .translate(center.scale(-scale));

                                let _ = window.paint_svg(
                                    svg_bounds,
                                    sprites[item.svg_idx].clone(),
                                    None,
                                    transform,
                                    color,
                                    cx,
                                );
                            }
                        });
                    },
                )
                .size_full(),
            )
            .into_any_element()
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_fireflies(
    window: &mut Window,
    items: &[ParticleSpec],
    ox: f32,
    oy: f32,
    w: f32,
    h: f32,
    t: f32,
    amber: Hsla,
    teal: Hsla,
    mint: Hsla,
) {
    let transparent = Hsla::transparent_black();
    for (idx, item) in items.iter().enumerate() {
        // Organic slow Lissajous drift across the content area
        let fx = 0.18 + item.sway_freq * 0.25;
        let fy = 0.14 + item.twinkle_freq * 0.18;
        let amp_x = 26.0 + item.sway_amp_px * 2.4;
        let amp_y = 18.0 + item.sway_amp_px * 1.8;

        let cx_px = ox + (item.x_norm * w + (t * fx + item.phase).sin() * amp_x).rem_euclid(w);
        let cy_px = oy + (item.y_norm * h + (t * fy + item.spin_phase).cos() * amp_y).rem_euclid(h);

        let edge_fade = ((cy_px - oy + 6.0) / 36.0)
            .clamp(0.0, 1.0)
            .min(((oy + h - cy_px + 6.0) / 48.0).clamp(0.0, 1.0));
        if edge_fade <= 0.01 {
            continue;
        }

        // Realistic asynchronous bioluminescent glow pulse
        let pulse =
            (0.5 + 0.5 * (t * (0.55 + item.twinkle_freq * 0.55) + item.phase).sin()).powf(2.2);
        let vis = (0.14 + 0.86 * pulse) * edge_fade;
        let col = match idx % 5 {
            0..=2 => amber,
            3 => teal,
            _ => mint,
        };

        let base_r = (item.size_px * 0.16).clamp(1.2, 2.3);
        let halo_r = base_r * 5.2;
        window.paint_quad(quad(
            Bounds::new(
                point(px(cx_px - halo_r), px(cy_px - halo_r)),
                size(px(halo_r * 2.0), px(halo_r * 2.0)),
            ),
            Corners::all(px(halo_r)),
            col.opacity(0.11 * vis),
            Edges::default(),
            transparent,
            BorderStyle::Solid,
        ));
        let mid_r = base_r * 2.4;
        window.paint_quad(quad(
            Bounds::new(
                point(px(cx_px - mid_r), px(cy_px - mid_r)),
                size(px(mid_r * 2.0), px(mid_r * 2.0)),
            ),
            Corners::all(px(mid_r)),
            col.opacity(0.28 * vis),
            Edges::default(),
            transparent,
            BorderStyle::Solid,
        ));
        window.paint_quad(quad(
            Bounds::new(
                point(px(cx_px - base_r), px(cy_px - base_r)),
                size(px(base_r * 2.0), px(base_r * 2.0)),
            ),
            Corners::all(px(base_r)),
            mix_hsla(gpui::white(), 0.55 * pulse, col).opacity(0.85 * vis),
            Edges::default(),
            transparent,
            BorderStyle::Solid,
        ));
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_festive_garland(
    window: &mut Window,
    ox: f32,
    oy: f32,
    w: f32,
    t: f32,
    wire_color: Hsla,
    palette: &[Hsla; 4],
    wire_cache: &RefCell<Option<GarlandWireCache>>,
) {
    if w < 140.0 {
        return;
    }
    let swag_count = ((w / 185.0).round() as usize).clamp(2, 8);
    let swag_w = w / swag_count as f32;
    let dip = 9.5_f32;
    let top_y = oy + 1.0;

    // 1. Subtle draped catenary wire (cached across VSync frames until bounds change)
    let (ox_bits, oy_bits, w_bits) = (ox.to_bits(), oy.to_bits(), w.to_bits());
    {
        let mut cache = wire_cache.borrow_mut();
        let hit = cache
            .as_ref()
            .is_some_and(|c| c.ox_bits == ox_bits && c.oy_bits == oy_bits && c.w_bits == w_bits);
        if !hit {
            let mut wire_pb = PathBuilder::stroke(px(1.0));
            let mut started = false;
            for s in 0..swag_count {
                let sx = ox + s as f32 * swag_w;
                let segs = 12usize;
                for k in 0..=segs {
                    let u = k as f32 / segs as f32;
                    let px_x = sx + u * swag_w;
                    let sag = 4.0 * u * (1.0 - u) * dip;
                    let pt = point(px(px_x), px(top_y + sag));
                    if !started {
                        wire_pb.move_to(pt);
                        started = true;
                    } else {
                        wire_pb.line_to(pt);
                    }
                }
            }
            *cache = Some(GarlandWireCache {
                ox_bits,
                oy_bits,
                w_bits,
                path: wire_pb.build().ok(),
            });
        }
        if let Some(path) = cache.as_ref().and_then(|c| c.path.as_ref()) {
            window.paint_path(path.clone(), wire_color);
        }
    }

    // 2. Softly breathing warm festive bulbs spaced gently along each swag
    let bulbs_per_swag = 3usize;
    let mut bulb_idx = 0usize;
    for s in 0..swag_count {
        let sx = ox + s as f32 * swag_w;
        for b in 0..bulbs_per_swag {
            let u = (b as f32 + 0.5) / bulbs_per_swag as f32;
            let bx = sx + u * swag_w;
            let sag = 4.0 * u * (1.0 - u) * dip;
            let by = top_y + sag + 2.4;

            let color = palette[bulb_idx % palette.len()];
            let phase = (bulb_idx as f32) * 1.37;
            let freq = 0.72 + ((bulb_idx % 3) as f32) * 0.18;
            let breath = 0.60 + 0.40 * (t * freq + phase).sin();

            // Outer warm halo
            let hr1 = 9.5;
            window.paint_quad(quad(
                Bounds::new(
                    point(px(bx - hr1), px(by - hr1)),
                    size(px(hr1 * 2.0), px(hr1 * 2.0)),
                ),
                Corners::all(px(hr1)),
                color.opacity(0.08 * breath),
                Edges::default(),
                Hsla::transparent_black(),
                BorderStyle::Solid,
            ));
            // Inner glow
            let hr2 = 4.8;
            window.paint_quad(quad(
                Bounds::new(
                    point(px(bx - hr2), px(by - hr2)),
                    size(px(hr2 * 2.0), px(hr2 * 2.0)),
                ),
                Corners::all(px(hr2)),
                color.opacity(0.20 * breath),
                Edges::default(),
                Hsla::transparent_black(),
                BorderStyle::Solid,
            ));
            // Crisp bulb body
            let br = 2.15;
            window.paint_quad(quad(
                Bounds::new(
                    point(px(bx - br), px(by - br)),
                    size(px(br * 2.0), px(br * 2.0)),
                ),
                Corners::all(px(br)),
                color.opacity(0.84 * breath),
                Edges::default(),
                Hsla::transparent_black(),
                BorderStyle::Solid,
            ));
            // Bright filament highlight
            let cr = 0.9;
            window.paint_quad(quad(
                Bounds::new(
                    point(px(bx - cr), px(by - cr - 0.3)),
                    size(px(cr * 2.0), px(cr * 2.0)),
                ),
                Corners::all(px(cr)),
                gpui::white().opacity(0.85 * breath),
                Edges::default(),
                Hsla::transparent_black(),
                BorderStyle::Solid,
            ));

            bulb_idx += 1;
        }
    }
}

/// Compact, dismissible festive mascot mini-greeting shown in the bottom-right corner of the
/// content zone when a seasonal holiday theme is active and hasn't been dismissed for the current
/// season. Automatically yields to the onboarding tour, What's New, and page modals.
pub fn render_seasonal_mascot_greeting(state_entity: Entity<AppState>, cx: &App) -> AnyElement {
    let (effect, spec) = {
        let p = cx.palette();
        let Some(eff) = p.seasonal_effect else {
            return div().into_any_element();
        };
        let Some(spec) = seasonal_theme_by_id(&p.id) else {
            return div().into_any_element();
        };
        (eff, spec)
    };

    let should_hide = {
        let s = state_entity.read(cx);
        s.tour_open
            || s.whats_new_open
            || s.sysproxy_tun_warning_open
            || s.has_page_modal_open()
            || s.clipboard_url.is_some()
            || s.is_seasonal_greeting_dismissed(spec)
    };
    if should_hide {
        return div().into_any_element();
    }

    let p = cx.palette();
    let locale = cx.locale();
    let (title, body) = spec.localized_greeting(locale);
    let mascot_name = cx.t("app", "tourMascotName");
    let pose = match effect {
        SeasonalEffect::Snow | SeasonalEffect::Sakura => MascotPose::Peace,
        SeasonalEffect::Hearts
        | SeasonalEffect::Fireflies
        | SeasonalEffect::Leaves
        | SeasonalEffect::Spooky => MascotPose::Smirk,
    };
    let hover_bg = ghost_hover_bg(p);
    let border_col = mix_hsla(p.primary, 0.34, p.border);
    let dismiss_state = state_entity.clone();

    let card = div()
        .id(("seasonal-greeting", effect as usize))
        .relative()
        .max_w(px(304.0))
        .pl(px(8.0))
        .pr(px(10.0))
        .py(px(8.0))
        .rounded(px(14.0))
        .bg(p.popover.opacity(0.95))
        .border_1()
        .border_color(border_col)
        .shadow_lg()
        .occlude()
        .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .flex()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .child(render_tour_mascot(p, pose, &mascot_name, 58.0))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(p.foreground)
                        .line_height(px(16.0))
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(11.2))
                        .text_color(p.muted_foreground)
                        .line_height(px(15.0))
                        .child(body),
                ),
        )
        .child(
            div()
                .id("seasonal-greeting-dismiss")
                .self_start()
                .flex_shrink_0()
                .size(px(22.0))
                .rounded_full()
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .hover(move |s| s.bg(hover_bg))
                .on_click(move |_, _, cx| {
                    let key = spec.current_dismiss_key();
                    dismiss_state.update(cx, |s, cx| s.dismiss_seasonal_greeting(key, cx));
                })
                .child(lucide_icon("x", px(12.0), p.muted_foreground)),
        );

    let wrapper = div().absolute().bottom(px(16.0)).right(px(18.0));
    if reduced_motion() {
        wrapper.child(card).into_any_element()
    } else {
        wrapper
            .child(card.with_animation(
                ("seasonal-greeting-enter", effect as usize),
                Animation::new(Duration::from_millis(200)).with_easing(ease_ui),
                |el, t| el.top(px(8.0 * (1.0 - t))).opacity(t),
            ))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snow_ticker_respects_hygiene_gates() {
        for eff in [
            SeasonalEffect::Snow,
            SeasonalEffect::Hearts,
            SeasonalEffect::Sakura,
            SeasonalEffect::Fireflies,
            SeasonalEffect::Leaves,
            SeasonalEffect::Spooky,
        ] {
            assert!(should_run_snow_ticker(Some(eff), true, false, false, false));
            assert!(!should_run_snow_ticker(
                Some(eff),
                false,
                false,
                false,
                false
            ));
        }
        assert!(!should_run_snow_ticker(None, true, false, false, false));
        assert!(!should_run_snow_ticker(
            Some(SeasonalEffect::Snow),
            true,
            true,
            false,
            false
        ));
        assert!(!should_run_snow_ticker(
            Some(SeasonalEffect::Snow),
            true,
            false,
            true,
            false
        ));
        assert!(!should_run_snow_ticker(
            Some(SeasonalEffect::Snow),
            true,
            false,
            false,
            true
        ));
    }

    #[test]
    fn particles_field_is_deterministic_and_bounded() {
        let a = build_particles();
        let b = build_particles();
        assert_eq!(a.len(), PARTICLE_COUNT_FULL);
        for (pa, pb) in a.iter().zip(b.iter()) {
            assert_eq!(pa.x_norm.to_bits(), pb.x_norm.to_bits());
            assert_eq!(pa.y_norm.to_bits(), pb.y_norm.to_bits());
            assert!((0.0..=1.0).contains(&pa.x_norm));
            assert!((0.0..=1.0).contains(&pa.y_norm));
            assert!(pa.size_px >= 8.0 && pa.speed_y_px > 0.0);
            assert!(pa.svg_idx < SNOWFLAKE_SVGS.len());
        }
    }
}
