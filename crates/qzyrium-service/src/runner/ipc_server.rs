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
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use tokio::sync::{watch, Mutex, Semaphore};
use tracing::{error, info, warn};

const MAX_CONCURRENT_IPC_CLIENTS: usize = 32;
const IPC_READ_TIMEOUT: Duration = Duration::from_secs(3);
const IPC_MUTATION_WAIT_TIMEOUT: Duration = Duration::from_secs(38);
const MAX_SYNC_GEO_FILE_BYTES: u64 = 80 * 1024 * 1024;

/// Opens a geo database source file without following leaf reparse points or allowing pipe
/// impersonation, then validates the ALREADY-OPEN handle (`FILE_TYPE_DISK`, non-reparse,
/// non-directory, fixed local volume path via `GetFinalPathNameByHandleW`, and size cap).
fn open_verified_local_geo_file(
    path: &std::path::Path,
) -> Result<Option<(std::fs::File, Option<std::time::SystemTime>)>> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{
        GetDriveTypeW, GetFileInformationByHandle, GetFileType, GetFinalPathNameByHandleW,
        BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_NAME_NORMALIZED, FILE_TYPE_DISK, SECURITY_ANONYMOUS,
        SECURITY_SQOS_PRESENT,
    };

    let open_res = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(
            FILE_FLAG_OPEN_REPARSE_POINT.0 | SECURITY_SQOS_PRESENT.0 | SECURITY_ANONYMOUS.0,
        )
        .open(path);
    let file = match open_res {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(e).with_context(|| format!("Failed to open geo file {}", path.display()));
        }
    };

    let handle = HANDLE(file.as_raw_handle());
    let file_type = unsafe { GetFileType(handle) };
    if file_type != FILE_TYPE_DISK {
        anyhow::bail!("Refusing non-disk geo source object: {}", path.display());
    }

    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    unsafe { GetFileInformationByHandle(handle, &mut info) }
        .with_context(|| format!("GetFileInformationByHandle failed for {}", path.display()))?;
    if (info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0) != 0 {
        anyhow::bail!(
            "Refusing symlink/reparse point geo source: {}",
            path.display()
        );
    }
    if (info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0) != 0 {
        return Ok(None);
    }

    // Verify the resolved final path on the open handle sits on a fixed local drive (never UNC/pipe).
    let mut wide_buf = vec![0u16; 1024];
    let final_len =
        unsafe { GetFinalPathNameByHandleW(handle, &mut wide_buf, FILE_NAME_NORMALIZED) };
    if final_len == 0 || final_len as usize >= wide_buf.len() {
        anyhow::bail!(
            "Failed to resolve final path for geo source: {}",
            path.display()
        );
    }
    let final_path = String::from_utf16_lossy(&wide_buf[..final_len as usize]);
    let rest = final_path
        .strip_prefix(r"\\?\")
        .ok_or_else(|| anyhow::anyhow!("Geo source final path is not a local volume path"))?;
    let bytes = rest.as_bytes();
    if bytes.len() < 3 || !bytes[0].is_ascii_alphabetic() || bytes[1] != b':' || bytes[2] != b'\\' {
        anyhow::bail!("Geo source resolved to non-local drive path");
    }
    let drive_root: Vec<u16> = format!("{}:\\\0", bytes[0] as char)
        .encode_utf16()
        .collect();
    const DRIVE_FIXED: u32 = 3;
    if unsafe { GetDriveTypeW(windows::core::PCWSTR(drive_root.as_ptr())) } != DRIVE_FIXED {
        anyhow::bail!("Geo source resolved to non-fixed drive");
    }

    let meta = file.metadata()?;
    if meta.len() > MAX_SYNC_GEO_FILE_BYTES {
        anyhow::bail!(
            "Geo source exceeds maximum size limit ({} bytes): {}",
            MAX_SYNC_GEO_FILE_BYTES,
            path.display()
        );
    }
    Ok(Some((file, meta.modified().ok())))
}

