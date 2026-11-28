//! Interactive 3D Globe ported 1-to-1 from `cobe-globe.ts` & `canvas-globe.ts`.

use crate::assets::EmbeddedAssets;
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    Bounds, Context, Hsla, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement, PathBuilder, Pixels, Point, Render, ScrollEvent,
    Styled, Window, canvas, div, point, px,
};
use std::f32::consts::PI;
use std::sync::OnceLock;

static LAND_POINTS: OnceLock<Vec<[f32; 3]>> = OnceLock::new();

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
        let mut samples = Vec::with_capacity(3000);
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
            scale: 1.38,
        }
    }
}

#[derive(Debug, Clone)]
pub struct GlobeRoute {
    pub id: String,
    pub from: (f32, f32), // (lon, lat)
    pub to: (f32, f32),
    pub color: Hsla,
    pub country: Option<String>,
    pub connecting: bool,
}

fn lonlat_to_vec(lon: f32, lat: f32) -> [f32; 3] {
    let rad = PI / 180.0;
    let lon_r = lon * rad;
    let lat_r = lat * rad;
    [
        lat_r.cos() * lon_r.cos(),
        lat_r.sin(),
        -lat_r.cos() * lon_r.sin(),
    ]
}

fn project_point(
    v: [f32; 3],
    sp: f32,
    cp: f32,
    st: f32,
    ct: f32,
    cx: f32,
    cy: f32,
    radius: f32,
) -> (f32, f32, f32) {
    let [x, y, z] = v;
    let rx = cp * x + sp * z;
    let ry = sp * st * x + ct * y - cp * st * z;
    let depth = -sp * ct * x + st * y + cp * ct * z;
    (cx + rx * radius, cy - ry * radius, depth)
}

pub struct GlobeView {
    pub camera: GlobeCamera,
    pub running: bool,
    pub routes: Vec<GlobeRoute>,
    dragging: Option<Point<Pixels>>,
}

impl GlobeView {
    pub fn new(_cx: &mut Context<Self>) -> Self {
        Self {
            camera: GlobeCamera::default(),
            running: false,
            routes: Vec::new(),
            dragging: None,
        }
    }

    pub fn set_state(&mut self, running: bool, routes: Vec<GlobeRoute>, cx: &mut Context<Self>) {
        let changed = self.running != running || self.routes.len() != routes.len();
        self.running = running;
        self.routes = routes;
        if changed {
            cx.notify();
        }
    }

    /// Map proxy node/country hint to approximate `(lon, lat)` coordinates for globe arcs.
    pub fn infer_coords(label: &str) -> Option<(f32, f32, &'static str)> {
        let s = label.to_uppercase();
        if s.contains("DE") || s.contains("GERMANY") || s.contains("FRANKFURT") || s.contains("🇩🇪") {
            Some((8.68, 50.11, "DE"))
        } else if s.contains("NL") || s.contains("NETHERLANDS") || s.contains("AMSTERDAM") || s.contains("🇳🇱") {
            Some((4.90, 52.37, "NL"))
        } else if s.contains("US") || s.contains("USA") || s.contains("AMERICA") || s.contains("🇺🇸") {
            Some((-77.04, 38.90, "US"))
        } else if s.contains("GB") || s.contains("UK") || s.contains("LONDON") || s.contains("🇬🇧") {
            Some((-0.12, 51.51, "GB"))
        } else if s.contains("FR") || s.contains("FRANCE") || s.contains("PARIS") || s.contains("🇫🇷") {
            Some((2.35, 48.86, "FR"))
        } else if s.contains("FI") || s.contains("FINLAND") || s.contains("HELSINKI") || s.contains("🇫🇮") {
            Some((24.94, 60.17, "FI"))
        } else if s.contains("SE") || s.contains("SWEDEN") || s.contains("STOCKHOLM") || s.contains("🇸🇪") {
            Some((18.07, 59.33, "SE"))
        } else if s.contains("PL") || s.contains("POLAND") || s.contains("WARSAW") || s.contains("🇵🇱") {
            Some((21.01, 52.23, "PL"))
        } else if s.contains("SG") || s.contains("SINGAPORE") || s.contains("🇸🇬") {
            Some((103.82, 1.35, "SG"))
        } else if s.contains("JP") || s.contains("JAPAN") || s.contains("TOKYO") || s.contains("🇯🇵") {
            Some((139.69, 35.69, "JP"))
        } else if s.contains("HK") || s.contains("HONG") || s.contains("🇭🇰") {
            Some((114.17, 22.32, "HK"))
        } else if s.contains("CA") || s.contains("CANADA") || s.contains("TORONTO") || s.contains("🇨🇦") {
            Some((-79.38, 43.65, "CA"))
        } else if s.contains("TR") || s.contains("TURKEY") || s.contains("ISTANBUL") || s.contains("🇹🇷") {
            Some((28.98, 41.01, "TR"))
        } else if s.contains("LV") || s.contains("LATVIA") || s.contains("RIGA") || s.contains("🇱🇻") {
            Some((24.11, 56.95, "LV"))
        } else if s.contains("EE") || s.contains("ESTONIA") || s.contains("TALLINN") || s.contains("🇪🇪") {
            Some((24.75, 59.44, "EE"))
        } else if s.contains("CH") || s.contains("SWITZ") || s.contains("ZURICH") || s.contains("🇨🇭") {
            Some((8.54, 47.37, "CH"))
        } else {
            None
        }
    }
}

