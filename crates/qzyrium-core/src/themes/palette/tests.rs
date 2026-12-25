use super::color_space::hue_distance_deg;
use super::*;
use std::collections::HashMap;

#[test]
fn oklch_white_and_black_and_argb_conversion() {
    let white = oklch(1.0, 0.0, 0.0, 1.0);
    assert_eq!(white.to_argb_u32(), 0xFFFF_FFFF);
    assert_eq!(white.to_hex(), "#ffffff");

    let black = oklch(0.0, 0.0, 0.0, 1.0);
    assert_eq!(black.to_argb_u32(), 0xFF00_0000);
    assert_eq!(black.to_hex(), "#000000");

    let semi_red = RgbaF32 {
        r: 1.0,
        g: 0.0,
        b: 0.0,
        a: 0.5,
    };
    assert_eq!(semi_red.to_argb_u32(), 0x80FF_0000);
}

#[test]
fn mix_rgba_preserves_chromaticity_with_transparent() {
    let red = hex_color("#ff0000");
    let mixed = mix_rgba(red, 0.2, RgbaF32::TRANSPARENT);
    assert!((mixed.r - 1.0).abs() < 1e-5);
    assert!(mixed.g.abs() < 1e-5);
    assert!(mixed.b.abs() < 1e-5);
    assert!((mixed.a - 0.2).abs() < 1e-5);
    assert_eq!(
        mix_rgba(red, 0.0, RgbaF32::TRANSPARENT),
        RgbaF32::TRANSPARENT
    );
}

#[test]
fn contrast_ratio_black_white_is_21() {
    let ratio = contrast_ratio(hex_color("#000000"), hex_color("#ffffff"));
    assert!((ratio - 21.0).abs() < 1e-3, "got {ratio}");
}

#[test]
fn parse_css_color_supports_hex_oklch_rgb_and_hsl() {
    let fb = hex_color("#123456");
    assert_eq!(parse_css_color("#0f8", fb).to_hex(), "#00ff88");
    assert_eq!(parse_css_color("#ff00aa80", fb).to_argb_u32(), 0x80FF_00AA);
    assert_eq!(parse_css_color("rgb(255, 128, 0)", fb).to_hex(), "#ff8000");
    assert_eq!(
        parse_css_color("rgba(100% 0% 50% / 50%)", fb).to_argb_u32(),
        0x80FF_0080
    );
    assert_eq!(
        parse_css_color("hsl(120, 100%, 50%)", fb).to_hex(),
        "#00ff00"
    );
    assert_eq!(
        parse_css_color("hsla(240 100% 50% / 50%)", fb).to_argb_u32(),
        0x8000_00FF
    );
    let ok = parse_css_color("oklch(0.76 0.19 149 / 0.5)", fb);
    let expected = oklch(0.76, 0.19, 149.0, 0.5);
    assert!((ok.r - expected.r).abs() < 1e-5);
    assert!((ok.g - expected.g).abs() < 1e-5);
    assert!((ok.b - expected.b).abs() < 1e-5);
    assert!((ok.a - expected.a).abs() < 1e-5);
    assert_eq!(parse_css_color("not-a-color", fb), fb);
}

#[test]
fn resolve_handles_system_builtin_custom_and_fallback() {
    let mut tokens = HashMap::new();
    tokens.insert("--primary".into(), "#38bdf8".into());
    let packs = vec![CustomThemePack {
        id: "arctic".into(),
        name: "Arctic".into(),
        base: "dark".into(),
        tokens,
    }];
    assert_eq!(SemanticPalette::resolve("system", true, &packs).id, "dark");
    assert_eq!(
        SemanticPalette::resolve("system", false, &packs).id,
        "light"
    );
    assert_eq!(SemanticPalette::resolve("light", true, &packs).id, "light");
    assert_eq!(SemanticPalette::resolve("dark", false, &packs).id, "dark");
    let custom = SemanticPalette::resolve("arctic", false, &packs);
    assert_eq!(custom.id, "arctic");
    assert_eq!(custom.mode, ThemeModeKind::Dark);
    let argb = custom.to_argb();
    assert_eq!(argb.id, "arctic");
    assert!(!argb.globe_routes.is_empty());
    assert!(
        argb.globe_routes.len() < 12,
        "expected clashing blue hues to be removed for #38bdf8, got {}",
        argb.globe_routes.len()
    );
    for &c in &argb.globe_routes {
        assert_ne!(c, argb.globe_active);
    }
    assert_eq!(
        SemanticPalette::resolve("missing", false, &packs).id,
        "dark"
    );
}

