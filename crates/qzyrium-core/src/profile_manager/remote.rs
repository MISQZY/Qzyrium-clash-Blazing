use super::ProfileFetchOptions;
use crate::atomic::{ensure_safe_identifier, read_checked, write_atomic, WriteBatch};
use crate::converter::{
    compute_hwid_header, convert_subscription_with_options,
    extract_yaml_comment_title, parse_metadata, SubscriptionConvertOptions, SubscriptionMetadata,
};
use crate::models::ProfileItem;
use crate::net::{
    fetch_external_safe, read_response_capped, validate_external_url, SafeFetchOpts,
};
use crate::settings::{
    generate_controller_secret, subscription_user_agent, DEFAULT_SUBSCRIPTION_TIMEOUT_SECONDS,
    DEFAULT_SUBSCRIPTION_USER_AGENT,
};
use anyhow::{bail, Context, Result};
use reqwest::header::{HeaderMap, HeaderValue, USER_AGENT};
use reqwest::Url;
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::time::Duration;
use tracing::info;

const MAX_SUBSCRIPTION_BYTES: usize = 15 * 1024 * 1024; // 15 MiB

/// Fetch and convert a remote subscription using the shared SSRF-safe HTTP client,
/// redirect validation, 15 MiB size cap, and User-Agent handling.
///
/// For requests that also need origin-scoped `x-hwid` headers derived from a persistent device
/// seed, use [`fetch_remote_subscription_with_salt`] or [`ProfileManager`].
pub async fn fetch_remote_subscription(
    url: &str,
    opts: &ProfileFetchOptions,
) -> Result<(String, SubscriptionMetadata)> {
    fetch_remote_subscription_with_salt(url, opts, None).await
}

/// Same as [`fetch_remote_subscription`], additionally sending origin-scoped `x-hwid` and
/// `x-device-os` headers when `opts.send_hwid` is true and a non-empty `machine_salt` is provided.
pub async fn fetch_remote_subscription_with_salt(
    url_str: &str,
    opts: &ProfileFetchOptions,
    machine_salt: Option<&str>,
) -> Result<(String, SubscriptionMetadata)> {
    fetch_remote_subscription_with_salt_and_convert_options(
        url_str,
        opts,
        machine_salt,
        &SubscriptionConvertOptions::default(),
    )
    .await
}

/// Same as [`fetch_remote_subscription_with_salt`], passing explicit [`SubscriptionConvertOptions`]
/// when converting non-YAML URI subscription lists.
pub async fn fetch_remote_subscription_with_salt_and_convert_options(
    url_str: &str,
    opts: &ProfileFetchOptions,
    machine_salt: Option<&str>,
    convert_opts: &SubscriptionConvertOptions,
) -> Result<(String, SubscriptionMetadata)> {
    let initial_url = Url::parse(url_str).context("Invalid subscription URL")?;
    validate_subscription_url(&initial_url)?;

    let timeout = Duration::from_secs(
        opts.timeout_secs
            .unwrap_or(DEFAULT_SUBSCRIPTION_TIMEOUT_SECONDS)
            .clamp(5, 300),
    );

    let proxy_url = if opts.update_via_proxy {
        let Some(port) = opts.proxy_port else {
            bail!("Proxy update requested but local proxy port is unavailable");
        };
        Some(format!("http://127.0.0.1:{}", port))
    } else {
        None
    };

    let ua = subscription_user_agent(
        opts.custom_ua
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or(opts.default_ua.as_deref()),
    );

    let device_os = match std::env::consts::OS {
        "windows" => "Windows",
        "macos" => "macOS",
        "linux" => "Linux",
        "android" => "Android",
        other => other,
    };

    info!(
        "Fetching remote subscription: {}",
        sanitize_url_for_log(&initial_url)
    );

    let salt = machine_salt.map(str::trim).filter(|s| !s.is_empty());
    let resp = fetch_external_safe(
        &initial_url,
        SafeFetchOpts {
            allow_http: true,
            max_redirects: 8,
            timeout,
            proxy_url: proxy_url.as_deref(),
            user_agent: None,
        },
        validate_subscription_url,
        |current_url| {
            let mut headers = HeaderMap::new();
            headers.insert(
                USER_AGENT,
                HeaderValue::from_str(&ua)
                    .unwrap_or_else(|_| HeaderValue::from_static(DEFAULT_SUBSCRIPTION_USER_AGENT)),
            );
            // Send HWID headers only to the original origin (never leak across cross-origin redirects)
            if opts.send_hwid && current_url.origin() == initial_url.origin() {
                if let Some(s) = salt {
                    let hwid = compute_hwid_header(url_str, s);
                    if let Ok(v) = HeaderValue::from_str(&hwid) {
                        headers.insert("x-hwid", v);
                    }
                    headers.insert("x-device-os", HeaderValue::from_static(device_os));
                }
            }
            headers
        },
    )
    .await?;

    let resp_headers = resp.headers().clone();
    let metadata = parse_metadata(&resp_headers);

    if let Err(status_err) = resp.error_for_status_ref() {
        if let Some(ref dev_status) = metadata.device_status {
            bail!(
                "Subscription rejected (device status: {}): {}",
                dev_status,
                status_err
            );
        }
        return Err(status_err.into());
    }

    // Stream response with strict 15 MiB ceiling before buffering
    let buf = read_response_capped(resp, MAX_SUBSCRIPTION_BYTES).await?;
    let raw_text = String::from_utf8(buf).context("Subscription body is not valid UTF-8")?;

    let converted = convert_subscription_with_options(&raw_text, convert_opts)
        .with_context(|| "Failed to parse and convert subscription content")?;

    Ok((converted, metadata))
}

