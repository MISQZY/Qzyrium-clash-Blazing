use super::tooltip::country;
use crate::assets::EmbeddedAssets;
use gpui::{Pixels, px};
use qzyrium_core::GlobeLocations;
use std::f32::consts::PI;
use std::sync::OnceLock;

static LAND_POINTS: OnceLock<Vec<[f32; 3]>> = OnceLock::new();
static LAND_DOT_LAYERS: OnceLock<LandDotLayers> = OnceLock::new();

#[derive(Debug, Clone, Copy)]
pub(super) struct TwinkleDot {
    pub(super) pos: [f32; 3],
    pub(super) phase: f32,
    pub(super) speed: f32,
    pub(super) is_spark: bool,
}

pub(super) struct LandDotLayers {
    pub(super) static_dots: Vec<[f32; 3]>,
    pub(super) twinkle_dots: Vec<TwinkleDot>,
}

#[inline]
fn hash_u32(mut x: u32) -> u32 {
    x = (x ^ 61) ^ (x >> 16);
    x = x.wrapping_add(x << 3);
    x ^= x >> 4;
    x = x.wrapping_mul(0x27d4_eb2d);
    x ^ (x >> 15)
}

#[inline]
fn hash_unit(seed: u32) -> f32 {
    hash_u32(seed) as f32 / u32::MAX as f32
}

pub(super) fn land_dot_layers() -> &'static LandDotLayers {
    LAND_DOT_LAYERS.get_or_init(|| {
        let points = land_points();
        let mut static_dots = Vec::with_capacity(points.len());
        let mut twinkle_dots = Vec::with_capacity(points.len() / 4);
        for (idx, &pos) in points.iter().enumerate() {
            let [x, y, z] = pos;
            if y <= -0.78 || y >= 0.88 {
                static_dots.push(pos);
                continue;
            }
            let seed = hash_u32((idx as u32).wrapping_mul(0x9e37_79b9) ^ 0x517c_c1b7);
            let cluster = 0.5
                + 0.5
                    * ((x * 5.3 + z * 3.7).sin() * (y * 6.1 - x * 2.9).cos()
                        + 0.4 * (z * 9.7 - y * 4.3).sin())
                    .clamp(-1.0, 1.0);
            if hash_unit(seed) < (0.12 + 0.16 * cluster) {
                let is_spark = hash_unit(seed ^ 0x27d4_eb2d) < 0.18;
                let phase = hash_unit(seed ^ 0x9e37_79b9) * std::f32::consts::TAU;
                let speed = if is_spark {
                    0.22 + hash_unit(seed ^ 0xc2b2_ae35) * 0.28
                } else {
                    0.18 + hash_unit(seed ^ 0x85eb_ca6b) * 0.24
                };
                twinkle_dots.push(TwinkleDot {
                    pos,
                    phase,
                    speed,
                    is_spark,
                });
            } else {
                static_dots.push(pos);
            }
        }
        LandDotLayers {
            static_dots,
            twinkle_dots,
        }
    })
}

pub fn land_points() -> &'static [[f32; 3]] {
    LAND_POINTS.get_or_init(|| {
        let Some(asset) = EmbeddedAssets::get("globe-land.png") else {
            return Vec::new();
        };
        let Ok(img) = image::load_from_memory(&asset.data) else {
            return Vec::new();
        };
        let rgba = img.to_rgba8();
        let (w, h) = rgba.dimensions();
        if w == 0 || h == 0 {
            return Vec::new();
        }
        // Exact Electron `canvas-globe.ts` Fibonacci sphere sampling (count = 8000)
        let mut samples = Vec::with_capacity(2800);
        let count = 8000usize;
        let golden_angle = PI * (3.0 - 5.0_f32.sqrt());
        for i in 0..count {
            let y = 1.0 - 2.0 * (i as f32 + 0.5) / count as f32;
            let latitude = y.asin();
            let longitude = (i as f32 * golden_angle) % (PI * 2.0);
            let u = ((longitude / (PI * 2.0)) * w as f32).floor() as u32;
            let v = (((0.5 - latitude / PI) * h as f32).floor() as u32).min(h - 1);
            let px_val = rgba.get_pixel(u.min(w - 1), v)[0];
            if px_val < 128 {
                continue;
            }
            let ring = (1.0 - y * y).sqrt();
            samples.push([-longitude.cos() * ring, y, longitude.sin() * ring]);
        }
        samples
    })
}

