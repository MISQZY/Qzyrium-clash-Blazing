//! Onboarding interactive 9-step Tour Overlay, exact vector Cyber-Glitch Cat Mascot
//! (`TourMascot.tsx` 8 poses + theme-adaptive SVG colors), floating SmartClipboardBanner,
//! and real GitHub-backed WhatsNewDialog.

use super::{app_tooltip, lucide_icon, modal_backdrop};
use crate::i18n::ActiveI18n;
use crate::state::{AppState, NavTab};
use crate::theme::{ActiveQzyriumPalette, QzyriumPalette, ThemeModeKind};
use gpui::{
    App, BorderStyle, Bounds, BoxShadow, Corners, Edges, Entity, Image, ImageFormat,
    InteractiveElement, IntoElement, ObjectFit, ParentElement, Pixels, Rgba,
    StatefulInteractiveElement, Styled, StyledImage, Window, canvas, div, img, point,
    prelude::FluentBuilder as _, px, quad, size,
};
use gpui_component::StyledExt;
use serde_json::json;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

thread_local! {
    static TOUR_TARGETS: RefCell<HashMap<&'static str, Bounds<Pixels>>> = RefCell::new(HashMap::new());
}

pub fn record_tour_target(name: &'static str, bounds: Bounds<Pixels>) {
    if f32::from(bounds.size.width) > 1.0 && f32::from(bounds.size.height) > 1.0 {
        TOUR_TARGETS.with(|m| {
            m.borrow_mut().insert(name, bounds);
        });
    }
}

pub fn get_tour_target(name: &'static str) -> Option<Bounds<Pixels>> {
    TOUR_TARGETS.with(|m| m.borrow().get(name).copied())
}

#[derive(Clone, Copy, PartialEq)]
struct TourBox {
    left: f32,
    top: f32,
    width: f32,
    height: f32,
}

fn move_tour_box(window: &mut Window, cx: &mut App, key: &'static str, target: TourBox) -> TourBox {
    let motion = window.use_keyed_state(key, cx, |_, _| (target, target, target, std::time::Instant::now()));
    motion.update(cx, |(from, to, current, started), _| {
        if *to != target {
            *from = *current;
            *to = target;
            *started = std::time::Instant::now();
        }
        let t = started.elapsed().as_secs_f32() / 0.15;
        if t >= 1.0 || *from == target || super::reduced_motion() {
            *current = target;
        } else {
            window.request_animation_frame();
            let k = super::ease_ui(t);
            let mix = |a: f32, b: f32| a + (b - a) * k;
            *current = TourBox {
                left: mix(from.left, target.left),
                top: mix(from.top, target.top),
                width: mix(from.width, target.width),
                height: mix(from.height, target.height),
            };
        }
        *current
    })
}

fn overlaps(a: TourBox, b: TourBox, margin: f32) -> bool {
    a.left < b.left + b.width + margin
        && a.left + a.width > b.left - margin
        && a.top < b.top + b.height + margin
        && a.top + a.height > b.top - margin
}