pub(crate) fn read_profile_in(data_dir: &Path, id: &str) -> Result<String> {
    ensure_safe_identifier(id)?;
    let path = data_dir.join("profiles").join(format!("{}.yaml", id));
    read_checked(&path, |text| {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return None;
        }
        validate_yaml(text).ok()?;
        Some(text.to_string())
    })
    .with_context(|| format!("Failed to read valid profile YAML at {}", path.display()))
}

pub(crate) fn is_valid_profile_yaml_bytes(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes)
        .ok()
        .map(|s| s.strip_prefix('\u{feff}').unwrap_or(s))
        .is_some_and(|s| !s.trim().is_empty() && validate_yaml(s).is_ok())
}

pub(crate) fn is_valid_profiles_json_bytes(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes)
        .ok()
        .map(|s| s.strip_prefix('\u{feff}').unwrap_or(s))
        .and_then(|s| serde_json::from_str::<Vec<ProfileItem>>(s).ok())
        .is_some_and(|list| validate_profile_ids(&list).is_ok())
}

pub(crate) fn stage_profiles_in(
    data_dir: &Path,
    profiles_file: &Path,
    batch: &mut WriteBatch,
    list: &[ProfileItem],
    contents: &std::collections::HashMap<String, String>,
) -> Result<()> {
    validate_profile_ids(list)?;
    if contents.len() != list.len() {
        bail!("Profile content count mismatch");
    }
    for item in list {
        let yaml = contents.get(&item.id).context("Missing profile content")?;
        validate_yaml(yaml)?;
        let path = data_dir.join("profiles").join(format!("{}.yaml", item.id));
        batch.add_checked(&path, yaml.as_bytes(), true, is_valid_profile_yaml_bytes)?;
    }
    batch.add_checked(
        profiles_file,
        &serde_json::to_vec_pretty(list)?,
        true,
        is_valid_profiles_json_bytes,
    )
}

pub(super) fn sanitize_url_for_log(url: &Url) -> String {
    match (url.host_str(), url.port()) {
        (Some(host), Some(port)) => format!("{}://{}:{}/***", url.scheme(), host, port),
        (Some(host), None) => format!("{}://{}/***", url.scheme(), host),
        _ => format!("{}://***", url.scheme()),
    }
}

pub(super) fn load_or_create_device_seed(data_dir: &Path) -> String {
    let seed_path = data_dir.join("subscription-device-id");
    if let Ok(existing) = fs::read_to_string(&seed_path) {
        let trimmed = existing.trim();
        if trimmed.len() >= 16 {
            return trimmed.to_string();
        }
    }
    let generated = generate_controller_secret();
    let _ = write_atomic(&seed_path, generated.as_bytes(), false);
    generated
}

pub(super) fn validate_subscription_url(url: &Url) -> Result<()> {
    if !url.username().is_empty() || url.password().is_some() {
        return Err(crate::net::SecurityPolicyError::new(
            "Subscription URLs with embedded credentials are not allowed",
        )
        .into());
    }
    validate_external_url(url, true)
}

pub(super) struct ScopeGuard<F: FnOnce()>(Option<F>);
impl<F: FnOnce()> Drop for ScopeGuard<F> {
    fn drop(&mut self) {
        if let Some(f) = self.0.take() {
            f();
        }
    }
}
pub(super) fn scopeguard<F: FnOnce()>(f: F) -> ScopeGuard<F> {
    ScopeGuard(Some(f))
}

