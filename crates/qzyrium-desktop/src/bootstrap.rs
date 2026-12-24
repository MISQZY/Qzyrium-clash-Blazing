#[cfg(any(windows, target_os = "linux"))]
use crate::paths::get_app_data_dir;
#[cfg(unix)]
use crate::hooks::DesktopBridgeHooks;
#[cfg(unix)]
use qzyrium_desktop::FileLogger;
use qzyrium_desktop::TrayController;
use std::path::Path;
#[cfg(unix)]
use std::sync::Arc;
use std::time::Duration;
#[cfg(target_os = "linux")]
use tracing::info;
use tracing::warn;

/// Handle early CLI modes that exit before initializing logging, UI, or single-instance locks.
/// Returns `true` if a mode was handled and `main()` should return immediately.
pub(crate) fn handle_early_cli_modes() -> bool {
    #[cfg(windows)]
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--proxy-watchdog")) {
        let pid = std::env::args_os()
            .nth(2)
            .and_then(|s| s.to_str().and_then(|s| s.parse::<u32>().ok()))
            .unwrap_or(0);
        let data_dir = std::env::args_os()
            .nth(3)
            .map(std::path::PathBuf::from)
            .unwrap_or_else(get_app_data_dir);
        if pid != 0 {
            crate::win_sys::run_proxy_watchdog(pid, data_dir);
        }
        return true;
    }

    // Packaging smoke test. Never touch the live profile, proxy or single-instance lock.
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--check-bundle")) {
        let exe = std::env::current_exe().expect("executable path");
        let exe_dir = exe.parent().unwrap();
        let required: Vec<String> =
            std::iter::once(qzyrium_core::process::SIDECAR_REL_PATH.to_string())
                .chain(
                    qzyrium_core::geo::GEO_FILES
                        .iter()
                        .map(|f| format!("resources/files/{f}")),
                )
                .chain(cfg!(windows).then(|| "qzyrium-service.exe".to_string()))
                .collect();
        for file in required {
            if !exe_dir
                .join(&file)
                .metadata()
                .is_ok_and(|m| m.is_file() && m.len() > 0)
            {
                eprintln!("Missing resource: {file}");
                std::process::exit(1);
            }
        }
        return true;
    }

    #[cfg(windows)]
    if let Some(upd) =
        qzyrium_desktop::portable_update::parse_apply_portable_update_args(std::env::args_os())
    {
        if let Err(e) =
            qzyrium_desktop::portable_update::run_portable_update(upd, &get_app_data_dir())
        {
            eprintln!("Portable self-update failed: {e:?}");
            std::process::exit(1);
        }
        return true;
    }

    #[cfg(target_os = "linux")]
    if let Some(upd) =
        qzyrium_desktop::portable_update::parse_apply_appimage_update_args(std::env::args_os())
    {
        if let Err(e) =
            qzyrium_desktop::portable_update::run_appimage_update(upd, &get_app_data_dir())
        {
            eprintln!("AppImage self-update failed: {e:?}");
            std::process::exit(1);
        }
        return true;
    }

    false
}

pub(crate) fn is_interactive_relaunch(mut args: impl Iterator<Item = String>) -> bool {
    args.any(|arg| matches!(arg.as_str(), "--elevated-restart" | "--update-relaunch"))
}

pub(crate) fn start_hidden(
    has_tray: bool,
    deep_link: bool,
    mut args: impl Iterator<Item = String>,
) -> bool {
    has_tray && !deep_link && args.any(|arg| matches!(arg.as_str(), "--silent" | "-s"))
}

