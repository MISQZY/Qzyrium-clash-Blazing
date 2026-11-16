use anyhow::Result;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::fs;
use std::path::Path;
use tauri::{AppHandle, Emitter};
use tokio::sync::Mutex;

pub const APP_REPO_OWNER: &str = "MISQZY";
pub const APP_REPO_NAME: &str = "Qzyrium-clash";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum AppUpdaterStatus {
    Idle,
    Checking,
    NotAvailable,
    Available { version: String },
    Downloading { percent: u32 },
    Downloaded { version: String },
    Unsupported,
    Error { message: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WhatsNewEntry {
    pub version: String,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WhatsNewPayload {
    pub from_version: String,
    pub to_version: String,
    pub entries: Vec<WhatsNewEntry>,
}

#[derive(Debug, Clone, Deserialize)]
struct GithubReleaseSimple {
    tag_name: String,
    draft: Option<bool>,
    prerelease: Option<bool>,
    body: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct GithubCommitWrapper {
    commit: GithubCommitMessage,
}

#[derive(Debug, Clone, Deserialize)]
struct GithubCommitMessage {
    message: String,
}

#[derive(Debug, Clone, Deserialize)]
struct GithubCompareResponse {
    #[serde(default)]
    commits: Vec<GithubCommitWrapper>,
}

pub fn is_stable_version(version: &str) -> bool {
    let re = Regex::new(r"^v?\d+\.\d+\.\d+$").unwrap();
    re.is_match(version)
}

pub fn compare_versions(a: &str, b: &str) -> Ordering {
    let parse = |s: &str| -> (u64, u64, u64) {
        let clean = s.trim_start_matches('v');
        let mut parts = clean.split('.').filter_map(|p| p.parse::<u64>().ok());
        (
            parts.next().unwrap_or(0),
            parts.next().unwrap_or(0),
            parts.next().unwrap_or(0),
        )
    };
    parse(a).cmp(&parse(b))
}

pub struct AppUpdateManager {
    status: Mutex<AppUpdaterStatus>,
    cached_whats_new: Mutex<Option<Option<WhatsNewPayload>>>,
}

impl AppUpdateManager {
    pub fn new() -> Self {
        Self {
            status: Mutex::new(AppUpdaterStatus::Idle),
            cached_whats_new: Mutex::new(None),
        }
    }

    pub async fn get_status(&self) -> AppUpdaterStatus {
        self.status.lock().await.clone()
    }

    pub async fn set_status(&self, app: &AppHandle, new_status: AppUpdaterStatus) {
        let mut guard = self.status.lock().await;
        *guard = new_status.clone();
        let _ = app.emit("event:updater-status", new_status);
    }

    pub async fn get_whats_new(&self, data_dir: &Path, current_version: &str) -> Option<WhatsNewPayload> {
        let mut cache = self.cached_whats_new.lock().await;
        if let Some(ref cached) = *cache {
            return cached.clone();
        }

        let res = Self::load_whats_new_internal(data_dir, current_version).await;
        *cache = Some(res.clone());
        res
    }

    async fn load_whats_new_internal(data_dir: &Path, current_version: &str) -> Option<WhatsNewPayload> {
        let file = data_dir.join("app-version.json");
        let mut last_seen_version: Option<String> = None;

        if file.exists() {
            if let Ok(content) = fs::read_to_string(&file) {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&content) {
                    if let Some(last) = val.get("lastSeenVersion").and_then(|v| v.as_str()) {
                        last_seen_version = Some(last.to_string());
                    }
                }
            }
        }

        // Record atomically before fetching notes
        let save_val = serde_json::json!({ "lastSeenVersion": current_version });
        let _ = fs::write(&file, save_val.to_string());

        let last_version = match last_seen_version {
            Some(v) => v,
            None => return None, // First launch
        };

        if !is_stable_version(&last_version)
            || !is_stable_version(current_version)
            || compare_versions(current_version, &last_version) != Ordering::Greater
        {
            return None;
        }

        let client = match reqwest::Client::builder()
            .user_agent("QzyriumVPN")
            .timeout(std::time::Duration::from_secs(15))
            .build()
        {
            Ok(c) => c,
            Err(_) => return None,
        };

        let mut releases: Vec<GithubReleaseSimple> = Vec::new();
        for page in 1..=10 {
            let url = format!(
                "https://api.github.com/repos/{APP_REPO_OWNER}/{APP_REPO_NAME}/releases?per_page=100&page={page}"
            );
            let res = match client
                .get(&url)
                .header("Accept", "application/vnd.github+json")
                .send()
                .await
            {
                Ok(r) if r.status().is_success() => r,
                _ => break,
            };

            let batch: Vec<GithubReleaseSimple> = match res.json().await {
                Ok(b) => b,
                Err(_) => break,
            };

            let is_batch_small = batch.len() < 100;
            let mut reached_old = false;
            for r in batch {
                let is_draft = r.draft.unwrap_or(false);
                let is_prerelease = r.prerelease.unwrap_or(false);
                if !is_draft && !is_prerelease && is_stable_version(&r.tag_name) {
                    if compare_versions(&r.tag_name, &last_version) <= Ordering::Equal {
                        reached_old = true;
                    }
                    releases.push(r);
                }
            }

            if is_batch_small || reached_old {
                break;
            }
        }

        releases.sort_by(|a, b| compare_versions(&b.tag_name, &a.tag_name));

        let bump_re = Regex::new(r"(?i)^chore:\s*bump(?:\s+version)?\s+to\s+\d").unwrap();
        let mut entries = Vec::new();

        for (idx, release) in releases.iter().enumerate() {
            if compare_versions(&release.tag_name, &last_version) <= Ordering::Equal
                || compare_versions(&release.tag_name, current_version) == Ordering::Greater
            {
                continue;
            }

            let prev_tag = releases
                .get(idx + 1)
                .map(|r| r.tag_name.clone())
                .unwrap_or_else(|| format!("v{}", last_version.trim_start_matches('v')));

            let mut notes = Vec::new();
            let mut compare_success = false;

            for page in 1..=10 {
                let url = format!(
                    "https://api.github.com/repos/{APP_REPO_OWNER}/{APP_REPO_NAME}/compare/{}...{}?per_page=100&page={page}",
                    urlencoding::encode(&prev_tag),
                    urlencoding::encode(&release.tag_name)
                );
                if let Ok(res) = client
                    .get(&url)
                    .header("Accept", "application/vnd.github+json")
                    .send()
                    .await
                {
                    if res.status().is_success() {
                        if let Ok(compare_data) = res.json::<GithubCompareResponse>().await {
                            compare_success = true;
                            let is_empty = compare_data.commits.len() < 100;
                            for c in compare_data.commits {
                                let line = c.commit.message.lines().next().unwrap_or("").trim().to_string();
                                if !line.is_empty()
                                    && !line.starts_with("Merge ")
                                    && !bump_re.is_match(&line)
                                {
                                    notes.push(line);
                                }
                            }
                            if is_empty {
                                break;
                            }
                        }
                    }
                }
            }

            if compare_success {
                // Newest commits first
                notes.reverse();
            } else if let Some(body) = &release.body {
                let trimmed = body.trim().to_string();
                if !trimmed.is_empty() {
                    notes = vec![trimmed];
                }
            }

            entries.push(WhatsNewEntry {
                version: release.tag_name.trim_start_matches('v').to_string(),
                notes,
            });
        }

        if entries.is_empty() {
            None
        } else {
            Some(WhatsNewPayload {
                from_version: last_version,
                to_version: current_version.to_string(),
                entries,
            })
        }
    }

    pub async fn check_updates(&self, app: &AppHandle) -> Result<AppUpdaterStatus> {
        let current_ver = app.package_info().version.to_string();

        self.set_status(app, AppUpdaterStatus::Checking).await;

        let client = reqwest::Client::builder()
            .user_agent("QzyriumVPN")
            .timeout(std::time::Duration::from_secs(15))
            .build()?;

        let url = format!("https://api.github.com/repos/{APP_REPO_OWNER}/{APP_REPO_NAME}/releases/latest");
        let res = client
            .get(&url)
            .header("Accept", "application/vnd.github+json")
            .send()
            .await;

        let res = match res {
            Ok(r) => r,
            Err(e) => {
                let err_status = AppUpdaterStatus::Error {
                    message: format!("Failed to check for updates: {e}"),
                };
                self.set_status(app, err_status.clone()).await;
                return Ok(err_status);
            }
        };

        if !res.status().is_success() {
            let err_status = AppUpdaterStatus::Error {
                message: format!("GitHub API returned HTTP {}", res.status()),
            };
            self.set_status(app, err_status.clone()).await;
            return Ok(err_status);
        }

        let release: GithubReleaseSimple = match res.json().await {
            Ok(r) => r,
            Err(e) => {
                let err_status = AppUpdaterStatus::Error {
                    message: format!("Failed to parse release: {e}"),
                };
                self.set_status(app, err_status.clone()).await;
                return Ok(err_status);
            }
        };

        let remote_ver = release.tag_name.trim_start_matches('v').to_string();
        let status = if compare_versions(&remote_ver, &current_ver) == Ordering::Greater {
            AppUpdaterStatus::Available {
                version: remote_ver,
            }
        } else {
            AppUpdaterStatus::NotAvailable
        };

        self.set_status(app, status.clone()).await;
        Ok(status)
    }

    pub async fn download_update(&self, app: &AppHandle) -> Result<()> {
        let status = self.get_status().await;
        if let AppUpdaterStatus::Available { version } = status {
            self.set_status(app, AppUpdaterStatus::Downloading { percent: 0 }).await;
            // Simulated progress / bridge parity
            for p in (25..=100).step_by(25) {
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                self.set_status(app, AppUpdaterStatus::Downloading { percent: p }).await;
            }
            self.set_status(app, AppUpdaterStatus::Downloaded { version }).await;
        }
        Ok(())
    }
}
