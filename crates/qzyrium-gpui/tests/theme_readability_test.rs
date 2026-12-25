use qzyrium_core::themes::palette::{
    contrast_ratio as core_contrast_ratio, mix_rgba, oklab_distance, rgba_to_oklch, RgbaF32,
};
use qzyrium_core::themes::{CustomThemePack as CoreThemePack, ThemeStore};
use qzyrium_gpui::theme::{
    contrast_ratio, mix_hsla, CustomThemePack, QzyriumPalette, ThemeModeKind,
};
use std::collections::HashMap;

fn pack(id: &str, name: &str, base: &str, pairs: &[(&str, &str)]) -> CoreThemePack {
    let mut tokens = HashMap::new();
    for (k, v) in pairs {
        tokens.insert((*k).to_string(), (*v).to_string());
    }
    CoreThemePack {
        id: id.to_string(),
        name: name.to_string(),
        base: base.to_string(),
        tokens,
    }
}

fn twenty_custom_themes() -> Vec<CoreThemePack> {
    vec![
        pack(
            "arctic-ocean",
            "Arctic Ocean",
            "dark",
            &[
                ("--background", "#0b111b"),
                ("--foreground", "#edf4fc"),
                ("--card", "#121c2b"),
                ("--primary", "#38bdf8"),
                ("--primary-foreground", "#06131f"),
                ("--secondary", "#1a283c"),
                ("--muted", "#152132"),
                ("--muted-foreground", "#93a8c4"),
                ("--border", "#24364e"),
                ("--sidebar", "#090e17"),
                ("--success", "#22c55e"),
                ("--warning", "#f59e0b"),
                ("--destructive", "#ef4444"),
                ("--info", "#60a5fa"),
                ("--radius", "10px"),
            ],
        ),
        pack(
            "nord-frost",
            "Nord Frost",
            "dark",
            &[
                ("--background", "#242933"),
                ("--foreground", "#eceff4"),
                ("--card", "#2e3440"),
                ("--primary", "#88c0d0"),
                ("--primary-foreground", "#1e232c"),
                ("--secondary", "#3b4252"),
                ("--muted", "#343b49"),
                ("--muted-foreground", "#aeb9cc"),
                ("--border", "#434c5e"),
                ("--sidebar", "#1f242d"),
                ("--success", "#a3be8c"),
                ("--warning", "#ebcb8b"),
                ("--destructive", "#bf616a"),
                ("--info", "#81a1c1"),
                ("--radius", "8px"),
            ],
        ),
        pack(
            "tokyo-night",
            "Tokyo Night",
            "dark",
            &[
                ("--background", "#16161e"),
                ("--foreground", "#c0caf5"),
                ("--card", "#1a1b26"),
                ("--primary", "#7aa2f7"),
                ("--primary-foreground", "#101423"),
                ("--secondary", "#24283b"),
                ("--muted", "#1f2335"),
                ("--muted-foreground", "#8994bd"),
                ("--border", "#2f354d"),
                ("--sidebar", "#13141c"),
                ("--success", "#9ece6a"),
                ("--warning", "#e0af68"),
                ("--destructive", "#f7768e"),
                ("--info", "#7dcfff"),
                ("--radius", "10px"),
            ],
        ),
        pack(
            "dracula-velvet",
            "Dracula Velvet",
            "dark",
            &[
                ("--background", "#1e1f29"),
                ("--foreground", "#f8f8f2"),
                ("--card", "#282a36"),
                ("--primary", "#bd93f9"),
                ("--primary-foreground", "#171421"),
                ("--secondary", "#343746"),
                ("--muted", "#2f3241"),
                ("--muted-foreground", "#a5adc9"),
                ("--border", "#44475a"),
                ("--sidebar", "#191a23"),
                ("--success", "#50fa7b"),
                ("--warning", "#f1fa8c"),
                ("--destructive", "#ff5555"),
                ("--info", "#8be9fd"),
                ("--radius", "10px"),
            ],
        ),
        pack(
            "gruvbox-ember",
            "Gruvbox Ember",
            "dark",
            &[
                ("--background", "#1d2021"),
                ("--foreground", "#ebdbb2"),
                ("--card", "#282828"),
                ("--primary", "#fe8019"),
                ("--primary-foreground", "#1d160e"),
                ("--secondary", "#3c3836"),
                ("--muted", "#32302f"),
                ("--muted-foreground", "#bdae93"),
                ("--border", "#504945"),
                ("--sidebar", "#17191a"),
                ("--success", "#b8bb26"),
                ("--warning", "#fabd2f"),
                ("--destructive", "#fb4934"),
                ("--info", "#83a598"),
                ("--radius", "8px"),
            ],
        ),
        pack(
            "catppuccin-mocha",
            "Catppuccin Mocha",
            "dark",
            &[
                ("--background", "#181825"),
                ("--foreground", "#cdd6f4"),
                ("--card", "#1e1e2e"),
                ("--primary", "#cba6f7"),
                ("--primary-foreground", "#151120"),
                ("--secondary", "#313244"),
                ("--muted", "#262637"),
                ("--muted-foreground", "#a6adc8"),
                ("--border", "#45475a"),
                ("--sidebar", "#11111b"),
                ("--success", "#a6e3a1"),
                ("--warning", "#f9e2af"),
                ("--destructive", "#f38ba8"),
                ("--info", "#89b4fa"),
                ("--radius", "12px"),
            ],
        ),
        pack(
            "cyberpunk-neon",
            "Cyberpunk Neon",
            "dark",
            &[
                ("--background", "#0c0814"),
                ("--foreground", "#f5ebff"),
                ("--card", "#160f24"),
                ("--primary", "#ff2e97"),
                ("--primary-foreground", "#1a0410"),
                ("--secondary", "#24183a"),
                ("--muted", "#1d1330"),
                ("--muted-foreground", "#b59cd4"),
                ("--border", "#362457"),
                ("--sidebar", "#090610"),
                ("--success", "#00f5a0"),
                ("--warning", "#ffd166"),
                ("--destructive", "#ff4d6d"),
                ("--info", "#00d2ff"),
                ("--radius", "6px"),
            ],
        ),
        pack(
            "oled-obsidian",
            "OLED Obsidian",
            "dark",
            &[
                ("--background", "#000000"),
                ("--foreground", "#fafafa"),
                ("--card", "#0b0b0d"),
                ("--primary", "#a3e635"),
                ("--primary-foreground", "#091202"),
                ("--secondary", "#17171b"),
                ("--muted", "#121216"),
                ("--muted-foreground", "#a1a1aa"),
                ("--border", "#242429"),
                ("--sidebar", "#050507"),
                ("--success", "#4ade80"),
                ("--warning", "#facc15"),
                ("--destructive", "#f87171"),
                ("--info", "#38bdf8"),
                ("--radius", "10px"),
            ],
        ),
        pack(
            "crimson-noir",
            "Crimson Noir",
            "dark",
            &[
                ("--background", "#120c0e"),
                ("--foreground", "#f8ecee"),
                ("--card", "#1c1316"),
                ("--primary", "#f43f5e"),
                ("--primary-foreground", "#1c0509"),
                ("--secondary", "#2b1c21"),
                ("--muted", "#23171b"),
                ("--muted-foreground", "#c2a1aa"),
                ("--border", "#3f2930"),
                ("--sidebar", "#0e090b"),
                ("--success", "#34d399"),
                ("--warning", "#fbbf24"),
                ("--destructive", "#ff4d6d"),
                ("--info", "#60a5fa"),
                ("--radius", "10px"),
            ],
        ),
        pack(
            "solarized-dark",
            "Solarized Dark",
            "dark",
            &[
                ("--background", "#002b36"),
                ("--foreground", "#eee8d5"),
                ("--card", "#073642"),
                ("--primary", "#2aa198"),
                ("--primary-foreground", "#001b1e"),
                ("--secondary", "#0e4654"),
                ("--muted", "#0a3f4d"),
                ("--muted-foreground", "#93a1a1"),
                ("--border", "#195868"),
                ("--sidebar", "#00232c"),
                ("--success", "#859900"),
                ("--warning", "#b58900"),
                ("--destructive", "#dc322f"),
                ("--info", "#268bd2"),
                ("--radius", "8px"),
            ],
        ),
        pack(
            "forest-moss",
            "Forest Moss",
            "dark",
            &[
                ("--background", "#0f1713"),
                ("--foreground", "#e9f2ec"),
                ("--card", "#16221c"),
                ("--primary", "#eab308"),
                ("--primary-foreground", "#1a1302"),
                ("--secondary", "#203229"),
                ("--muted", "#1b2a22"),
                ("--muted-foreground", "#9cb5a6"),
                ("--border", "#2d4539"),
                ("--sidebar", "#0c1310"),
                ("--success", "#4ade80"),
                ("--warning", "#fbbf24"),
                ("--destructive", "#f87171"),
                ("--info", "#38bdf8"),
                ("--radius", "10px"),
            ],
        ),
        pack(
            "monochrome-slate",
            "Monochrome Slate",
            "dark",
            &[
                ("--background", "oklch(0.13 0.005 260)"),
                ("--foreground", "oklch(0.96 0.004 260)"),
                ("--card", "oklch(0.18 0.006 260)"),
                ("--primary", "#f4f4f5"),
                ("--primary-foreground", "#111113"),
                ("--muted", "oklch(0.22 0.006 260)"),
                ("--muted-foreground", "oklch(0.72 0.006 260)"),
                ("--border", "oklch(0.30 0.007 260)"),
                ("--sidebar", "oklch(0.11 0.005 260)"),
                ("--radius", "6px"),
            ],
        ),
        pack(
            "paper-minimal",
            "Paper Minimal",
            "light",
            &[
                ("--background", "#f6f7f9"),
                ("--foreground", "#141820"),
                ("--card", "#ffffff"),
                ("--primary", "#2563eb"),
                ("--primary-foreground", "#ffffff"),
                ("--secondary", "#eef1f6"),
                ("--muted", "#edf0f5"),
                ("--muted-foreground", "#4b5565"),
                ("--border", "#d8dee8"),
                ("--sidebar", "#fbfcfe"),
                ("--success", "#15803d"),
                ("--warning", "#b45309"),
                ("--destructive", "#dc2626"),
                ("--info", "#1d4ed8"),
                ("--radius", "10px"),
            ],
        ),
        pack(
            "catppuccin-latte",
            "Catppuccin Latte",
            "light",
            &[
                ("--background", "#eff1f5"),
                ("--foreground", "#4c4f69"),
                ("--card", "#fcfcfd"),
                ("--primary", "#8839ef"),
                ("--primary-foreground", "#ffffff"),
                ("--secondary", "#e6e9ef"),
                ("--muted", "#e6e9ef"),
                ("--muted-foreground", "#5c5f77"),
                ("--border", "#ccd0da"),
                ("--sidebar", "#e6e9ef"),
                ("--success", "#40a02b"),
                ("--warning", "#df8e1d"),
                ("--destructive", "#d20f39"),
                ("--info", "#1e66f5"),
                ("--radius", "12px"),
            ],
        ),
        pack(
            "solarized-light",
            "Solarized Light",
            "light",
            &[
                ("--background", "#fdf6e3"),
                ("--foreground", "#073642"),
                ("--card", "#fffbf0"),
                ("--primary", "#268bd2"),
                ("--primary-foreground", "#ffffff"),
                ("--secondary", "#eee8d5"),
                ("--muted", "#f3ecd8"),
                ("--muted-foreground", "#586e75"),
                ("--border", "#dcd3b8"),
                ("--sidebar", "#f5eed9"),
                ("--success", "#637300"),
                ("--warning", "#9a7400"),
                ("--destructive", "#cb2c29"),
                ("--info", "#1d6fa5"),
                ("--radius", "8px"),
            ],
        ),
        pack(
            "sakura-blossom",
            "Sakura Blossom",
            "light",
            &[
                ("--background", "#fdf4f7"),
                ("--foreground", "#2b1620"),
                ("--card", "#ffffff"),
                ("--primary", "#db2777"),
                ("--primary-foreground", "#ffffff"),
                ("--secondary", "#fae8ef"),
                ("--muted", "#f8e4ec"),
                ("--muted-foreground", "#6e4658"),
                ("--border", "#ecccd9"),
                ("--sidebar", "#fff9fb"),
                ("--success", "#15803d"),
                ("--warning", "#b45309"),
                ("--destructive", "#be123c"),
                ("--info", "#2563eb"),
                ("--radius", "12px"),
            ],
        ),
        pack(
            "matcha-cream",
            "Matcha Cream",
            "light",
            &[
                ("--background", "#f3f7f2"),
                ("--foreground", "#18261c"),
                ("--card", "#fbfdfb"),
                ("--primary", "#15803d"),
                ("--primary-foreground", "#ffffff"),
                ("--secondary", "#e4efe2"),
                ("--muted", "#e7f0e6"),
                ("--muted-foreground", "#425c49"),
                ("--border", "#cddccd"),
                ("--sidebar", "#eef5ed"),
                ("--success", "#166534"),
                ("--warning", "#a16207"),
                ("--destructive", "#b91c1c"),
                ("--info", "#0369a1"),
                ("--radius", "10px"),
            ],
        ),
        pack(
            "sunlit-amber",
            "Sunlit Amber",
            "light",
            &[
                ("--background", "#fcf9f2"),
                ("--foreground", "#261d10"),
                ("--card", "#ffffff"),
                ("--primary", "#f59e0b"),
                ("--primary-foreground", "#1f1402"),
                ("--secondary", "#f6ecd8"),
                ("--muted", "#f5ebd8"),
                ("--muted-foreground", "#695538"),
                ("--border", "#e5d5b7"),
                ("--sidebar", "#faf4e8"),
                ("--success", "#15803d"),
                ("--warning", "#b45309"),
                ("--destructive", "#dc2626"),
                ("--info", "#1d4ed8"),
                ("--radius", "10px"),
            ],
        ),
        pack(
            "lavender-mist",
            "Lavender Mist",
            "light",
            &[
                ("--background", "hsl(250 38% 96%)"),
                ("--foreground", "hsl(252 35% 15%)"),
                ("--card", "hsl(250 45% 99%)"),
                ("--primary", "hsl(248 72% 54%)"),
                ("--primary-foreground", "#ffffff"),
                ("--secondary", "hsl(250 30% 91%)"),
                ("--muted", "hsl(250 28% 92%)"),
                ("--muted-foreground", "hsl(252 18% 40%)"),
                ("--border", "hsl(250 24% 84%)"),
                ("--sidebar", "hsl(250 34% 94%)"),
                ("--radius", "12px"),
            ],
        ),
        pack(
            "desert-sand",
            "Desert Sand",
            "light",
            &[
                ("--background", "rgb(248, 242, 234)"),
                ("--foreground", "rgb(45, 31, 22)"),
                ("--card", "rgb(255, 252, 247)"),
                ("--primary", "rgb(194, 65, 12)"),
                ("--primary-foreground", "rgb(255, 255, 255)"),
                ("--muted", "rgb(238, 228, 215)"),
                ("--muted-foreground", "rgb(104, 80, 64)"),
                ("--border", "rgb(220, 205, 187)"),
                ("--sidebar", "rgb(243, 235, 224)"),
                ("--radius", "8px"),
            ],
        ),
    ]
}

