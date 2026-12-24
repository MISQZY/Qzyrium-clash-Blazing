//! App self-updates, preloading, silent portable/AppImage launch, and What's New releases.

use super::spawn_progress_listener;
use crate::i18n::ActiveI18n;
use crate::state::{AppState, ToastKind};
use anyhow::Result;
use gpui::Context;
use qzyrium_core::updater::{
    AppReleaseTarget, check_app_update_with_proxy, download_app_installer_with_progress,
    fetch_whats_new_releases,
};
use std::path::PathBuf;
use std::sync::Arc;

#[cfg(windows)]
fn is_inside_temp_dir(path: &std::path::Path) -> bool {
    if let (Ok(canon_path), Ok(canon_temp)) = (
        std::fs::canonicalize(path),
        std::fs::canonicalize(std::env::temp_dir()),
    ) {
        return canon_path.starts_with(&canon_temp);
    }
    path.to_string_lossy()
        .to_ascii_lowercase()
        .contains("\\temp\\")
}

#[cfg(any(windows, target_os = "linux"))]
fn is_dir_writable(dir: &std::path::Path) -> bool {
    let probe = dir.join(format!(".qzyrium-write-probe-{}.tmp", std::process::id()));
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

#[cfg(any(windows, target_os = "linux"))]
fn paths_refer_to_same_file(a: &std::path::Path, b: &std::path::Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => a
            .to_string_lossy()
            .eq_ignore_ascii_case(&b.to_string_lossy()),
    }
}

#[cfg(target_os = "linux")]
fn resolve_linux_appimage_target() -> Option<PathBuf> {
    let candidate = std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())?;
    let path_str = candidate.to_string_lossy().to_ascii_lowercase();
    if !path_str.ends_with(".appimage") || !candidate.is_file() {
        return None;
    }
    let parent = candidate.parent()?;
    if !is_dir_writable(parent) {
        return None;
    }
    Some(candidate)
}

#[cfg(target_os = "linux")]
fn is_linux_self_replacing_appimage(path: &std::path::Path) -> bool {
    let name_lower = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !name_lower.ends_with(".appimage") {
        return false;
    }
    resolve_linux_appimage_target().is_some_and(|target| !paths_refer_to_same_file(&target, path))
}

#[cfg(windows)]
fn resolve_portable_target_exe() -> Option<PathBuf> {
    let raw_args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    let candidate = raw_args
        .iter()
        .position(|a| a == "--portable-exe")
        .and_then(|idx| raw_args.get(idx + 1))
        .map(PathBuf::from)
        .or_else(|| {
            if raw_args.iter().any(|a| a == "--portable") {
                std::env::current_exe().ok()
            } else {
                None
            }
        })?;
    let path_str = candidate.to_string_lossy().to_ascii_lowercase();
    if !path_str.ends_with(".exe") || !candidate.is_file() || is_inside_temp_dir(&candidate) {
        return None;
    }
    let parent = candidate.parent()?;
    if !is_dir_writable(parent) {
        return None;
    }
    Some(candidate)
}

#[cfg(windows)]
fn is_windows_self_replacing_installer(path: &std::path::Path) -> bool {
    let name_lower = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !name_lower.ends_with(".exe") {
        return false;
    }
    if name_lower.contains("setup") {
        return true;
    }
    resolve_portable_target_exe().is_some_and(|target| !paths_refer_to_same_file(&target, path))
}