pub(super) fn selected_profile<'a>(list: &'a [ProfileItem], id: Option<&str>) -> Option<&'a ProfileItem> {
    match id {
        Some(id) => list.iter().find(|p| p.id == id),
        None => list.first(),
    }
}

pub(crate) fn validate_profile_ids(list: &[ProfileItem]) -> Result<()> {
    let mut ids = HashSet::new();
    for p in list {
        ensure_safe_identifier(&p.id)?;
        if !ids.insert(p.id.to_ascii_lowercase()) {
            bail!("Duplicate profile id");
        }
    }
    Ok(())
}

pub(super) fn apply_remote_title_if_not_manual(
    profile: &mut ProfileItem,
    provider_name: Option<String>,
    content: &str,
) {
    if profile.name_source.as_deref() == Some("manual") {
        return;
    }
    let next_name = provider_name
        .or_else(|| extract_yaml_comment_title(content))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    if let Some(next) = next_name {
        profile.name = next;
        profile.name_source = Some("subscription".to_string());
    }
}

pub(crate) fn validate_yaml(text: &str) -> Result<()> {
    let cleaned = text.strip_prefix('\u{feff}').unwrap_or(text);
    crate::config_builder::parse_yaml_to_json(cleaned)
        .context("Invalid profile YAML")
        .and_then(|json| {
            if !json.is_object() {
                bail!("Profile YAML must be a non-empty document with a mapping");
            }
            Ok(())
        })
}

/// Effective auto-update interval in minutes: explicit per-profile override ->
/// server hint (`profile-update-interval` header) -> global default -> 1440 (24h).
pub fn effective_profile_interval_mins(
    profile: &ProfileItem,
    global_interval_mins: Option<u32>,
) -> u32 {
    profile
        .update_interval
        .filter(|&m| m > 0)
        .or_else(|| profile.server_interval.filter(|&m| m > 0))
        .or_else(|| global_interval_mins.filter(|&m| m > 0))
        .unwrap_or(1440)
}

pub(super) fn normalized_updated_secs(updated_at: i64) -> i64 {
    if updated_at > 10_000_000_000 {
        updated_at / 1000
    } else {
        updated_at
    }
}

pub(super) fn is_auto_update_eligible_remote(profile: &ProfileItem) -> bool {
    profile.profile_type == "remote"
        && profile
            .url
            .as_deref()
            .is_some_and(|u| !u.trim().is_empty())
        && profile.auto_update != Some(false)
}

/// Returns true if a remote profile is eligible for startup refresh under `max_age_secs`.
pub fn is_profile_stale_for_startup(
    profile: &ProfileItem,
    max_age_secs: i64,
    now_unix: i64,
) -> bool {
    if !is_auto_update_eligible_remote(profile) {
        return false;
    }
    let updated_secs = normalized_updated_secs(profile.updated_at);
    updated_secs <= 0 || now_unix.saturating_sub(updated_secs) >= max_age_secs.max(0)
}

/// Returns true if a remote profile is eligible for automatic background refresh at `now_unix`.
pub fn is_profile_due_for_auto_update(
    profile: &ProfileItem,
    global_interval_mins: Option<u32>,
    now_unix: i64,
) -> bool {
    if !is_auto_update_eligible_remote(profile) {
        return false;
    }
    let interval_mins = effective_profile_interval_mins(profile, global_interval_mins);
    let updated_secs = normalized_updated_secs(profile.updated_at);
    updated_secs <= 0 || now_unix.saturating_sub(updated_secs) >= i64::from(interval_mins) * 60
}

/// Computes seconds until the soonest eligible remote profile becomes due for auto-update.
/// Returns `None` when there are no eligible remote profiles.
pub fn next_auto_update_delay_secs(
    profiles: &[ProfileItem],
    global_interval_mins: Option<u32>,
    now_unix: i64,
) -> Option<u64> {
    let mut soonest: Option<u64> = None;
    for profile in profiles {
        if !is_auto_update_eligible_remote(profile) {
            continue;
        }
        let interval_secs = i64::from(effective_profile_interval_mins(profile, global_interval_mins)) * 60;
        let updated_secs = normalized_updated_secs(profile.updated_at);
        let delay = if updated_secs <= 0 {
            0u64
        } else {
            let elapsed = now_unix.saturating_sub(updated_secs);
            interval_secs.saturating_sub(elapsed).max(0) as u64
        };
        soonest = Some(match soonest {
            Some(cur) => cur.min(delay),
            None => delay,
        });
    }
    soonest
}