/// Copies an already-opened verified geo source handle into `dst` atomically without reopening `src`.
fn sync_verified_geo_handle(
    src_file: &mut std::fs::File,
    src_mtime: Option<std::time::SystemTime>,
    dst: &std::path::Path,
) -> Result<bool> {
    use std::io::{Read, Write};

    let needs_copy = match std::fs::symlink_metadata(dst) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
        Err(e) => return Err(e.into()),
        Ok(dst_meta) => {
            crate::security::reject_reparse_point(dst)?;
            dst_meta.len() == 0
                || matches!((src_mtime, dst_meta.modified().ok()), (Some(s), Some(d)) if s > d)
        }
    };
    if !needs_copy {
        return Ok(false);
    }

    let parent = dst
        .parent()
        .ok_or_else(|| anyhow::anyhow!("Geo destination has no parent directory"))?;
    std::fs::create_dir_all(parent)?;
    let tmp_name = format!(
        ".{}.sync.{}.tmp",
        dst.file_name().and_then(|n| n.to_str()).unwrap_or("geo"),
        std::process::id()
    );
    let tmp_path = parent.join(tmp_name);
    let _ = std::fs::remove_file(&tmp_path);

    let copy_res = (|| -> Result<()> {
        let mut tmp_file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)?;
        let mut limited = src_file.take(MAX_SYNC_GEO_FILE_BYTES + 1);
        let written = std::io::copy(&mut limited, &mut tmp_file)?;
        if written > MAX_SYNC_GEO_FILE_BYTES {
            anyhow::bail!("Geo source exceeded size limit during copy");
        }
        tmp_file.flush()?;
        let _ = tmp_file.sync_all();
        drop(tmp_file);
        if let Some(mtime) = src_mtime {
            if let Ok(f) = std::fs::OpenOptions::new().write(true).open(&tmp_path) {
                let _ = f.set_modified(mtime);
            }
        }
        // Replace target atomically on Windows via MoveFileExW(MOVEFILE_REPLACE_EXISTING).
        let src_w: Vec<u16> = tmp_path.as_os_str().encode_wide_nul();
        let dst_w: Vec<u16> = dst.as_os_str().encode_wide_nul();
        unsafe {
            windows::Win32::Storage::FileSystem::MoveFileExW(
                windows::core::PCWSTR(src_w.as_ptr()),
                windows::core::PCWSTR(dst_w.as_ptr()),
                windows::Win32::Storage::FileSystem::MOVEFILE_REPLACE_EXISTING
                    | windows::Win32::Storage::FileSystem::MOVEFILE_WRITE_THROUGH,
            )
        }
        .with_context(|| format!("Failed to replace geo file {}", dst.display()))?;
        Ok(())
    })();

    if copy_res.is_err() {
        let _ = std::fs::remove_file(&tmp_path);
    }
    copy_res?;
    Ok(true)
}

trait OsStrWideExt {
    fn encode_wide_nul(&self) -> Vec<u16>;
}

impl OsStrWideExt for std::ffi::OsStr {
    fn encode_wide_nul(&self) -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        self.encode_wide().chain(std::iter::once(0)).collect()
    }
}

