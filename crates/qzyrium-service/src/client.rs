use crate::protocol::{CoreHandleInfo, ServiceRequest, ServiceResponse, ServiceStatus};
use anyhow::{bail, Result};
use qzyrium_core::models::CustomRuleItem;
use serde_json::Value;
use std::time::Duration;

#[cfg(windows)]
pub async fn send_request(req: &ServiceRequest, timeout: Duration) -> Result<ServiceResponse> {
    use crate::protocol::{MAX_IPC_MESSAGE_BYTES, SERVICE_PIPE_NAME};
    use anyhow::Context;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::windows::named_pipe::ClientOptions;

    const ERROR_PIPE_BUSY: i32 = 231;

    let payload = serde_json::to_vec(req)?;
    if payload.len() > MAX_IPC_MESSAGE_BYTES {
        bail!("Service IPC request exceeds 16 MiB limit");
    }

    tokio::time::timeout(timeout, async move {
        let mut client = {
            let mut attempts = 0u32;
            loop {
                match ClientOptions::new().open(SERVICE_PIPE_NAME) {
                    Ok(c) => break c,
                    Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) && attempts < 30 => {
                        attempts += 1;
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                    Err(e) => {
                        return Err(e).context("Failed to connect to Qzyrium TUN Service pipe");
                    }
                }
            }
        };

        let len_prefix = (payload.len() as u32).to_le_bytes();
        client.write_all(&len_prefix).await?;
        client.write_all(&payload).await?;
        client.flush().await?;

        let mut resp_len_buf = [0u8; 4];
        client.read_exact(&mut resp_len_buf).await?;
        let resp_len = u32::from_le_bytes(resp_len_buf) as usize;
        if resp_len == 0 || resp_len > MAX_IPC_MESSAGE_BYTES {
            bail!("Invalid response frame length from TUN service: {}", resp_len);
        }
        let mut resp_bytes = vec![0u8; resp_len];
        client.read_exact(&mut resp_bytes).await?;
        let resp: ServiceResponse =
            serde_json::from_slice(&resp_bytes).context("Invalid JSON response from TUN service")?;
        Ok(resp)
    })
    .await
    .context("Timed out waiting for Qzyrium TUN Service")?
}

#[cfg(not(windows))]
pub async fn send_request(_req: &ServiceRequest, _timeout: Duration) -> Result<ServiceResponse> {
    bail!("Qzyrium TUN Service is only supported on Windows")
}

pub async fn ping() -> Result<ServiceStatus> {
    match send_request(&ServiceRequest::Ping, Duration::from_secs(3)).await? {
        ServiceResponse::Pong(status) => Ok(status),
        ServiceResponse::Error { message } => bail!("Service error: {}", message),
        other => bail!("Unexpected response to Ping: {:?}", other),
    }
}

pub async fn status() -> Result<ServiceStatus> {
    match send_request(&ServiceRequest::Status, Duration::from_secs(3)).await? {
        ServiceResponse::Status(status) => Ok(status),
        ServiceResponse::Error { message } => bail!("Service error: {}", message),
        other => bail!("Unexpected response to Status: {:?}", other),
    }
}

pub async fn start_core(
    profile_yaml: String,
    settings: Value,
    custom_rules: Vec<CustomRuleItem>,
) -> Result<CoreHandleInfo> {
    let req = ServiceRequest::StartCore {
        profile_yaml,
        settings,
        custom_rules,
    };
    match send_request(&req, Duration::from_secs(20)).await? {
        ServiceResponse::CoreStarted(info) => Ok(info),
        ServiceResponse::Error { message } => bail!("{}", message),
        other => bail!("Unexpected response to StartCore: {:?}", other),
    }
}

pub async fn reload_core(
    profile_yaml: String,
    settings: Value,
    custom_rules: Vec<CustomRuleItem>,
) -> Result<CoreHandleInfo> {
    let req = ServiceRequest::ReloadCore {
        profile_yaml,
        settings,
        custom_rules,
    };
    match send_request(&req, Duration::from_secs(20)).await? {
        ServiceResponse::CoreReloaded(info) => Ok(info),
        ServiceResponse::Error { message } => bail!("{}", message),
        other => bail!("Unexpected response to ReloadCore: {:?}", other),
    }
}

pub async fn stop_core() -> Result<()> {
    match send_request(&ServiceRequest::StopCore, Duration::from_secs(10)).await? {
        ServiceResponse::Stopped => Ok(()),
        ServiceResponse::Error { message } => bail!("{}", message),
        other => bail!("Unexpected response to StopCore: {:?}", other),
    }
}

pub async fn get_logs() -> Result<Vec<String>> {
    match send_request(&ServiceRequest::GetLogs, Duration::from_secs(3)).await? {
        ServiceResponse::Logs { lines } => Ok(lines),
        ServiceResponse::Error { message } => bail!("{}", message),
        other => bail!("Unexpected response to GetLogs: {:?}", other),
    }
}
