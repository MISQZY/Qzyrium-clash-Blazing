use qzyrium_desktop::{is_elevated, resolve_resource_file};
use std::path::{Path, PathBuf};

pub(crate) fn get_app_data_dir() -> PathBuf {
    // Ignore user-controlled QZYRIUM_USER_DATA when running elevated to prevent LPE redirection
    if !is_elevated() {
        if let Some(override_dir) = std::env::var_os("QZYRIUM_USER_DATA")
            .map(PathBuf::from)
            .filter(|p| !p.as_os_str().is_empty())
        {
            return override_dir;
        }
    }
    #[cfg(target_os = "macos")]
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        return home
            .join("Library")
            .join("Application Support")
            .join("qzyrium-clash-blazing");
    }
    #[cfg(target_os = "linux")]
    if let Some(base) = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
    {
        return base.join("qzyrium-clash-blazing");
    }
    #[cfg(windows)]
    if let Ok(roaming) = std::env::var("APPDATA") {
        return PathBuf::from(roaming).join(qzyrium_desktop::PRODUCT_NAME);
    }
    std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("artifacts")
        .join("data")
}

pub(crate) fn core_binary_name() -> &'static str {
    if cfg!(windows) {
        "mihomo.exe"
    } else {
        "mihomo"
    }
}

pub(crate) fn channel_dir(data_dir: &Path, channel: &str) -> PathBuf {
    let ch = match channel.trim().to_ascii_lowercase().as_str() {
        "alpha" => "alpha",
        "prizrak" => "prizrak",
        "custom" => "custom",
        "local" => "local",
        _ => "release",
    };
    data_dir.join("cores").join(ch)
}

pub(crate) fn channel_binary_path(data_dir: &Path, channel: &str) -> PathBuf {
    channel_dir(data_dir, channel).join(core_binary_name())
}

pub(crate) fn locate_sidecar_for_channel(data_dir: &Path, channel: &str) -> PathBuf {
    let bin = core_binary_name();
    let ch_core = channel_binary_path(data_dir, channel);
    if ch_core.exists() {
        return ch_core;
    }
    // Only fall back to legacy `cores/mihomo` and bundled sidecar for the default stable channel.
    // Non-stable channels (`alpha`, `prizrak`, `custom`, `local`) must report "not installed"
    // consistently at both startup and runtime instead of silently booting bundled stable Mihomo.
    let is_default_stable = matches!(
        channel.trim().to_ascii_lowercase().as_str(),
        "stable" | "release" | ""
    );
    if !is_default_stable {
        return ch_core;
    }
    let user_core = data_dir.join("cores").join(bin);
    if user_core.exists() {
        return user_core;
    }
    if let Some(bundled) = resolve_resource_file(&format!("sidecar/{}", bin)) {
        return bundled;
    }
    ch_core
}

#[cfg(windows)]
pub(crate) fn locate_service_exe() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let direct = dir.join("qzyrium-service.exe");
            if direct.is_file() {
                return Some(direct);
            }
            let sidecar = dir
                .join("resources")
                .join("sidecar")
                .join("qzyrium-service.exe");
            if sidecar.is_file() {
                return Some(sidecar);
            }
        }
    }
    if let Some(res) = resolve_resource_file("sidecar/qzyrium-service.exe") {
        return Some(res);
    }
    None
}