pub const DEFAULT_GLOBE_SCALE: f32 = 1.0;
pub const MIN_GLOBE_SCALE: f32 = 0.65;
pub const MAX_GLOBE_SCALE: f32 = 3.2;
const LEGACY_FIT_SCALE_RATIO: f32 = 1.38;

#[derive(Debug, Clone, Copy)]
pub struct GlobeCamera {
    pub phi: f32,
    pub theta: f32,
    pub scale: f32,
}

impl Default for GlobeCamera {
    fn default() -> Self {
        Self {
            phi: -1.95,
            theta: 0.55,
            scale: DEFAULT_GLOBE_SCALE,
        }
    }
}

#[inline(always)]
fn lonlat_to_vec(lon: f32, lat: f32) -> [f32; 3] {
    let rad = PI / 180.0;
    let lon_r = lon * rad;
    let lat_r = lat * rad;
    let cl = lat_r.cos();
    [cl * lon_r.cos(), lat_r.sin(), -cl * lon_r.sin()]
}

fn snap_to_land_point(target: [f32; 3], samples: &[[f32; 3]]) -> [f32; 3] {
    let Some(&first) = samples.first() else {
        return target;
    };
    let mut best = target[0] * first[0] + target[1] * first[1] + target[2] * first[2];
    let mut closest = first;
    for &pt in &samples[1..] {
        let alignment = target[0] * pt[0] + target[1] * pt[1] + target[2] * pt[2];
        if alignment > best {
            best = alignment;
            closest = pt;
        }
    }
    closest
}

#[inline(always)]
fn surface_point(lon: f32, lat: f32) -> [f32; 3] {
    snap_to_land_point(lonlat_to_vec(lon, lat), land_points())
}

#[inline(always)]
fn valid_lonlat(lon: f32, lat: f32) -> bool {
    lon.is_finite() && lat.is_finite()
}

/// Precomputed orthographic rotation matrix matching `canvas-globe.ts`.
#[derive(Clone, Copy)]
pub(super) struct GlobeProjection {
    sp: f32,
    cp: f32,
    st: f32,
    ct: f32,
    spst: f32,
    cpst: f32,
    spct: f32,
    cpct: f32,
}

impl GlobeProjection {
    pub(super) fn from_camera(camera: GlobeCamera) -> Self {
        let sp = camera.phi.sin();
        let cp = camera.phi.cos();
        let st = camera.theta.sin();
        let ct = camera.theta.cos();
        Self {
            sp,
            cp,
            st,
            ct,
            spst: sp * st,
            cpst: cp * st,
            spct: sp * ct,
            cpct: cp * ct,
        }
    }

    #[inline(always)]
    pub(super) fn project_unit(&self, [x, y, z]: [f32; 3]) -> (f32, f32, f32) {
        let rx = self.cp * x + self.sp * z;
        let ry = self.spst * x + self.ct * y - self.cpst * z;
        let depth = -self.spct * x + self.st * y + self.cpct * z;
        (rx, ry, depth)
    }

    #[inline(always)]
    pub(super) fn project_front(
        &self,
        [x, y, z]: [f32; 3],
        cx_pt: f32,
        cy_pt: f32,
        radius: f32,
    ) -> Option<(f32, f32, f32)> {
        let depth = -self.spct * x + self.st * y + self.cpct * z;
        if depth < 0.0 {
            return None;
        }
        let sx = cx_pt + (self.cp * x + self.sp * z) * radius;
        let sy = cy_pt - (self.spst * x + self.ct * y - self.cpst * z) * radius;
        Some((sx, sy, depth))
    }
}

/// Exact Electron `globeLayout(camera, viewport)` geometry.
#[derive(Clone, Copy)]
pub(super) struct GlobeLayout {
    pub(super) available: f32,
    pub(super) radius: f32,
    pub(super) cx_pt: f32,
    pub(super) cy_pt: f32,
}

