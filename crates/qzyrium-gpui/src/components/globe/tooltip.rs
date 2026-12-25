use gpui::{point, px, Hsla, PathBuilder, Window};
use std::collections::HashMap;
use std::sync::OnceLock;

pub(super) struct Endpoint<'a> {
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) depth: f32,
    pub(super) active: bool,
    pub(super) color: Hsla,
    pub(super) alpha: f32,
    pub(super) name: &'a str,
    pub(super) count: usize,
}

pub(super) struct CachedLabel {
    pub(super) leader: Option<gpui::Path>,
    pub(super) leader_color: Hsla,
    pub(super) line: gpui::ShapedLine,
    pub(super) x: f32,
    pub(super) y: f32,
}

pub(super) fn layout_labels(
    endpoints: &mut [Endpoint],
    [left, top, right, bottom]: [f32; 4],
    foreground: Hsla,
    window: &mut Window,
) -> Vec<CachedLabel> {
    endpoints.sort_by(|a, b| b.active.cmp(&a.active).then(b.depth.total_cmp(&a.depth)));
    let mut placed: Vec<(f32, f32, f32)> = Vec::new();
    let mut out = Vec::with_capacity(endpoints.len());
    for e in endpoints.iter() {
        let text = if e.count > 1 {
            format!("{} · {}", e.name, e.count)
        } else {
            e.name.to_owned()
        };
        let mut style = window.text_style();
        style.color = if e.active {
            e.color
        } else {
            foreground.opacity(e.alpha)
        };
        style.font_weight = gpui::FontWeight::MEDIUM;
        let run = style.to_run(text.len());
        let line = window
            .text_system()
            .shape_line(text.into(), px(11.), &[run], None);
        let width = f32::from(line.width).ceil() + 6.;
        'position: for dy in [0., -20., 20., -40., 40., -60., 60., -80., 80.] {
            let y = e.y + dy;
            if y - 8. < top || y + 8. > bottom {
                continue;
            }
            for x in [e.x + 10., e.x - width - 10.] {
                if x < left
                    || x + width > right
                    || placed.iter().any(|&(a, b, w)| {
                        (y - b).abs() < 20. && x < a + w + 5. && x + width + 5. > a
                    })
                    || endpoints
                        .iter()
                        .any(|m| (y - m.y).abs() < 15. && x < m.x + 7. && x + width > m.x - 7.)
                {
                    continue;
                }
                placed.push((x, y, width));
                let mut leader = PathBuilder::stroke(px(1.));
                leader.move_to(point(px(e.x), px(e.y)));
                leader.line_to(point(px(if x < e.x { x + width } else { x }), px(y)));
                let leader_path = leader.build().ok();
                out.push(CachedLabel {
                    leader: leader_path,
                    leader_color: e.color.opacity(0.75),
                    line,
                    x: x + 3.,
                    y: y - 8.,
                });
                break 'position;
            }
        }
    }
    out
}

pub(super) fn paint_cached_labels(labels: &[CachedLabel], window: &mut Window, cx: &mut gpui::App) {
    for label in labels {
        if let Some(ref leader) = label.leader {
            window.paint_path(leader.clone(), label.leader_color);
        }
        let _ = label.line.paint(
            point(px(label.x), px(label.y)),
            px(16.),
            gpui::TextAlign::Left,
            None,
            window,
            cx,
        );
    }
}

pub(super) fn paint_labels(
    endpoints: &mut [Endpoint],
    bounds: [f32; 4],
    foreground: Hsla,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    let labels = layout_labels(endpoints, bounds, foreground, window);
    paint_cached_labels(&labels, window, cx);
}

pub(super) fn country(point: &qzyrium_core::GlobePoint, locale: &str) -> String {
    // Intl.DisplayNames for the region codes in country-centers.json, in en/ru order.
    static COUNTRIES: OnceLock<HashMap<String, [String; 2]>> = OnceLock::new();
    let countries = COUNTRIES.get_or_init(|| {
        serde_json::from_str(include_str!("../../../assets/country-names.json"))
            .expect("country names")
    });
    let label = point.label.rsplit(", ").next().unwrap_or("").trim();
    let code = point
        .country_code
        .as_deref()
        .unwrap_or(label)
        .trim()
        .to_ascii_uppercase();
    countries
        .get(&code)
        .map(|names| names[usize::from(locale.starts_with("ru"))].clone())
        .unwrap_or_else(|| {
            if label.is_empty() {
                code
            } else {
                label.to_owned()
            }
        })
}

pub(crate) fn route_path(route: &qzyrium_core::GlobeRoute, locale: &str) -> String {
    let mut labels = std::iter::once(&route.from)
        .chain(&route.hops)
        .chain(std::iter::once(&route.to))
        .map(|point| {
            let name = country(point, locale);
            let city = point
                .city
                .as_deref()
                .or_else(|| point.label.split_once(", ").map(|(city, _)| city));
            match city.map(str::trim) {
                Some(city)
                    if !city.is_empty()
                        && !name.is_empty()
                        && !city.eq_ignore_ascii_case(&name)
                        && !point
                            .country_code
                            .as_deref()
                            .is_some_and(|code| city.eq_ignore_ascii_case(code)) =>
                {
                    format!("{city}, {name}")
                }
                Some(city) if name.is_empty() => city.to_owned(),
                _ => name,
            }
        })
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    labels.dedup();
    labels.join(" → ")
}

