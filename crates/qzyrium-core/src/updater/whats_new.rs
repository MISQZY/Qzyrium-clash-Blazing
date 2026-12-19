use super::http::github_json;
use super::types::{
    compare_semver, stable_release_for_target, AppReleaseTarget, GithubRelease, APP_REPO,
};
use crate::models::WhatsNewRelease;
use crate::net::shared_client;
use anyhow::{Context, Result};
use reqwest::Client;
use serde_json::Value;
use std::sync::OnceLock;
use std::time::Duration;

pub(super) fn commit_notes(messages: Vec<String>, comparison: bool) -> Vec<String> {
    static HOUSEKEEPING: OnceLock<regex::Regex> = OnceLock::new();
    let housekeeping = HOUSEKEEPING.get_or_init(|| {
        regex::Regex::new(
            r"(?i)^(?:chore(?:\(release\))?:\s*bump(?:\s+version)?\s+to\s+\d|release qzyrium-clash blazing v?\d+\.\d+\.\d+$)",
        )
        .expect("valid housekeeping regex")
    });
    let mut notes: Vec<_> = messages
        .iter()
        .filter_map(|m| m.lines().next())
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with("Merge ") && !housekeeping.is_match(s))
        .map(str::to_owned)
        .collect();
    // GitHub compare is chronological, /commits is already newest first.
    if comparison {
        notes.reverse();
    }
    notes
}

async fn release_commits(
    client: &Client,
    base: &str,
    tag: &str,
    previous: Option<&str>,
) -> Result<Vec<String>> {
    // The first Blaze release only contains a Full Changelog link. Anchor
    // history at its tag so unreleased work from the default branch stays out.
    let endpoint = match previous {
        Some(prev) => format!("{base}/compare/{prev}...{tag}?"),
        None => format!("{base}/commits?sha={tag}&"),
    };
    let mut messages = Vec::new();
    for page in 1..=10 {
        let data: Value = github_json(
            client,
            format!("{endpoint}per_page=100&page={page}"),
            Duration::from_secs(8),
        )
        .await?;
        let commits = if previous.is_some() {
            &data["commits"]
        } else {
            &data
        };
        let commits = commits.as_array().context("Missing GitHub commits")?;
        messages.extend(
            commits
                .iter()
                .filter_map(|item| item["commit"]["message"].as_str().map(str::to_owned)),
        );
        if commits.len() < 100 {
            break;
        }
    }
    Ok(commit_notes(messages, previous.is_some()))
}

pub async fn fetch_whats_new_releases(
    target: AppReleaseTarget,
    current_version: &str,
) -> Result<Vec<WhatsNewRelease>> {
    fetch_whats_new_releases_since(target, current_version, None).await
}

pub async fn fetch_whats_new_releases_since(
    target: AppReleaseTarget,
    current_version: &str,
    last_seen_version: Option<&str>,
) -> Result<Vec<WhatsNewRelease>> {
    let Some(repo) = APP_REPO else {
        return Ok(Vec::new());
    };
    let client = shared_client()?;
    let base = format!("https://api.github.com/repos/{repo}");
    let current = current_version.trim().trim_start_matches(['v', 'V']);
    let floor = last_seen_version
        .map(|s| s.trim().trim_start_matches(['v', 'V']))
        .filter(|s| !s.is_empty());
    let mut releases = Vec::new();
    for page in 1..=5 {
        let batch: Vec<GithubRelease> = github_json(
            client,
            format!("{base}/releases?per_page=100&page={page}"),
            Duration::from_secs(8),
        )
        .await?;
        let last = batch.len() < 100;
        releases.extend(
            batch
                .into_iter()
                .filter(|r| stable_release_for_target(r, target)),
        );
        let reached_floor = match floor {
            Some(f) => releases.iter().any(|r| {
                target
                    .parse_stable_version(&r.tag_name)
                    .is_some_and(|v| compare_semver(v, f).is_le())
            }),
            None => releases.iter().any(|r| {
                target
                    .parse_stable_version(&r.tag_name)
                    .is_some_and(|v| compare_semver(v, current).is_lt())
            }),
        };
        if last || reached_floor {
            break;
        }
    }
    releases.sort_by(|a, b| {
        let va = target.parse_stable_version(&a.tag_name).unwrap_or("0.0.0");
        let vb = target.parse_stable_version(&b.tag_name).unwrap_or("0.0.0");
        compare_semver(vb, va)
    });
    let Some(start_idx) = releases
        .iter()
        .position(|r| target.parse_stable_version(&r.tag_name) == Some(current))
    else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for idx in start_idx..releases.len().min(start_idx + 8) {
        let release = &releases[idx];
        let ver = target
            .parse_stable_version(&release.tag_name)
            .unwrap_or(current);
        if idx > start_idx {
            let Some(f) = floor else { break };
            if compare_semver(ver, f).is_le() {
                break;
            }
        }
        let previous = releases.get(idx + 1).map(|r| r.tag_name.as_str());
        let previous_version = releases
            .get(idx + 1)
            .and_then(|r| target.parse_stable_version(&r.tag_name))
            .map(str::to_owned);
        let mut notes = release_commits(client, &base, &release.tag_name, previous)
            .await
            .unwrap_or_default();
        if notes.is_empty() {
            if let Some(body) = release
                .body
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                notes.push(body.to_owned());
            }
        }
        out.push(WhatsNewRelease {
            version: ver.to_owned(),
            previous_version,
            notes,
        });
    }
    Ok(out)
}