/// Direct Rust port of Electron `lib/tour-layout.ts::placeTourMascot`.
fn place_tour_mascot(
    area: TourBox,
    card: TourBox,
    spotlight: Option<TourBox>,
) -> Option<TourBox> {
    const PAD: f32 = 16.0;
    const ASPECT: f32 = 200.0 / 220.0;
    let card_cx = card.left + card.width * 0.5;
    let card_cy = card.top + card.height * 0.5;
    let area_cx = area.left + area.width * 0.5;
    let area_cy = area.top + area.height * 0.5;
    let go_right = card_cx < area_cx;
    let go_bottom = card_cy < area_cy;

    for height in [164.0_f32, 136.0, 110.0, 84.0] {
        let width = height * ASPECT;
        let corners = [
            (go_right, go_bottom),
            (!go_right, go_bottom),
            (go_right, !go_bottom),
            (!go_right, !go_bottom),
        ];
        for (right, bottom) in corners {
            let left = if right {
                area.left + area.width - width - PAD
            } else {
                area.left + PAD
            };
            let top = if bottom {
                area.top + area.height - height - PAD
            } else {
                area.top + PAD
            };
            let b = TourBox {
                left,
                top,
                width,
                height,
            };
            if overlaps(b, card, 12.0) {
                continue;
            }
            if let Some(sp) = spotlight {
                if overlaps(b, sp, 8.0) {
                    continue;
                }
            }
            return Some(b);
        }
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MascotPose {
    Smirk,
    Navigate,
    File,
    Cool,
    Guard,
    Power,
    Confused,
    Peace,
}

fn mix_rgb(base: (u8, u8, u8), primary: (u8, u8, u8), primary_weight: f32) -> String {
    let w = primary_weight.clamp(0.0, 1.0);
    let r = (base.0 as f32 * (1.0 - w) + primary.0 as f32 * w).round() as u8;
    let g = (base.1 as f32 * (1.0 - w) + primary.1 as f32 * w).round() as u8;
    let b = (base.2 as f32 * (1.0 - w) + primary.2 as f32 * w).round() as u8;
    format!("#{:02x}{:02x}{:02x}", r, g, b)
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn build_mascot_svg(
    primary_rgb: (u8, u8, u8),
    is_dark: bool,
    pose: MascotPose,
    mascot_name: &str,
) -> String {
    let cur = format!(
        "#{:02x}{:02x}{:02x}",
        primary_rgb.0, primary_rgb.1, primary_rgb.2
    );
    let (fur_top, fur_bottom, paws, tag, ink, edge, visor, eye_white, glitch) = if is_dark {
        (
            mix_rgb((0x16, 0x10, 0x2a), primary_rgb, 0.06),
            "#08060e".to_string(),
            "#0e0a18".to_string(),
            "#12101e".to_string(),
            "#040208".to_string(),
            mix_rgb((0xd3, 0xd9, 0xf2), primary_rgb, 0.65),
            "#0c0816".to_string(),
            mix_rgb((0xf0, 0xe6, 0xff), primary_rgb, 0.20),
            mix_rgb((0x8c, 0xdd, 0xf8), primary_rgb, 0.45),
        )
    } else {
        (
            mix_rgb((0xff, 0xff, 0xff), primary_rgb, 0.07),
            mix_rgb((0xd7, 0xdf, 0xeb), primary_rgb, 0.13),
            mix_rgb((0xee, 0xf1, 0xf8), primary_rgb, 0.09),
            "#f9fafc".to_string(),
            "#222532".to_string(),
            mix_rgb((0x35, 0x39, 0x4a), primary_rgb, 0.50),
            mix_rgb((0xc5, 0xce, 0xdc), primary_rgb, 0.15),
            mix_rgb((0xff, 0xff, 0xff), primary_rgb, 0.07),
            mix_rgb((0x54, 0x7b, 0xb8), primary_rgb, 0.45),
        )
    };

    const HEAD: &str = "M31 88 21 80 32 75 25 19 67 43 79 35 78 42 100 35 111 40 126 33 124 43 180 23 169 75 182 81 172 89 186 94 169 101 178 108 161 114 165 125 144 127 Q99 150 55 129 L37 131 41 118 24 116 32 105 17 101Z";
    const BODY: &str = "M65 128 58 144 65 145 53 162 60 161 48 187 58 184 52 205 Q97 219 152 205 L146 190 155 192 146 167 151 170 140 145 145 146 133 127Z";

    let tired = pose == MascotPose::Peace;
    let (eye_l, eye_r) = match pose {
        MascotPose::Confused => (
            "M48 90 Q67 80 86 92 Q87 119 65 116 48 113 48 90Z",
            "M113 96 153 86 Q150 111 132 112 119 111 113 96Z",
        ),
        MascotPose::Guard | MascotPose::Power => (
            "M47 87 87 99 Q80 119 62 109 51 104 47 87Z",
            "M112 99 153 87 Q149 111 132 111 119 110 112 99Z",
        ),
        MascotPose::Peace | MascotPose::Navigate => (
            "M47 96 87 99 Q81 118 62 112 51 109 47 96Z",
            "M112 100 153 94 Q148 115 130 113 119 111 112 100Z",
        ),
        _ => (
            "M47 86 87 96 Q79 118 61 109 49 103 47 86Z",
            "M112 96 153 84 Q150 110 131 110 118 108 112 96Z",
        ),
    };

    let tilt: i32 = match pose {
        MascotPose::Confused => 9,
        MascotPose::Smirk => -6,
        MascotPose::Navigate => -4,
        MascotPose::Peace => 5,
        _ => 0,
    };

    let tail_d = if tired {
        "M146 201Q187 214 185 184L179 176 173 183Q182 206 151 190Z"
    } else {
        "M148 198Q194 201 187 161L179 149 183 143 168 152 174 168Q184 190 150 183Z"
    };

    let body_transform = if tired {
        r#" transform="rotate(4 100 180)""#
    } else {
        ""
    };

    let default_paws = if pose != MascotPose::Navigate {
        format!(
            r#"<g>
<path d="M62 176Q54 180 53 201L50 207Q64 217 85 210L86 190 78 177 74 182 70 174Z" fill="{paws}" stroke="{edge}" stroke-width="1.6"/>
<path d="M124 184 131 175 136 180 140 176Q152 184 150 202L154 207Q140 217 119 210Z" fill="{paws}" stroke="{edge}" stroke-width="1.6"/>
<path d="m62 201-1 8m9-7v9m62-10-1 8m9-7 1 9" stroke="{edge}" stroke-width="1.3" opacity="0.65"/>
</g>"#
        )
    } else {
        String::new()
    };

    let head_transform = if pose == MascotPose::Navigate {
        format!("translate(0 7) rotate({tilt} 100 98)")
    } else {
        format!("rotate({tilt} 100 98)")
    };

    let brows_d = match pose {
        MascotPose::Guard => "m46 81 42 13m23 0 43-13",
        MascotPose::Confused => "m48 81 37-2m28 10 41-12",
        _ => "m46 82 41 10m25 0 42-12",
    };

    let mouth_d = match pose {
        MascotPose::Confused => "M96 130q6-4 11 0",
        MascotPose::Peace => "M94 129h13",
        _ => "M94 128q9 5 17-4l-2 8",
    };

    let fang = if !tired && pose != MascotPose::Confused {
        format!(r#"<path d="m105 128 5-2-2 6z" fill="{eye_white}"/>"#)
    } else {
        String::new()
    };

    let sunglasses = if pose == MascotPose::Cool {
        format!(
            r#"<g>
<path d="m42 84 49 8-4 23-35-8zm66 8 50-10-9 26-35 7z" fill="{ink}" stroke="{cur}" stroke-width="2"/>
<path d="m89 95 20-1m-65-8-8-2m121 0 9-4" stroke="{cur}" stroke-width="3"/>
<path d="m54 92 15 3m-11 1 16 3m48-4 15-3m-11 7 15-3" stroke="{eye_white}" stroke-width="3"/>
</g>"#
        )
    } else {
        String::new()
    };

    let pose_prop = match pose {
        MascotPose::Navigate => format!(
            r#"<g>
<path d="m49 171 104-2 7 7-2 32-111 2-5-7 1-26z" fill="{tag}" stroke="{cur}" stroke-width="1.8"/>
<path d="m49 178 103-2m-98 27 96-2" stroke="{edge}" stroke-width="1" opacity="0.55"/>
<path d="M61 166Q55 156 65 155Q77 153 83 164L85 175Q72 183 58 176Z" fill="{paws}" stroke="{edge}" stroke-width="1.6"/>
<path d="M123 164Q128 153 140 154Q151 155 145 167L148 175Q134 183 120 175Z" fill="{paws}" stroke="{edge}" stroke-width="1.6"/>
<path d="m66 169-1 7m9-8v8m56-7v7m9-7 1 6" fill="none" stroke="{edge}" stroke-width="1.2"/>
<path d="M84 192h31m-11-9 11 9-11 10" fill="none" stroke="{cur}" stroke-width="2.7" stroke-linejoin="miter"/>
<path d="M48 188h6m93 11h10" stroke="{glitch}" stroke-width="2"/>
</g>"#
        ),
        MascotPose::File => format!(
            r#"<g transform="rotate(-9 105 179)">
<path d="M76 155h44l13 14v34H76Z" fill="{tag}" stroke="{cur}" stroke-width="1.8"/>
<path d="M119 156v14h13m-46 9 6 4-6 4m14 0h13m-27 8h29" fill="none" stroke="{cur}" stroke-width="2"/>
<path d="M70 174q-9-4-12 5t12 12l11-4-1-11zm67-1q11-1 12 8t-17 10l-8-4 2-11z" fill="{paws}" stroke="{edge}" stroke-width="1.6"/>
</g>"#
        ),
        MascotPose::Guard => format!(
            r#"<g>
<path d="m87 158 26-7 26 7-3 24q-7 14-23 22-20-9-26-22z" fill="{tag}" stroke="{cur}" stroke-width="2"/>
<path d="m94 164 19-5 18 5-2 16q-4 10-16 16-13-7-17-16z" fill="{cur}" opacity="0.15"/>
<path d="m102 175 8 8 15-16" stroke="{cur}" stroke-width="3" fill="none"/>
<path d="M82 175q-15-6-17 6t23 11m52-17q13-6 15 6t-20 11" fill="{paws}" stroke="{edge}" stroke-width="1.6"/>
</g>"#
        ),
        MascotPose::Power => format!(
            r#"<g>
<circle cx="112" cy="178" r="23" fill="{tag}" stroke="{cur}" stroke-width="1.8"/>
<path d="M103 167a14 14 0 1 0 18 0m-9-9v18" fill="none" stroke="{cur}" stroke-width="3"/>
<path d="M64 179q4-12 20-6l18 10-4 10-22-1Z" fill="{paws}" stroke="{edge}" stroke-width="1.7"/>
<path d="m148 152 8-9-1 11 8-2-10 13 1-12z" fill="{glitch}"/>
</g>"#
        ),
        MascotPose::Confused => format!(
            r#"<g>
<path d="M64 172q-13-10-22-7l-8 6 7 8 21 4m77-11q13-10 22-7l8 6-7 8-21 4" fill="{paws}" stroke="{edge}" stroke-width="1.7"/>
<path d="M167 39q-2-12 8-12 10 0 8 8-1 5-8 7v6m0 7v3" fill="none" stroke="{cur}" stroke-width="2.7"/>
</g>"#
        ),
        MascotPose::Peace => format!(
            r#"<g>
<path d="M137 182q10-5 12-22l-3-16q1-6 5-2l7 13 6-21q3-6 6-1l-1 23 8-5 6 6-8 13-8 4q-3 17-20 21Z" fill="{paws}" stroke="{edge}" stroke-width="1.7"/>
<path d="m157 163 14 6m-8-21 5 1" stroke="{cur}" stroke-width="1.5"/>
</g>"#
        ),
        _ => String::new(),
    };

    let crown = if matches!(pose, MascotPose::Smirk | MascotPose::Cool | MascotPose::Peace) {
        format!(
            r#"<path d="m79 25-2-17 12 10 9-16 8 15 15-9-6 18-20 3z" fill="none" stroke="{cur}" stroke-width="1.8" transform="rotate(-9 99 16)"/>"#
        )
    } else {
        String::new()
    };

    let safe_name = escape_xml(mascot_name);

    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="400" height="440" viewBox="0 0 200 220">
<defs>
<linearGradient id="fur" x1="0" y1="0" x2="0.8" y2="1"><stop offset="0" stop-color="{fur_top}"/><stop offset="1" stop-color="{fur_bottom}"/></linearGradient>
<linearGradient id="ear" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="{glitch}"/><stop offset="0.55" stop-color="{cur}"/><stop offset="1" stop-color="{fur_bottom}"/></linearGradient>
<pattern id="noise" width="43" height="37" patternUnits="userSpaceOnUse">
<path d="M0 4h18m9 2h12M8 19h27m-6 3h14M0 33h11" stroke="{cur}" stroke-width="0.6" opacity="0.22"/>
<path d="M4 6h7v2H4zm22 20h10v2H26z" fill="{glitch}" opacity="0.22"/>
<text x="8" y="15" font-size="5" font-family="Consolas, monospace" fill="{cur}" opacity="0.18">0101</text>
</pattern>
<pattern id="scan" width="4" height="3" patternUnits="userSpaceOnUse"><path d="M0 0h4" stroke="{ink}" opacity="0.13" stroke-width="0.5"/></pattern>
<clipPath id="head-c"><path d="{HEAD}"/></clipPath>
<clipPath id="body-c"><path d="{BODY}"/></clipPath>
<clipPath id="eye-0"><path d="{eye_l}"/></clipPath>
<clipPath id="eye-1"><path d="{eye_r}"/></clipPath>
</defs>
<ellipse cx="103" cy="213" rx="79" ry="5" fill="{cur}" opacity="0.12"/>
<path d="{tail_d}" fill="url(#fur)" stroke="{edge}" stroke-width="2"/>
<path d="m177 161 9 3m-10 2 11 3" stroke="{glitch}" stroke-width="2"/>
<g{body_transform}>
<path d="{BODY}" fill="url(#fur)" stroke="{edge}" stroke-width="2"/>
<path d="{BODY}" fill="url(#noise)"/>
<g clip-path="url(#body-c)">
<path d="m61 140 20 7-12 11 28-8-11 17 21-12 25 14-5-17 23 8" fill="{paws}" opacity="0.7"/>
<path d="M50 183h27v3H47m94-20h17v4h-24M57 202h23v2H55" fill="{cur}" opacity="0.7"/>
<path d="M63 150h9m40 44h24m-60 6h12" stroke="{glitch}" stroke-width="2"/>
</g>
{default_paws}
</g>
<g transform="{head_transform}">
<path d="{HEAD}" transform="translate(-1.8 1)" fill="none" stroke="{glitch}" stroke-width="2.3" opacity="0.75"/>
<path d="{HEAD}" transform="translate(1.6 -0.6)" fill="none" stroke="{cur}" stroke-width="2.2" opacity="0.8"/>
<path d="{HEAD}" fill="url(#fur)" stroke="{edge}" stroke-width="1.6"/>
<path d="m32 29 30 22-25 16zm139 4-34 20 27 15z" fill="url(#ear)"/>
<path d="m33 31 5 31 12-9m118-18-5 29-11-9" stroke="{eye_white}" stroke-width="1.3" fill="none" opacity="0.7"/>
<g clip-path="url(#head-c)">
<path d="{HEAD}" fill="url(#noise)"/>
<path d="M20 56h24v4H20m-2 28h29v3H18m136-39h31v4h-27m-4 52h30v3h-30M30 113h27v4H28M91 39h16v3H91" fill="{cur}" opacity="0.8"/>
<path d="M27 62h18m-20 2h8m124-5h19m-23 38h29m-29 3h13M29 118h20" stroke="{glitch}" stroke-width="2.1"/>
<path d="m41 42 7 5-6 4 12 5-14 4m124-10-10 5 10 4-13 3" fill="{eye_white}" opacity="0.6"/>
</g>
<g>
<path d="{eye_l}" fill="{eye_white}" stroke="{ink}" stroke-width="2"/>
<g clip-path="url(#eye-0)">
<ellipse cx="72" cy="98" rx="8" ry="14" fill="{cur}"/>
<ellipse cx="73" cy="98" rx="2.8" ry="11" fill="{ink}"/>
<path d="M67 94v4" stroke="#ffffff" stroke-width="2"/>
<path d="{eye_l}" fill="url(#scan)"/>
</g>
</g>
<g>
<path d="{eye_r}" fill="{eye_white}" stroke="{ink}" stroke-width="2"/>
<g clip-path="url(#eye-1)">
<ellipse cx="132" cy="98" rx="8" ry="14" fill="{cur}"/>
<ellipse cx="133" cy="98" rx="2.8" ry="11" fill="{ink}"/>
<path d="M127 94v4" stroke="#ffffff" stroke-width="2"/>
<path d="{eye_r}" fill="url(#scan)"/>
</g>
</g>
<path d="{brows_d}" stroke="{edge}" stroke-width="2.5"/>
<path d="m96 115 7 2-4 4z" fill="{cur}"/>
<path d="{mouth_d}" fill="none" stroke="{edge}" stroke-width="1.8"/>
{fang}
<path d="M48 112 16 106m30 11-33 6m143-10 31-8m-30 13 30 9" fill="none" stroke="{edge}" stroke-width="1.3"/>
<path d="M43 71q-9 2-8 8m1-3q-8 4-4 10" fill="none" stroke="{glitch}" stroke-width="2"/>
{sunglasses}
<path d="m57 131 88-3-7 12-74 6z" fill="{visor}" stroke="{edge}" stroke-width="1.5"/>
<path d="m68 132 9-1 1 11-9 1zm61-3 8-1-1 11-9 1z" fill="{paws}" stroke="{edge}"/>
<path d="m80 140 44-2 2 15-45 2z" fill="{tag}" stroke="{cur}" stroke-width="1.3"/>
<text x="103" y="150" transform="rotate(-3 103 150)" text-anchor="middle" font-size="8" font-weight="700" font-family="Segoe UI, sans-serif" fill="{cur}">{safe_name}</text>
</g>
{pose_prop}
{crown}
<g fill="{cur}"><path d="M15 69h13v3H15m-7 24h16v2H8m161-40h18v3h-18m-11 62h24v2h-24M23 193h19v2H23m124 11h26v2h-26"/><path d="M20 74h4v4h-4m159 20h5v5h-5M31 182h5v5h-5" opacity="0.7"/></g>
<path d="M12 71h10m153-11h17m-15 68h12M22 198h16m104 14h27" stroke="{glitch}" stroke-width="2" opacity="0.8"/>
</svg>"##
    )
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct MascotCacheKey {
    rgb: (u8, u8, u8),
    is_dark: bool,
    pose: MascotPose,
    name: String,
}

fn cached_mascot_image(
    p: &QzyriumPalette,
    pose: MascotPose,
    mascot_name: &str,
) -> Arc<Image> {
    static CACHE: OnceLock<Mutex<HashMap<MascotCacheKey, Arc<Image>>>> = OnceLock::new();
    let rgba: Rgba = p.primary.into();
    let rgb = (
        (rgba.r * 255.0).round().clamp(0.0, 255.0) as u8,
        (rgba.g * 255.0).round().clamp(0.0, 255.0) as u8,
        (rgba.b * 255.0).round().clamp(0.0, 255.0) as u8,
    );
    let is_dark = p.mode == ThemeModeKind::Dark;
    let key = MascotCacheKey {
        rgb,
        is_dark,
        pose,
        name: mascot_name.to_string(),
    };
    let map = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(existing) = guard.get(&key) {
        return existing.clone();
    }
    if guard.len() > 64 {
        guard.clear();
    }
    let svg = build_mascot_svg(rgb, is_dark, pose, mascot_name);
    let image = Arc::new(Image::from_bytes(ImageFormat::Svg, svg.into_bytes()));
    guard.insert(key, image.clone());
    image
}

/// Render the exact Electron Cyber-Glitch Cat Tour Mascot (`TourMascot.tsx`) with theme-adaptive
/// colors, 8 dynamic poses, and localized collar tag (`Цифрик` / `Qzy`).
pub fn render_tour_mascot(
    p: &QzyriumPalette,
    pose: MascotPose,
    mascot_name: &str,
    height_px: f32,
) -> impl IntoElement {
    let image = cached_mascot_image(p, pose, mascot_name);
    let width_px = height_px * (200.0 / 220.0);
    div()
        .flex_shrink_0()
        .w(px(width_px))
        .h(px(height_px))
        .flex()
        .items_center()
        .justify_center()
        .child(
            img(image)
                .w(px(width_px))
                .h(px(height_px))
                .object_fit(ObjectFit::Contain),
        )
}

/// Real GitHub-backed WhatsNewDialog matching `WhatsNewDialog.tsx`.
pub fn render_whats_new_dialog(
    state_entity: Entity<AppState>,
    _window: &mut Window,
    cx: &mut App,
) -> gpui::AnyElement {
    if !state_entity.read(cx).whats_new_open {
        return div().into_any_element();
    }
    let p = cx.palette().clone();
    let s = state_entity.read(cx);
    let loading = s.whats_new_loading;
    let releases = s.whats_new_releases.clone();
    let st_close = state_entity.clone();
    let st_ok = state_entity.clone();

    let title = cx.t("app", "whatsNewTitle");
    let loading_lbl = cx.t("app", "whatsNewLoading");
    let empty_lbl = cx.t("app", "whatsNewEmpty");
    let close_lbl = cx.t("common", "close");
    let current_ver = env!("CARGO_PKG_VERSION");
    let has_releases = !releases.is_empty();

    modal_backdrop("whats-new-backdrop", state_entity.read(cx).closing_dialog,
            div()
                .id("whats-new-modal")
                .w(px(540.0))
                .max_w_full()
                .max_h(px(580.0))
                .overflow_hidden()
                .p(px(22.0))
                .rounded(px(14.0))
                .bg(p.card)
                .border_1()
                .border_color(p.border)
                .shadow_lg()
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .flex()
                                .items_center()
                                .gap(px(10.0))
                                .child(lucide_icon("sparkles", px(18.0), p.primary))
                                .child(
                                    div()
                                        .text_base()
                                        .font_semibold()
                                        .text_color(p.foreground)
                                        .child(title),
                                )
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .px(px(8.0))
                                        .py(px(2.0))
                                        .rounded(px(6.0))
                                        .bg(p.primary.opacity(0.14))
                                        .text_size(px(11.0))
                                        .font_medium()
                                        .text_color(p.primary)
                                        .child(format!("v{}", current_ver)),
                                ),
                        )
                        .child(
                            div()
                                .id("whats-new-x")
                                .flex_shrink_0()
                                .p(px(6.0))
                                .rounded(px(6.0))
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.muted))
                                .on_click(move |_, _, cx| {
                                    st_close.update(cx, |s, cx| {
                                        s.close_active_modal(cx);
                                    });
                                })
                                .child(lucide_icon("x", px(16.0), p.muted_foreground)),
                        ),
                )
                .child(
                    div()
                        .id("whats-new-scroll")
                        .flex_1()
                        .min_h(px(160.0))
                        .max_h(px(400.0))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .when(loading, |col| {
                            col.items_center()
                                .justify_center()
                                .py(px(40.0))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(p.muted_foreground)
                                        .child(loading_lbl),
                                )
                        })
                        .when(!loading && has_releases, |col| {
                            col.children(releases.into_iter().map(|rel| {
                                div()
                                    .p(px(12.0))
                                    .rounded(px(10.0))
                                    .bg(p.muted.opacity(0.45))
                                    .border_1()
                                    .border_color(p.border)
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w(px(0.0))
                                                    .text_xs()
                                                    .font_semibold()
                                                    .text_color(p.foreground)
                                                    .child(format!("v{} — {}", rel.version, rel.title)),
                                            )
                                            .child(
                                                div()
                                                    .flex_shrink_0()
                                                    .text_size(px(10.0))
                                                    .text_color(p.muted_foreground)
                                                    .child(rel.date),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(p.muted_foreground)
                                            .child(rel.body),
                                    )
                            }))
                        })
                        .when(!loading && !has_releases, |col| {
                            col.items_center()
                                .justify_center()
                                .py(px(36.0))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(p.muted_foreground)
                                        .child(empty_lbl),
                                )
                        }),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .child(
                            div()
                                .id("whats-new-ok")
                                .px(px(18.0))
                                .py(px(8.0))
                                .rounded(px(8.0))
                                .bg(p.primary)
                                .text_xs()
                                .font_medium()
                                .text_color(p.primary_foreground)
                                .cursor_pointer()
                                .on_click(move |_, _, cx| {
                                    st_ok.update(cx, |s, cx| {
                                        s.close_active_modal(cx);
                                    });
                                })
                                .child(close_lbl),
                        ),
                ),
        )
        .into_any_element()
}