fn check_palette(name: &str, p: &QzyriumPalette, issues: &mut Vec<String>) {
    let checks: &[(&str, gpui::Hsla, gpui::Hsla, f32)] = &[
        ("foreground/background", p.foreground, p.background, 4.5),
        ("foreground/card", p.foreground, p.card, 4.5),
        ("card_foreground/card", p.card_foreground, p.card, 4.5),
        (
            "popover_foreground/popover",
            p.popover_foreground,
            p.popover,
            4.5,
        ),
        ("foreground/popover", p.foreground, p.popover, 4.5),
        (
            "primary_foreground/primary",
            p.primary_foreground,
            p.primary,
            4.5,
        ),
        ("primary/card", p.primary, p.card, 3.0),
        ("primary/background", p.primary, p.background, 3.0),
        (
            "secondary_foreground/secondary",
            p.secondary_foreground,
            p.secondary,
            4.5,
        ),
        (
            "muted_foreground/background",
            p.muted_foreground,
            p.background,
            3.5,
        ),
        ("muted_foreground/card", p.muted_foreground, p.card, 3.5),
        (
            "accent_foreground/accent",
            p.accent_foreground,
            p.accent,
            4.5,
        ),
        (
            "destructive_foreground/destructive",
            p.destructive_foreground,
            p.destructive,
            4.5,
        ),
        ("destructive/card", p.destructive, p.card, 3.0),
        ("success/card", p.success, p.card, 3.0),
        ("warning/card", p.warning, p.card, 3.0),
        (
            "warning_foreground/warning",
            p.warning_foreground,
            p.warning,
            4.5,
        ),
        ("info/card", p.info, p.card, 3.0),
        (
            "sidebar_foreground/sidebar",
            p.sidebar_foreground,
            p.sidebar,
            4.5,
        ),
        (
            "sidebar_primary_fg/sidebar_primary",
            p.sidebar_primary_foreground,
            p.sidebar_primary,
            4.5,
        ),
        (
            "sidebar_accent_fg/sidebar_accent",
            p.sidebar_accent_foreground,
            p.sidebar_accent,
            4.5,
        ),
        ("log_debug/card", p.log_debug, p.card, 3.0),
        ("log_info/card", p.log_info, p.card, 3.0),
        ("log_warning/card", p.log_warning, p.card, 3.0),
        ("log_error/card", p.log_error, p.card, 3.0),
        ("log_proxy/card", p.log_proxy, p.card, 3.0),
    ];
    for &(label, fg, bg, min) in checks {
        let ratio = contrast_ratio(fg, bg);
        if ratio < min {
            issues.push(format!("{name}: {label} contrast={ratio:.2} < {min:.1}"));
        }
    }

    let to_rgba = |c: gpui::Hsla| {
        let rgb = c.to_rgb();
        RgbaF32 {
            r: rgb.r,
            g: rgb.g,
            b: rgb.b,
            a: rgb.a,
        }
    };
    let is_dark = p.mode == ThemeModeKind::Dark;
    let active = to_rgba(p.globe_active);
    let surface = to_rgba(p.globe_surface);
    let black = RgbaF32 {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    };
    let effective_surface = if is_dark {
        mix_rgba(surface, 0.92, black)
    } else {
        surface
    };
    let active_dot = mix_rgba(active, if is_dark { 0.84 } else { 0.71 }, effective_surface);
    let (_, act_c, act_h) = rgba_to_oklch(active);
    let (_, dot_c, dot_h) = rgba_to_oklch(active_dot);
    let hue_dist = |h1: f32, h2: f32| {
        let d = (h1 - h2).rem_euclid(360.0);
        d.min(360.0 - d)
    };

    if p.globe_routes.len() < 6 {
        issues.push(format!(
            "{name}: globe_routes len={} < 6",
            p.globe_routes.len()
        ));
    }
    for (i, &route_hsla) in p.globe_routes.iter().enumerate() {
        let rc = to_rgba(route_hsla);
        let (_, rc_c, rc_h) = rgba_to_oklch(rc);
        if rc_c >= 0.04 && act_c >= 0.04 && hue_dist(rc_h, act_h) < 36.0 {
            issues.push(format!(
                "{name}: globe_routes[{i}] hue={rc_h:.1} clashes with globe_active hue={act_h:.1}"
            ));
        }
        if rc_c >= 0.04 && dot_c >= 0.04 && hue_dist(rc_h, dot_h) < 36.0 {
            issues.push(format!(
                "{name}: globe_routes[{i}] hue={rc_h:.1} clashes with active_dot hue={dot_h:.1}"
            ));
        }
        let d_act = oklab_distance(rc, active);
        if d_act < 0.13 {
            issues.push(format!(
                "{name}: globe_routes[{i}] oklab_dist(active)={d_act:.3} < 0.13"
            ));
        }
        let d_surf = oklab_distance(rc, effective_surface);
        if d_surf < 0.20 {
            issues.push(format!(
                "{name}: globe_routes[{i}] oklab_dist(surface)={d_surf:.3} < 0.20"
            ));
        }
        let c_surf = core_contrast_ratio(rc, effective_surface);
        if c_surf < 2.0 {
            issues.push(format!(
                "{name}: globe_routes[{i}] contrast(surface)={c_surf:.2} < 2.0"
            ));
        }
    }
}

