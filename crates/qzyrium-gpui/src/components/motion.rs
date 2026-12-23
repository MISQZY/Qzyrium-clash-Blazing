use gpui::{Animation, AnimationExt, AnyElement, Div, ElementId, IntoElement, Styled, px};
#[cfg(target_os = "linux")]
use std::path::PathBuf;
use std::time::Duration;
#[cfg(any(windows, target_os = "linux"))]
use std::time::Instant;

#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
pub(super) fn parse_gtk_animations_disabled(contents: &str) -> bool {
    contents.lines().any(|raw| {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            return false;
        }
        let Some((key, value)) = line.split_once('=') else {
            return false;
        };
        if !key.trim().eq_ignore_ascii_case("gtk-enable-animations") {
            return false;
        }
        let v = value.trim();
        v == "0" || v.eq_ignore_ascii_case("false")
    })
}

#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
pub(super) fn parse_kde_animations_disabled(contents: &str) -> bool {
    contents.lines().any(|raw| {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            return false;
        }
        let Some((key, value)) = line.split_once('=') else {
            return false;
        };
        if !key.trim().eq_ignore_ascii_case("AnimationDurationFactor") {
            return false;
        }
        value
            .trim()
            .parse::<f32>()
            .ok()
            .is_some_and(|factor| factor.is_finite() && factor <= 0.0)
    })
}

#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
pub(super) fn parse_linux_platform_profile_low_power(contents: &str) -> bool {
    contents.trim().eq_ignore_ascii_case("low-power")
}

#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
pub(super) fn is_linux_battery_low_discharging(status: &str, capacity: &str) -> bool {
    status.trim().eq_ignore_ascii_case("discharging")
        && capacity.trim().parse::<u32>().ok().is_some_and(|c| c <= 20)
}

pub fn reduced_motion() -> bool {
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{
            SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
        };
        static REDUCED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *REDUCED.get_or_init(|| {
            let mut enabled = 1i32;
            // SPI_GETCLIENTAREAANIMATION writes one Win32 BOOL.
            unsafe {
                SystemParametersInfoW(
                    SPI_GETCLIENTAREAANIMATION,
                    0,
                    Some(std::ptr::addr_of_mut!(enabled).cast()),
                    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
                )
            }
            .is_ok()
                && enabled == 0
        })
    }
    #[cfg(target_os = "linux")]
    {
        static REDUCED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *REDUCED.get_or_init(|| {
            if let Ok(val) = std::env::var("GTK_ENABLE_ANIMATIONS") {
                let v = val.trim();
                if v == "0" || v.eq_ignore_ascii_case("false") {
                    return true;
                }
            }
            let config_root = std::env::var_os("XDG_CONFIG_HOME")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .or_else(|| {
                    std::env::var_os("HOME")
                        .filter(|v| !v.is_empty())
                        .map(|h| PathBuf::from(h).join(".config"))
                });
            let Some(root) = config_root else {
                return false;
            };
            for rel in ["gtk-4.0/settings.ini", "gtk-3.0/settings.ini"] {
                if let Ok(text) = std::fs::read_to_string(root.join(rel)) {
                    if parse_gtk_animations_disabled(&text) {
                        return true;
                    }
                }
            }
            if let Ok(text) = std::fs::read_to_string(root.join("kdeglobals")) {
                if parse_kde_animations_disabled(&text) {
                    return true;
                }
            }
            false
        })
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    false
}