/// Floating top-right SmartClipboardBanner matching `SmartClipboardBanner.tsx`.
pub fn render_smart_clipboard_banner(
    state_entity: Entity<AppState>,
    _window: &mut Window,
    cx: &mut App,
) -> gpui::AnyElement {
    let Some(url) = state_entity.read(cx).clipboard_url.clone() else {
        return div().into_any_element();
    };
    let p = cx.palette().clone();
    let st_import = state_entity.clone();
    let st_dismiss = state_entity.clone();

    div()
        .id("smart-clipboard-banner")
        .when_some(Some(url), |el, url| {
            let short = if url.chars().count() > 48 {
                format!("{}...", url.chars().take(45).collect::<String>())
            } else {
                url.clone()
            };
            let title_lbl = cx.t("profiles", "subscriptionDetected");
            let import_lbl = cx.t("profiles", "importSubscription");

            el.absolute()
                .top(px(52.0))
                .right(px(20.0))
                .w(px(360.0))
                .px(px(14.0))
                .py(px(11.0))
                .rounded(px(10.0))
                .bg(p.popover)
                .border_1()
                .border_color(p.primary.opacity(0.45))
                .shadow_lg()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(lucide_icon("sparkles", px(16.0), p.primary))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_xs()
                                .font_semibold()
                                .text_color(p.foreground)
                                .child(title_lbl),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .font_family("Consolas")
                                .text_color(p.muted_foreground)
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .child(short),
                        ),
                )
                .child(
                    div()
                        .id("clipboard-import-btn")
                        .flex_shrink_0()
                        .px(px(10.0))
                        .py(px(5.0))
                        .rounded(px(6.0))
                        .bg(p.primary)
                        .text_size(px(11.0))
                        .font_medium()
                        .whitespace_nowrap()
                        .text_color(p.primary_foreground)
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            st_import.update(cx, |s, cx| s.import_from_clipboard_banner(cx));
                        })
                        .child(import_lbl),
                )
                .child(
                    div()
                        .id("clipboard-dismiss-btn")
                        .flex_shrink_0()
                        .p(px(4.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .tooltip(app_tooltip(cx.t("profiles", "dismiss")))
                        .hover(move |s| s.bg(p.muted))
                        .on_click(move |_, _, cx| {
                            st_dismiss.update(cx, |s, cx| s.dismiss_clipboard(cx));
                        })
                        .child(lucide_icon("x", px(14.0), p.muted_foreground)),
                )
        })
        .into_any_element()
}

