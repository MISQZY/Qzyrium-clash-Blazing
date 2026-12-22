use super::geometry::{
    GlyphPathKey, ORBIT_DOT_COUNT, PowerButtonMotion, REST_ARC_ANGLE, RimArcKey,
    cursor_rim_angle, orbit_unit_dirs, point_in_circle, step_motion, wrap_angle_diff,
};
    use gpui::{Bounds, Hsla, point, px, size};
    use std::f32::consts::PI;

    #[test]
    fn point_in_circle_accepts_circle_and_rejects_square_corners() {
        let bounds = Bounds::new(point(px(10.0), px(20.0)), size(px(100.0), px(100.0)));
        assert!(point_in_circle(bounds, point(px(60.0), px(70.0))));
        assert!(point_in_circle(bounds, point(px(10.0), px(70.0))));
        assert!(point_in_circle(bounds, point(px(60.0), px(20.0))));
        // Square bounding box corners lie outside the inscribed circle.
        assert!(!point_in_circle(bounds, point(px(12.0), px(22.0))));
        assert!(!point_in_circle(bounds, point(px(108.0), px(118.0))));
        // Degenerate bounds always return false.
        let tiny = Bounds::new(point(px(0.0), px(0.0)), size(px(2.0), px(2.0)));
        assert!(!point_in_circle(tiny, point(px(1.0), px(1.0))));
    }

    #[test]
    fn wrap_angle_diff_takes_shortest_path() {
        assert!((wrap_angle_diff(0.0) - 0.0).abs() < 1e-6);
        assert!((wrap_angle_diff(3.0 * PI / 2.0) - (-PI / 2.0)).abs() < 1e-5);
        assert!((wrap_angle_diff(-3.0 * PI / 2.0) - (PI / 2.0)).abs() < 1e-5);
        assert!((wrap_angle_diff(PI) - PI).abs() < 1e-5);
        assert!((wrap_angle_diff(-PI) - PI).abs() < 1e-5);
    }

    #[test]
    fn cursor_rim_angle_respects_center_deadzone() {
        let bounds = Bounds::new(point(px(0.0), px(0.0)), size(px(100.0), px(100.0)));
        // Deadzone is radius * 0.14 = 7px from (50, 50).
        assert_eq!(
            cursor_rim_angle(bounds, point(px(50.0), px(50.0)), REST_ARC_ANGLE),
            REST_ARC_ANGLE
        );
        assert_eq!(
            cursor_rim_angle(bounds, point(px(54.0), px(52.0)), REST_ARC_ANGLE),
            REST_ARC_ANGLE
        );
        // Outside deadzone: right = 0, bottom = PI/2, left = PI.
        assert!(
            (cursor_rim_angle(bounds, point(px(90.0), px(50.0)), REST_ARC_ANGLE) - 0.0).abs()
                < 1e-5
        );
        assert!(
            (cursor_rim_angle(bounds, point(px(50.0), px(90.0)), REST_ARC_ANGLE) - PI * 0.5).abs()
                < 1e-5
        );
        assert!(
            (cursor_rim_angle(bounds, point(px(10.0), px(50.0)), REST_ARC_ANGLE).abs() - PI).abs()
                < 1e-5
        );
    }

    #[test]
    fn step_motion_snaps_without_animation_and_converges_smoothly() {
        let mut instant = PowerButtonMotion {
            hovered: true,
            pressed: true,
            target_angle: 0.25,
            ..Default::default()
        };
        assert!(!step_motion(&mut instant, 0.016, false));
        assert_eq!(instant.hover_t, 1.0);
        assert_eq!(instant.press_t, 1.0);
        assert_eq!(instant.rim_angle, 0.25);

        // Animate shortest path across wrap boundary from +3.0 to -3.0 rad.
        let mut m = PowerButtonMotion {
            hovered: true,
            pressed: false,
            hover_t: 0.0,
            press_t: 0.0,
            rim_angle: 3.0,
            target_angle: -3.0,
            last_tick: None,
        };
        assert!(step_motion(&mut m, 0.016, true));
        assert!(m.hover_t > 0.0 && m.hover_t < 1.0);
        assert!(
            m.rim_angle > 3.0,
            "should move through +PI instead of unwinding backward"
        );

        let mut settled = false;
        for _ in 0..200 {
            if !step_motion(&mut m, 0.016, true) {
                settled = true;
                break;
            }
        }
        assert!(settled, "motion should converge cleanly");
        assert_eq!(m.hover_t, 1.0);
        assert_eq!(m.press_t, 0.0);
        assert_eq!(m.rim_angle, -3.0);
    }

    #[test]
    fn orbit_unit_dirs_precomputes_unit_circle() {
        let dirs = orbit_unit_dirs();
        assert_eq!(dirs.len(), ORBIT_DOT_COUNT);
        for &(angle, dx, dy) in dirs {
            assert!((dx * dx + dy * dy - 1.0).abs() < 1e-5);
            assert!((angle.cos() - dx).abs() < 1e-6);
            assert!((angle.sin() - dy).abs() < 1e-6);
        }
    }

    #[test]
    fn rim_and_glyph_cache_keys_detect_changes_and_quantize_noise() {
        let col = Hsla {
            h: 0.4,
            s: 0.7,
            l: 0.5,
            a: 1.0,
        };
        let r1 = RimArcKey::from_frame(50.0, 50.0, 136.0, 1.0, 82.0, 1.0, 0.9, 0.1, col);
        let r_same = RimArcKey::from_frame(50.0, 50.0, 136.0, 1.001, 82.01, 1.0, 0.9, 0.1, col);
        let r_angle = RimArcKey::from_frame(50.0, 50.0, 136.0, 1.05, 82.0, 1.0, 0.9, 0.1, col);
        assert_eq!(r1, r_same);
        assert_ne!(r1, r_angle);

        let g1 = GlyphPathKey::from_frame(50.0, 50.0, 136.0, 28.5, 7.6, col, col, 0.2);
        let g_same = GlyphPathKey::from_frame(50.0, 50.0, 136.0, 28.51, 7.6, col, col, 0.2);
        let g_size = GlyphPathKey::from_frame(50.0, 50.0, 136.0, 29.0, 7.6, col, col, 0.2);
        assert_eq!(g1, g_same);
        assert_ne!(g1, g_size);
    }
