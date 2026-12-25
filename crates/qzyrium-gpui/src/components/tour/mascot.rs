//! Exact vector Cyber-Glitch Cat Mascot (`TourMascot.tsx` 8 poses + theme-adaptive SVG colors).

use crate::theme::{default_mono_font_family, QzyriumPalette, DISPLAY_FONT_FAMILY};
use gpui::{
    div, img, px, Hsla, Image, ImageFormat, IntoElement, ObjectFit, ParentElement, Rgba, Styled,
    StyledImage,
};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct MascotColors {
    primary: (u8, u8, u8),
    fur_top: (u8, u8, u8),
    fur_bottom: (u8, u8, u8),
    paws: (u8, u8, u8),
    tag: (u8, u8, u8),
    ink: (u8, u8, u8),
    edge: (u8, u8, u8),
    visor: (u8, u8, u8),
    eye_white: (u8, u8, u8),
    glitch: (u8, u8, u8),
}

impl MascotColors {
    fn from_palette(p: &QzyriumPalette) -> Self {
        Self {
            primary: hsla_to_rgb8(p.primary),
            fur_top: hsla_to_rgb8(p.mascot_fur_top),
            fur_bottom: hsla_to_rgb8(p.mascot_fur_bottom),
            paws: hsla_to_rgb8(p.mascot_paws),
            tag: hsla_to_rgb8(p.mascot_tag),
            ink: hsla_to_rgb8(p.mascot_ink),
            edge: hsla_to_rgb8(p.mascot_edge),
            visor: hsla_to_rgb8(p.mascot_visor),
            eye_white: hsla_to_rgb8(p.mascot_eye_white),
            glitch: hsla_to_rgb8(p.mascot_glitch),
        }
    }
}

fn hsla_to_rgb8(color: Hsla) -> (u8, u8, u8) {
    let rgba: Rgba = color.into();
    (
        (rgba.r * 255.0).round().clamp(0.0, 255.0) as u8,
        (rgba.g * 255.0).round().clamp(0.0, 255.0) as u8,
        (rgba.b * 255.0).round().clamp(0.0, 255.0) as u8,
    )
}

