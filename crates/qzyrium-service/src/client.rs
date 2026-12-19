use crate::protocol::{CoreHandleInfo, ServiceRequest, ServiceResponse, ServiceStatus};
use anyhow::{bail, Result};
use qzyrium_core::models::CustomRuleItem;
use serde_json::Value;
use std::time::Duration;

#[cfg(windows)]
pub async fn send_request(req: &ServiceRequest, timeout: Duration) -> Result<ServiceResponse> {
    use crate::protocol::{read_framed_json, write_framed_json, SERVICE_PIPE_NAME};
    use anyhow::Context;
    use tokio::net::windows::named_pipe::ClientOptions;

    const ERROR_PIPE_BUSY: i32 = 231;

    tokio::time::timeout(timeout, async {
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

        write_framed_json(&mut client, req).await?;
        read_framed_json(&mut client).await
    })
    .await
    .context("Timed out waiting for Qzyrium TUN Service")?
}

#[cfg(not(windows))]
pub async fn send_request(_req: &ServiceRequest, _timeout: Duration) -> Result<ServiceResponse> {
    bail!("Qzyrium TUN Service is only supported on Windows")
}

async fn call<T>(
    req: &ServiceRequest,
    timeout: Duration,
    op: &str,
    extract: impl FnOnce(ServiceResponse) -> std::result::Result<T, ServiceResponse>,
) -> Result<T> {
    match send_request(req, timeout).await? {
        ServiceResponse::Error { message } => bail!("{}", message),
        resp => match extract(resp) {
            Ok(val) => Ok(val),
            Err(other) => bail!("Unexpected response to {}: {:?}", op, other),
        },
    }
}

pub async fn ping() -> Result<ServiceStatus> {
    call(&ServiceRequest::Ping, Duration::from_secs(3), "Ping", |r| {
        match r {
            ServiceResponse::Pong(status) => Ok(status),
            other => Err(other),
        }
    })
    .await
}

pub async fn status() -> Result<ServiceStatus> {
    call(
        &ServiceRequest::Status,
        Duration::from_secs(3),
        "Status",
        |r| match r {
            ServiceResponse::Status(status) => Ok(status),
            other => Err(other),
        },
    )
    .await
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
    call(&req, Duration::from_secs(20), "StartCore", |r| match r {
        ServiceResponse::CoreStarted(info) => Ok(info),
        other => Err(other),
    })
    .await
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
    call(&req, Duration::from_secs(20), "ReloadCore", |r| match r {
        ServiceResponse::CoreReloaded(info) => Ok(info),
        other => Err(other),
    })
    .await
}

pub async fn stop_core() -> Result<()> {
    call(
        &ServiceRequest::StopCore,
        Duration::from_secs(10),
        "StopCore",
        |r| match r {
            ServiceResponse::Stopped => Ok(()),
            other => Err(other),
        },
    )
    .await
}

pub async fn get_logs() -> Result<Vec<String>> {
    call(
        &ServiceRequest::GetLogs,
        Duration::from_secs(3),
        "GetLogs",
        |r| match r {
            ServiceResponse::Logs { lines } => Ok(lines),
            other => Err(other),
        },
    )
    .await
}
