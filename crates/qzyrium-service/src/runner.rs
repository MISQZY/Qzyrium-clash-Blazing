#[cfg(windows)]
mod imp {
    use crate::protocol::{
        read_framed_json, write_framed_json, CoreHandleInfo, ServiceRequest, ServiceResponse,
        ServiceStatus, PROTOCOL_VERSION, SERVICE_NAME, SERVICE_PIPE_NAME,
    };
    use crate::security::{
        load_manifest, pipe_sddl_for_owner, service_root_dir, verify_manifest_and_mihomo,
        KillOnCloseJob,
    };
    use anyhow::{bail, Context, Result};
    use qzyrium_core::atomic::write_atomic;
    use qzyrium_core::config_builder::ActiveConfigBuilder;
    use qzyrium_core::models::EffectiveCoreSummary;
    use qzyrium_core::process::{hidden_tokio_command, run_mihomo_config_test};
    use qzyrium_core::settings::{generate_controller_secret, validate_settings_value};
    use qzyrium_core::MihomoApiClient;
    use std::collections::VecDeque;
    use std::path::PathBuf;
    use std::sync::{Arc, OnceLock, RwLock};
    use std::time::Duration;
    use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, BufReader};
    use tokio::net::windows::named_pipe::ServerOptions;
    use tokio::process::Child;
    use tokio::sync::{oneshot, watch, Mutex, Semaphore};
    use tracing::{error, info, warn};
    use windows::core::{HSTRING, PWSTR};
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };
    use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
    use windows::Win32::System::Services::*;

    const MAX_LOG_LINES: usize = 500;
    const MAX_CONCURRENT_IPC_CLIENTS: usize = 32;
    const IPC_READ_TIMEOUT: Duration = Duration::from_secs(3);
    const IPC_MUTATION_WAIT_TIMEOUT: Duration = Duration::from_secs(38);

    static CORE_JOB: OnceLock<Result<KillOnCloseJob, String>> = OnceLock::new();

    fn assign_to_job(child: &Child) -> Result<()> {
        let job = CORE_JOB
            .get_or_init(|| KillOnCloseJob::new().map_err(|e| format!("{e:#}")))
            .as_ref()
            .map_err(|e| anyhow::anyhow!("{}", e))?;
        job.assign_child(child)
    }

    fn spawn_log_drain<R: AsyncRead + Unpin + Send + 'static>(
        reader: R,
        logs: Arc<Mutex<VecDeque<String>>>,
    ) {
        tokio::spawn(async move {
            let mut lines = BufReader::new(reader).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                CoreManager::push_log(&logs, line).await;
            }
        });
    }

    struct PreparedConfig {
        mihomo_bin: PathBuf,
        run_dir: PathBuf,
        candidate_path: PathBuf,
        config_path: PathBuf,
        rendered: String,
        effective: EffectiveCoreSummary,
    }

    struct RunningCore {
        child: Child,
        pid: u32,
        controller_port: u16,
        mixed_port: u16,
        secret: String,
        low_mem: bool,
    }

    struct CoreManager {
        root_dir: PathBuf,
        running: Option<RunningCore>,
        logs: Arc<Mutex<VecDeque<String>>>,
        status_snapshot: Arc<RwLock<ServiceStatus>>,
        mihomo_sha256: String,
        mihomo_version: Option<String>,
    }

    impl CoreManager {
        fn new(
            root_dir: PathBuf,
            mihomo_sha256: String,
            logs: Arc<Mutex<VecDeque<String>>>,
            status_snapshot: Arc<RwLock<ServiceStatus>>,
        ) -> Self {
            let mgr = Self {
                root_dir,
                running: None,
                logs,
                status_snapshot,
                mihomo_sha256,
                mihomo_version: None,
            };
            mgr.publish_snapshot();
            mgr
        }

        fn build_status(&self) -> ServiceStatus {
            ServiceStatus {
                protocol_version: PROTOCOL_VERSION,
                service_version: env!("CARGO_PKG_VERSION").to_string(),
                mihomo_sha256: self.mihomo_sha256.clone(),
                core_running: self.running.is_some(),
                core_pid: self.running.as_ref().map(|c| c.pid),
                controller_port: self.running.as_ref().map(|c| c.controller_port),
                mixed_port: self.running.as_ref().map(|c| c.mixed_port),
                mihomo_version: self.mihomo_version.clone(),
            }
        }

        fn publish_snapshot(&self) {
            if let Ok(mut guard) = self.status_snapshot.write() {
                *guard = self.build_status();
            }
        }

        async fn push_log(logs: &Arc<Mutex<VecDeque<String>>>, line: String) {
            let mut guard = logs.lock().await;
            if guard.len() >= MAX_LOG_LINES {
                guard.pop_front();
            }
            guard.push_back(line);
        }

        fn check_alive(&mut self) {
            if let Some(ref mut core) = self.running {
                if let Ok(Some(_)) = core.child.try_wait() {
                    self.running = None;
                    self.publish_snapshot();
                }
            }
        }

        fn status(&mut self) -> ServiceStatus {
            self.check_alive();
            let st = self.build_status();
            if let Ok(mut guard) = self.status_snapshot.write() {
                *guard = st.clone();
            }
            st
        }

        async fn stop_core(&mut self) {
            let Some(mut core) = self.running.take() else {
                self.publish_snapshot();
                return;
            };
            self.publish_snapshot();
            let api = MihomoApiClient::new(core.controller_port, Some(core.secret.clone()));
            // Gracefully disable TUN and flush connections so Wintun tears down routes/DNS cleanly
            api.graceful_teardown_tun().await;
            let _ = core.child.kill().await;
            let _ = tokio::time::timeout(Duration::from_secs(3), core.child.wait()).await;
            self.publish_snapshot();
        }

        async fn validate_config(
            mihomo_bin: &std::path::Path,
            run_dir: &std::path::Path,
            config_path: &std::path::Path,
        ) -> Result<()> {
            let out =
                run_mihomo_config_test(mihomo_bin, run_dir, config_path, Duration::from_secs(15))
                    .await?;
            if !out.status.success() {
                let stderr = String::from_utf8_lossy(&out.stderr);
                let stdout = String::from_utf8_lossy(&out.stdout);
                let detail = stderr
                    .lines()
                    .chain(stdout.lines())
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .collect::<Vec<_>>()
                    .join(" | ");
                bail!("Mihomo configuration validation failed: {}", detail);
            }
            Ok(())
        }

        async fn prepare_and_validate_config(
            &mut self,
            profile_yaml: &str,
            mut settings: serde_json::Value,
            custom_rules: &[qzyrium_core::models::CustomRuleItem],
            runtime_secret: &str,
            required_ctrl_port: Option<u16>,
        ) -> Result<Option<PreparedConfig>> {
            // Verify pinned admin-only mihomo.exe SHA-256 on blocking pool before touching any running core
            let root_for_verify = self.root_dir.clone();
            let (mihomo_bin, manifest) = tokio::task::spawn_blocking(move || {
                verify_manifest_and_mihomo(&root_for_verify)
            })
            .await
            .context("verify_manifest_and_mihomo worker failed")??;
            self.mihomo_sha256 = manifest.mihomo_sha256;
            self.publish_snapshot();

            validate_settings_value(&settings)?;
            let Some(root_obj) = settings.as_object_mut() else {
                bail!("Service settings must be a JSON object");
            };
            let kernel_val = root_obj
                .entry("kernel".to_string())
                .or_insert_with(|| serde_json::json!({}));
            let Some(k) = kernel_val.as_object_mut() else {
                bail!("Service settings.kernel must be a JSON object");
            };
            k.insert(
                "controllerSecret".to_string(),
                serde_json::Value::String(runtime_secret.to_string()),
            );

            let builder = ActiveConfigBuilder::from_settings(settings);
            let (rendered, effective) =
                builder.render_with_rules_and_effective(profile_yaml, custom_rules)?;

            if let Some(expected_port) = required_ctrl_port {
                if effective.controller_port != expected_port {
                    return Ok(None);
                }
            }

            let run_dir = self.root_dir.join("run");
            std::fs::create_dir_all(&run_dir)?;
            let candidate_path = run_dir.join("config.candidate.yaml");
            let config_path = run_dir.join("config.yaml");
            write_atomic(&candidate_path, rendered.as_bytes(), false)?;

            if let Err(err) = Self::validate_config(&mihomo_bin, &run_dir, &candidate_path).await {
                let _ = std::fs::remove_file(&candidate_path);
                return Err(err);
            }

            Ok(Some(PreparedConfig {
                mihomo_bin,
                run_dir,
                candidate_path,
                config_path,
                rendered,
                effective,
            }))
        }

        async fn start_with_prepared(
            &mut self,
            prepared: PreparedConfig,
            runtime_secret: String,
            low_mem: bool,
        ) -> Result<CoreHandleInfo> {
            self.stop_core().await;
            write_atomic(&prepared.config_path, prepared.rendered.as_bytes(), false)?;
            let _ = std::fs::remove_file(&prepared.candidate_path);

            {
                let mut logs = self.logs.lock().await;
                logs.clear();
            }

            let mut cmd = hidden_tokio_command(&prepared.mihomo_bin);
            cmd.arg("-d")
                .arg(&prepared.run_dir)
                .arg("-f")
                .arg(&prepared.config_path)
                .arg("-ext-ctl")
                .arg(format!("127.0.0.1:{}", prepared.effective.controller_port))
                .env("GOGC", if low_mem { "20" } else { "35" })
                .env("GOMEMLIMIT", if low_mem { "32MiB" } else { "48MiB" })
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .kill_on_drop(true);

            let mut child = cmd
                .spawn()
                .with_context(|| format!("Failed to spawn {}", prepared.mihomo_bin.display()))?;
            if let Err(err) = assign_to_job(&child) {
                let _ = child.kill().await;
                return Err(err);
            }
            let pid = child.id().unwrap_or(0);

            if let Some(stdout) = child.stdout.take() {
                spawn_log_drain(stdout, self.logs.clone());
            }
            if let Some(stderr) = child.stderr.take() {
                spawn_log_drain(stderr, self.logs.clone());
            }

            // Wait up to 10s for Mihomo controller API to respond with our runtime secret
            let api = MihomoApiClient::new(
                prepared.effective.controller_port,
                Some(runtime_secret.clone()),
            );
            let mut exit_status = None;
            let ready = api
                .wait_ready(Duration::from_secs(10), || match child.try_wait() {
                    Ok(Some(status)) => {
                        exit_status = Some(status);
                        false
                    }
                    _ => true,
                })
                .await;
            let ver = match ready {
                Ok(ver) => ver,
                Err(err) => {
                    if let Some(exit) = exit_status {
                        tokio::time::sleep(Duration::from_millis(120)).await;
                        let tail = self
                            .logs
                            .lock()
                            .await
                            .iter()
                            .cloned()
                            .collect::<Vec<_>>()
                            .join(" | ");
                        bail!("Mihomo exited during startup ({}): {}", exit, tail);
                    }
                    // Gracefully tear down TUN before killing on timeout
                    api.graceful_teardown_tun().await;
                    let _ = child.kill().await;
                    let _ = tokio::time::timeout(Duration::from_secs(3), child.wait()).await;
                    return Err(err);
                }
            };
            self.mihomo_version = Some(ver);
            self.running = Some(RunningCore {
                child,
                pid,
                controller_port: prepared.effective.controller_port,
                mixed_port: prepared.effective.mixed_port,
                secret: runtime_secret.clone(),
                low_mem,
            });
            self.publish_snapshot();
            Ok(CoreHandleInfo {
                pid,
                controller_port: prepared.effective.controller_port,
                mixed_port: prepared.effective.mixed_port,
                secret: runtime_secret,
            })
        }

        async fn start_or_restart(
            &mut self,
            profile_yaml: &str,
            settings: serde_json::Value,
            custom_rules: &[qzyrium_core::models::CustomRuleItem],
        ) -> Result<CoreHandleInfo> {
            let low_mem = settings["general"]["lowMemoryMode"]
                .as_bool()
                .unwrap_or(false);
            let runtime_secret = generate_controller_secret();
            let prepared = self
                .prepare_and_validate_config(
                    profile_yaml,
                    settings,
                    custom_rules,
                    &runtime_secret,
                    None,
                )
                .await?
                .expect("prepare_and_validate_config with no required port always returns Some");

            self.start_with_prepared(prepared, runtime_secret, low_mem)
                .await
        }

        async fn reload_core(
            &mut self,
            profile_yaml: &str,
            settings: serde_json::Value,
            custom_rules: &[qzyrium_core::models::CustomRuleItem],
        ) -> Result<CoreHandleInfo> {
            self.check_alive();
            let low_mem = settings["general"]["lowMemoryMode"]
                .as_bool()
                .unwrap_or(false);
            let Some(ref core) = self.running else {
                return self
                    .start_or_restart(profile_yaml, settings, custom_rules)
                    .await;
            };
            // Process env vars (GOGC/GOMEMLIMIT) only take effect on spawn
            if core.low_mem != low_mem {
                return self
                    .start_or_restart(profile_yaml, settings, custom_rules)
                    .await;
            }
            // Preserve the active runtime secret & verify whether controller port changed
            let runtime_secret = core.secret.clone();
            let current_ctrl_port = core.controller_port;

            let Some(prepared) = self
                .prepare_and_validate_config(
                    profile_yaml,
                    settings.clone(),
                    custom_rules,
                    &runtime_secret,
                    Some(current_ctrl_port),
                )
                .await?
            else {
                return self
                    .start_or_restart(profile_yaml, settings, custom_rules)
                    .await;
            };

            let prev_config = std::fs::read(&prepared.config_path).ok();
            write_atomic(&prepared.config_path, prepared.rendered.as_bytes(), false)?;
            let _ = std::fs::remove_file(&prepared.candidate_path);

            let api = MihomoApiClient::new(current_ctrl_port, Some(runtime_secret.clone()));
            match api
                .reload_config(&prepared.config_path.to_string_lossy())
                .await
            {
                Ok(()) => {
                    if let Some(ref mut c) = self.running {
                        c.mixed_port = prepared.effective.mixed_port;
                        let info = CoreHandleInfo {
                            pid: c.pid,
                            controller_port: c.controller_port,
                            mixed_port: c.mixed_port,
                            secret: c.secret.clone(),
                        };
                        self.publish_snapshot();
                        return Ok(info);
                    }
                }
                Err(reload_err) => {
                    if let Some(prev) = prev_config {
                        let _ = write_atomic(&prepared.config_path, &prev, false);
                    }
                    self.check_alive();
                    if self.running.is_some() {
                        return Err(reload_err);
                    }
                }
            }
            // Core exited during reload; reuse the already-validated PreparedConfig without running mihomo -t twice
            self.start_with_prepared(prepared, runtime_secret, low_mem)
                .await
        }
    }

    fn create_secured_pipe(
        pipe_name: &str,
        sddl: &str,
        first_instance: bool,
    ) -> Result<tokio::net::windows::named_pipe::NamedPipeServer> {
        let sddl_h = HSTRING::from(sddl);
        let mut sd = PSECURITY_DESCRIPTOR::default();
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                &sddl_h,
                SDDL_REVISION_1,
                &mut sd,
                None,
            )
            .context("Failed to create pipe security descriptor")?;
        }
        let mut sa = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd.0,
            bInheritHandle: false.into(),
        };
        let mut opts = ServerOptions::new();
        opts.first_pipe_instance(first_instance)
            .reject_remote_clients(true);
        let res = unsafe {
            opts.create_with_security_attributes_raw(pipe_name, &mut sa as *mut _ as *mut _)
        };
        unsafe {
            let _ = LocalFree(HLOCAL(sd.0));
        }
        res.context("Failed to create Qzyrium TUN Service named pipe")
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

    async fn handle_pipe_client(
        mut pipe: tokio::net::windows::named_pipe::NamedPipeServer,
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
            // Run state mutations in a detached non-cancellable task so an IPC timeout never
            // drops `child` mid-start/stop without `graceful_teardown_tun()`.
            ServiceRequest::StartCore {
                profile_yaml,
                settings,
                custom_rules,
            } => {
                let mgr = manager.clone();
                let op = tokio::spawn(async move {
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
                });
                match tokio::time::timeout(IPC_MUTATION_WAIT_TIMEOUT, op).await {
                    Ok(Ok(r)) => r,
                    Ok(Err(join_err)) => ServiceResponse::Error {
                        message: format!("Core start task failed: {}", join_err),
                    },
                    Err(_) => ServiceResponse::Error {
                        message: "Timed out waiting for core startup".to_string(),
                    },
                }
            }
            ServiceRequest::ReloadCore {
                profile_yaml,
                settings,
                custom_rules,
            } => {
                let mgr = manager.clone();
                let op = tokio::spawn(async move {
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
                });
                match tokio::time::timeout(IPC_MUTATION_WAIT_TIMEOUT, op).await {
                    Ok(Ok(r)) => r,
                    Ok(Err(join_err)) => ServiceResponse::Error {
                        message: format!("Core reload task failed: {}", join_err),
                    },
                    Err(_) => ServiceResponse::Error {
                        message: "Timed out waiting for core reload".to_string(),
                    },
                }
            }
            ServiceRequest::StopCore => {
                let mgr = manager.clone();
                let op = tokio::spawn(async move {
                    let mut guard = mgr.lock().await;
                    guard.stop_core().await;
                    ServiceResponse::Stopped
                });
                match tokio::time::timeout(Duration::from_secs(12), op).await {
                    Ok(Ok(r)) => r,
                    Ok(Err(join_err)) => ServiceResponse::Error {
                        message: format!("Core stop task failed: {}", join_err),
                    },
                    Err(_) => ServiceResponse::Error {
                        message: "Timed out waiting for core stop".to_string(),
                    },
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

    async fn run_ipc_server_with_ready(
        root: PathBuf,
        pipe_name: &str,
        mut shutdown_rx: watch::Receiver<bool>,
        ready_tx: Option<oneshot::Sender<()>>,
    ) -> Result<()> {
        let manifest = load_manifest(&root).context("Failed to load service-manifest.json")?;
        let sddl = pipe_sddl_for_owner(manifest.owner_sid.as_deref());
        let logs = Arc::new(Mutex::new(VecDeque::with_capacity(MAX_LOG_LINES)));
        let status_snapshot = Arc::new(RwLock::new(ServiceStatus {
            protocol_version: PROTOCOL_VERSION,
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
        if let Some(tx) = ready_tx {
            let _ = tx.send(());
        }

        let permits = Arc::new(Semaphore::new(MAX_CONCURRENT_IPC_CLIENTS));

        loop {
            tokio::select! {
                _ = shutdown_rx.changed() => {
                    if *shutdown_rx.borrow() {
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
                                    _ = shutdown_rx.changed() => {
                                        if *shutdown_rx.borrow() {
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

    async fn run_ipc_loop(
        shutdown_rx: watch::Receiver<bool>,
        ready_tx: Option<oneshot::Sender<()>>,
    ) -> Result<()> {
        run_ipc_server_with_ready(service_root_dir(), SERVICE_PIPE_NAME, shutdown_rx, ready_tx)
            .await
    }

    pub fn run_console() -> Result<()> {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()?;
        let (tx, rx) = watch::channel(false);
        rt.spawn(async move {
            let _ = tokio::signal::ctrl_c().await;
            let _ = tx.send(true);
        });
        rt.block_on(run_ipc_loop(rx, None))
    }

    static SCM_SHUTDOWN: OnceLock<Mutex<Option<watch::Sender<bool>>>> = OnceLock::new();
    static SCM_STATUS_HANDLE: OnceLock<usize> = OnceLock::new();

    fn set_scm_state(state: SERVICE_STATUS_CURRENT_STATE, controls: u32, exit_code: u32) {
        if let Some(&raw) = SCM_STATUS_HANDLE.get() {
            let status = SERVICE_STATUS {
                dwServiceType: SERVICE_WIN32_OWN_PROCESS,
                dwCurrentState: state,
                dwControlsAccepted: controls,
                dwWin32ExitCode: exit_code,
                dwServiceSpecificExitCode: 0,
                dwCheckPoint: 0,
                dwWaitHint: 5000,
            };
            unsafe {
                let _ = SetServiceStatus(SERVICE_STATUS_HANDLE(raw as *mut _), &status);
            }
        }
    }

    unsafe extern "system" fn service_ctrl_handler(
        control: u32,
        _event_type: u32,
        _event_data: *mut core::ffi::c_void,
        _context: *mut core::ffi::c_void,
    ) -> u32 {
        match control {
            SERVICE_CONTROL_STOP | SERVICE_CONTROL_SHUTDOWN => {
                set_scm_state(SERVICE_STOP_PENDING, 0, 0);
                if let Some(lock) = SCM_SHUTDOWN.get() {
                    if let Ok(guard) = lock.try_lock() {
                        if let Some(ref tx) = *guard {
                            let _ = tx.send(true);
                        }
                    }
                }
                0
            }
            SERVICE_CONTROL_INTERROGATE => 0,
            _ => 0,
        }
    }

    unsafe extern "system" fn service_main(_argc: u32, _argv: *mut PWSTR) {
        let name = HSTRING::from(SERVICE_NAME);
        let Ok(handle) = RegisterServiceCtrlHandlerExW(&name, Some(service_ctrl_handler), None)
        else {
            return;
        };
        let _ = SCM_STATUS_HANDLE.set(handle.0 as usize);
        set_scm_state(SERVICE_START_PENDING, 0, 0);

        let (tx, rx) = watch::channel(false);
        let slot = SCM_SHUTDOWN.get_or_init(|| Mutex::new(None));
        if let Ok(mut guard) = slot.try_lock() {
            *guard = Some(tx);
        }

        let rt = match tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
        {
            Ok(rt) => rt,
            Err(_) => {
                set_scm_state(SERVICE_STOPPED, 0, 1);
                return;
            }
        };

        let (ready_tx, ready_rx) = oneshot::channel::<()>();
        // Only advertise SERVICE_RUNNING to SCM once manifest loading and initial pipe creation succeed.
        rt.spawn(async move {
            if ready_rx.await.is_ok() {
                set_scm_state(
                    SERVICE_RUNNING,
                    SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN,
                    0,
                );
            }
        });
        let exit_code = match rt.block_on(run_ipc_loop(rx, Some(ready_tx))) {
            Ok(()) => 0,
            Err(e) => {
                error!("Qzyrium TUN Service exited with error: {:#}", e);
                1
            }
        };
        set_scm_state(SERVICE_STOPPED, 0, exit_code);
    }

    pub fn run_windows_service() -> Result<()> {
        let mut svc_name: Vec<u16> = SERVICE_NAME
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let table = [
            SERVICE_TABLE_ENTRYW {
                lpServiceName: PWSTR(svc_name.as_mut_ptr()),
                lpServiceProc: Some(service_main),
            },
            SERVICE_TABLE_ENTRYW::default(),
        ];
        unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) }
            .context("StartServiceCtrlDispatcherW failed (must be started by Windows SCM)")
    }
}

#[cfg(windows)]
pub use imp::{run_console, run_ipc_server, run_windows_service};

#[cfg(not(windows))]
pub fn run_console() -> anyhow::Result<()> {
    anyhow::bail!("Qzyrium TUN Service is Windows-only")
}

#[cfg(not(windows))]
pub fn run_windows_service() -> anyhow::Result<()> {
    anyhow::bail!("Qzyrium TUN Service is Windows-only")
}
