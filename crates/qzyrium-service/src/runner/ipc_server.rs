use super::core_manager::{CoreManager, MAX_LOG_LINES};
use crate::protocol::{
    read_framed_json, write_framed_json, ServiceRequest, ServiceResponse, ServiceStatus,
    PROTOCOL_VERSION, SERVICE_REVISION,
};
use crate::security::{load_manifest, pipe_sddl_for_owner, OwnedSecurityDescriptor};
use anyhow::{Context, Result};
use std::collections::VecDeque;
use std::future::Future;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use tokio::sync::{watch, Mutex, Semaphore};
use tracing::{error, info, warn};

const MAX_CONCURRENT_IPC_CLIENTS: usize = 32;
const IPC_READ_TIMEOUT: Duration = Duration::from_secs(3);
const IPC_MUTATION_WAIT_TIMEOUT: Duration = Duration::from_secs(38);

fn create_secured_pipe(
    pipe_name: &str,
    sddl: &str,
    first_instance: bool,
) -> Result<NamedPipeServer> {
    let sd =
        OwnedSecurityDescriptor::from_sddl(sddl).context("Failed to create pipe security descriptor")?;
    let mut sa = sd.security_attributes();
    let mut opts = ServerOptions::new();
    opts.first_pipe_instance(first_instance)
        .reject_remote_clients(true);
    unsafe { opts.create_with_security_attributes_raw(pipe_name, &mut sa as *mut _ as *mut _) }
        .context("Failed to create Qzyrium TUN Service named pipe")
}

fn read_status_nonblocking(
    manager: &Arc<Mutex<CoreManager>>,
    status_snapshot: &Arc<RwLock<ServiceStatus>>,
) -> ServiceStatus {
    if let Ok(mut mgr) = manager.try_lock() {
        mgr.status()
    } else {
        status_snapshot
            .read()
            .map(|g| g.clone())
            .unwrap_or_else(|e| e.into_inner().clone())
    }
}

