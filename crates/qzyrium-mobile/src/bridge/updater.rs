use super::{err_json, SERIALIZATION_ERROR_JSON};
use qzyrium_core::atomic::write_atomic;
use qzyrium_core::geo::LocalGeoIp;
use qzyrium_core::net::is_security_policy_error;
use qzyrium_core::updater::{
    check_app_update_isolated_with_options, download_geo_file_with_proxy_detailed,
    try_apply_mirror, AppReleaseTarget, AppUpdateStatus, GeoDownloadOutcome,
};
use serde_json::json;
use std::path::PathBuf;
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
    let run = move || -> Result<AppUpdateStatus, String> {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        rt.block_on(async move {
            match tokio::time::timeout(
                Duration::from_secs(20),
                check_app_update_isolated_with_options(
                    release_target,
                    &version,
                    &preferred_abis,
                    fallback_proxy.as_deref(),
                ),
            )
            .await
            {
                Ok(Ok(status)) => Ok(status),
                Ok(Err(e)) => Err(e.to_string()),
                Err(_) => Err("Update check timed out after 20s".to_string()),
            }
        })
    };

    if tokio::runtime::Handle::try_current().is_ok() {
        std::thread::spawn(run)
            .join()
            .map_err(|_| "Update check thread panicked".to_string())?
    } else {
        run()
    }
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
        "ios" => AppReleaseTarget::Ios,
        other => return err_json(format!("Unsupported update target: {other}")),
    };
    let preferred_abis = parse_preferred_abis_csv(preferred_abis_csv);
    let proxy = {
        let trimmed = fallback_proxy.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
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
            "https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/country.mmdb",
            "Country.mmdb",
            Some("country.mmdb"),
        )),
        "country.mmdb" => Ok((
            "https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/country.mmdb",
            "country.mmdb",
            Some("Country.mmdb"),
        )),
        "geoip.dat" => Ok((
            "https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/geoip.dat",
            "geoip.dat",
            None,
        )),
        "geosite.dat" => Ok((
            "https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/geosite.dat",
            "geosite.dat",
            None,
        )),
        other => Err(format!("Unsupported geodata file: {other}")),
    }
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
    // Validate mirror synchronously before spawning a runtime so SSRF mirrors fail immediately.
    if let Err(err) = try_apply_mirror(url, mirror_prefix) {
        return Err((is_security_policy_error(&err), err.to_string()));
    }
    let dir = PathBuf::from(dir_trimmed);
    std::fs::create_dir_all(&dir)
        .map_err(|e| (false, format!("Failed to create destination directory: {e}")))?;

    let primary_path = dir.join(primary_name);
    let mirror_owned = mirror_prefix.to_owned();
    let proxy_owned = {
        let trimmed = fallback_proxy.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    };
    let primary_for_task = primary_path.clone();

    let run = move || -> Result<GeoDownloadOutcome, (bool, String)> {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| (false, e.to_string()))?;
        rt.block_on(async move {
            match tokio::time::timeout(
                Duration::from_secs(180),
                download_geo_file_with_proxy_detailed(
                    url,
                    &mirror_owned,
                    &primary_for_task,
                    proxy_owned.as_deref(),
                ),
            )
            .await
            {
                Ok(Ok(outcome)) => Ok(outcome),
                Ok(Err(e)) => Err((is_security_policy_error(&e), e.to_string())),
                Err(_) => Err((false, "Geodata download timed out after 180s".to_string())),
            }
        })
    };

    let outcome = if tokio::runtime::Handle::try_current().is_ok() {
        std::thread::spawn(run)
            .join()
            .map_err(|_| (false, "Geodata download thread panicked".to_string()))??
    } else {
        run()?
    };

    // Mirror `country.mmdb` <-> `Country.mmdb` atomically on mobile so both Mihomo and LocalGeoIp
    // see the updated database immediately on case-sensitive filesystems.
    if let Some(alt_name) = mirror_name {
        let alt_path = dir.join(alt_name);
        let bytes = std::fs::read(&primary_path)
            .map_err(|e| (false, format!("Failed to read downloaded geodata for mirror: {e}")))?;
        write_atomic(&alt_path, &bytes, false)
            .map_err(|e| (false, format!("Failed to mirror {alt_name}: {e}")))?;
        LocalGeoIp::clear_cache();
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