#[test]
fn route_tooltip_localizes_and_collapses_duplicate_endpoints() {
    use qzyrium_core::{GlobePoint, GlobeRoute};
    let to = GlobePoint {
        label: "DE".into(),
        ..Default::default()
    };
    let route = GlobeRoute {
        from: GlobePoint {
            label: "Vidnoye, Russian Federation".into(),
            country_code: Some("RU".into()),
            ..Default::default()
        },
        hops: vec![to.clone()],
        to,
        ..Default::default()
    };
    assert_eq!(route_path(&route, "en"), "Vidnoye, Russia → Germany");
    assert_eq!(route_path(&route, "ru"), "Vidnoye, Россия → Германия");
}

#[cfg(test)]
mod reveal_tests {
    use super::super::geometry::CachedRouteGeom;
    use super::super::{sync_route_reveals, Reveal, REVEAL_SECONDS};
    use std::collections::HashMap;
    use std::time::{Duration, Instant};

    fn dummy_route(id: &str, dest: [f32; 3]) -> CachedRouteGeom {
        CachedRouteGeom {
            id: id.to_string(),
            color_index: 0,
            arc_segments: Vec::new(),
            hop_vecs: Vec::new(),
            dest_vec: dest,
            destination: id.to_string(),
        }
    }

    #[test]
    fn shutdown_retraces_startup() {
        let start = Instant::now();
        let stop = start + Duration::from_secs(5);
        let mut reveal = Reveal::new(start);
        for ms in [0, 100, 350, 1100, 1700, 1950, 2500] {
            let at = reveal.sample(start + Duration::from_millis(ms), true);
            let mut reverse = Reveal::new(start);
            reverse.reverse(stop, true);
            let back = reverse.sample(stop + Duration::from_millis(2500 - ms), false);
            assert!((at - back).abs() < 0.00001);
        }
        reveal.reverse(stop, true);
        assert_eq!(reveal.sample(stop + Duration::from_secs(3), false), 0.);
    }

    #[test]
    fn quick_toggles_reverse_from_current_frame() {
        let start = Instant::now();
        let mut reveal = Reveal::new(start);
        let stop = start + Duration::from_secs(1);
        reveal.reverse(stop, true);
        assert_eq!(reveal.sample(stop, false), 1.);
        let restart = stop + Duration::from_millis(250);
        reveal.reverse(restart, false);
        assert_eq!(reveal.sample(restart, true), 0.75);
        assert_eq!(
            reveal.sample(restart + Duration::from_millis(250), true),
            1.
        );
    }

    #[test]
    fn skipped_frames_snap_to_target_without_replay() {
        let now = Instant::now();
        let mut reveal = Reveal::new(now);
        assert_eq!(reveal.frame(now, true, false), REVEAL_SECONDS);
        reveal.reverse(now, true);
        assert_eq!(reveal.frame(now, false, false), 0.);
        assert_eq!(reveal.frame(now, false, true), 0.);
    }

    #[test]
    fn sync_route_reveals_animates_only_new_or_changed_routes() {
        let t0 = Instant::now();
        let t1 = t0 + Duration::from_secs(3);
        let t2 = t1 + Duration::from_secs(1);
        let t3 = t2 + Duration::from_secs(1);

        let a = dummy_route("a", [1.0, 0.0, 0.0]);
        let b = dummy_route("b", [0.0, 1.0, 0.0]);
        let mut reveals = HashMap::new();
        reveals.insert("a".to_string(), Reveal::new(t0));

        // Adding B starts B at 0 while leaving A fully revealed.
        sync_route_reveals(
            &mut reveals,
            std::slice::from_ref(&a),
            &[a.clone(), b.clone()],
            t1,
        );
        assert_eq!(reveals["a"].sample(t1, true), REVEAL_SECONDS);
        assert_eq!(reveals["b"].sample(t1, true), 0.);

        // Reordering preserves both reveals.
        sync_route_reveals(
            &mut reveals,
            &[a.clone(), b.clone()],
            &[b.clone(), a.clone()],
            t2,
        );
        assert_eq!(reveals["a"].sample(t2, true), REVEAL_SECONDS);
        assert_eq!(reveals["b"].sample(t2, true), 1.);

        // Changing A's destination coordinates restarts A without touching B.
        let a_moved = dummy_route("a", [0.0, 0.0, 1.0]);
        sync_route_reveals(
            &mut reveals,
            &[b.clone(), a.clone()],
            &[b.clone(), a_moved.clone()],
            t3,
        );
        assert_eq!(reveals["a"].sample(t3, true), 0.);
        assert_eq!(reveals["b"].sample(t3, true), 2.);

        // Removing B prunes it so re-adding B animates freshly.
        let t4 = t3 + Duration::from_secs(1);
        sync_route_reveals(
            &mut reveals,
            &[b.clone(), a_moved.clone()],
            std::slice::from_ref(&a_moved),
            t4,
        );
        assert!(!reveals.contains_key("b"));
        sync_route_reveals(
            &mut reveals,
            std::slice::from_ref(&a_moved),
            &[a_moved.clone(), b],
            t4,
        );
        assert_eq!(reveals["b"].sample(t4, true), 0.);
        assert_eq!(reveals["a"].sample(t4, true), 1.);
    }

