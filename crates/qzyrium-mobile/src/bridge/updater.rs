use super::remote::normalize_local_proxy_url;
use super::{err_json, SERIALIZATION_ERROR_JSON};
use qzyrium_core::atomic::rename_with_retry;
use qzyrium_core::net::is_security_policy_error;
use qzyrium_core::updater::{
    check_app_update_isolated_with_options, download_geo_file_with_proxy_detailed,
    try_apply_mirror, AppReleaseTarget, AppUpdateStatus, GeoDownloadOutcome,
    DEFAULT_GEO_COUNTRY_URL, DEFAULT_GEO_GEOIP_URL, DEFAULT_GEO_GEOSITE_URL,
};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

pub(super) fn parse_preferred_abis_csv(csv: &str) -> Vec<String> {
    csv.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}

fn run_isolated_update_check(
    release_target: AppReleaseTarget,
    current_version: &str,
    preferred_abis: Vec<String>,
    fallback_proxy: Option<String>,
) -> Result<AppUpdateStatus, String> {
    let version = current_version.to_owned();
    super::run_blocking_async(Duration::from_secs(20), "Update check", async move {
        check_app_update_isolated_with_options(
            release_target,
            &version,
            &preferred_abis,
            fallback_proxy.as_deref(),
        )
        .await
        .map_err(|e| e.to_string())
    })?
}

pub fn bridge_check_app_update_ex(
    target: &str,
    current_version: &str,
    preferred_abis_csv: &str,
    fallback_proxy: &str,
) -> String {
    let release_target = match target.trim().to_ascii_lowercase().as_str() {
        "desktop" => AppReleaseTarget::Desktop,
        "android" => AppReleaseTarget::Android,
        other => return err_json(format!("Unsupported update target: {other}")),
    };
    let preferred_abis = parse_preferred_abis_csv(preferred_abis_csv);
    let proxy = match normalize_local_proxy_url(fallback_proxy) {
        Ok(p) => p,
        Err(e) => return err_json(e),
    };
    match run_isolated_update_check(release_target, current_version, preferred_abis, proxy) {
        Ok(status) => serde_json::to_string(&json!({
            "ok": true,
            "currentVersion": status.current_version,
            "latestVersion": status.latest_version,
            "updateAvailable": status.update_available,
            "releaseUrl": status.release_url,
            "installerUrl": status.installer_url,
            "installerSha256": status.installer_sha256,
            "notes": status.notes,
        }))
        .unwrap_or_else(|_| SERIALIZATION_ERROR_JSON.to_string()),
        Err(e) => err_json(e),
    }
}

pub fn bridge_check_app_update(target: &str, current_version: &str) -> String {
    bridge_check_app_update_ex(target, current_version, "", "")
}

fn resolve_geo_file_spec(
    file_name: &str,
) -> Result<(&'static str, &'static str, Option<&'static str>), String> {
    match file_name.trim() {
        "Country.mmdb" => Ok((
            DEFAULT_GEO_COUNTRY_URL,
            "Country.mmdb",
            Some("country.mmdb"),
        )),
        "country.mmdb" => Ok((
            DEFAULT_GEO_COUNTRY_URL,
            "country.mmdb",
            Some("Country.mmdb"),
        )),
        "geoip.dat" => Ok((DEFAULT_GEO_GEOIP_URL, "geoip.dat", None)),
        "geosite.dat" => Ok((DEFAULT_GEO_GEOSITE_URL, "geosite.dat", None)),
        other => Err(format!("Unsupported geodata file: {other}")),
    }
}

fn mirror_geo_file(primary_path: &Path, alt_path: &Path) -> std::io::Result<()> {
    // On case-insensitive filesystems (APFS on macOS, NTFS), `Country.mmdb` and `country.mmdb`
    // can already reference the exact same inode; skip mirroring to avoid leaking hardlinked `.tmp` files.
    #[cfg(unix)]
    if let (Ok(m1), Ok(m2)) = (std::fs::metadata(primary_path), std::fs::metadata(alt_path)) {
        use std::os::unix::fs::MetadataExt;
        if m1.dev() == m2.dev() && m1.ino() == m2.ino() {
            return Ok(());
        }
    }
    if primary_path
        .file_name()
        .and_then(|a| alt_path.file_name().map(|b| a.eq_ignore_ascii_case(b)))
        .unwrap_or(false)
        && cfg!(windows)
    {
        return Ok(());
    }

    static MIRROR_SEQ: AtomicU64 = AtomicU64::new(0);
    let parent = alt_path.parent().unwrap_or_else(|| Path::new("."));
    let alt_name = alt_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("geo.mmdb");
    let seq = MIRROR_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_path = parent.join(format!(
        ".{alt_name}.mirror.{}.{seq}.tmp",
        std::process::id()
    ));

    let _ = std::fs::remove_file(&tmp_path);
    // Prefer a zero-copy hard link to a sibling temp file and atomically replace `alt_path`.
    // Never unlink `alt_path` beforehand so case-insensitive filesystems cannot lose `primary_path`.
    if std::fs::hard_link(primary_path, &tmp_path).is_err() {
        if let Err(err) = std::fs::copy(primary_path, &tmp_path) {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(err);
        }
        let f = match std::fs::OpenOptions::new().write(true).open(&tmp_path) {
            Ok(file) => file,
            Err(err) => {
                let _ = std::fs::remove_file(&tmp_path);
                return Err(err);
            }
        };
        if let Err(err) = f.sync_all() {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(err);
        }
    }

    if let Err(err) = rename_with_retry(&tmp_path, alt_path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err);
    }
    // POSIX rename(2) is a no-op returning Ok(()) when oldpath and newpath are hardlinks to the same file.
    let _ = std::fs::remove_file(&tmp_path);
    Ok(())
}