/// Run a core state mutation in a detached non-cancellable task so an IPC timeout never
/// drops a live `Child` mid-start/stop without `graceful_teardown_tun()`.
async fn run_detached_mutation<F>(timeout: Duration, label: &'static str, fut: F) -> ServiceResponse
where
    F: Future<Output = ServiceResponse> + Send + 'static,
{
    let op = tokio::spawn(fut);
    match tokio::time::timeout(timeout, op).await {
        Ok(Ok(resp)) => resp,
        Ok(Err(join_err)) => ServiceResponse::Error {
            message: format!("Core {label} task failed: {join_err}"),
        },
        Err(_) => ServiceResponse::Error {
            message: format!("Timed out waiting for core {label}"),
        },
    }
}

async fn handle_pipe_client(
    mut pipe: NamedPipeServer,
    manager: Arc<Mutex<CoreManager>>,
    logs: Arc<Mutex<VecDeque<String>>>,
    status_snapshot: Arc<RwLock<ServiceStatus>>,
) {
    let req_res: Result<ServiceRequest> =
        tokio::time::timeout(IPC_READ_TIMEOUT, read_framed_json(&mut pipe))
            .await
            .unwrap_or_else(|_| Err(anyhow::anyhow!("IPC client read timed out")));

    let req = match req_res {
        Ok(req) => req,
        Err(err) => {
            warn!("TUN service IPC read error: {}", err);
            let _ = pipe.disconnect();
            return;
        }
    };

    let resp = match req {
        ServiceRequest::Ping => {
            ServiceResponse::Pong(read_status_nonblocking(&manager, &status_snapshot))
        }
        ServiceRequest::Status => {
            ServiceResponse::Status(read_status_nonblocking(&manager, &status_snapshot))
        }
        ServiceRequest::GetLogs => {
            let lines = logs.lock().await.iter().cloned().collect();
            ServiceResponse::Logs { lines }
        }
        ServiceRequest::StartCore {
            profile_yaml,
            settings,
            custom_rules,
        } => {
            let mgr = manager.clone();
            run_detached_mutation(IPC_MUTATION_WAIT_TIMEOUT, "startup", async move {
                let mut guard = mgr.lock().await;
                match guard
                    .start_or_restart(&profile_yaml, settings, &custom_rules)
                    .await
                {
                    Ok(info) => ServiceResponse::CoreStarted(info),
                    Err(e) => ServiceResponse::Error {
                        message: format!("{:#}", e),
                    },
                }
            })
            .await
        }
        ServiceRequest::ReloadCore {
            profile_yaml,
            settings,
            custom_rules,
        } => {
            let mgr = manager.clone();
            run_detached_mutation(IPC_MUTATION_WAIT_TIMEOUT, "reload", async move {
                let mut guard = mgr.lock().await;
                match guard
                    .reload_core(&profile_yaml, settings, &custom_rules)
                    .await
                {
                    Ok(info) => ServiceResponse::CoreReloaded(info),
                    Err(e) => ServiceResponse::Error {
                        message: format!("{:#}", e),
                    },
                }
            })
            .await
        }
        ServiceRequest::StopCore => {
            let mgr = manager.clone();
            run_detached_mutation(Duration::from_secs(12), "stop", async move {
                let mut guard = mgr.lock().await;
                guard.stop_core().await;
                ServiceResponse::Stopped
            })
            .await
        }
    };

    let write_res: Result<()> = tokio::time::timeout(Duration::from_secs(5), async {
        write_framed_json(&mut pipe, &resp).await?;
        // Wait for the client to finish reading the response and close its end before
        // disconnecting the pipe — DisconnectNamedPipe discards unread kernel buffer bytes!
        let mut eof = [0u8; 1];
        let _ = tokio::time::timeout(Duration::from_secs(2), pipe.read(&mut eof)).await;
        Ok(())
    })
    .await
    .unwrap_or_else(|_| Err(anyhow::anyhow!("IPC response write timed out")));

    if let Err(err) = write_res {
        warn!("TUN service IPC write error: {}", err);
    }
    let _ = pipe.disconnect();
}

pub(super) async fn run_ipc_server_with_ready(
    root: PathBuf,
    pipe_name: &str,
    mut shutdown_rx: watch::Receiver<bool>,
    on_ready: Option<Box<dyn FnOnce() + Send>>,
) -> Result<()> {
    let manifest = load_manifest(&root).context("Failed to load service-manifest.json")?;
    let sddl = pipe_sddl_for_owner(manifest.owner_sid.as_deref());
    let logs = Arc::new(Mutex::new(VecDeque::with_capacity(MAX_LOG_LINES)));
    let status_snapshot = Arc::new(RwLock::new(ServiceStatus {
        protocol_version: PROTOCOL_VERSION,
        service_revision: SERVICE_REVISION,
        service_version: env!("CARGO_PKG_VERSION").to_string(),
        mihomo_sha256: manifest.mihomo_sha256.clone(),
        core_running: false,
        core_pid: None,
        controller_port: None,
        mixed_port: None,
        mihomo_version: None,
    }));
    let manager = Arc::new(Mutex::new(CoreManager::new(
        root,
        manifest.mihomo_sha256,
        logs.clone(),
        status_snapshot.clone(),
    )));

    let mut server = create_secured_pipe(pipe_name, &sddl, true)?;
    info!("Qzyrium TUN Service listening on {}", pipe_name);
    if let Some(cb) = on_ready {
        cb();
    }

    let permits = Arc::new(Semaphore::new(MAX_CONCURRENT_IPC_CLIENTS));

    loop {
        tokio::select! {
            res = shutdown_rx.changed() => {
                if res.is_err() || *shutdown_rx.borrow() {
                    break;
                }
            }
            conn = server.connect() => {
                if let Err(err) = conn {
                    warn!("Named pipe connect error: {}", err);
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                }
                let connected = server;
                // Never exit the accept loop via `?` on transient pipe creation errors,
                // because skipping shutdown cleanup would leave Wintun routes orphaned.
                server = loop {
                    match create_secured_pipe(pipe_name, &sddl, false) {
                        Ok(next) => break next,
                        Err(err) => {
                            error!("Failed to recreate named pipe instance: {:#}", err);
                            tokio::select! {
                                res = shutdown_rx.changed() => {
                                    if res.is_err() || *shutdown_rx.borrow() {
                                        drop(connected);
                                        info!("Qzyrium TUN Service stopping core...");
                                        manager.lock().await.stop_core().await;
                                        return Ok(());
                                    }
                                }
                                _ = tokio::time::sleep(Duration::from_millis(200)) => {}
                            }
                        }
                    }
                };
                match permits.clone().try_acquire_owned() {
                    Ok(permit) => {
                        let mgr = manager.clone();
                        let logs_ref = logs.clone();
                        let snap_ref = status_snapshot.clone();
                        tokio::spawn(async move {
                            let _permit = permit;
                            handle_pipe_client(connected, mgr, logs_ref, snap_ref).await;
                        });
                    }
                    Err(_) => {
                        warn!("Rejecting IPC client: concurrent client limit reached");
                        drop(connected);
                    }
                }
            }
        }
    }

    info!("Qzyrium TUN Service stopping core...");
    manager.lock().await.stop_core().await;
    Ok(())
}

pub async fn run_ipc_server(
    root: PathBuf,
    pipe_name: &str,
    shutdown_rx: watch::Receiver<bool>,
) -> Result<()> {
    run_ipc_server_with_ready(root, pipe_name, shutdown_rx, None).await
}
