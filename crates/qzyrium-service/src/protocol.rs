use qzyrium_core::models::CustomRuleItem;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const SERVICE_NAME: &str = "QzyriumTunService";
pub const SERVICE_DISPLAY_NAME: &str = "Qzyrium VPN TUN Service";
pub const SERVICE_DESCRIPTION: &str =
    "Privileged TUN core manager for Qzyrium VPN (runs Mihomo safely without elevating the UI).";
pub const SERVICE_PIPE_NAME: &str = r"\\.\pipe\QzyriumTunServiceV1";
pub const PROTOCOL_VERSION: u32 = 1;
/// Monotonic revision of the `qzyrium-service` runtime/security implementation.
/// Bump ONLY when `qzyrium-service` itself changes so UI-only desktop releases do not
/// trigger unnecessary UAC reinstall prompts for an already compatible TUN service.
pub const SERVICE_REVISION: u32 = 4;
pub const MAX_IPC_MESSAGE_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceManifest {
    pub protocol_version: u32,
    pub service_version: String,
    pub mihomo_sha256: String,
    pub owner_sid: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceStatus {
    pub protocol_version: u32,
    #[serde(default)]
    pub service_revision: u32,
    pub service_version: String,
    pub mihomo_sha256: String,
    pub core_running: bool,
    pub core_pid: Option<u32>,
    pub controller_port: Option<u16>,
    pub mixed_port: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direct_probe_port: Option<u16>,
    pub mihomo_version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoreHandleInfo {
    pub pid: u32,
    pub controller_port: u16,
    pub mixed_port: u16,
    pub secret: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direct_probe_port: Option<u16>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum ServiceRequest {
    Ping,
    Status,
    StartCore {
        profile_yaml: String,
        settings: Value,
        #[serde(default)]
        custom_rules: Vec<CustomRuleItem>,
    },
    ReloadCore {
        profile_yaml: String,
        settings: Value,
        #[serde(default)]
        custom_rules: Vec<CustomRuleItem>,
    },
    StopCore,
    GetLogs,
    SyncGeo {
        source_dir: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ServiceResponse {
    Pong(ServiceStatus),
    Status(ServiceStatus),
    CoreStarted(CoreHandleInfo),
    CoreReloaded(CoreHandleInfo),
    Stopped,
    Logs { lines: Vec<String> },
    GeoSynced { copied: usize },
    Error { message: String },
}

/// Write a 4-byte little-endian length-prefixed JSON frame, enforcing `MAX_IPC_MESSAGE_BYTES`.
pub async fn write_framed_json<W, T>(writer: &mut W, value: &T) -> anyhow::Result<()>
where
    W: tokio::io::AsyncWrite + Unpin,
    T: Serialize + ?Sized,
{
    use anyhow::bail;
    use tokio::io::AsyncWriteExt;

    let payload = serde_json::to_vec(value)?;
    if payload.is_empty() || payload.len() > MAX_IPC_MESSAGE_BYTES {
        bail!("Service IPC message exceeds 16 MiB limit");
    }
    writer
        .write_all(&(payload.len() as u32).to_le_bytes())
        .await?;
    writer.write_all(&payload).await?;
    writer.flush().await?;
    Ok(())
}

/// Read a 4-byte little-endian length-prefixed JSON frame, enforcing `MAX_IPC_MESSAGE_BYTES`.
pub async fn read_framed_json<R, T>(reader: &mut R) -> anyhow::Result<T>
where
    R: tokio::io::AsyncRead + Unpin,
    T: serde::de::DeserializeOwned,
{
    use anyhow::{bail, Context};
    use tokio::io::AsyncReadExt;

    let mut len_buf = [0u8; 4];
    reader.read_exact(&mut len_buf).await?;
    let len = u32::from_le_bytes(len_buf) as usize;
    if len == 0 || len > MAX_IPC_MESSAGE_BYTES {
        bail!("Invalid IPC frame length: {}", len);
    }
    let mut buf = Vec::with_capacity(len.min(64 * 1024));
    let n = reader.take(len as u64).read_to_end(&mut buf).await?;
    if n != len {
        bail!(
            "Unexpected EOF reading IPC frame (expected {} bytes, got {})",
            len,
            n
        );
    }
    serde_json::from_slice(&buf).context("Invalid JSON frame on service IPC")
}

impl ServiceStatus {
    /// Returns true if the running TUN service matches the required IPC protocol and
    /// service binary revision (regardless of UI-only `service_version` bumps).
    pub fn is_compatible_revision(&self) -> bool {
        self.protocol_version == PROTOCOL_VERSION && self.service_revision == SERVICE_REVISION
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_status_revision_compat_upgrades_legacy_and_skips_ui_only_bumps() {
        // Legacy 0.2.4 payload without `serviceRevision` deserializes to 0 -> triggers one-time upgrade.
        let legacy_json = r#"{
            "protocolVersion": 1,
            "serviceVersion": "0.2.4",
            "mihomoSha256": "abc",
            "coreRunning": false,
            "corePid": null,
            "controllerPort": null,
            "mixedPort": null,
            "mihomoVersion": null
        }"#;
        let legacy: ServiceStatus = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(legacy.service_revision, 0);
        assert!(!legacy.is_compatible_revision());

        // Older revisions are incompatible with the current revision so upgrades refresh the service.
        let prev_rev = ServiceStatus {
            protocol_version: PROTOCOL_VERSION,
            service_revision: SERVICE_REVISION - 1,
            service_version: "0.4.0".to_string(),
            mihomo_sha256: "abc".to_string(),
            core_running: false,
            core_pid: None,
            controller_port: None,
            mixed_port: None,
            direct_probe_port: None,
            mihomo_version: None,
        };
        assert!(!prev_rev.is_compatible_revision());

        // Matching protocol + revision stays compatible across UI-only app version bumps (e.g. 0.4.0 -> 0.4.1).
        let current = ServiceStatus {
            protocol_version: PROTOCOL_VERSION,
            service_revision: SERVICE_REVISION,
            service_version: "0.2.5".to_string(),
            mihomo_sha256: "abc".to_string(),
            core_running: false,
            core_pid: None,
            controller_port: None,
            mixed_port: None,
            direct_probe_port: None,
            mihomo_version: None,
        };
        assert!(current.is_compatible_revision());
    }
}
