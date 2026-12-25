use anyhow::Result;
use qzyrium_core::{is_vpn_actively_routed, VpnMode, VpnStatusKind};
use std::sync::OnceLock;
use tray_icon::Icon;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TrayVisualState {
    Active,
    Inactive,
    Starting,
    Error,
}

impl TrayVisualState {
    pub(super) fn resolve(status: VpnStatusKind, mode: VpnMode) -> Self {
        match status {
            VpnStatusKind::Starting => Self::Starting,
            VpnStatusKind::Error => Self::Error,
            _ if is_vpn_actively_routed(status, mode) => Self::Active,
            _ => Self::Inactive,
        }
    }
}

pub(super) fn cached_status_icon(visual: TrayVisualState) -> Result<Icon> {
    static ACTIVE: OnceLock<Vec<u8>> = OnceLock::new();
    static INACTIVE: OnceLock<Vec<u8>> = OnceLock::new();
    static STARTING: OnceLock<Vec<u8>> = OnceLock::new();
    static ERROR: OnceLock<Vec<u8>> = OnceLock::new();

    let cell = match visual {
        TrayVisualState::Active => &ACTIVE,
        TrayVisualState::Inactive => &INACTIVE,
        TrayVisualState::Starting => &STARTING,
        TrayVisualState::Error => &ERROR,
    };
    let rgba = cell.get_or_init(|| render_status_icon_rgba(visual));
    Ok(Icon::from_rgba(rgba.clone(), 32, 32)?)
}

fn render_status_icon_rgba(visual: TrayVisualState) -> Vec<u8> {
    const ICON_PNG: &[u8] = include_bytes!("../../../../resources/icon.png");
    static BASE_LOGO: OnceLock<Option<Vec<u8>>> = OnceLock::new();

    let size = 64u32;
    let radius = 16.0f32;
    let inset = 8u32;
    let logo_size = size - inset * 2;
    let mut canvas = vec![0u8; (size * size * 4) as usize];

    let bg: [u8; 3] = match visual {
        TrayVisualState::Active => [22, 101, 52],
        TrayVisualState::Inactive => [75, 85, 99],
        TrayVisualState::Starting => [146, 90, 14],
        TrayVisualState::Error => [153, 27, 27],
    };

    for y in 0..size {
        for x in 0..size {
            let dx = (radius - x as f32 - 0.5)
                .max(x as f32 + 0.5 - (size as f32 - radius))
                .max(0.0);
            let dy = (radius - y as f32 - 0.5)
                .max(y as f32 + 0.5 - (size as f32 - radius))
                .max(0.0);
            if dx * dx + dy * dy > radius * radius {
                continue;
            }
            let idx = ((y * size + x) * 4) as usize;
            canvas[idx] = bg[0];
            canvas[idx + 1] = bg[1];
            canvas[idx + 2] = bg[2];
            canvas[idx + 3] = 255;
        }
    }

    let logo_raw = BASE_LOGO.get_or_init(|| {
        image::load_from_memory(ICON_PNG).ok().map(|img| {
            img.resize_exact(logo_size, logo_size, image::imageops::FilterType::Lanczos3)
                .to_rgba8()
                .into_raw()
        })
    });

    if let Some(src) = logo_raw.as_deref() {
        let grayscale = visual == TrayVisualState::Inactive;
        for y in 0..logo_size {
            for x in 0..logo_size {
                let s_idx = ((y * logo_size + x) * 4) as usize;
                let d_idx = (((y + inset) * size + (x + inset)) * 4) as usize;
                let alpha = src[s_idx + 3] as f32 / 255.0;
                if alpha <= 0.0 {
                    continue;
                }
                let gray = (src[s_idx] as f32 * 0.2126
                    + src[s_idx + 1] as f32 * 0.7152
                    + src[s_idx + 2] as f32 * 0.0722)
                    .round();
                for ch in 0..3 {
                    let fg = if grayscale {
                        gray
                    } else {
                        src[s_idx + ch] as f32
                    };
                    let blended = (fg * alpha + canvas[d_idx + ch] as f32 * (1.0 - alpha)).round();
                    canvas[d_idx + ch] = blended.clamp(0.0, 255.0) as u8;
                }
            }
        }
    }

    let rgba_img =
        image::RgbaImage::from_raw(size, size, canvas).expect("Invalid tray icon buffer");
    image::imageops::resize(&rgba_img, 32, 32, image::imageops::FilterType::Lanczos3).into_raw()
}
