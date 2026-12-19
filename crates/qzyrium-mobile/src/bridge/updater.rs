use super::{err_json, SERIALIZATION_ERROR_JSON};
use qzyrium_core::updater::{
    check_app_update_isolated_with_options, AppReleaseTarget, AppUpdateStatus,
};
use serde_json::json;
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
