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
    use std::sync::{Arc, OnceLock};
    use std::time::Duration;
    use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, BufReader};
    use tokio::net::windows::named_pipe::ServerOptions;
    use tokio::process::Child;
    use tokio::sync::{watch, Mutex};
    use tracing::{error, info, warn};
    use windows::core::{HSTRING, PWSTR};
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };
    use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
    use windows::Win32::System::Services::*;

    const MAX_LOG_LINES: usize = 500;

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
    }

    struct CoreManager {
        root_dir: PathBuf,
        running: Option<RunningCore>,
        logs: Arc<Mutex<VecDeque<String>>>,
        mihomo_sha256: String,
        mihomo_version: Option<String>,
    }

    impl CoreManager {
        fn new(root_dir: PathBuf, mihomo_sha256: String) -> Self {
            Self {
                root_dir,
                running: None,
                logs: Arc::new(Mutex::new(VecDeque::with_capacity(MAX_LOG_LINES))),
                mihomo_sha256,
                mihomo_version: None,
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
                }
            }
        }

        fn status(&mut self) -> ServiceStatus {
            self.check_alive();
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

        async fn stop_core(&mut self) {
            let Some(mut core) = self.running.take() else {
                return;
            };
            let api = MihomoApiClient::new(core.controller_port, Some(core.secret.clone()));
            // Gracefully disable TUN and flush connections so Wintun tears down routes/DNS cleanly
            api.graceful_teardown_tun().await;
            let _ = core.child.kill().await;
            let _ = tokio::time::timeout(Duration::from_secs(3), core.child.wait()).await;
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
            // Verify pinned admin-only mihomo.exe SHA-256 before touching any running core
            let (mihomo_bin, manifest) = verify_manifest_and_mihomo(&self.root_dir)?;
            self.mihomo_sha256 = manifest.mihomo_sha256;

            validate_settings_value(&settings)?;
            if let Some(k) = settings.get_mut("kernel").and_then(|v| v.as_object_mut()) {
                k.insert(
                    "controllerSecret".to_string(),
                    serde_json::Value::String(runtime_secret.to_string()),
                );
            }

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
                    let _ = child.wait().await;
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
            });
            Ok(CoreHandleInfo {
                pid,
                controller_port: prepared.effective.controller_port,
                mixed_port: prepared.effective.mixed_port,
                secret: runtime_secret,
            })
        }

        async fn reload_core(
            &mut self,
            profile_yaml: &str,
            settings: serde_json::Value,
            custom_rules: &[qzyrium_core::models::CustomRuleItem],
        ) -> Result<CoreHandleInfo> {
            self.check_alive();
            let Some(ref core) = self.running else {
                return self
                    .start_or_restart(profile_yaml, settings, custom_rules)
                    .await;
            };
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

            let api = MihomoApiClient::new(current_ctrl_port, Some(runtime_secret));
            match api
                .reload_config(&prepared.config_path.to_string_lossy())
                .await
            {
                Ok(()) => {
                    if let Some(ref mut c) = self.running {
                        c.mixed_port = prepared.effective.mixed_port;
                        return Ok(CoreHandleInfo {
                            pid: c.pid,
                            controller_port: c.controller_port,
                            mixed_port: c.mixed_port,
                            secret: c.secret.clone(),
                        });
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
            self.start_or_restart(profile_yaml, settings, custom_rules)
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

    async fn handle_pipe_client(
        mut pipe: tokio::net::windows::named_pipe::NamedPipeServer,
        manager: Arc<Mutex<CoreManager>>,
    ) {
        let res: Result<()> = tokio::time::timeout(Duration::from_secs(45), async {
            let req: ServiceRequest = read_framed_json(&mut pipe).await?;

            let resp = match req {
                ServiceRequest::Ping => {
                    let mut mgr = manager.lock().await;
                    ServiceResponse::Pong(mgr.status())
                }
                ServiceRequest::Status => {
                    let mut mgr = manager.lock().await;
                    ServiceResponse::Status(mgr.status())
                }
                ServiceRequest::StartCore {
                    profile_yaml,
                    settings,
                    custom_rules,
                } => {
                    let mut mgr = manager.lock().await;
                    match mgr
                        .start_or_restart(&profile_yaml, settings, &custom_rules)
                        .await
                    {
                        Ok(info) => ServiceResponse::CoreStarted(info),
                        Err(e) => ServiceResponse::Error {
                            message: format!("{:#}", e),
                        },
                    }
                }
                ServiceRequest::ReloadCore {
                    profile_yaml,
                    settings,
                    custom_rules,
                } => {
                    let mut mgr = manager.lock().await;
                    match mgr
                        .reload_core(&profile_yaml, settings, &custom_rules)
                        .await
                    {
                        Ok(info) => ServiceResponse::CoreReloaded(info),
                        Err(e) => ServiceResponse::Error {
                            message: format!("{:#}", e),
                        },
                    }
                }
                ServiceRequest::StopCore => {
                    let mut mgr = manager.lock().await;
                    mgr.stop_core().await;
                    ServiceResponse::Stopped
                }
                ServiceRequest::GetLogs => {
                    let logs = {
                        let mgr = manager.lock().await;
                        mgr.logs.clone()
                    };
                    let lines = logs.lock().await.iter().cloned().collect();
                    ServiceResponse::Logs { lines }
                }
            };

            write_framed_json(&mut pipe, &resp).await?;
            // Wait for the client to finish reading the response and close its end before
            // disconnecting the pipe — DisconnectNamedPipe discards unread kernel buffer bytes!
            let mut eof = [0u8; 1];
            let _ = tokio::time::timeout(Duration::from_secs(2), pipe.read(&mut eof)).await;
            Ok(())
        })
        .await
        .unwrap_or_else(|_| Err(anyhow::anyhow!("IPC client timed out")));

        if let Err(err) = res {
            warn!("TUN service IPC error: {}", err);
        }
        let _ = pipe.disconnect();
    }

    pub async fn run_ipc_server(
        root: PathBuf,
        pipe_name: &str,
        mut shutdown_rx: watch::Receiver<bool>,
    ) -> Result<()> {
        let manifest = load_manifest(&root).context("Failed to load service-manifest.json")?;
        let sddl = pipe_sddl_for_owner(manifest.owner_sid.as_deref());
        let manager = Arc::new(Mutex::new(CoreManager::new(root, manifest.mihomo_sha256)));

        let mut server = create_secured_pipe(pipe_name, &sddl, true)?;
        info!("Qzyrium TUN Service listening on {}", pipe_name);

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
                    server = create_secured_pipe(pipe_name, &sddl, false)?;
                    let mgr = manager.clone();
                    tokio::spawn(async move {
                        handle_pipe_client(connected, mgr).await;
                    });
                }
            }
        }

        info!("Qzyrium TUN Service stopping core...");
        manager.lock().await.stop_core().await;
        Ok(())
    }

    async fn run_ipc_loop(shutdown_rx: watch::Receiver<bool>) -> Result<()> {
        run_ipc_server(service_root_dir(), SERVICE_PIPE_NAME, shutdown_rx).await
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
        rt.block_on(run_ipc_loop(rx))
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

        set_scm_state(
            SERVICE_RUNNING,
            SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN,
            0,
        );
        let exit_code = match rt.block_on(run_ipc_loop(rx)) {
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