/// 9-step localized Interactive Onboarding Tour matching `TourProvider.tsx`, `TourOverlay.tsx`,
/// `TourMascot.tsx`, and `tour.css` with live spotlight cutout around the active step's UI target.
pub fn render_tour_overlay(
    state_entity: Entity<AppState>,
    window: &mut Window,
    cx: &mut App,
) -> gpui::AnyElement {
    if !state_entity.read(cx).tour_open {
        return div().into_any_element();
    }
    let p = cx.palette().clone();
    let s = state_entity.read(cx);
    let step = s.tour_step;

    // Exact 9 steps matching Electron `TourProvider.tsx` & `TourOverlay.tsx`
    let steps: &[(&str, &str, NavTab, MascotPose, Option<&'static str>)] = &[
        ("tour_welcome_title", "tour_welcome_description", NavTab::Dashboard, MascotPose::Smirk, None),
        ("tour_navigation_title", "tour_navigation_description", NavTab::Dashboard, MascotPose::Navigate, Some("navigation")),
        ("tour_profiles_title", "tour_profiles_description", NavTab::Profiles, MascotPose::File, Some("add-profile")),
        ("tour_proxies_title", "tour_proxies_description", NavTab::Proxies, MascotPose::Cool, Some("proxies")),
        ("tour_capture_title", "tour_capture_description", NavTab::Settings, MascotPose::Guard, Some("capture")),
        ("tour_connect_title", "tour_connect_description", NavTab::Dashboard, MascotPose::Power, Some("connect")),
        ("tour_routing_title", "tour_routing_description", NavTab::Dashboard, MascotPose::Confused, Some("routing")),
        ("tour_connections_title", "tour_connections_description", NavTab::Connections, MascotPose::Navigate, Some("connections")),
        ("tour_finish_title", "tour_finish_description", NavTab::Settings, MascotPose::Peace, Some("restart-tour")),
    ];

    let total = steps.len();
    let idx = step.min(total - 1);
    let (title_key, desc_key, _tab, pose, target_key) = steps[idx];

    let mascot_name = cx.t("app", "tourMascotName");
    let counter_lbl = cx.t_args(
        "app",
        "tourCounter",
        &[
            ("current", &(idx + 1).to_string()),
            ("total", &total.to_string()),
        ],
    );
    let title = cx.t("app", title_key);
    let desc = cx.t_args("app", desc_key, &[("name", &mascot_name)]);
    let skip_lbl = cx.t("app", "tourSkip");
    let back_lbl = cx.t("app", "tourBack");
    let next_lbl = cx.t("app", "tourNext");
    let finish_lbl = cx.t("app", "tourFinish");
    let close_tip = cx.t("app", "tourClose");

    let st_close = state_entity.clone();
    let st_skip = state_entity.clone();
    let st_prev = state_entity.clone();
    let st_next = state_entity.clone();

    let vp = window.viewport_size();
    let win_w: f32 = vp.width.into();
    let win_h: f32 = vp.height.into();
    let titlebar_bottom: f32 = 37.0;

    // Resolve live target bounds recorded on the previous/current paint pass
    let target_box: Option<TourBox> = target_key
        .and_then(get_tour_target)
        .map(|b| TourBox {
            left: b.origin.x.into(),
            top: b.origin.y.into(),
            width: b.size.width.into(),
            height: b.size.height.into(),
        })
        .filter(|b| {
            b.width > 4.0
                && b.height > 4.0
                && b.top + b.height > titlebar_bottom + 4.0
                && b.top < win_h - 4.0
        });

    let card_w = (win_w - 24.0).clamp(1.0, 360.0);
    // Two borders, padding, counter, title, six 19.5px lines, progress, controls and gaps.
    let max_height = (win_h - titlebar_bottom - 24.0).max(1.0);
    let card_h = 300.0_f32.min(max_height);
    let min_top = titlebar_bottom + 12.0;
    let clamp_x = |v: f32| v.clamp(12.0, (win_w - card_w - 12.0).max(12.0));
    let clamp_y = |v: f32| v.clamp(min_top, (win_h - card_h - 12.0).max(min_top));

    let card_box = if let Some(rect) = target_box {
        let candidates = [
            (rect.left + rect.width + 18.0, rect.top + (rect.height - card_h) * 0.5),
            (rect.left - card_w - 18.0, rect.top + (rect.height - card_h) * 0.5),
            (rect.left + (rect.width - card_w) * 0.5, rect.top + rect.height + 18.0),
            (rect.left + (rect.width - card_w) * 0.5, rect.top - card_h - 18.0),
        ]
        .map(|(l, t)| TourBox {
            left: clamp_x(l),
            top: clamp_y(t),
            width: card_w,
            height: card_h,
        });

        let has_clearance = |gap: f32, c: TourBox| -> bool {
            c.left >= rect.left + rect.width + gap
                || c.left + c.width <= rect.left - gap
                || c.top >= rect.top + rect.height + gap
                || c.top + c.height <= rect.top - gap
        };
        let overlap_area = |c: TourBox| -> f32 {
            let x = ((c.left + c.width).min(rect.left + rect.width + 5.0)
                - c.left.max(rect.left - 5.0))
            .max(0.0);
            let y = ((c.top + c.height).min(rect.top + rect.height + 5.0)
                - c.top.max(rect.top - 5.0))
            .max(0.0);
            x * y
        };

        candidates
            .iter()
            .copied()
            .find(|&c| has_clearance(10.0, c))
            .or_else(|| candidates.iter().copied().find(|&c| has_clearance(5.0, c)))
            .unwrap_or_else(|| {
                candidates
                    .into_iter()
                    .min_by(|a, b| {
                        overlap_area(*a)
                            .partial_cmp(&overlap_area(*b))
                            .unwrap_or(std::cmp::Ordering::Equal)
                    })
                    .unwrap()
            })
    } else {
        TourBox {
            left: clamp_x((win_w - card_w) * 0.5),
            top: clamp_y(titlebar_bottom + (win_h - titlebar_bottom - card_h) * 0.5),
            width: card_w,
            height: card_h,
        }
    };

    let mascot_box = place_tour_mascot(
        TourBox {
            left: 16.0,
            top: titlebar_bottom + 16.0,
            width: (win_w - 32.0).max(120.0),
            height: (win_h - titlebar_bottom - 32.0).max(120.0),
        },
        card_box,
        target_box,
    );

    let card_box = move_tour_box(window, cx, "tour-card-motion", card_box);
    let mascot_box = mascot_box.map(|b| move_tour_box(window, cx, "tour-mascot-motion", b));
    let card_el = div()
        .id("tour-card")
        .absolute()
        .left(px(card_box.left))
        .top(px(card_box.top))
        .w(px(card_w))
        .max_w_full()
        .max_h(px(max_height)).overflow_y_scroll()
        .p(px(20.0))
        .rounded(px(18.0))
        .bg(p.popover)
        .border_1()
        .border_color(p.border)
        .shadow(vec![BoxShadow {
            color: gpui::black().opacity(0.35),
            offset: point(px(0.0), px(24.0)),
            blur_radius: px(80.0),
            spread_radius: px(0.0),
            inset: false,
        }])
        .flex()
        .flex_col()
        .gap(px(16.0))
        // Top row: localized counter ("Шаг X из 9") + Close X button
        .child(
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_medium()
                        .text_color(p.muted_foreground)
                        .child(counter_lbl),
                )
                .child(
                    div()
                        .id("tour-close-x")
                        .flex_shrink_0()
                        .p(px(5.0))
                        .rounded(px(6.0))
                        .cursor_pointer()
                        .tooltip(app_tooltip(close_tip))
                        .hover(move |s| s.bg(p.muted))
                        .on_click(move |_, _, cx| {
                            st_close.update(cx, |s, cx| {
                                s.tour_open = false;
                                s.save_settings_patch(
                                    json!({ "general": { "tourCompleted": true } }),
                                    cx,
                                );
                                cx.notify();
                            });
                        })
                        .child(lucide_icon("x", px(16.0), p.muted_foreground)),
                ),
        )
        // Title & description
        .child(
            div()
                .flex_shrink_0()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_base().line_height(px(24.0))
                        .font_semibold()
                        .text_color(p.popover_foreground)
                        .child(title),
                )
                .child(
                    div()
                        .min_h(px(117.0))
                        .text_xs()
                        .line_height(px(19.5))
                        .text_color(p.muted_foreground)
                        .child(desc),
                ),
        )
        // 9-segment horizontal progress bar matching `.tour-progress`
        .child(
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(px(5.0))
                .children((0..total).map(|i| {
                    div()
                        .flex_1()
                        .h(px(3.0))
                        .rounded(px(2.0))
                        .bg(if i <= idx { p.primary } else { p.muted })
                })),
        )
        // Footer buttons matching Electron `TourOverlay.tsx`
        .child(
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(if idx > 0 {
                    let prev_tab = steps[idx - 1].2;
                    div()
                        .id("tour-prev")
                        .flex_shrink_0()
                        .h(px(32.0))
                        .px(px(12.0))
                        .rounded(px(8.0))
                        .bg(p.card.opacity(0.6))
                        .border_1()
                        .border_color(p.border)
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .text_xs()
                        .font_medium()
                        .whitespace_nowrap()
                        .text_color(p.foreground)
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.muted))
                        .on_click(move |_, _, cx| {
                            st_prev.update(cx, |s, cx| {
                                s.tour_step = s.tour_step.saturating_sub(1);
                                s.set_tab(prev_tab, cx);
                                cx.notify();
                            });
                        })
                        .child(lucide_icon("arrow-left", px(14.0), p.foreground))
                        .child(back_lbl)
                        .into_any_element()
                } else {
                    div()
                        .id("tour-skip")
                        .flex_shrink_0()
                        .h(px(32.0))
                        .px(px(10.0))
                        .rounded(px(8.0))
                        .flex()
                        .items_center()
                        .text_xs()
                        .whitespace_nowrap()
                        .text_color(p.muted_foreground)
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.muted).text_color(p.foreground))
                        .on_click(move |_, _, cx| {
                            st_skip.update(cx, |s, cx| {
                                s.tour_open = false;
                                s.save_settings_patch(
                                    json!({ "general": { "tourCompleted": true } }),
                                    cx,
                                );
                                cx.notify();
                            });
                        })
                        .child(skip_lbl)
                        .into_any_element()
                })
                .child(
                    div()
                        .id("tour-next")
                        .flex_shrink_0()
                        .h(px(32.0))
                        .px(px(14.0))
                        .rounded(px(8.0))
                        .bg(p.primary)
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .text_xs()
                        .font_medium()
                        .whitespace_nowrap()
                        .text_color(p.primary_foreground)
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            st_next.update(cx, |s, cx| {
                                if s.tour_step + 1 < total {
                                    s.tour_step += 1;
                                    s.set_tab(steps[s.tour_step].2, cx);
                                } else {
                                    s.tour_open = false;
                                    s.save_settings_patch(
                                        json!({ "general": { "tourCompleted": true } }),
                                        cx,
                                    );
                                }
                                cx.notify();
                            });
                        })
                        .child(if idx + 1 < total { next_lbl } else { finish_lbl })
                        .child(lucide_icon("arrow-right", px(14.0), p.primary_foreground)),
                ),
        );

    let spotlight_primary = p.primary;
    let st_reposition = state_entity.clone();
    let prev_target = target_box;
    let spotlight = target_box.map(|b| move_tour_box(window, cx, "tour-spotlight-motion", b));

    // Full-viewport overlay starting below TitleBar (y = 37px) so window controls stay usable,
    // painting a 4-quadrant dimmed cutout around the live target bounds + glowing 2px primary ring.
    div()
        .id("tour-overlay-backdrop")
        .absolute()
        .top(px(titlebar_bottom))
        .left_0()
        .right_0()
        .bottom_0()
        .occlude()
        .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .child(
            canvas(
                |_bounds, _window, _cx| {},
                move |overlay_bounds: Bounds<Pixels>, _, window, _cx| {
                    let ox: f32 = overlay_bounds.origin.x.into();
                    let oy: f32 = overlay_bounds.origin.y.into();
                    let ow: f32 = overlay_bounds.size.width.into();
                    let oh: f32 = overlay_bounds.size.height.into();
                    let dim = gpui::black().opacity(0.65);

                    let live = target_key.and_then(get_tour_target).filter(|b| {
                        let bh: f32 = b.size.height.into();
                        let bw: f32 = b.size.width.into();
                        let by: f32 = b.origin.y.into();
                        bw > 4.0 && bh > 4.0 && by + bh > oy + 4.0 && by < oy + oh - 4.0
                    });

                    // If freshly painted target bounds differ from the bounds used during render,
                    // request 1 next-frame layout pass so Card & Mascot snap next to the spotlight.
                    if let Some(lb) = live {
                        let lx: f32 = lb.origin.x.into();
                        let ly: f32 = lb.origin.y.into();
                        let lw: f32 = lb.size.width.into();
                        let lh: f32 = lb.size.height.into();
                        let changed = match prev_target {
                            None => true,
                            Some(pb) => {
                                (pb.left - lx).abs() > 2.0
                                    || (pb.top - ly).abs() > 2.0
                                    || (pb.width - lw).abs() > 2.0
                                    || (pb.height - lh).abs() > 2.0
                            }
                        };
                        if changed {
                            let st = st_reposition.clone();
                            window.on_next_frame(move |_, cx| {
                                st.update(cx, |_, cx| cx.notify());
                            });
                        }

                        // Cutout padded by 5px on each side (matching `.tour-spotlight`)
                        let TourBox { left: lx, top: ly, width: lw, height: lh } =
                            spotlight.unwrap_or(TourBox { left: lx, top: ly, width: lw, height: lh });
                        let pad = 5.0_f32;
                        let sx = (lx - pad).clamp(ox, ox + ow);
                        let sy = (ly - pad).clamp(oy, oy + oh);
                        let sr = (lx + lw + pad).clamp(ox, ox + ow);
                        let sb = (ly + lh + pad).clamp(oy, oy + oh);
                        let sw = (sr - sx).max(0.0);
                        let sh = (sb - sy).max(0.0);

                        let fill_rect = |x: f32, y: f32, w: f32, h: f32, win: &mut Window| {
                            if w > 0.5 && h > 0.5 {
                                win.paint_quad(quad(
                                    Bounds::new(point(px(x), px(y)), size(px(w), px(h))),
                                    Corners::default(),
                                    dim,
                                    Edges::default(),
                                    gpui::transparent_black(),
                                    BorderStyle::Solid,
                                ));
                            }
                        };

                        // 4 dimmed bands surrounding the crisp un-dimmed target area
                        fill_rect(ox, oy, ow, sy - oy, window);
                        fill_rect(ox, sb, ow, (oy + oh) - sb, window);
                        fill_rect(ox, sy, sx - ox, sh, window);
                        fill_rect(sr, sy, (ox + ow) - sr, sh, window);

                        // Crisp 2px primary border frame around the spotlight cutout (matching `.tour-spotlight`)
                        let spot_bounds = Bounds::new(point(px(sx), px(sy)), size(px(sw), px(sh)));
                        window.paint_quad(quad(
                            spot_bounds,
                            Corners::all(px(12.0)),
                            gpui::transparent_black(),
                            Edges::all(px(2.0)),
                            spotlight_primary,
                            BorderStyle::Solid,
                        ));
                    } else {
                        // Full-screen dimmer (e.g. step 0 Welcome or target temporarily unavailable)
                        window.paint_quad(quad(
                            overlay_bounds,
                            Corners::default(),
                            dim,
                            Edges::default(),
                            gpui::transparent_black(),
                            BorderStyle::Solid,
                        ));
                    }
                },
            )
            .size_full(),
        )
        // Mascot placed in opposite viewport corner (offset by -titlebar_bottom since parent starts at titlebar_bottom)
        .when_some(mascot_box, |root, mb| {
            root.child(
                div()
                    .absolute()
                    .left(px(mb.left))
                    .top(px((mb.top - titlebar_bottom).max(8.0)))
                    .child(render_tour_mascot(&p, pose, &mascot_name, mb.height)),
            )
        })
        // Tour Card positioned cleanly beside/opposite spotlight
        .child(
            div()
                .absolute()
                .left(px(card_box.left))
                .top(px((card_box.top - titlebar_bottom).max(8.0)))
                .child(card_el.relative().left_0().top_0()),
        )
        .into_any_element()
}