impl GlobeLayout {
    pub(super) fn compute_with_reserved(
        w: f32,
        h: f32,
        ox: f32,
        oy: f32,
        reserved: f32,
        camera: GlobeCamera,
    ) -> Self {
        let available = (w - reserved).max(120.0);
        let (top, bottom, margin_x) = if reserved > 0.0 {
            (
                (h * 0.155).clamp(48.0, 92.0),
                (h * 0.21).clamp(64.0, 126.0),
                (available * 0.105).clamp(20.0, 60.0),
            )
        } else {
            (
                (h * 0.11).clamp(28.0, 50.0),
                (h * 0.22).clamp(56.0, 110.0),
                (available * 0.10).clamp(20.0, 52.0),
            )
        };
        let usable_h = (h - top - bottom).max(100.0);
        let fit_radius = ((available - margin_x * 2.0) * 0.5)
            .min(usable_h * 0.5)
            .max(40.0);
        let base_radius = fit_radius.min((h * 0.4 * LEGACY_FIT_SCALE_RATIO).max(40.0));
        let radius = (base_radius * camera.scale.clamp(MIN_GLOBE_SCALE, MAX_GLOBE_SCALE)).max(40.0);
        let cx_pt = ox + available * 0.5;
        let cy_pt = oy + top + usable_h * 0.5;
        Self {
            available,
            radius,
            cx_pt,
            cy_pt,
        }
    }

    #[cfg(test)]
    pub(super) fn compute(
        w: f32,
        h: f32,
        ox: f32,
        oy: f32,
        viewport_width: Pixels,
        camera: GlobeCamera,
    ) -> Self {
        Self::compute_with_reserved(w, h, ox, oy, reserved_width(viewport_width), camera)
    }
}

/// Shared stacked-mode predicate based on actual page content dimensions.
pub(crate) fn dashboard_is_stacked(content_w: Pixels, content_h: Pixels, lite_mode: bool) -> bool {
    !lite_mode
        && (content_w < px(540.0)
            || (content_w <= px(620.0) && content_h > content_w * 1.35))
}

/// Right-side width reserved for the floating dashboard control card + padding.
pub(crate) fn reserved_width_for_content(content_w: Pixels, stacked: bool) -> f32 {
    if stacked {
        0.0
    } else if content_w >= px(1520.0) {
        396.0
    } else if content_w >= px(1180.0) {
        368.0
    } else if content_w >= px(940.0) {
        336.0
    } else if content_w > px(760.0) {
        312.0
    } else {
        280.0
    }
}

// CSS media queries use the full viewport, including the sidebar.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn reserved_width(viewport_width: Pixels) -> f32 {
    if viewport_width >= px(1800.0) {
        396.0
    } else if viewport_width >= px(1440.0) {
        368.0
    } else if viewport_width >= px(1200.0) {
        336.0
    } else if viewport_width > px(1000.0) {
        312.0
    } else if viewport_width > px(760.0) {
        264.0
    } else {
        0.0
    }
}

/// Precomputed 3D quadratic Bezier route arcs matching Electron `prepareRouteProjection`.
#[derive(Clone)]
pub(super) struct CachedRouteGeom {
    pub(super) id: String,
    pub(super) color_index: usize,
    pub(super) arc_segments: Vec<Vec<[f32; 3]>>,
    pub(super) hop_vecs: Vec<[f32; 3]>,
    pub(super) dest_vec: [f32; 3],
    pub(super) destination: String,
}

#[derive(Default)]
pub(super) struct CachedGlobeGeometry {
    pub(super) origin_vec: Option<[f32; 3]>,
    pub(super) routes: Vec<CachedRouteGeom>,
}