/// Returns `true` when OS battery/energy saver mode is active (cached for 10s).
pub fn power_saver_active() -> bool {
    #[cfg(windows)]
    {
        use std::sync::{Mutex, OnceLock};
        use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

        static CACHE: OnceLock<Mutex<(Instant, bool)>> = OnceLock::new();
        const TTL: Duration = Duration::from_secs(10);

        let now = Instant::now();
        let cache = CACHE.get_or_init(|| {
            let mut status = SYSTEM_POWER_STATUS::default();
            let saver = unsafe { GetSystemPowerStatus(&mut status) }.is_ok()
                && status.SystemStatusFlag != 0;
            Mutex::new((now, saver))
        });
        let Ok(mut guard) = cache.lock() else {
            return false;
        };
        if now.duration_since(guard.0) >= TTL {
            let mut status = SYSTEM_POWER_STATUS::default();
            let saver = unsafe { GetSystemPowerStatus(&mut status) }.is_ok()
                && status.SystemStatusFlag != 0;
            *guard = (now, saver);
        }
        guard.1
    }
    #[cfg(target_os = "linux")]
    {
        use std::sync::{Mutex, OnceLock};

        fn probe_linux_power_saver() -> bool {
            if let Ok(profile) = std::fs::read_to_string("/sys/firmware/acpi/platform_profile") {
                if parse_linux_platform_profile_low_power(&profile) {
                    return true;
                }
            }
            let Ok(entries) = std::fs::read_dir("/sys/class/power_supply") else {
                return false;
            };
            for entry in entries.flatten() {
                let name = entry.file_name();
                if !name.to_string_lossy().starts_with("BAT") {
                    continue;
                }
                let path = entry.path();
                let Ok(status) = std::fs::read_to_string(path.join("status")) else {
                    continue;
                };
                let Ok(capacity) = std::fs::read_to_string(path.join("capacity")) else {
                    continue;
                };
                if is_linux_battery_low_discharging(&status, &capacity) {
                    return true;
                }
            }
            false
        }

        static CACHE: OnceLock<Mutex<(Instant, bool)>> = OnceLock::new();
        const TTL: Duration = Duration::from_secs(10);

        let now = Instant::now();
        let cache = CACHE.get_or_init(|| Mutex::new((now, probe_linux_power_saver())));
        let Ok(mut guard) = cache.lock() else {
            return false;
        };
        if now.duration_since(guard.0) >= TTL {
            *guard = (now, probe_linux_power_saver());
        }
        guard.1
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    false
}

pub fn cubic_bezier(t: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    if t <= 0. || t >= 1. {
        return t.clamp(0., 1.);
    }
    let curve = |u: f32, a: f32, b: f32| {
        let v = 1. - u;
        u * (3. * v * (v * a + u * b) + u * u)
    };
    // CSS time is the x coordinate, so invert it before evaluating y.
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..16 {
        let mid = (lo + hi) * 0.5;
        if curve(mid, x1, x2) < t {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    curve((lo + hi) * 0.5, y1, y2)
}

pub fn ease_ui(t: f32) -> f32 {
    cubic_bezier(t, 0.22, 1., 0.36, 1.)
}

/// One-shot fade + subtle vertical slide entrance respecting `reduced_motion()`.
/// Positive `offset_y` slides up from below; negative `offset_y` reveals downward.
pub fn animate_enter(
    id: impl Into<ElementId>,
    offset_y: f32,
    ms: u64,
    el: Div,
) -> AnyElement {
    if reduced_motion() {
        return el.into_any_element();
    }
    el.relative()
        .with_animation(
            id,
            Animation::new(Duration::from_millis(ms)).with_easing(ease_ui),
            move |el, t| el.top(px(offset_y * (1.0 - t))).opacity(0.88 + 0.12 * t),
        )
        .into_any_element()
}

/// Standard CSS `ease-out` curve (`cubic-bezier(0, 0, 0.58, 1)`).
pub fn ease_out(t: f32) -> f32 {
    cubic_bezier(t, 0.0, 0.0, 0.58, 1.0)
}

/// Standard CSS `ease-in-out` curve (`cubic-bezier(0.42, 0, 0.58, 1)`).
pub fn ease_in_out(t: f32) -> f32 {
    cubic_bezier(t, 0.42, 0.0, 0.58, 1.0)
}

/// Smooth breathing opacity pulse (`0.25..=0.95`) repeating every `period_secs`.
pub fn pulse_alpha(elapsed_secs: f32, period_secs: f32) -> f32 {
    if period_secs <= 0.0 {
        return 1.0;
    }
    let half = period_secs * 0.5;
    let phase = 1.0 - (elapsed_secs.rem_euclid(period_secs) / half - 1.0).abs();
    0.25 + 0.70 * ease_in_out(phase)
}