fn validate_local_sync_geo_source_dir(raw: &str) -> Result<PathBuf> {
    use std::path::{Component, Prefix};
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        anyhow::bail!("Invalid SyncGeo source directory (empty path)");
    }
    if trimmed.starts_with(r"\\") || trimmed.starts_with("//") {
        anyhow::bail!("Invalid SyncGeo source directory (must be a local absolute path)");
    }
    if trimmed
        .split(['\\', '/'])
        .any(|seg| seg == "." || seg == "..")
    {
        anyhow::bail!("Invalid SyncGeo source directory (traversal segments are forbidden)");
    }
    let src = PathBuf::from(trimmed);
    if !src.is_absolute() {
        anyhow::bail!("Invalid SyncGeo source directory (must be a local absolute path)");
    }
    let mut comps = src.components();
    let Some(Component::Prefix(prefix)) = comps.next() else {
        anyhow::bail!("Invalid SyncGeo source directory (must start with a local drive letter)");
    };
    let drive_letter = match prefix.kind() {
        Prefix::Disk(letter) => letter,
        _ => anyhow::bail!("Invalid SyncGeo source directory (non-disk prefix is forbidden)"),
    };
    if !matches!(comps.next(), Some(Component::RootDir)) {
        anyhow::bail!("Invalid SyncGeo source directory (drive-relative paths are forbidden)");
    }
    let mut normal_count = 0usize;
    for comp in comps {
        match comp {
            Component::Normal(_) => normal_count += 1,
            _ => {
                anyhow::bail!("Invalid SyncGeo source directory (traversal segments are forbidden)")
            }
        }
    }
    if normal_count == 0 {
        anyhow::bail!("Invalid SyncGeo source directory (drive root is forbidden)");
    }
    // Verify the drive is a fixed local volume (reject network/SMB/WebDAV/removable roots).
    let root_wide: Vec<u16> = format!("{}:\\\0", drive_letter as char)
        .encode_utf16()
        .collect();
    let drive_type = unsafe {
        windows::Win32::Storage::FileSystem::GetDriveTypeW(windows::core::PCWSTR(
            root_wide.as_ptr(),
        ))
    };
    const DRIVE_FIXED: u32 = 3;
    if drive_type != DRIVE_FIXED {
        anyhow::bail!("Invalid SyncGeo source directory (drive is not a fixed local disk)");
    }
    Ok(src)
}

fn reject_reparse_points_with_ancestors(src: &std::path::Path) -> Result<()> {
    let mut cur = Some(src);
    while let Some(dir) = cur {
        // Stop before the drive root (e.g. `C:\`) which has no parent and cannot be a junction.
        if dir.parent().is_none() {
            break;
        }
        crate::security::reject_reparse_point(dir)?;
        cur = dir.parent();
    }
    Ok(())
}