/// Spawn the downloaded platform installer off the UI thread.
/// Returns `Ok(true)` when the current app should exit cleanly so the installer can
/// overwrite the running binary silently (Windows NSIS setup or portable self-update).
async fn launch_downloaded_installer(
    path: PathBuf,
    relaunch_silent: bool,
    expected_sha256: Option<String>,
) -> Result<bool> {
    tokio::task::spawn_blocking(move || -> Result<bool> {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let name_lower = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let is_setup = name_lower.ends_with(".exe") && name_lower.contains("setup");
            if is_setup {
                let mut cmd = std::process::Command::new(&path);
                // Native `/S` activates silent mode before `.onInit` (zero wizard flash),
                // while `/UPDATE` tells the installer to relaunch Qzyrium after copying files.
                cmd.arg("/S").arg("/UPDATE");
                if relaunch_silent {
                    cmd.arg("/SILENTLAUNCH");
                }
                if let Ok(exe) = std::env::current_exe() {
                    if let Some(dir) = exe.parent() {
                        let dir_str = dir.to_string_lossy();
                        let is_temp_dir = is_inside_temp_dir(dir);
                        if !dir_str.is_empty()
                            && !is_temp_dir
                            && !dir_str.contains('"')
                            && !dir_str.contains('\r')
                            && !dir_str.contains('\n')
                        {
                            // NSIS requires /D= to be the final unquoted parameter.
                            cmd.raw_arg(format!("/D={dir_str}"));
                        }
                    }
                }
                cmd.spawn()?;
                return Ok(true);
            }
            if name_lower.ends_with(".exe") {
                if let Some(target_exe) = resolve_portable_target_exe() {
                    if !paths_refer_to_same_file(&target_exe, &path) {
                        let mut cmd = std::process::Command::new(&path);
                        cmd.arg("--apply-portable-update")
                            .arg(&target_exe)
                            .arg(std::process::id().to_string());
                        if let Some(ref sha) = expected_sha256 {
                            cmd.arg("--expected-sha256").arg(sha);
                        }
                        if relaunch_silent {
                            cmd.arg("--silent");
                        }
                        cmd.spawn()?;
                        return Ok(true);
                    }
                }
                // Legacy portable build without `--portable-exe`: reveal downloaded exe in Explorer.
                let mut select_arg = std::ffi::OsString::from("/select,");
                select_arg.push(&path);
                let explorer = qzyrium_core::process::system32_binary("explorer.exe")
                    .parent()
                    .and_then(|p| p.parent())
                    .map(|win_dir| win_dir.join("explorer.exe"))
                    .filter(|p| p.is_file())
                    .unwrap_or_else(|| PathBuf::from("explorer.exe"));
                if std::process::Command::new(explorer)
                    .arg(select_arg)
                    .spawn()
                    .is_ok()
                {
                    return Ok(false);
                }
            }
            open::that(&path)?;
            Ok(false)
        }
        #[cfg(target_os = "linux")]
        {
            let name_lower = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if name_lower.ends_with(".appimage") {
                if let Some(target_appimage) = resolve_linux_appimage_target() {
                    if !paths_refer_to_same_file(&target_appimage, &path) {
                        use std::os::unix::fs::PermissionsExt;
                        let _ = std::fs::set_permissions(
                            &path,
                            std::fs::Permissions::from_mode(0o755),
                        );
                        let mut cmd = std::process::Command::new(&path);
                        cmd.arg("--apply-appimage-update")
                            .arg(&target_appimage)
                            .arg(std::process::id().to_string());
                        if let Some(ref sha) = expected_sha256 {
                            cmd.arg("--expected-sha256").arg(sha);
                        }
                        if relaunch_silent {
                            cmd.arg("--silent");
                        }
                        cmd.spawn()?;
                        return Ok(true);
                    }
                }
            }
            open::that(&path)?;
            Ok(false)
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            let _ = relaunch_silent;
            open::that(&path)?;
            Ok(false)
        }
    })
    .await
    .map_err(|e| anyhow::anyhow!("Installer launch task panicked: {e}"))?
}

fn spawn_app_update_progress(cx: &mut Context<AppState>) -> Arc<dyn Fn(u8) + Send + Sync> {
    spawn_progress_listener(cx, |s, pct, cx| {
        if s.app_downloading_update {
            s.app_update_progress = Some(pct);
            cx.notify();
        }
    })
}