#[cfg(unix)]
pub(crate) fn spawn_unix_signal_handler(
    tokio_handle: &tokio::runtime::Handle,
    hooks: Arc<DesktopBridgeHooks>,
    file_logger: Arc<FileLogger>,
) {
    tokio_handle.spawn(async move {
        use tokio::signal::unix::{signal, SignalKind};
        let mut sigterm = signal(SignalKind::terminate()).ok();
        let mut sigint = signal(SignalKind::interrupt()).ok();
        tokio::select! {
            _ = async {
                if let Some(ref mut s) = sigterm {
                    let _ = s.recv().await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {}
            _ = async {
                if let Some(ref mut s) = sigint {
                    let _ = s.recv().await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {}
        }
        match tokio::time::timeout(
            Duration::from_secs(5),
            hooks.shutdown_and_restore_proxy(),
        )
        .await
        {
            Ok(Ok(())) => {}
            Ok(Err(e)) => warn!("Cleanup on Unix signal reported error: {e}"),
            Err(_) => warn!("Cleanup on Unix signal timed out after 5s"),
        }
        file_logger.flush();
        qzyrium_desktop::elevation::stop_single_instance_ipc_server();
        std::process::exit(0);
    });
}

pub(crate) fn spawn_update_artifact_cleanup(
    tokio_handle: &tokio::runtime::Handle,
    data_dir: &Path,
) {
    let cleanup_dir = data_dir.to_path_buf();
    let startup_time = std::time::SystemTime::now();
    let mut skip_paths = Vec::new();
    let current_exe = std::env::current_exe().ok();
    if let Some(ref cur) = current_exe {
        skip_paths.push(cur.clone());
    }
    let raw_args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    let portable_exe = raw_args
        .iter()
        .position(|a| a == "--portable-exe")
        .and_then(|pos| raw_args.get(pos + 1))
        .map(std::path::PathBuf::from);
    if let Some(ref p) = portable_exe {
        skip_paths.push(p.clone());
    }
    #[cfg(target_os = "linux")]
    let appimage_path = std::env::var_os("APPIMAGE")
        .map(std::path::PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty());
    #[cfg(target_os = "linux")]
    if let Some(ref p) = appimage_path {
        skip_paths.push(p.clone());
    }
    tokio_handle.spawn(async move {
        tokio::time::sleep(Duration::from_secs(4)).await;
        let _ = tokio::task::spawn_blocking(move || {
            qzyrium_desktop::portable_update::cleanup_stale_update_installers(
                &cleanup_dir,
                &skip_paths,
                startup_time,
            );
            if let Some(ref p) = portable_exe {
                qzyrium_desktop::portable_update::cleanup_portable_update_artifacts(p);
            }
            #[cfg(windows)]
            if let Some(ref cur) = current_exe {
                if portable_exe.as_ref() != Some(cur) {
                    qzyrium_desktop::portable_update::cleanup_portable_update_artifacts(cur);
                }
            }
            #[cfg(not(windows))]
            let _ = current_exe;
            #[cfg(target_os = "linux")]
            if let Some(ref p) = appimage_path {
                qzyrium_desktop::portable_update::cleanup_portable_update_artifacts(p);
            }
        })
        .await;
    });
}

#[cfg(target_os = "linux")]
fn probe_dbus_name_has_owner(cmd: &str, args: &[&str], timeout: Duration) -> Option<bool> {
    use std::io::Read;
    use std::process::{Command, Stdio};

    let mut child = Command::new(cmd)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = std::time::Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return Some(false);
                }
                let mut stdout = String::new();
                if let Some(mut pipe) = child.stdout.take() {
                    let _ = pipe.read_to_string(&mut stdout);
                }
                let has_owner = stdout
                    .split(|c: char| !c.is_ascii_alphanumeric())
                    .any(|tok| tok == "true");
                return Some(has_owner);
            }
            Ok(None) => {
                if std::time::Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Some(false);
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return Some(false);
            }
        }
    }
}

/// Probe the Linux session D-Bus for an active `org.kde.StatusNotifierWatcher` before
/// enabling close-to-tray, so desktops without AppIndicator support (e.g. stock GNOME)
/// never trap the user in an unreachable headless windowless state.
#[cfg(target_os = "linux")]
fn linux_sni_watcher_available() -> bool {
    let has_session_bus = std::env::var_os("DBUS_SESSION_BUS_ADDRESS")
        .is_some_and(|v| !v.is_empty())
        || std::env::var_os("XDG_RUNTIME_DIR")
            .map(|d| std::path::PathBuf::from(d).join("bus"))
            .is_some_and(|p| p.exists());
    if !has_session_bus {
        return false;
    }

    let timeout = Duration::from_millis(800);
    if let Some(has_owner) = probe_dbus_name_has_owner(
        "dbus-send",
        &[
            "--session",
            "--print-reply=literal",
            "--reply-timeout=800",
            "--dest=org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus.NameHasOwner",
            "string:org.kde.StatusNotifierWatcher",
        ],
        timeout,
    ) {
        return has_owner;
    }
    if let Some(has_owner) = probe_dbus_name_has_owner(
        "gdbus",
        &[
            "call",
            "--session",
            "--timeout",
            "1",
            "--dest",
            "org.freedesktop.DBus",
            "--object-path",
            "/org/freedesktop/DBus",
            "--method",
            "org.freedesktop.DBus.NameHasOwner",
            "org.kde.StatusNotifierWatcher",
        ],
        timeout,
    ) {
        return has_owner;
    }
    if let Some(has_owner) = probe_dbus_name_has_owner(
        "busctl",
        &[
            "--user",
            "--timeout=1",
            "call",
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "NameHasOwner",
            "s",
            "org.kde.StatusNotifierWatcher",
        ],
        timeout,
    ) {
        return has_owner;
    }
    false
}

/// Windows (Win32) and Linux (pure-Rust ksni StatusNotifierItem over D-Bus) can initialize
/// before `app.run`. macOS AppKit `NSStatusItem` must be created on the main thread inside
/// `app.run` after `NSApplication` is initialized.
pub(crate) fn init_pre_run_tray(locale: &str) -> Option<TrayController> {
    if cfg!(target_os = "macos") {
        return None;
    }
    #[cfg(target_os = "linux")]
    let can_init_tray = if linux_sni_watcher_available() {
        true
    } else {
        info!("Linux StatusNotifierWatcher unavailable on D-Bus; disabling close-to-tray");
        false
    };
    #[cfg(not(target_os = "linux"))]
    let can_init_tray = true;

    if can_init_tray {
        match TrayController::new(locale) {
            Ok(t) => Some(t),
            Err(e) => {
                warn!("System tray unavailable: {e}");
                None
            }
        }
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::start_hidden;

    #[test]
    fn silent_requires_tray_and_never_hides_import() {
        for flag in ["--silent", "-s"] {
            let args = || std::iter::once(flag.to_owned());
            assert!(start_hidden(true, false, args()));
            assert!(!start_hidden(false, false, args()));
            assert!(!start_hidden(true, true, args()));
        }
        assert!(!start_hidden(true, false, std::iter::empty()));
    }
}