#[test]
fn audit_all_20_custom_themes_and_builtins() {
    let mut issues = Vec::new();
    check_palette("dark", &QzyriumPalette::dark(), &mut issues);
    check_palette("light", &QzyriumPalette::light(), &mut issues);

    let packs = twenty_custom_themes();
    assert_eq!(packs.len(), 20);
    for core_pack in packs {
        ThemeStore::validate(&core_pack)
            .unwrap_or_else(|e| panic!("Theme {} failed validation: {e}", core_pack.id));
        let gpui_pack: CustomThemePack = core_pack.into();
        let palette = QzyriumPalette::from_pack(&gpui_pack);
        check_palette(&palette.id, &palette, &mut issues);
    }
    for spec in qzyrium_core::SEASONAL_THEMES {
        let palette = QzyriumPalette::from_seasonal(spec);
        check_palette(&palette.id, &palette, &mut issues);
    }

    assert!(
        issues.is_empty(),
        "Theme readability audit found {} issue(s):\n{}",
        issues.len(),
        issues.join("\n")
    );
}

#[test]
fn partial_themes_do_not_leak_green_accent_and_broken_themes_are_rescued() {
    // Monochrome dark theme omitting --accent / --sidebar-accent must stay neutral (not green)
    let mono = pack(
        "mono-test",
        "Mono Test",
        "dark",
        &[
            ("--background", "#101012"),
            ("--foreground", "#f5f5f7"),
            ("--card", "#18181b"),
            ("--primary", "#e4e4e7"),
            ("--primary-foreground", "#111113"),
        ],
    );
    let p_mono = QzyriumPalette::from_pack(&mono.into());
    let accent_rgb = p_mono.accent.to_rgb();
    assert!(
        (accent_rgb.g - accent_rgb.r).abs() < 0.05 && (accent_rgb.g - accent_rgb.b).abs() < 0.05,
        "monochrome theme accent leaked non-neutral hue: {:?}",
        accent_rgb
    );

    // Deliberately broken low-contrast custom theme must be automatically rescued
    let broken = pack(
        "broken-contrast",
        "Broken Contrast",
        "light",
        &[
            ("--background", "#ffffff"),
            ("--foreground", "#e5e5e5"),
            ("--card", "#fafafa"),
            ("--primary", "#ffff55"),
            ("--primary-foreground", "#ffffff"),
            ("--muted-foreground", "#dddddd"),
            ("--warning", "#ffee66"),
            ("--destructive", "#ffcccc"),
        ],
    );
    let p_broken = QzyriumPalette::from_pack(&broken.into());
    let mut issues = Vec::new();
    check_palette("broken-contrast", &p_broken, &mut issues);
    assert!(
        issues.is_empty(),
        "Broken custom theme was not rescued to readable contrast:\n{}",
        issues.join("\n")
    );
}

