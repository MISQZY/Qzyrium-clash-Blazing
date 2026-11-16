use std::path::PathBuf;
use tauri::{AppHandle, Manager};

pub fn core_binary_name() -> &'static str {
    if cfg!(windows) {
        "mihomo.exe"
    } else {
        "mihomo"
    }
}

pub fn resolve_installed_core(
    data_dir: &std::path::Path,
    channel: &str,
    bundled: &std::path::Path,
) -> PathBuf {
    let channel = crate::core::updater::CoreChannel::from_str_opt(Some(channel));
    let installed = data_dir
        .join("cores")
        .join(channel.as_str())
        .join(core_binary_name());
    if installed.is_file() {
        installed
    } else {
        bundled.to_path_buf()
    }
}

pub fn resolve_bundled_core_path(app: &AppHandle, data_dir: &std::path::Path) -> PathBuf {
    // 1. Data dir override
    let p = data_dir
        .join("resources")
        .join("sidecar")
        .join(core_binary_name());
    if p.exists() {
        return p;
    }

    // 2. Resource dir from Tauri
    if let Ok(res_dir) = app.path().resource_dir() {
        let p = res_dir
            .join("resources")
            .join("sidecar")
            .join(core_binary_name());
        if p.exists() {
            return p;
        }
    }

    // 3. Beside current executable
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            let p = parent
                .join("resources")
                .join("sidecar")
                .join(core_binary_name());
            if p.exists() {
                return p;
            }
            let p_up = parent
                .join("_up_")
                .join("resources")
                .join("sidecar")
                .join(core_binary_name());
            if p_up.exists() {
                return p_up;
            }
        }
    }

    // 4. Working directory
    let cwd_p = PathBuf::from("resources")
        .join("sidecar")
        .join(core_binary_name());
    if cwd_p.exists() {
        return cwd_p;
    }

    let parent_cwd_p = PathBuf::from("..")
        .join("resources")
        .join("sidecar")
        .join(core_binary_name());
    if parent_cwd_p.exists() {
        return parent_cwd_p;
    }

    data_dir
        .join("resources")
        .join("sidecar")
        .join(core_binary_name())
}

pub fn resolve_mihomo_path(app: &AppHandle, data_dir: &std::path::Path) -> PathBuf {
    let settings_file = data_dir.join("settings.json");
    let channel = if settings_file.exists() {
        std::fs::read_to_string(&settings_file)
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .and_then(|v| {
                v.pointer("/kernel/channel")
                    .and_then(|c| c.as_str().map(String::from))
            })
    } else {
        None
    };
    crate::core::updater::resolve_core_binary_path(app, data_dir, channel.as_deref())
}

pub fn resolve_files_dir(app: &AppHandle, data_dir: &std::path::Path) -> Option<PathBuf> {
    let candidates = [
        data_dir.join("resources").join("files"),
        app.path()
            .resource_dir()
            .map(|r| r.join("resources").join("files"))
            .unwrap_or_default(),
        app.path()
            .resource_dir()
            .map(|r| r.join("_up_").join("resources").join("files"))
            .unwrap_or_default(),
        std::env::current_exe()
            .ok()
            .and_then(|e| e.parent().map(|p| p.join("resources").join("files")))
            .unwrap_or_default(),
        std::env::current_exe()
            .ok()
            .and_then(|e| {
                e.parent()
                    .map(|p| p.join("_up_").join("resources").join("files"))
            })
            .unwrap_or_default(),
        PathBuf::from("resources").join("files"),
        PathBuf::from("..").join("resources").join("files"),
    ];

    for candidate in candidates {
        if candidate.exists() && candidate.is_dir() {
            return Some(candidate);
        }
    }
    None
}

pub fn install_geo_resources(app: &AppHandle, data_dir: &std::path::Path) {
    if let Some(files_dir) = resolve_files_dir(app, data_dir) {
        for file in &["country.mmdb", "geosite.dat", "geoip.dat"] {
            let src = files_dir.join(file);
            let dst = data_dir.join(file);
            if src.exists() {
                let should_copy = if !dst.exists() {
                    true
                } else if let (Ok(src_meta), Ok(dst_meta)) = (src.metadata(), dst.metadata()) {
                    src_meta.len() != dst_meta.len()
                } else {
                    false
                };

                if should_copy {
                    if let Err(e) = std::fs::copy(&src, &dst) {
                        tracing::warn!("Failed to copy geo database {:?}: {}", file, e);
                    } else {
                        tracing::info!("Synchronized geo database {:?} to {:?}", file, dst);
                    }
                }
            }
        }
    }
}

pub async fn install_geo_resources_async(app: &AppHandle, data_dir: &std::path::Path) {
    let app = app.clone();
    let data_dir = data_dir.to_path_buf();
    let _ = tokio::task::spawn_blocking(move || {
        install_geo_resources(&app, &data_dir);
    }).await;
}
