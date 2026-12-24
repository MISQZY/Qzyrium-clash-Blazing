use qzyrium_service::security::OwnedSecurityDescriptor;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use windows::core::HSTRING;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_PIPE_CONNECTED, GENERIC_WRITE, HANDLE,
};
use windows::Win32::Security::SECURITY_ATTRIBUTES;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, WriteFile, FILE_FLAGS_AND_ATTRIBUTES, FILE_FLAG_FIRST_PIPE_INSTANCE,
    FILE_SHARE_NONE, OPEN_EXISTING, PIPE_ACCESS_INBOUND, SECURITY_ANONYMOUS,
    SECURITY_SQOS_PRESENT,
};

struct ServerControl {
    stop: Arc<AtomicBool>,
    finished: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

static SERVER_CONTROL: Mutex<Option<ServerControl>> = Mutex::new(None);

struct FinishGuard(Arc<AtomicBool>);
impl Drop for FinishGuard {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

#[cfg(not(test))]
const PIPE_NAME: &str = r"\\.\pipe\QzyriumVPNRustIPC";
const PIPE_TYPE_BYTE: u32 = 0x0000_0000;
const PIPE_READMODE_BYTE: u32 = 0x0000_0000;
const PIPE_WAIT: u32 = 0x0000_0000;
const PIPE_REJECT_REMOTE_CLIENTS: u32 = 0x0000_0008;
const FILE_FLAG_OVERLAPPED_RAW: u32 = 0x4000_0000;
const ERROR_IO_PENDING_RAW: u32 = 997;
const WAIT_OBJECT_0_RAW: u32 = 0;

#[repr(C)]
struct RawOverlapped {
    internal: usize,
    internal_high: usize,
    offset: u32,
    offset_high: u32,
    h_event: HANDLE,
}

// `Win32_System_Pipes` / `Win32_System_IO` are not enabled in qzyrium-desktop/Cargo.toml (`--locked`).
#[link(name = "kernel32")]
extern "system" {
    fn CreateNamedPipeW(
        lp_name: *const u16,
        dw_open_mode: u32,
        dw_pipe_mode: u32,
        n_max_instances: u32,
        n_out_buffer_size: u32,
        n_in_buffer_size: u32,
        n_default_time_out: u32,
        lp_security_attributes: *const SECURITY_ATTRIBUTES,
    ) -> HANDLE;
    fn ConnectNamedPipe(h_named_pipe: HANDLE, lp_overlapped: *mut RawOverlapped) -> i32;
    fn DisconnectNamedPipe(h_named_pipe: HANDLE) -> i32;
    fn CreateEventW(
        lp_event_attributes: *const SECURITY_ATTRIBUTES,
        b_manual_reset: i32,
        b_initial_state: i32,
        lp_name: *const u16,
    ) -> HANDLE;
    fn WaitForSingleObject(h_handle: HANDLE, dw_milliseconds: u32) -> u32;
    fn CancelIoEx(h_file: HANDLE, lp_overlapped: *mut RawOverlapped) -> i32;
    fn GetOverlappedResult(
        h_file: HANDLE,
        lp_overlapped: *mut RawOverlapped,
        lp_number_of_bytes_transferred: *mut u32,
        b_wait: i32,
    ) -> i32;
    #[link_name = "ReadFile"]
    fn read_file_overlapped(
        h_file: HANDLE,
        lp_buffer: *mut u8,
        n_number_of_bytes_to_read: u32,
        lp_number_of_bytes_read: *mut u32,
        lp_overlapped: *mut RawOverlapped,
    ) -> i32;
}

const ERROR_PIPE_LISTENING_RAW: u32 = 536;
const WAIT_TIMEOUT_RAW: u32 = 258;

unsafe fn connect_pipe_overlapped(
    h: HANDLE,
    stop_flag: &AtomicBool,
    tx: &tokio::sync::mpsc::UnboundedSender<Option<String>>,
) -> bool {
    let ev = CreateEventW(core::ptr::null(), 1, 0, core::ptr::null());
    if ev.is_invalid() {
        return false;
    }
    let mut ov = RawOverlapped {
        internal: 0,
        internal_high: 0,
        offset: 0,
        offset_high: 0,
        h_event: ev,
    };
    let connected = if ConnectNamedPipe(h, &mut ov) != 0 {
        true
    } else {
        match GetLastError() {
            e if e == ERROR_PIPE_CONNECTED => true,
            e if e.0 == ERROR_IO_PENDING_RAW => loop {
                if tx.is_closed() || stop_flag.load(Ordering::SeqCst) {
                    CancelIoEx(h, &mut ov);
                    let mut transferred = 0u32;
                    let _ = GetOverlappedResult(h, &mut ov, &mut transferred, 1);
                    break false;
                }
                match WaitForSingleObject(ev, 250) {
                    WAIT_OBJECT_0_RAW => {
                        let mut transferred = 0u32;
                        break GetOverlappedResult(h, &mut ov, &mut transferred, 0) != 0;
                    }
                    WAIT_TIMEOUT_RAW => continue,
                    _ => {
                        CancelIoEx(h, &mut ov);
                        let mut transferred = 0u32;
                        let _ = GetOverlappedResult(h, &mut ov, &mut transferred, 1);
                        break false;
                    }
                }
            },
            e if e.0 == ERROR_PIPE_LISTENING_RAW => false,
            _ => false,
        }
    };
    let _ = CloseHandle(ev);
    connected
}

/// Perform an overlapped read with a bounded timeout so a silent local client
/// holding the pipe handle open cannot permanently wedge the single-instance thread.
unsafe fn read_pipe_with_timeout(
    h: HANDLE,
    buf: &mut [u8],
    timeout_ms: u32,
    stop_flag: &AtomicBool,
) -> Option<usize> {
    let ev = CreateEventW(core::ptr::null(), 1, 0, core::ptr::null());
    if ev.is_invalid() {
        return None;
    }
    let mut ov = RawOverlapped {
        internal: 0,
        internal_high: 0,
        offset: 0,
        offset_high: 0,
        h_event: ev,
    };
    let mut read = 0u32;
    let ok = read_file_overlapped(
        h,
        buf.as_mut_ptr(),
        buf.len() as u32,
        &mut read,
        &mut ov,
    );
    let result = if ok != 0 {
        Some(read as usize)
    } else if GetLastError().0 == ERROR_IO_PENDING_RAW {
        let mut waited = 0u32;
        loop {
            if stop_flag.load(Ordering::SeqCst) || waited >= timeout_ms {
                CancelIoEx(h, &mut ov);
                let mut transferred = 0u32;
                let _ = GetOverlappedResult(h, &mut ov, &mut transferred, 1);
                break None;
            }
            let slice = (timeout_ms - waited).min(100);
            match WaitForSingleObject(ev, slice) {
                WAIT_OBJECT_0_RAW => {
                    let mut transferred = 0u32;
                    if GetOverlappedResult(h, &mut ov, &mut transferred, 0) != 0 {
                        break Some(transferred as usize);
                    } else {
                        break None;
                    }
                }
                WAIT_TIMEOUT_RAW => waited = waited.saturating_add(slice),
                _ => {
                    CancelIoEx(h, &mut ov);
                    let mut transferred = 0u32;
                    let _ = GetOverlappedResult(h, &mut ov, &mut transferred, 1);
                    break None;
                }
            }
        }
    } else {
        None
    };
    let _ = CloseHandle(ev);
    result
}

/// Returns the current process token user SID string (e.g. `S-1-5-21-...`).
fn current_user_sid_string() -> Option<String> {
    qzyrium_service::security::current_user_sid_string().ok()
}

/// Build a security descriptor granting the current user's medium-integrity processes
/// write access to an elevated instance's IPC pipe (so shortcuts & `clash://` links
/// still reach the app while running as Administrator for TUN mode).
fn pipe_security_descriptor_for_current_user() -> Option<OwnedSecurityDescriptor> {
    let sid = current_user_sid_string()?;
    let sddl = format!("D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;{sid})S:(ML;;NW;;;ME)");
    OwnedSecurityDescriptor::from_sddl(&sddl).ok()
}

fn pipe_name() -> Option<HSTRING> {
    #[cfg(not(test))]
    let scoped = {
        let sid = current_user_sid_string()?;
        format!(r"{}-{}", PIPE_NAME, sid)
    };
    #[cfg(test)]
    let scoped = format!(r"\\.\pipe\QzyriumVPNRustIPCTest{}", std::process::id());
    Some(HSTRING::from(scoped))
}

pub fn notify(deep_link: Option<&str>) -> bool {
    let Some(name) = pipe_name() else {
        return false;
    };
    let payload = match deep_link {
        Some(url) => format!("URL:{}\n", url),
        None => "ACTIVATE\n".to_string(),
    };
    let bytes = payload.as_bytes();
    for attempt in 0..5 {
        unsafe {
            if let Ok(h) = CreateFileW(
                &name,
                GENERIC_WRITE.0,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(SECURITY_SQOS_PRESENT.0 | SECURITY_ANONYMOUS.0),
                None,
            ) {
                let mut written = 0u32;
                let ok = WriteFile(h, Some(bytes), Some(&mut written), None).is_ok();
                let _ = CloseHandle(h);
                return ok;
            }
        }
        if attempt < 4 {
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
    }
    false
}

pub fn stop_server() {
    let Some(mut ctrl) = SERVER_CONTROL
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
    else {
        return;
    };
    ctrl.stop.store(true, Ordering::SeqCst);
    let Some(name) = pipe_name() else {
        return;
    };
    // Wake ConnectNamedPipe by opening & immediately closing a dummy client handle
    // until the listener thread observes `stop == true`, closes the pipe, and exits.
    for _ in 0..25 {
        if ctrl.finished.load(Ordering::SeqCst) {
            break;
        }
        unsafe {
            if let Ok(h) = CreateFileW(
                &name,
                GENERIC_WRITE.0,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(SECURITY_SQOS_PRESENT.0 | SECURITY_ANONYMOUS.0),
                None,
            ) {
                let _ = CloseHandle(h);
            }
        }
        if ctrl.finished.load(Ordering::SeqCst) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    if ctrl.finished.load(Ordering::SeqCst) {
        if let Some(handle) = ctrl.handle.take() {
            let _ = handle.join();
        }
    }
}

pub fn spawn_server() -> tokio::sync::mpsc::UnboundedReceiver<Option<String>> {
    stop_server();
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let stop = Arc::new(AtomicBool::new(false));
    let finished = Arc::new(AtomicBool::new(false));
    let stop_t = stop.clone();
    let finished_t = finished.clone();
    let handle = std::thread::spawn(move || {
        let _finish_guard = FinishGuard(finished_t);
        let Some(name) = pipe_name() else {
            tracing::error!(
                "Failed to resolve user SID for single-instance IPC pipe; refusing unscoped pipe name"
            );
            return;
        };
        let sd = pipe_security_descriptor_for_current_user();
        let Some(ref sd_owned) = sd else {
            tracing::error!(
                "Failed to build user-scoped security descriptor for single-instance IPC pipe; refusing to start with default ACL"
            );
            return;
        };
        let sa = sd_owned.security_attributes();
        let sa_ptr = &sa as *const SECURITY_ATTRIBUTES;
        let h = unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                (PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE).0 | FILE_FLAG_OVERLAPPED_RAW,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                0,
                16384,
                2000,
                sa_ptr,
            )
        };
        let mut single_handle = (!h.is_invalid()).then_some(h);
        let mut first = single_handle.is_none();
        loop {
            if tx.is_closed() || stop_t.load(Ordering::SeqCst) {
                break;
            }
            let h = if let Some(existing) = single_handle {
                existing
            } else {
                let open_mode = if first {
                    (PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE).0
                        | FILE_FLAG_OVERLAPPED_RAW
                } else {
                    PIPE_ACCESS_INBOUND.0 | FILE_FLAG_OVERLAPPED_RAW
                };
                let created = unsafe {
                    CreateNamedPipeW(
                        name.as_ptr(),
                        open_mode,
                        PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                        1,
                        0,
                        16384,
                        2000,
                        sa_ptr,
                    )
                };
                if created.is_invalid() {
                    for _ in 0..10 {
                        if tx.is_closed() || stop_t.load(Ordering::SeqCst) {
                            return;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(25));
                    }
                    continue;
                }
                first = false;
                single_handle = Some(created);
                created
            };
            let connected = unsafe { connect_pipe_overlapped(h, &stop_t, &tx) };
            if tx.is_closed() || stop_t.load(Ordering::SeqCst) {
                break;
            }
            if connected {
                let mut buf = [0u8; 16384];
                if let Some(read) = unsafe { read_pipe_with_timeout(h, &mut buf, 2000, &stop_t) } {
                    if read > 0 {
                        let msg = String::from_utf8_lossy(&buf[..read])
                            .trim()
                            .to_string();
                        let event = msg
                            .strip_prefix("URL:")
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty());
                        if tx.send(event).is_err() {
                            break;
                        }
                    }
                }
            }
            unsafe {
                let _ = DisconnectNamedPipe(h);
            }
        }
        if let Some(h) = single_handle {
            unsafe {
                let _ = DisconnectNamedPipe(h);
                let _ = CloseHandle(h);
            }
        }
    });
    *SERVER_CONTROL.lock().unwrap_or_else(|e| e.into_inner()) = Some(ServerControl {
        stop,
        finished,
        handle: Some(handle),
    });
    rx
}