#[test]
fn builtin_light_and_dark_tinted_banner_surfaces_meet_wcag_aa() {
    for (name, p) in [
        ("light", QzyriumPalette::light()),
        ("dark", QzyriumPalette::dark()),
    ] {
        let warning_banner_bg = mix_hsla(p.warning, 0.15, p.card);
        let warning_ratio = contrast_ratio(p.warning, warning_banner_bg);
        assert!(
            warning_ratio >= 4.5,
            "{name}: warning text on tinted warning banner contrast={warning_ratio:.2} < 4.5"
        );

        let destructive_banner_bg = mix_hsla(p.destructive, 0.18, p.card);
        let destructive_ratio = contrast_ratio(p.destructive, destructive_banner_bg);
        assert!(
            destructive_ratio >= 4.5,
            "{name}: destructive text on soft-destructive banner contrast={destructive_ratio:.2} < 4.5"
        );
    }
}

#[test]
fn tonal_surfaces_preserve_contrast_and_separation_across_all_themes() {
    use qzyrium_gpui::components::{
        card_border_color, tonal_control_bg, tonal_control_hover_bg, tonal_thumb_bg,
        tonal_track_bg, tonal_well_bg,
    };

    let to_rgba = |c: gpui::Hsla| {
        let rgb = c.to_rgb();
        RgbaF32 {
            r: rgb.r,
            g: rgb.g,
            b: rgb.b,
            a: rgb.a,
        }
    };

    let mut palettes = vec![
        ("dark".to_string(), QzyriumPalette::dark()),
        ("light".to_string(), QzyriumPalette::light()),
        (
            "obsidian-gold".to_string(),
            QzyriumPalette::from_pack(
                &pack(
                    "obsidian-gold",
                    "Obsidian Gold",
                    "dark",
                    &[
                        ("--background", "#09090b"),
                        ("--card", "#111114"),
                        ("--secondary", "#18181d"),
                        ("--muted", "#151519"),
                        ("--foreground", "#f8f6f0"),
                        ("--muted-foreground", "#a6a298"),
                        ("--primary", "#eab308"),
                        ("--primary-foreground", "#1a1302"),
                        ("--border", "#26252b"),
                    ],
                )
                .into(),
            ),
        ),
    ];
    for core_pack in twenty_custom_themes() {
        let id = core_pack.id.clone();
        palettes.push((id, QzyriumPalette::from_pack(&core_pack.into())));
    }
    for spec in qzyrium_core::SEASONAL_THEMES {
        palettes.push((spec.id.to_string(), QzyriumPalette::from_seasonal(spec)));
    }

    let mut issues = Vec::new();
    for (name, p) in &palettes {
        let ctrl = tonal_control_bg(p);
        let ctrl_hover = tonal_control_hover_bg(p);
        let well = tonal_well_bg(p);
        let track = tonal_track_bg(p);
        let thumb = tonal_thumb_bg(p);
        let border = card_border_color(p);

        for (label, fg, bg, min) in [
            ("fg/tonal_control_bg", p.foreground, ctrl, 4.5_f32),
            ("muted_fg/tonal_control_bg", p.muted_foreground, ctrl, 3.0),
            ("fg/tonal_well_bg", p.foreground, well, 4.5),
            ("fg/tonal_thumb_bg", p.foreground, thumb, 4.5),
            ("primary/tonal_thumb_bg", p.primary, thumb, 3.0),
            ("muted_fg/tonal_track_bg", p.muted_foreground, track, 3.0),
        ] {
            let ratio = contrast_ratio(fg, bg);
            if ratio < min {
                issues.push(format!("{name}: {label} contrast={ratio:.2} < {min:.1}"));
            }
        }

        for (label, a, b, min_dist) in [
            ("tonal_control_bg vs card", ctrl, p.card, 0.035_f32),
            ("tonal_well_bg vs card", well, p.card, 0.025),
            ("tonal_thumb_bg vs tonal_track_bg", thumb, track, 0.045),
            (
                "tonal_control_hover_bg vs tonal_control_bg",
                ctrl_hover,
                ctrl,
                0.025,
            ),
        ] {
            let dist = oklab_distance(to_rgba(a), to_rgba(b));
            if dist < min_dist {
                issues.push(format!(
                    "{name}: {label} oklab_dist={dist:.3} < {min_dist:.3}"
                ));
            }
        }

        if border.a < 0.07 {
            issues.push(format!(
                "{name}: card_border_color alpha={:.3} < 0.070",
                border.a
            ));
        }
    }

    assert!(
        issues.is_empty(),
        "Tonal surface contrast/separation audit found {} issue(s):\n{}",
        issues.len(),
        issues.join("\n")
    );
}