fn rgb8_hex((r, g, b): (u8, u8, u8)) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn build_mascot_svg(
    colors: MascotColors,
    pose: MascotPose,
    mascot_name: &str,
    seasonal_effect: Option<qzyrium_core::SeasonalEffect>,
) -> String {
    let cur = rgb8_hex(colors.primary);
    let fur_top = rgb8_hex(colors.fur_top);
    let fur_bottom = rgb8_hex(colors.fur_bottom);
    let paws = rgb8_hex(colors.paws);
    let tag = rgb8_hex(colors.tag);
    let ink = rgb8_hex(colors.ink);
    let edge = rgb8_hex(colors.edge);
    let visor = rgb8_hex(colors.visor);
    let eye_white = rgb8_hex(colors.eye_white);
    let glitch = rgb8_hex(colors.glitch);
    let mono_family = default_mono_font_family();
    let svg_mono_font = if mono_family == "monospace" {
        "monospace".to_string()
    } else {
        format!("{mono_family}, monospace")
    };
    let svg_label_font = format!("{DISPLAY_FONT_FAMILY}, sans-serif");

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

    let seasonal_accessory = match seasonal_effect {
        Some(qzyrium_core::SeasonalEffect::Snow) => format!(
            r##"<g>
<path d="M72 37 C79 14, 106 5, 126 16 C119 20, 118 28, 120 36 Z" fill="#dc2626" stroke="{edge}" stroke-width="1.5" stroke-linejoin="round"/>
<path d="M98 12 C110 11, 119 14, 125 17 C118 21, 118 28, 120 36 L109 35 C109 24, 105 16, 98 12 Z" fill="#991b1b" opacity="0.42"/>
<path d="M68 38 Q97 30 125 37 Q127 43 121 44 Q97 38 72 44 Q66 43 68 38 Z" fill="#f1f7ff" stroke="{edge}" stroke-width="1.35" stroke-linejoin="round"/>
<circle cx="127" cy="18" r="5.4" fill="#f1f7ff" stroke="{edge}" stroke-width="1.35"/>
<circle cx="125.5" cy="16.5" r="1.7" fill="#ffffff" opacity="0.9"/>
</g>"##
        ),
        Some(qzyrium_core::SeasonalEffect::Hearts) => format!(
            r##"<g>
<ellipse cx="47" cy="117" rx="8.5" ry="4.2" fill="#f472b6" opacity="0.30"/>
<ellipse cx="151" cy="116" rx="8.5" ry="4.2" fill="#f472b6" opacity="0.30"/>
<g transform="translate(106 16) rotate(12)">
<path d="M0 10 C-9 4 -12 -3 -7 -8 C-3 -11 0 -7 0 -5 C0 -7 3 -11 7 -8 C12 -3 9 4 0 10 Z" fill="#f472b6" stroke="{edge}" stroke-width="1.35" stroke-linejoin="round"/>
<path d="M-4 -4 C-5 -6 -3 -7 -1.5 -5.5" fill="none" stroke="#ffffff" stroke-width="1.3" stroke-linecap="round" opacity="0.8"/>
</g>
</g>"##
        ),
        Some(qzyrium_core::SeasonalEffect::Sakura) => format!(
            r##"<g transform="translate(131 35) rotate(14)">
<path d="M0 -3 C-3 -10 -7 -12 -3 -15 C-1 -16 0 -13 0 -12 C0 -13 1 -16 3 -15 C7 -12 3 -10 0 -3 Z" fill="#f9a8d4" stroke="{edge}" stroke-width="1.1"/>
<path d="M2.5 -1 C9 -4 12 -7 14 -3 C15 -1 12 0 11 0 C12 0 15 2 14 4 C11 7 8 3 2.5 -1 Z" fill="#fbcfe8" stroke="{edge}" stroke-width="1.1"/>
<path d="M1.5 2 C6 8 8 12 4 14 C2 15 1 12 0.5 11 C0.5 12 -1 15 -3 14 C-7 11 -3 7 1.5 2 Z" fill="#f9a8d4" stroke="{edge}" stroke-width="1.1"/>
<path d="M-2 1 C-8 4 -12 7 -14 3 C-15 1 -12 0 -11 0 C-12 0 -15 -2 -14 -4 C-11 -7 -8 -3 -2 1 Z" fill="#fbcfe8" stroke="{edge}" stroke-width="1.1"/>
<circle cx="0" cy="0" r="3.2" fill="#fcd34d" stroke="{edge}" stroke-width="1"/>
</g>"##
        ),
        Some(qzyrium_core::SeasonalEffect::Fireflies) => {
            let shades = if pose != MascotPose::Cool {
                r##"<g>
<path d="m43 85 48 8-4 21-34-7zm65 8 49-9-8 24-35 6z" fill="#0b1f1c" opacity="0.88" stroke="#fbbf24" stroke-width="1.8"/>
<path d="m89 95 20-1m-65-8-8-2m121 0 9-4" stroke="#fbbf24" stroke-width="2.4"/>
<path d="m55 92 12 2.5m48-3.5 12-2.5" stroke="#2dd4bf" stroke-width="2.2" opacity="0.75"/>
</g>"##
            } else {
                ""
            };
            format!(
                r##"<g>{shades}
<circle cx="144" cy="22" r="7.5" fill="#fbbf24" opacity="0.22"/>
<circle cx="144" cy="22" r="3.2" fill="#fef08a" stroke="#fbbf24" stroke-width="1"/>
</g>"##
            )
        }
        Some(qzyrium_core::SeasonalEffect::Leaves) => format!(
            r##"<g transform="translate(97 26) rotate(-14)">
<path d="M0 -14 L3.5 -6 L11 -9 L8 -1 L15 2 L8 6 L10 11 L2 9 L0 15 L-2 9 L-10 11 L-8 6 L-15 2 L-8 -1 L-11 -9 L-3.5 -6 Z" fill="#f59e0b" stroke="{edge}" stroke-width="1.35" stroke-linejoin="round"/>
<path d="M0 -8 V9 M0 1 L6 -3 M0 2 L-6 -2" fill="none" stroke="#92400e" stroke-width="1.1" stroke-linecap="round" opacity="0.7"/>
</g>"##
        ),
        Some(qzyrium_core::SeasonalEffect::Spooky) => format!(
            r##"<g>
<path d="M62 39 Q97 31 132 39 Q135 44 127 45 Q97 38 67 45 Q59 44 62 39 Z" fill="#2e1065" stroke="{edge}" stroke-width="1.5" stroke-linejoin="round"/>
<path d="M74 37 L92 6 Q98 1 116 12 Q107 14 108 21 L120 37 Z" fill="#3b0764" stroke="{edge}" stroke-width="1.5" stroke-linejoin="round"/>
<path d="M76 34 Q97 29 118 34 L119 38 Q97 33 75 38 Z" fill="#fb923c" stroke="{edge}" stroke-width="1.1"/>
<rect x="92.5" y="30.5" width="9" height="6.5" rx="1.2" fill="none" stroke="#fbbf24" stroke-width="1.6"/>
</g>"##
        ),
        None => String::new(),
    };

    let crown = if seasonal_effect.is_none()
        && matches!(
            pose,
            MascotPose::Smirk | MascotPose::Cool | MascotPose::Peace
        ) {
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
<text x="8" y="15" font-size="5" font-family="{svg_mono_font}" fill="{cur}" opacity="0.18">0101</text>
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
<text x="103" y="150" transform="rotate(-3 103 150)" text-anchor="middle" font-size="8" font-weight="700" font-family="{svg_label_font}" fill="{cur}">{safe_name}</text>
{seasonal_accessory}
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
    colors: MascotColors,
    pose: MascotPose,
    name: String,
    seasonal_effect: Option<qzyrium_core::SeasonalEffect>,
}

fn cached_mascot_image(p: &QzyriumPalette, pose: MascotPose, mascot_name: &str) -> Arc<Image> {
    static CACHE: OnceLock<Mutex<HashMap<MascotCacheKey, Arc<Image>>>> = OnceLock::new();
    let colors = MascotColors::from_palette(p);
    let seasonal_effect = p.seasonal_effect;
    let key = MascotCacheKey {
        colors,
        pose,
        name: mascot_name.to_string(),
        seasonal_effect,
    };
    let map = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(existing) = guard.get(&key) {
        return existing.clone();
    }
    if guard.len() > 64 {
        guard.clear();
    }
    let svg = build_mascot_svg(colors, pose, mascot_name, seasonal_effect);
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