impl Render for GlobeView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let camera = self.camera;
        let running = self.running;
        let routes = self.routes.clone();
        let points = land_points();

        let dot_color = if running {
            p.globe_active.opacity(0.75)
        } else {
            p.globe_inactive.opacity(0.45)
        };
        let sphere_bg = p.globe_surface;
        let sphere_border = if running {
            p.primary.opacity(0.28)
        } else {
            p.border
        };

        div()
            .id("connection-globe")
            .size_full()
            .relative()
            .overflow_hidden()
            .cursor_grab()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, _, _| {
                    this.dragging = Some(ev.position);
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, _| {
                    this.dragging = None;
                }),
            )
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                if let Some(prev) = this.dragging {
                    let dx = f32::from(ev.position.x - prev.x);
                    let dy = f32::from(ev.position.y - prev.y);
                    this.camera.phi += dx * 0.005;
                    this.camera.theta = (this.camera.theta + dy * 0.005).clamp(-1.45, 1.45);
                    this.dragging = Some(ev.position);
                    cx.notify();
                }
            }))
            .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| {
                let delta = ev.delta.pixel_delta(px(16.0));
                let dy = f32::from(delta.y);
                this.camera.scale = (this.camera.scale - dy * 0.0015).clamp(0.8, 2.0);
                cx.notify();
            }))
            .child(
                canvas(
                    move |_bounds, _window, _cx| {},
                    move |bounds: Bounds<Pixels>, _, window, _cx| {
                        let w = f32::from(bounds.size.width).max(1.0);
                        let h = f32::from(bounds.size.height).max(1.0);
                        let ox = f32::from(bounds.origin.x);
                        let oy = f32::from(bounds.origin.y);

                        let fit_radius = ((w - 48.0).min(h - 48.0) / 2.0).max(40.0);
                        let radius = (h * 0.4 * camera.scale).min(fit_radius);
                        let cx_pos = ox + w / 2.0;
                        let cy_pos = oy + h / 2.0;

                        // 1. Sphere disk + subtle rim
                        let mut disk = PathBuilder::fill();
                        let steps = 72;
                        for i in 0..=steps {
                            let ang = (i as f32 / steps as f32) * PI * 2.0;
                            let pt = point(
                                px(cx_pos + ang.cos() * radius),
                                px(cy_pos + ang.sin() * radius),
                            );
                            if i == 0 {
                                disk.move_to(pt);
                            } else {
                                disk.line_to(pt);
                            }
                        }
                        if let Ok(path) = disk.build() {
                            window.paint_path(path, sphere_bg);
                        }

                        let mut rim = PathBuilder::stroke(px(1.0));
                        for i in 0..=steps {
                            let ang = (i as f32 / steps as f32) * PI * 2.0;
                            let pt = point(
                                px(cx_pos + ang.cos() * radius),
                                px(cy_pos + ang.sin() * radius),
                            );
                            if i == 0 {
                                rim.move_to(pt);
                            } else {
                                rim.line_to(pt);
                            }
                        }
                        if let Ok(path) = rim.build() {
                            window.paint_path(path, sphere_border);
                        }

                        // 2. Land dots
                        let sp = camera.phi.sin();
                        let cp = camera.phi.cos();
                        let st = camera.theta.sin();
                        let ct = camera.theta.cos();
                        let dot_r = (radius / 150.0).max(1.1);

                        let mut land_path = PathBuilder::fill();
                        for &pt in points {
                            let (sx, sy, depth) =
                                project_point(pt, sp, cp, st, ct, cx_pos, cy_pos, radius);
                            if depth < 0.0 {
                                continue;
                            }
                            // Octagon dot approximation for fast batched GPU fill
                            land_path.move_to(point(px(sx + dot_r), px(sy)));
                            for k in 1..=6 {
                                let a = (k as f32 / 6.0) * PI * 2.0;
                                land_path.line_to(point(
                                    px(sx + a.cos() * dot_r),
                                    px(sy + a.sin() * dot_r),
                                ));
                            }
                        }
                        if let Ok(path) = land_path.build() {
                            window.paint_path(path, dot_color);
                        }

                        // 3. Route arcs & endpoints
                        for route in &routes {
                            let a = lonlat_to_vec(route.from.0, route.from.1);
                            let b = lonlat_to_vec(route.to.0, route.to.1);
                            let sum = [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
                            let len = (sum[0] * sum[0] + sum[1] * sum[1] + sum[2] * sum[2]).sqrt();
                            let up = [sp * st, ct, -cp * st];
                            let r_mid = if len > 0.001 {
                                (2.0725 - 0.5 * len).max(1.03)
                            } else {
                                1.03
                            };
                            let mid = if len > 0.001 {
                                [
                                    (sum[0] / len) * r_mid + up[0] * 0.015,
                                    (sum[1] / len) * r_mid + up[1] * 0.015,
                                    (sum[2] / len) * r_mid + up[2] * 0.015,
                                ]
                            } else {
                                [0.0, 0.825, 0.0]
                            };

                            let mut arc = PathBuilder::stroke(px(1.75));
                            let mut prev_vis = false;
                            for i in 0..=32 {
                                let t = i as f32 / 32.0;
                                let u = 1.0 - t;
                                let v = [
                                    u * u * a[0] + 2.0 * u * t * mid[0] + t * t * b[0],
                                    u * u * a[1] + 2.0 * u * t * mid[1] + t * t * b[1],
                                    u * u * a[2] + 2.0 * u * t * mid[2] + t * t * b[2],
                                ];
                                let (sx, sy, depth) =
                                    project_point(v, sp, cp, st, ct, cx_pos, cy_pos, radius);
                                let rx = (sx - cx_pos) / radius;
                                let ry = (cy_pos - sy) / radius;
                                let vis = depth >= 0.0 || (rx * rx + ry * ry >= 1.0);
                                if vis {
                                    let p_pt = point(px(sx), px(sy));
                                    if prev_vis {
                                        arc.line_to(p_pt);
                                    } else {
                                        arc.move_to(p_pt);
                                    }
                                }
                                prev_vis = vis;
                            }
                            if let Ok(path) = arc.build() {
                                window.paint_path(path, route.color);
                            }

                            let (ex, ey, edepth) =
                                project_point(b, sp, cp, st, ct, cx_pos, cy_pos, radius);
                            if edepth >= 0.0 {
                                let mut ep = PathBuilder::fill();
                                let er = 4.0_f32;
                                ep.move_to(point(px(ex + er), px(ey)));
                                for k in 1..=8 {
                                    let ang = (k as f32 / 8.0) * PI * 2.0;
                                    ep.line_to(point(
                                        px(ex + ang.cos() * er),
                                        px(ey + ang.sin() * er),
                                    ));
                                }
                                if let Ok(path) = ep.build() {
                                    window.paint_path(path, route.color);
                                }
                            }
                        }
                    },
                )
                .size_full(),
            )
    }
}
