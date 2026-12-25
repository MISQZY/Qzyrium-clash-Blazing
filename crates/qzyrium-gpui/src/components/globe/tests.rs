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
        dot_edge_alpha(
            0.0,
            200.0,
            0.0,
            0.0,
            400.0,
            400.0,
            48.0,
            [1.0, 0.0, 0.0, 0.0]
        ),
        0.0
    );
    assert!(
        (dot_edge_alpha(
            24.0,
            200.0,
            0.0,
            0.0,
            400.0,
            400.0,
            48.0,
            [1.0, 0.0, 0.0, 0.0]
        ) - 0.5)
            .abs()
            < 1e-6
    );
    assert_eq!(
        dot_edge_alpha(
            200.0,
            200.0,
            0.0,
            0.0,
            400.0,
            400.0,
            48.0,
            [1.0, 0.0, 0.0, 0.0]
        ),
        1.0
    );
    // Inactive top edge does not fade dots near y=0.
    assert_eq!(
        dot_edge_alpha(
            200.0,
            0.0,
            0.0,
            0.0,
            400.0,
            400.0,
            48.0,
            [1.0, 0.0, 0.0, 0.0]
        ),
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

    let (cs_light, rs_light, hs_light) = twinkle_dot_visual(base_light, r, 1.0, true, false, 1.0);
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
    let dk_twinkle = DotProjectionKey::from_frame(cam, 0.0, 0.0, 800.0, 600.0, px(1200.0), false);
    let mut cam_moved = cam;
    cam_moved.phi += 0.01;
    let dk_cam = DotProjectionKey::from_frame(cam_moved, 0.0, 0.0, 800.0, 600.0, px(1200.0), true);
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

#[test]
fn endpoint_pulse_guards_timings_and_dedup_behave_correctly() {
    assert!(should_run_endpoint_pulse_ticker(
        true, true, true, false, false, false, false
    ));
    assert!(!should_run_endpoint_pulse_ticker(
        false, true, true, false, false, false, false
    ));
    assert!(!should_run_endpoint_pulse_ticker(
        true, false, true, false, false, false, false
    ));
    assert!(!should_run_endpoint_pulse_ticker(
        true, true, false, false, false, false, false
    ));
    assert!(!should_run_endpoint_pulse_ticker(
        true, true, true, true, false, false, false
    ));
    assert!(!should_run_endpoint_pulse_ticker(
        true, true, true, false, true, false, false
    ));
    assert!(!should_run_endpoint_pulse_ticker(
        true, true, true, false, false, true, false
    ));
    assert!(!should_run_endpoint_pulse_ticker(
        true, true, true, false, false, false, true
    ));

    let (active_ms, pause_ms, frame_ms) = endpoint_pulse_timings(false);
    let (ps_active_ms, ps_pause_ms, ps_frame_ms) = endpoint_pulse_timings(true);
    assert_eq!(active_ms, ps_active_ms);
    assert!(frame_ms >= 33);
    assert!(pause_ms > active_ms);
    assert!(ps_frame_ms > frame_ms);
    assert!(ps_pause_ms > pause_ms);

    assert!((endpoint_pulse_eased(0.0) - 0.0).abs() < 1e-4);
    assert!((endpoint_pulse_eased(1.0) - 1.0).abs() < 1e-4);
    assert!(endpoint_pulse_eased(0.4) > endpoint_pulse_eased(0.1));

    let c1 = Hsla {
        h: 0.3,
        s: 0.7,
        l: 0.5,
        a: 1.0,
    };
    let c2 = Hsla {
        h: 0.6,
        s: 0.7,
        l: 0.5,
        a: 1.0,
    };
    let mut eps = Vec::new();
    push_dedup_pulse_endpoint(
        &mut eps,
        ProjectedEndpointPulse {
            x: 100.0,
            y: 200.0,
            r_core: 3.5,
            color: c1,
            active: false,
        },
    );
    push_dedup_pulse_endpoint(
        &mut eps,
        ProjectedEndpointPulse {
            x: 100.5,
            y: 200.5,
            r_core: 5.0,
            color: c2,
            active: true,
        },
    );
    assert_eq!(eps.len(), 1);
    assert!(eps[0].active);
    assert_eq!(eps[0].color, c2);
    assert_eq!(eps[0].r_core, 5.0);
}