fn create_secured_pipe(
    pipe_name: &str,
    sddl: &str,
    first_instance: bool,
) -> Result<NamedPipeServer> {
    let sd = OwnedSecurityDescriptor::from_sddl(sddl)
        .context("Failed to create pipe security descriptor")?;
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

const MUTATION_PENDING: u8 = 0;
const MUTATION_COMPLETED: u8 = 1;
const MUTATION_ABANDONED: u8 = 2;

#[derive(Clone)]
struct MutationCancel {
    abandoned: Arc<AtomicBool>,
    state: Arc<AtomicU8>,
}

impl MutationCancel {
    fn new() -> (Self, Arc<AtomicBool>, Arc<AtomicU8>) {
        let abandoned = Arc::new(AtomicBool::new(false));
        let state = Arc::new(AtomicU8::new(MUTATION_PENDING));
        (
            Self {
                abandoned: abandoned.clone(),
                state: state.clone(),
            },
            abandoned,
            state,
        )
    }

    fn is_abandoned(&self) -> bool {
        self.abandoned.load(Ordering::Acquire)
    }

    /// Atomically commit mutation completion before returning the response.
    /// Returns `false` if the IPC caller already timed out and claimed abandonment.
    fn try_complete(&self) -> bool {
        self.state
            .compare_exchange(
                MUTATION_PENDING,
                MUTATION_COMPLETED,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
    }
}

/// Run a core state mutation in a detached non-cancellable task so an IPC timeout never
/// drops a live `Child` mid-start/stop without `graceful_teardown_tun()`.
///
/// On timeout, marks `abandoned = true` and transitions state to `MUTATION_ABANDONED` so
/// the detached worker can abort early or stop any newly spawned core instead of leaving
/// an orphaned Mihomo running with a `runtime_secret` the client never received.
async fn run_detached_mutation<F, Fut>(
    timeout: Duration,
    label: &'static str,
    make_fut: F,
) -> ServiceResponse
where
    F: FnOnce(MutationCancel) -> Fut,
    Fut: Future<Output = ServiceResponse> + Send + 'static,
{
    let (cancel, abandoned, state) = MutationCancel::new();
    let mut op = tokio::spawn(make_fut(cancel));
    match tokio::time::timeout(timeout, &mut op).await {
        Ok(Ok(resp)) => resp,
        Ok(Err(join_err)) => ServiceResponse::Error {
            message: format!("Core {label} task failed: {join_err}"),
        },
        Err(_) => {
            abandoned.store(true, Ordering::Release);
            if state
                .compare_exchange(
                    MUTATION_PENDING,
                    MUTATION_ABANDONED,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                )
                .is_ok()
            {
                ServiceResponse::Error {
                    message: format!("Timed out waiting for core {label}"),
                }
            } else {
                // Worker already committed MUTATION_COMPLETED right as the timeout fired;
                // deliver its response rather than returning a spurious timeout error.
                match op.await {
                    Ok(resp) => resp,
                    Err(join_err) => ServiceResponse::Error {
                        message: format!("Core {label} task failed: {join_err}"),
                    },
                }
            }
        }
    }
}

async fn handle_pipe_client(
    mut pipe: NamedPipeServer,
    root: Arc<PathBuf>,
    manager: Arc<Mutex<CoreManager>>,
    logs: Arc<Mutex<VecDeque<String>>>,
    status_snapshot: Arc<RwLock<ServiceStatus>>,
    shutdown_flag: Arc<AtomicBool>,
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
            let shutdown = shutdown_flag.clone();
            run_detached_mutation(IPC_MUTATION_WAIT_TIMEOUT, "startup", move |cancel| async move {
                let mut guard = mgr.lock().await;
                if shutdown.load(Ordering::Acquire) {
                    return ServiceResponse::Error {
                        message: "Core startup cancelled due to service shutdown".to_string(),
                    };
                }
                if cancel.is_abandoned() {
                    return ServiceResponse::Error {
                        message: "Core startup cancelled after IPC timeout".to_string(),
                    };
                }
                match guard
                    .start_or_restart(
                        &profile_yaml,
                        settings,
                        &custom_rules,
                        &cancel.abandoned,
                        &shutdown,
                    )
                    .await
                {
                    Ok(info) => {
                        if !cancel.try_complete() {
                            warn!(
                                "Core startup finished after IPC timeout; stopping orphaned core (pid {})",
                                info.pid
                            );
                            guard.stop_core().await;
                            return ServiceResponse::Error {
                                message: "Timed out waiting for core startup".to_string(),
                            };
                        }
                        if shutdown.load(Ordering::Acquire) {
                            warn!(
                                "Core startup finished during service shutdown; stopping core (pid {})",
                                info.pid
                            );
                            guard.stop_core().await;
                            return ServiceResponse::Error {
                                message: "Core startup cancelled due to service shutdown".to_string(),
                            };
                        }
                        ServiceResponse::CoreStarted(info)
                    }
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
            let shutdown = shutdown_flag.clone();
            run_detached_mutation(IPC_MUTATION_WAIT_TIMEOUT, "reload", move |cancel| async move {
                let mut guard = mgr.lock().await;
                if shutdown.load(Ordering::Acquire) {
                    return ServiceResponse::Error {
                        message: "Core reload cancelled due to service shutdown".to_string(),
                    };
                }
                if cancel.is_abandoned() {
                    return ServiceResponse::Error {
                        message: "Core reload cancelled after IPC timeout".to_string(),
                    };
                }
                let prev_identity = guard.running_identity();
                match guard
                    .reload_core(
                        &profile_yaml,
                        settings,
                        &custom_rules,
                        &cancel.abandoned,
                        &shutdown,
                    )
                    .await
                {
                    Ok(info) => {
                        if !cancel.try_complete() {
                            let same_running_core =
                                prev_identity.as_ref() == Some(&(info.pid, info.secret.clone()));
                            if !same_running_core {
                                warn!(
                                    "Core reload spawned new process (pid {}) after IPC timeout; stopping orphaned core",
                                    info.pid
                                );
                                guard.stop_core().await;
                            } else {
                                warn!(
                                    "In-place hot reload finished after IPC timeout; leaving existing core (pid {}) intact",
                                    info.pid
                                );
                            }
                            return ServiceResponse::Error {
                                message: "Timed out waiting for core reload".to_string(),
                            };
                        }
                        if shutdown.load(Ordering::Acquire) {
                            warn!(
                                "Core reload finished during service shutdown; stopping core (pid {})",
                                info.pid
                            );
                            guard.stop_core().await;
                            return ServiceResponse::Error {
                                message: "Core reload cancelled due to service shutdown".to_string(),
                            };
                        }
                        ServiceResponse::CoreReloaded(info)
                    }
                    Err(e) => ServiceResponse::Error {
                        message: format!("{:#}", e),
                    },
                }
            })
            .await
        }
        ServiceRequest::StopCore => {
            let mgr = manager.clone();
            run_detached_mutation(Duration::from_secs(12), "stop", move |cancel| async move {
                let mut guard = mgr.lock().await;
                guard.stop_core().await;
                let _ = cancel.try_complete();
                ServiceResponse::Stopped
            })
            .await
        }
        ServiceRequest::SyncGeo { source_dir } => {
            match validate_local_sync_geo_source_dir(&source_dir) {
                Err(err) => ServiceResponse::Error {
                    message: format!("{err}"),
                },
                Ok(src) => {
                    let root_dir = root.clone();
                    // Never hold `CoreManager`'s mutex while reading from a user-writable
                    // directory: a stalled or raced I/O operation must never deadlock
                    // StartCore/ReloadCore/StopCore or graceful service shutdown.
                    run_detached_mutation(
                        Duration::from_secs(15),
                        "sync_geo",
                        move |cancel| async move {
                            if cancel.is_abandoned() {
                                return ServiceResponse::Error {
                                    message: "Geo sync cancelled after IPC timeout".to_string(),
                                };
                            }
                            let cancel_bg = cancel.clone();
                            let res = tokio::task::spawn_blocking(move || -> Result<usize> {
                                reject_reparse_points_with_ancestors(&src)?;
                                let src_meta =
                                    std::fs::symlink_metadata(&src).with_context(|| {
                                        format!("Geo source dir inaccessible: {}", src.display())
                                    })?;
                                if !src_meta.is_dir() {
                                    anyhow::bail!(
                                        "Geo source path is not a directory: {}",
                                        src.display()
                                    );
                                }
                                let run_dir = root_dir.join("run");
                                crate::security::reject_reparse_point(&run_dir)?;
                                let mut copied = 0usize;
                                for name in qzyrium_core::geo::GEO_FILES {
                                    if cancel_bg.is_abandoned() {
                                        anyhow::bail!("Geo sync cancelled after IPC timeout");
                                    }
                                    let (opened, dst_name) =
                                        if name.eq_ignore_ascii_case("country.mmdb") {
                                            let upper = open_verified_local_geo_file(
                                                &src.join("Country.mmdb"),
                                            )?;
                                            if upper.is_some() {
                                                (upper, "Country.mmdb")
                                            } else {
                                                (
                                                    open_verified_local_geo_file(
                                                        &src.join("country.mmdb"),
                                                    )?,
                                                    "Country.mmdb",
                                                )
                                            }
                                        } else {
                                            (open_verified_local_geo_file(&src.join(name))?, *name)
                                        };
                                    let Some((mut src_file, src_mtime)) = opened else {
                                        continue;
                                    };
                                    let d = run_dir.join(dst_name);
                                    if sync_verified_geo_handle(&mut src_file, src_mtime, &d)? {
                                        copied += 1;
                                    }
                                }
                                if copied > 0 {
                                    crate::security::lock_admin_only_dir(&run_dir)?;
                                }
                                Ok(copied)
                            })
                            .await;
                            let _ = cancel.try_complete();
                            match res {
                                Ok(Ok(copied)) => ServiceResponse::GeoSynced { copied },
                                Ok(Err(e)) => ServiceResponse::Error {
                                    message: format!("Failed to sync geo resources: {e:#}"),
                                },
                                Err(e) => ServiceResponse::Error {
                                    message: format!("Geo sync task panicked: {e}"),
                                },
                            }
                        },
                    )
                    .await
                }
            }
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
    let sddl = pipe_sddl_for_owner(manifest.owner_sid.as_deref())?;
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
        direct_probe_port: None,
        mihomo_version: None,
    }));
    let root_arc = Arc::new(root.clone());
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
    let shutdown_flag = Arc::new(AtomicBool::new(*shutdown_rx.borrow()));

    if !shutdown_flag.load(Ordering::Acquire) {
        loop {
            tokio::select! {
                res = shutdown_rx.changed() => {
                    if res.is_err() || *shutdown_rx.borrow() {
                        shutdown_flag.store(true, Ordering::Release);
                        break;
                    }
                }
                conn = server.connect() => {
                    if let Err(err) = conn {
                        warn!("Named pipe connect error: {}", err);
                        tokio::select! {
                            res = shutdown_rx.changed() => {
                                if res.is_err() || *shutdown_rx.borrow() {
                                    shutdown_flag.store(true, Ordering::Release);
                                    break;
                                }
                            }
                            _ = tokio::time::sleep(Duration::from_millis(100)) => {}
                        }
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
                                            shutdown_flag.store(true, Ordering::Release);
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
                            let root_ref = root_arc.clone();
                            let mgr = manager.clone();
                            let logs_ref = logs.clone();
                            let snap_ref = status_snapshot.clone();
                            let shutdown_ref = shutdown_flag.clone();
                            tokio::spawn(async move {
                                let _permit = permit;
                                handle_pipe_client(
                                    connected,
                                    root_ref,
                                    mgr,
                                    logs_ref,
                                    snap_ref,
                                    shutdown_ref,
                                )
                                .await;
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
    }

    shutdown_flag.store(true, Ordering::Release);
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

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::Notify;

    #[tokio::test]
    async fn run_detached_mutation_marks_abandoned_and_triggers_cleanup_on_timeout() {
        let cleaned_up = Arc::new(AtomicBool::new(false));
        let observed_abandoned = Arc::new(AtomicBool::new(false));
        let done = Arc::new(Notify::new());

        let cleaned_bg = cleaned_up.clone();
        let observed_bg = observed_abandoned.clone();
        let done_bg = done.clone();

        let resp = run_detached_mutation(
            Duration::from_millis(40),
            "startup",
            move |cancel| async move {
                tokio::time::sleep(Duration::from_millis(120)).await;
                observed_bg.store(cancel.is_abandoned(), Ordering::SeqCst);
                if !cancel.try_complete() {
                    cleaned_bg.store(true, Ordering::SeqCst);
                }
                done_bg.notify_one();
                ServiceResponse::Stopped
            },
        )
        .await;

        match resp {
            ServiceResponse::Error { message } => {
                assert!(
                    message.contains("Timed out waiting for core startup"),
                    "unexpected error message: {message}"
                );
            }
            other => panic!("expected timeout Error, got {other:?}"),
        }

        tokio::time::timeout(Duration::from_secs(2), done.notified())
            .await
            .expect("detached worker must finish cleanup");
        assert!(
            observed_abandoned.load(Ordering::SeqCst),
            "detached worker must observe abandoned=true after timeout"
        );
        assert!(
            cleaned_up.load(Ordering::SeqCst),
            "detached worker must run orphan cleanup when try_complete() fails"
        );
    }

    #[tokio::test]
    async fn run_detached_mutation_returns_result_when_completed_in_time() {
        let resp =
            run_detached_mutation(Duration::from_secs(1), "stop", move |cancel| async move {
                assert!(!cancel.is_abandoned());
                assert!(cancel.try_complete());
                ServiceResponse::Stopped
            })
            .await;

        assert!(matches!(resp, ServiceResponse::Stopped));
    }

    #[test]
    fn sync_geo_source_dir_rejects_mixed_slash_unc_device_and_traversal() {
        for bad in [
            "",
            "   ",
            r"\\attacker\share",
            "//attacker/share",
            r"\/attacker\share",
            r"/\attacker\share",
            r"\/?\C:\foo",
            r"\\?\C:\foo",
            r"\\.\pipe\foo",
            "C:relative",
            r"C:\",
            r"C:\a\..\b",
            r"C:\a\.\b",
        ] {
            assert!(
                validate_local_sync_geo_source_dir(bad).is_err(),
                "expected SyncGeo source path {bad:?} to be rejected"
            );
        }
        let temp = std::env::temp_dir();
        assert!(
            validate_local_sync_geo_source_dir(temp.to_str().unwrap()).is_ok(),
            "expected local temp dir {:?} to be accepted",
            temp
        );
    }
}