impl CachedGlobeGeometry {
    pub(super) fn from_locations(loc: &GlobeLocations, locale: &str) -> Self {
        let origin_vec = loc
            .origin
            .as_ref()
            .filter(|o| valid_lonlat(o.lon, o.lat))
            .map(|o| surface_point(o.lon, o.lat));
        let mut routes = Vec::with_capacity(loc.routes.len());
        const ARC_SEGS: usize = 24;

        for route in &loc.routes {
            if !valid_lonlat(route.from.lon, route.from.lat)
                || !valid_lonlat(route.to.lon, route.to.lat)
            {
                continue;
            }
            let mut waypoints = Vec::with_capacity(2 + route.hops.len());
            waypoints.push(surface_point(route.from.lon, route.from.lat));
            let mut hop_vecs = Vec::with_capacity(route.hops.len());
            for hop in &route.hops {
                if !valid_lonlat(hop.lon, hop.lat) {
                    continue;
                }
                let hv = surface_point(hop.lon, hop.lat);
                hop_vecs.push(hv);
                waypoints.push(hv);
            }
            let dest_vec = surface_point(route.to.lon, route.to.lat);
            waypoints.push(dest_vec);

            let mut arc_segments = Vec::with_capacity(waypoints.len().saturating_sub(1));
            for pair in waypoints.windows(2) {
                let a = pair[0];
                let b = pair[1];
                let sx = a[0] + b[0];
                let sy = a[1] + b[1];
                let sz = a[2] + b[2];
                let len = (sx * sx + sy * sy + sz * sz).sqrt();
                let (mx, my, mz) = if len.is_finite() && len > 0.001 {
                    let r_mid = (2.0725 - 0.5 * len).max(1.03);
                    let m = r_mid / len;
                    (sx * m, sy * m, sz * m)
                } else {
                    (0.0, 0.825, 0.0)
                };

                let mut pts = Vec::with_capacity(ARC_SEGS + 1);
                for i in 0..=ARC_SEGS {
                    let t = i as f32 / ARC_SEGS as f32;
                    let u = 1.0 - t;
                    let uu = u * u;
                    let ut2 = 2.0 * u * t;
                    let tt = t * t;
                    pts.push([
                        uu * a[0] + ut2 * mx + tt * b[0],
                        uu * a[1] + ut2 * my + tt * b[1],
                        uu * a[2] + ut2 * mz + tt * b[2],
                    ]);
                }
                arc_segments.push(pts);
            }

            routes.push(CachedRouteGeom {
                id: route.id.clone(),
                destination: {
                    let name = country(&route.to, locale);
                    if name.is_empty() {
                        route.name.clone()
                    } else {
                        name
                    }
                },
                color_index: route.color_index,
                arc_segments,
                hop_vecs,
                dest_vec,
            });
        }

        Self { origin_vec, routes }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qzyrium_core::{GlobeLocations, GlobePoint, GlobeRoute};

    #[test]
    fn snap_to_land_point_picks_closest_dot_and_handles_empty() {
        let target = [0.6_f32, 0.8, 0.0];
        assert_eq!(snap_to_land_point(target, &[]), target);

        let samples = [
            [-1.0_f32, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.7, 0.71, 0.0],
        ];
        assert_eq!(snap_to_land_point(target, &samples), samples[2]);
    }

    #[test]
    fn from_locations_snaps_origin_hops_and_destination_to_land_points() {
        let samples = land_points();
        assert!(!samples.is_empty(), "globe-land.png samples must be loaded");

        let origin = GlobePoint {
            lat: 55.7558,
            lon: 37.6173,
            label: "Moscow, RU".into(),
            country_code: Some("RU".into()),
            city: Some("Moscow".into()),
        };
        let hop = GlobePoint {
            lat: 50.1109,
            lon: 8.6821,
            label: "Frankfurt, DE".into(),
            country_code: Some("DE".into()),
            city: Some("Frankfurt".into()),
        };
        let dest = GlobePoint {
            lat: 35.0,
            lon: -40.0,
            label: "Offshore".into(),
            country_code: None,
            city: None,
        };
        let loc = GlobeLocations {
            origin: Some(origin.clone()),
            routes: vec![GlobeRoute {
                id: "r1".into(),
                name: "Test route".into(),
                color_index: 0,
                from: origin,
                to: dest,
                hops: vec![hop],
                delay: None,
                active_connections: 1,
                is_chain_segment: false,
            }],
            pending_nodes: Vec::new(),
            status_note: None,
        };

        let geom = CachedGlobeGeometry::from_locations(&loc, "en");
        let origin_vec = geom.origin_vec.expect("origin_vec should be present");
        assert!(samples.contains(&origin_vec));

        let route = &geom.routes[0];
        assert_eq!(route.hop_vecs.len(), 1);
        assert!(samples.contains(&route.hop_vecs[0]));
        assert!(samples.contains(&route.dest_vec));
        assert_eq!(route.arc_segments.len(), 2);
        for seg in &route.arc_segments {
            assert!(samples.contains(seg.first().expect("segment start")));
            assert!(samples.contains(seg.last().expect("segment end")));
        }
        assert_eq!(route.arc_segments[0].first(), Some(&origin_vec));
        assert_eq!(route.arc_segments[0].last(), Some(&route.hop_vecs[0]));
        assert_eq!(route.arc_segments[1].first(), Some(&route.hop_vecs[0]));
        assert_eq!(route.arc_segments[1].last(), Some(&route.dest_vec));
    }

    #[test]
    fn layout_preserves_default_fit_and_allows_deep_zoom() {
        let w: f32 = 1000.0;
        let h: f32 = 600.0;
        let vw = px(1280.0);
        let reserved = reserved_width(vw);
        let available = (w - reserved).max(120.0);
        let (top, bottom, margin_x) = if reserved > 0.0 {
            (92.0, 126.0, 60.0)
        } else {
            (50.0, 110.0, 52.0)
        };
        let usable_h = (h - top - bottom).max(100.0);
        let fit_radius = ((available - margin_x * 2.0) * 0.5)
            .min(usable_h * 0.5)
            .max(40.0);
        let expected_base = fit_radius.min((h * 0.4 * LEGACY_FIT_SCALE_RATIO).max(40.0));

        let default_layout = GlobeLayout::compute(w, h, 0.0, 0.0, vw, GlobeCamera::default());
        assert!((default_layout.radius - expected_base).abs() < 1e-3);

        let zoom_2 = GlobeLayout::compute(
            w,
            h,
            0.0,
            0.0,
            vw,
            GlobeCamera {
                scale: 2.0,
                ..GlobeCamera::default()
            },
        );
        assert!(zoom_2.radius > fit_radius);
        assert!((zoom_2.radius - expected_base * 2.0).abs() < 1e-3);

        let zoom_max = GlobeLayout::compute(
            w,
            h,
            0.0,
            0.0,
            vw,
            GlobeCamera {
                scale: MAX_GLOBE_SCALE,
                ..GlobeCamera::default()
            },
        );
        assert!((zoom_max.radius - expected_base * MAX_GLOBE_SCALE).abs() < 1e-3);

        let zoom_over = GlobeLayout::compute(
            w,
            h,
            0.0,
            0.0,
            vw,
            GlobeCamera {
                scale: 10.0,
                ..GlobeCamera::default()
            },
        );
        assert!((zoom_over.radius - zoom_max.radius).abs() < 1e-3);

        let zoom_min = GlobeLayout::compute(
            w,
            h,
            0.0,
            0.0,
            vw,
            GlobeCamera {
                scale: MIN_GLOBE_SCALE,
                ..GlobeCamera::default()
            },
        );
        assert!((zoom_min.radius - (expected_base * MIN_GLOBE_SCALE).max(40.0)).abs() < 1e-3);

        let zoom_under = GlobeLayout::compute(
            w,
            h,
            0.0,
            0.0,
            vw,
            GlobeCamera {
                scale: 0.1,
                ..GlobeCamera::default()
            },
        );
        assert!((zoom_under.radius - zoom_min.radius).abs() < 1e-3);
    }

    #[test]
    fn land_dot_layers_partition_points_and_filter_poles() {
        let all = land_points();
        let layers = land_dot_layers();
        assert!(!all.is_empty());
        assert_eq!(layers.static_dots.len() + layers.twinkle_dots.len(), all.len());
        assert!(!layers.twinkle_dots.is_empty());

        let mut spark_count = 0usize;
        let mut breath_count = 0usize;
        for dot in &layers.twinkle_dots {
            assert!(dot.pos[1] > -0.78 && dot.pos[1] < 0.88);
            assert!(dot.phase.is_finite() && (0.0..=std::f32::consts::TAU).contains(&dot.phase));
            assert!(dot.speed.is_finite() && dot.speed > 0.0);
            if dot.is_spark {
                spark_count += 1;
            } else {
                breath_count += 1;
            }
        }
        assert!(spark_count > 0);
        assert!(breath_count > 0);
    }
}