fn download_geo_file_core(
    file_name: &str,
    dest_dir: &str,
    mirror_prefix: &str,
    fallback_proxy: &str,
) -> Result<GeoDownloadOutcome, (bool, String)> {
    let (url, primary_name, mirror_name) =
        resolve_geo_file_spec(file_name).map_err(|e| (false, e))?;
    let dir_trimmed = dest_dir.trim();
    if dir_trimmed.is_empty() {
        return Err((false, "Destination directory must not be empty".to_string()));
    }
    // Validate mirror synchronously before spawning async work so SSRF mirrors fail immediately.
    if let Err(err) = try_apply_mirror(url, mirror_prefix) {
        return Err((is_security_policy_error(&err), err.to_string()));
    }
    let dir = PathBuf::from(dir_trimmed);
    std::fs::create_dir_all(&dir).map_err(|e| {
        (
            false,
            format!("Failed to create destination directory: {e}"),
        )
    })?;

    let primary_path = dir.join(primary_name);
    let mirror_owned = mirror_prefix.to_owned();
    let proxy_owned = normalize_local_proxy_url(fallback_proxy).map_err(|e| (false, e))?;
    let primary_for_task = primary_path.clone();

    let outcome =
        super::run_blocking_async(Duration::from_secs(180), "Geodata download", async move {
            download_geo_file_with_proxy_detailed(
                url,
                &mirror_owned,
                &primary_for_task,
                proxy_owned.as_deref(),
            )
            .await
            .map_err(|e| (is_security_policy_error(&e), e.to_string()))
        })
        .map_err(|msg| (false, msg))??;

    // Mirror `country.mmdb` <-> `Country.mmdb` atomically on mobile so both Mihomo and LocalGeoIp
    // see the updated database immediately on case-sensitive filesystems without buffering into RAM.
    // `download_geo_file_with_proxy_detailed` already cleared `LocalGeoIp`'s cache.
    if let Some(alt_name) = mirror_name {
        let alt_path = dir.join(alt_name);
        mirror_geo_file(&primary_path, &alt_path)
            .map_err(|e| (false, format!("Failed to mirror {alt_name}: {e}")))?;
    }

    Ok(outcome)
}

pub fn bridge_download_geo_file(
    file_name: &str,
    dest_dir: &str,
    mirror_prefix: &str,
    fallback_proxy: &str,
) -> Result<String, String> {
    let outcome = download_geo_file_core(file_name, dest_dir, mirror_prefix, fallback_proxy)
        .map_err(|(_, msg)| msg)?;
    serde_json::to_string(&json!({
        "ok": true,
        "bytes": outcome.bytes,
        "usedMirror": outcome.used_mirror,
        "usedProxy": outcome.used_proxy,
    }))
    .map_err(|e| e.to_string())
}

pub fn bridge_download_geo_file_result(
    file_name: &str,
    dest_dir: &str,
    mirror_prefix: &str,
    fallback_proxy: &str,
) -> String {
    match download_geo_file_core(file_name, dest_dir, mirror_prefix, fallback_proxy) {
        Ok(outcome) => serde_json::to_string(&json!({
            "ok": true,
            "bytes": outcome.bytes,
            "usedMirror": outcome.used_mirror,
            "usedProxy": outcome.used_proxy,
        }))
        .unwrap_or_else(|_| SERIALIZATION_ERROR_JSON.to_string()),
        Err((blocked, msg)) => serde_json::to_string(&json!({
            "ok": false,
            "blocked": blocked,
            "error": msg,
        }))
        .unwrap_or_else(|_| SERIALIZATION_ERROR_JSON.to_string()),
    }
}