    #[test]
    fn disconnect_starts_continuously_and_retracts_from_endpoint_to_origin() {
        use super::super::{hop_marker_alpha, route_animation_frame, segment_draw_fraction};

        // Zero jump at the exact instant disconnect starts (steady state and mid-connect).
        for start_pos in [REVEAL_SECONDS, 1.0_f32, 0.45_f32] {
            for is_active in [false, true] {
                let before = route_animation_frame(start_pos, start_pos, true, is_active, 5.0);
                let after = route_animation_frame(start_pos, start_pos, false, is_active, 5.0);
                assert!((before.draw - after.draw).abs() < 1e-5);
                assert!((before.alpha - after.alpha).abs() < 1e-5);
                assert!((before.fade - after.fade).abs() < 1e-5);
                assert!((before.dest_alpha - after.dest_alpha).abs() < 1e-5);
            }
        }

        let start = route_animation_frame(REVEAL_SECONDS, REVEAL_SECONDS, false, false, 5.0);
        // No initial freeze: after 0.25s of disconnect, draw has already noticeably retracted.
        let early = route_animation_frame(REVEAL_SECONDS - 0.25, REVEAL_SECONDS, false, false, 5.0);
        assert!(early.draw < start.draw - 0.05);
        assert!(early.alpha <= start.alpha + 1e-5);

        let mut prev_draw = start.draw;
        for step in 1..=25 {
            let r_age = REVEAL_SECONDS - step as f32 * 0.1;
            let f = route_animation_frame(r_age, REVEAL_SECONDS, false, false, 5.0);
            assert!(f.draw <= prev_draw + 1e-5);
            assert!(f.alpha <= start.alpha + 1e-5);
            prev_draw = f.draw;
        }

        // Dashes and destination marker release before the arc finishes retracting.
        let at_35pct = route_animation_frame(
            REVEAL_SECONDS * (1.0 - 0.35),
            REVEAL_SECONDS,
            false,
            false,
            5.0,
        );
        assert_eq!(at_35pct.fade, 0.0);
        assert_eq!(at_35pct.dest_alpha, 0.0);
        assert!(at_35pct.draw > 0.0);

        // At retract >= 0.86, arc has completely reached origin while origin_age > 0 fades last.
        let origin_age = REVEAL_SECONDS * (1.0 - 0.86);
        let at_86pct = route_animation_frame(origin_age, REVEAL_SECONDS, false, false, 5.0);
        assert_eq!(at_86pct.draw, 0.0);
        assert_eq!(at_86pct.alpha, 0.0);
        assert!(origin_age > 0.3);

        // Multi-hop: outer segment retracts to 0 before inner segment begins retracting,
        // and intermediate hop fades as draw crosses u = 0.5.
        assert_eq!(segment_draw_fraction(0.75, 0, 2), 1.0);
        assert!((segment_draw_fraction(0.75, 1, 2) - 0.5).abs() < 1e-5);
        assert_eq!(segment_draw_fraction(0.4, 1, 2), 0.0);
        assert!((segment_draw_fraction(0.4, 0, 2) - 0.8).abs() < 1e-5);

        let mid_outer = super::super::RouteAnimationFrame {
            draw: 0.75,
            alpha: 0.35,
            fade: 0.0,
            dest_alpha: 0.0,
            hop_base: 1.0,
            retracting: true,
        };
        let crossing_hop = super::super::RouteAnimationFrame {
            draw: 0.49,
            ..mid_outer
        };
        let past_hop = super::super::RouteAnimationFrame {
            draw: 0.40,
            ..mid_outer
        };
        assert_eq!(hop_marker_alpha(&mid_outer, 0, 2), 1.0);
        assert!((hop_marker_alpha(&crossing_hop, 0, 2) - 0.5).abs() < 1e-5);
        assert_eq!(hop_marker_alpha(&past_hop, 0, 2), 0.0);

        // Freshly highlighted route with frozen active_age retracts strictly monotonically.
        let frozen_active_age = 0.25_f32;
        let active_start = route_animation_frame(
            REVEAL_SECONDS,
            REVEAL_SECONDS,
            false,
            true,
            frozen_active_age,
        );
        let active_mid = route_animation_frame(
            REVEAL_SECONDS * 0.5,
            REVEAL_SECONDS,
            false,
            true,
            frozen_active_age,
        );
        let active_end = route_animation_frame(
            REVEAL_SECONDS * (1.0 - 0.86),
            REVEAL_SECONDS,
            false,
            true,
            frozen_active_age,
        );
        assert!(active_mid.draw < active_start.draw);
        assert_eq!(active_end.draw, 0.0);
    }
}