impl AppState {
    pub(in crate::state) fn ensure_periodic_app_update_check(&mut self, cx: &mut Context<Self>) {
        if self.app_update_periodic_started {
            return;
        }
        self.app_update_periodic_started = true;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(6 * 60 * 60))
                .await;
            let keep_going = this
                .update(cx, |s, cx| {
                    if s.settings["general"]["autoCheckUpdates"]
                        .as_bool()
                        .unwrap_or(true)
                        && !s.app_checking_update
                    {
                        s.check_for_app_updates(false, cx);
                    }
                })
                .is_ok();
            if !keep_going {
                break;
            }
        })
        .detach();
    }

    fn clear_ready_app_update(&mut self) {
        self.app_update_ready_path = None;
        self.app_update_ready_version = None;
        self.app_update_ready_exists = false;
    }

    pub fn has_ready_app_update(&self) -> bool {
        self.app_update_ready_exists
            && self.app_update_ready_version.is_some()
            && self.app_update_ready_version == self.app_update_version
            && self.app_update_ready_path.is_some()
    }

    pub fn preload_app_update_in_background(&mut self, cx: &mut Context<Self>) {
        if self.app_downloading_update || self.has_ready_app_update() {
            return;
        }
        let (Some(target_version), Some(installer_url), Some(expected_sha)) = (
            self.app_update_version.clone(),
            self.app_update_installer_url.clone(),
            self.app_update_installer_sha256.clone(),
        ) else {
            return;
        };
        let fallback_proxy = self.local_proxy_url();
        let dest_dir = self.services.data_dir.join("updates");
        self.app_downloading_update = true;
        self.app_update_progress = Some(0);
        cx.notify();

        let progress_cb = spawn_app_update_progress(cx);
        self.spawn_tokio(
            cx,
            move |_| async move {
                let path = download_app_installer_with_progress(
                    AppReleaseTarget::Desktop,
                    &installer_url,
                    Some(expected_sha.as_str()),
                    &dest_dir,
                    fallback_proxy.as_deref(),
                    Some(progress_cb),
                )
                .await?;
                let exists = tokio::fs::metadata(&path)
                    .await
                    .is_ok_and(|m| m.is_file());
                Ok((path, exists))
            },
            move |res, s, cx| {
                s.app_downloading_update = false;
                s.app_update_progress = None;
                match res {
                    Ok((path, exists)) => {
                        if exists
                            && s.app_update_version.as_deref() == Some(target_version.as_str())
                        {
                            s.app_update_ready_path = Some(path);
                            s.app_update_ready_version = Some(target_version.clone());
                            s.app_update_ready_exists = true;
                            let msg = cx.t_args(
                                "networksettings",
                                "updateReadyToRestart",
                                &[("version", &target_version)],
                            );
                            s.push_toast(msg, ToastKind::Info, cx);
                        }
                    }
                    Err(e) => {
                        tracing::warn!("Background app update pre-download failed: {e}");
                    }
                }
                // If a newer version was discovered while this download was in flight, start it once.
                let superseded = s
                    .app_update_version
                    .as_deref()
                    .is_some_and(|v| v != target_version.as_str());
                let auto_dl = s.settings["general"]["autoDownloadUpdates"]
                    .as_bool()
                    .unwrap_or(true);
                if superseded && auto_dl && !s.has_ready_app_update() {
                    s.preload_app_update_in_background(cx);
                }
                cx.notify();
            },
        );
    }

    pub fn download_and_launch_app_update(&mut self, cx: &mut Context<Self>) {
        if self.app_downloading_update {
            return;
        }
        let preloaded_path = if self.has_ready_app_update() {
            self.app_update_ready_path.clone()
        } else {
            None
        };
        let initial_installer_url = self.app_update_installer_url.clone();
        let initial_expected_sha = self.app_update_installer_sha256.clone();
        let fallback_proxy = self.local_proxy_url();
        let relaunch_silent = self.view_suspended;
        self.app_downloading_update = true;
        self.app_update_progress = if preloaded_path.is_some() {
            Some(100)
        } else {
            Some(0)
        };
        cx.notify();
        let dest_dir = self.services.data_dir.join("updates");
        let no_installer_tpl = cx.t("networksettings", "noInstallerForPlatform");

        // Live progress listener for sidebar & settings update buttons
        let progress_cb = spawn_app_update_progress(cx);

        self.spawn_tokio(
            cx,
            move |services| async move {
                // Re-verify preloaded installer SHA-256 before launch to prevent TOCTOU tampering;
                // fall back to fresh download if missing or hash-mismatched.
                let verified_preloaded = match (preloaded_path, initial_expected_sha.as_deref()) {
                    (Some(p), Some(expected)) => {
                        let p_check = p.clone();
                        let expected_owned = expected.to_string();
                        let ok = tokio::task::spawn_blocking(move || {
                            p_check.is_file()
                                && qzyrium_core::atomic::sha256_file(&p_check)
                                    .is_ok_and(|actual| actual.eq_ignore_ascii_case(&expected_owned))
                        })
                        .await
                        .unwrap_or(false);
                        if ok { Some(p) } else { None }
                    }
                    _ => None,
                };

                let (path, active_expected_sha) = if let Some(ready) = verified_preloaded {
                    (ready, initial_expected_sha.clone())
                } else {
                    // Always resolve a real installer URL + SHA-256 instead of opening the browser releases page.
                    let (installer_url, expected_sha) =
                        if let (Some(u), Some(sha)) = (initial_installer_url, initial_expected_sha)
                        {
                            (u, Some(sha))
                        } else {
                            let fresh = check_app_update_with_proxy(
                                AppReleaseTarget::Desktop,
                                &services.app_version,
                                fallback_proxy.as_deref(),
                            )
                            .await?;
                            let url = fresh.installer_url.ok_or_else(|| {
                                anyhow::anyhow!(
                                    "{}",
                                    no_installer_tpl.replace("{version}", &fresh.latest_version)
                                )
                            })?;
                            (url, fresh.installer_sha256)
                        };

                    let downloaded = download_app_installer_with_progress(
                        AppReleaseTarget::Desktop,
                        &installer_url,
                        expected_sha.as_deref(),
                        &dest_dir,
                        fallback_proxy.as_deref(),
                        Some(progress_cb),
                    )
                    .await?;
                    (downloaded, expected_sha)
                };

                // On Windows setup/portable upgrades and Linux AppImage self-updates, stop
                // Mihomo/proxy/watchdog BEFORE spawning the updater so files unlock cleanly.
                #[cfg(any(windows, target_os = "linux"))]
                {
                    #[cfg(windows)]
                    let self_replacing = is_windows_self_replacing_installer(&path);
                    #[cfg(target_os = "linux")]
                    let self_replacing = is_linux_self_replacing_appimage(&path);
                    let prepared_exit = if self_replacing {
                        if let Err(e) = services.hooks.prepare_app_update_exit().await {
                            services.hooks.cancel_app_update_exit();
                            let still_running = services.hooks.is_core_running().await;
                            return Ok((Err(e), Some(still_running)));
                        }
                        true
                    } else {
                        false
                    };

                    let launch_res =
                        launch_downloaded_installer(path, relaunch_silent, active_expected_sha)
                            .await;
                    if prepared_exit && !matches!(launch_res, Ok(true)) {
                        services.hooks.cancel_app_update_exit();
                        let still_running = services.hooks.is_core_running().await;
                        return Ok((launch_res, Some(still_running)));
                    }
                    Ok((launch_res, None))
                }
                #[cfg(not(any(windows, target_os = "linux")))]
                {
                    Ok((
                        launch_downloaded_installer(path, relaunch_silent, active_expected_sha)
                            .await,
                        None,
                    ))
                }
            },
            |outer, s, cx| {
                s.app_downloading_update = false;
                s.app_update_progress = None;
                let (res, core_running_override) = match outer {
                    Ok((inner, core_opt)) => (inner, core_opt),
                    Err(e) => (Err(e), None),
                };
                if matches!(res, Ok(true)) {
                    cx.notify();
                    // Close every open GPUI window immediately so the app exits cleanly
                    // without requiring the user to close the window manually.
                    let windows = cx.windows();
                    for handle in windows {
                        let _ = handle.update(cx, |_, window, _| {
                            window.remove_window();
                        });
                    }
                    cx.quit();
                    return;
                }
                if core_running_override == Some(false)
                    && s.core_status != crate::state::CoreState::Stopped
                {
                    s.core_status = crate::state::CoreState::Stopped;
                    s.reset_session_state(true, cx);
                }
                if let Err(e) = res {
                    s.push_toast(e.to_string(), ToastKind::Error, cx);
                }
                cx.notify();
            },
        );
    }

    pub fn check_for_app_updates(&mut self, notify_up_to_date: bool, cx: &mut Context<Self>) {
        if self.app_checking_update {
            return;
        }
        self.app_checking_update = true;
        cx.notify();
        let fallback_proxy = self.local_proxy_url();
        let ready_path_to_verify = self.app_update_ready_path.clone();
        self.spawn_tokio(
            cx,
            move |services| async move {
                let status = check_app_update_with_proxy(
                    AppReleaseTarget::Desktop,
                    &services.app_version,
                    fallback_proxy.as_deref(),
                )
                .await?;
                let verified_path = match ready_path_to_verify {
                    Some(p) => {
                        let exists = tokio::fs::metadata(&p).await.is_ok_and(|m| m.is_file());
                        Some((p, exists))
                    }
                    None => None,
                };
                Ok((status, verified_path))
            },
            move |res, s, cx| {
                s.app_checking_update = false;
                match res {
                    Ok((status, verified_path)) => {
                        s.app_update_check_succeeded = true;
                        if status.update_available {
                            let is_new_notice = s.app_update_version.as_deref()
                                != Some(status.latest_version.as_str());
                            let verified_missing = matches!(
                                verified_path,
                                Some((ref checked_path, false))
                                    if s.app_update_ready_path.as_ref() == Some(checked_path)
                            );
                            if s.app_update_ready_version.as_deref()
                                != Some(status.latest_version.as_str())
                                || verified_missing
                            {
                                s.clear_ready_app_update();
                            }
                            s.app_update_version = Some(status.latest_version.clone());
                            s.app_update_url = status.release_url;
                            s.app_update_installer_url = status.installer_url;
                            s.app_update_installer_sha256 = status.installer_sha256;
                            let auto_dl = s.settings["general"]["autoDownloadUpdates"]
                                .as_bool()
                                .unwrap_or(true);
                            if auto_dl
                                && !s.has_ready_app_update()
                                && s.app_update_installer_url.is_some()
                                && s.app_update_installer_sha256.is_some()
                            {
                                s.preload_app_update_in_background(cx);
                            } else if is_new_notice || notify_up_to_date {
                                let msg = cx.t_args(
                                    "networksettings",
                                    "updateAvailable",
                                    &[("version", &status.latest_version)],
                                );
                                s.push_toast(msg, ToastKind::Info, cx);
                            }
                        } else {
                            s.app_update_version = None;
                            s.app_update_url = None;
                            s.app_update_installer_url = None;
                            s.app_update_installer_sha256 = None;
                            s.clear_ready_app_update();
                            if notify_up_to_date {
                                let msg = cx.t("networksettings", "latestVersionInstalled");
                                s.push_toast(msg, ToastKind::Success, cx);
                            }
                        }
                    }
                    Err(e) => {
                        tracing::warn!("App update check failed: {e}");
                        if notify_up_to_date {
                            s.push_toast(e.to_string(), ToastKind::Error, cx);
                        }
                    }
                }
                cx.notify();
            },
        );
    }

    pub fn open_whats_new(&mut self, cx: &mut Context<Self>) {
        self.prepare_open_modal();
        self.whats_new_open = true;
        if self.whats_new_loading || !self.whats_new_releases.is_empty() {
            cx.notify();
            return;
        }
        self.whats_new_loading = true;
        cx.notify();
        self.spawn_tokio_default(
            cx,
            |services| async move {
                fetch_whats_new_releases(AppReleaseTarget::Desktop, &services.app_version)
                    .await
                    .unwrap_or_default()
            },
            |res, s, cx| {
                s.whats_new_loading = false;
                s.whats_new_releases = res;
                cx.notify();
            },
        );
    }
}