#[test]
fn rgba_to_oklch_round_trips_base_route_colors() {
    // Exact round-trip for in-gamut OKLCH colors across all 12 hues.
    for &hue in &GLOBE_ROUTE_BASE_HUES {
        let c = oklch(0.65, 0.10, hue, 1.0);
        let (l, chroma, h) = rgba_to_oklch(c);
        assert!((l - 0.65).abs() < 1e-3, "in-gamut H={hue}: L={l}");
        assert!((chroma - 0.10).abs() < 1e-3, "in-gamut H={hue}: C={chroma}");
        assert!(
            hue_distance_deg(h, hue) < 0.5,
            "in-gamut H={hue}: got H={h}"
        );
    }

    // Base route colors may clip slightly at the sRGB gamut boundary (e.g. cyan-blue).
    for is_dark in [true, false] {
        let expected_l = if is_dark { 0.76 } else { 0.56 };
        for (i, &hue) in GLOBE_ROUTE_BASE_HUES.iter().enumerate() {
            let c = globe_route_color(i, is_dark);
            let (l, chroma, h) = rgba_to_oklch(c);
            assert!(
                (l - expected_l).abs() < 0.06,
                "dark={is_dark} idx={i}: L={l} expected {expected_l}"
            );
            assert!(
                (0.08..=0.18).contains(&chroma),
                "dark={is_dark} idx={i}: C={chroma}"
            );
            assert!(
                hue_distance_deg(h, hue) < 15.0,
                "dark={is_dark} idx={i}: H={h} expected {hue}"
            );
        }
    }
}

#[test]
fn builtin_themes_filter_out_clashing_green_hues() {
    for (name, p, is_dark) in [
        ("dark", SemanticPalette::dark(), true),
        ("light", SemanticPalette::light(), false),
    ] {
        assert!(
            p.globe_routes.len() >= 6 && p.globe_routes.len() < 12,
            "{name}: unexpected route count {}",
            p.globe_routes.len()
        );
        let raw_green_149 = globe_route_color(0, is_dark);
        let raw_cyan_180 = globe_route_color(5, is_dark);
        let raw_green_120 = globe_route_color(10, is_dark);
        assert_ne!(p.globe_route_color(0), raw_green_149);
        assert!(!p.globe_routes.contains(&raw_green_149));
        assert!(!p.globe_routes.contains(&raw_cyan_180));
        assert!(!p.globe_routes.contains(&raw_green_120));
    }
}

#[test]
fn custom_themes_remove_their_own_clashing_hues() {
    let cases = [
        ("#38bdf8", 210.0_f32), // blue
        ("#a855f7", 285.0_f32), // purple
        ("#f97316", 38.0_f32),  // orange
        ("#ec4899", 345.0_f32), // pink
        ("#eab308", 82.0_f32),  // yellow
    ];
    for (primary, expected_clashing_hue) in cases {
        let mut tokens = HashMap::new();
        tokens.insert("--primary".into(), primary.into());
        let pack = CustomThemePack {
            id: "custom-test".into(),
            name: "Custom Test".into(),
            base: "dark".into(),
            tokens,
        };
        let p = SemanticPalette::from_pack(&pack);
        assert!(
            p.globe_routes.len() >= 6 && p.globe_routes.len() < 12,
            "primary={primary}: unexpected route count {}",
            p.globe_routes.len()
        );
        for &rc in &p.globe_routes {
            let (_, _, h) = rgba_to_oklch(rc);
            assert!(
                hue_distance_deg(h, expected_clashing_hue) >= 20.0,
                "primary={primary}: retained clashing hue {h:.1} near {expected_clashing_hue}"
            );
        }
    }
}

#[test]
fn monochrome_theme_keeps_all_12_route_colors() {
    let mut tokens = HashMap::new();
    tokens.insert("--background".into(), "oklch(0.13 0.005 260)".into());
    tokens.insert("--foreground".into(), "oklch(0.96 0.004 260)".into());
    tokens.insert("--card".into(), "oklch(0.18 0.006 260)".into());
    tokens.insert("--primary".into(), "#f4f4f5".into());
    tokens.insert("--primary-foreground".into(), "#111113".into());
    let pack = CustomThemePack {
        id: "mono".into(),
        name: "Mono".into(),
        base: "dark".into(),
        tokens,
    };
    let p = SemanticPalette::from_pack(&pack);
    assert_eq!(p.globe_routes.len(), 12);
}

#[test]
fn extreme_mid_gray_surface_falls_back_to_readable_colors() {
    let mid_gray = hex_color("#7d7d7d");
    let candidates = base_globe_route_colors(false);
    let result = normalize_globe_route_colors(&candidates, mid_gray, mid_gray, false);
    assert!(!result.is_empty());
    assert!(result.len() <= 4);
    for c in result {
        let ratio = contrast_ratio(c, mid_gray);
        assert!(
            ratio >= 2.0,
            "fallback color {} has low contrast {ratio:.2} on #7d7d7d",
            c.to_hex()
        );
    }
}
