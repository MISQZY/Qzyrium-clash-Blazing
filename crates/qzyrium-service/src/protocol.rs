use qzyrium_core::models::CustomRuleItem;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const SERVICE_NAME: &str = "QzyriumTunService";
pub const SERVICE_DISPLAY_NAME: &str = "Qzyrium VPN TUN Service";
pub const SERVICE_DESCRIPTION: &str =
    "Privileged TUN core manager for Qzyrium VPN (runs Mihomo safely without elevating the UI).";
pub const SERVICE_PIPE_NAME: &str = r"\\.\pipe\QzyriumTunServiceV1";
pub const PROTOCOL_VERSION: u32 = 1;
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
    pub service_version: String,
    pub mihomo_sha256: String,
    pub core_running: bool,
    pub core_pid: Option<u32>,
    pub controller_port: Option<u16>,
    pub mixed_port: Option<u16>,
    pub mihomo_version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoreHandleInfo {
    pub pid: u32,
    pub controller_port: u16,
    pub mixed_port: u16,
    pub secret: String,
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
    Error { message: String },
}
