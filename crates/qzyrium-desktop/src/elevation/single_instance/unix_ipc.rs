pub(super) fn verify_private_unix_dir(dir: &std::path::Path, allow_tighten: bool) -> bool {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let meta = match std::fs::symlink_metadata(dir) {
        Ok(m) => m,
        Err(_) => return false,
    };
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return false;
    }
    let euid = unsafe { libc::geteuid() };
    if meta.uid() != euid {
        return false;
    }
    let mode = meta.permissions().mode() & 0o777;
    if mode != 0o700 {
        if !allow_tighten {
            return false;
        }
        if std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).is_err() {
            return false;
        }
        let recheck = match std::fs::symlink_metadata(dir) {
            Ok(m) => m,
            Err(_) => return false,
        };
        if recheck.file_type().is_symlink()
            || !recheck.is_dir()
            || recheck.uid() != euid
            || (recheck.permissions().mode() & 0o777) != 0o700
        {
            return false;
        }
    }
    true
}

pub(super) fn user_runtime_dir() -> Option<std::path::PathBuf> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    let (dir, is_tmp_fallback) = match std::env::var_os("XDG_RUNTIME_DIR")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(|p| p.join(crate::DATA_DIR_SLUG))
        .or_else(|| {
            std::env::var_os("HOME")
                .map(std::path::PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|h| h.join(".cache").join(crate::DATA_DIR_SLUG))
        }) {
        Some(p) => (p, false),
        None => (
            std::env::temp_dir().join(format!("{}-{}", crate::DATA_DIR_SLUG, unsafe {
                libc::geteuid()
            })),
            true,
        ),
    };

    if is_tmp_fallback {
        let existed = std::fs::symlink_metadata(&dir).is_ok();
        if !existed {
            let mut builder = std::fs::DirBuilder::new();
            builder.mode(0o700);
            if builder.create(&dir).is_err() {
                return None;
            }
            let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
        }
        if !verify_private_unix_dir(&dir, false) {
            tracing::error!(
                "Refusing to use insecure single-instance runtime directory: {}",
                dir.display()
            );
            return None;
        }
    } else {
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true).mode(0o700);
        if builder.create(&dir).is_err() {
            return None;
        }
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
        if !verify_private_unix_dir(&dir, true) {
            tracing::error!(
                "Refusing to use insecure single-instance runtime directory: {}",
                dir.display()
            );
            return None;
        }
    }
    Some(dir)
}

use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

struct ServerControl {
    stop: Arc<AtomicBool>,
    finished: Arc<AtomicBool>,
    path: PathBuf,
    handle: Option<std::thread::JoinHandle<()>>,
}

static SERVER_CONTROL: Mutex<Option<ServerControl>> = Mutex::new(None);

struct FinishGuard(Arc<AtomicBool>);
impl Drop for FinishGuard {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

fn sock_path() -> Option<PathBuf> {
    Some(user_runtime_dir()?.join("ipc.sock"))
}

pub fn notify(deep_link: Option<&str>) -> bool {
    let Some(path) = sock_path() else {
        return false;
    };
    let payload = match deep_link {
        Some(url) => format!("URL:{}\n", url),
        None => "ACTIVATE\n".to_string(),
    };
    let bytes = payload.as_bytes();
    for attempt in 0..5 {
        if let Ok(mut stream) = UnixStream::connect(&path) {
            return stream.write_all(bytes).is_ok();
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
    for _ in 0..25 {
        if ctrl.finished.load(Ordering::SeqCst) {
            break;
        }
        let _ = UnixStream::connect(&ctrl.path);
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
    let _ = std::fs::remove_file(&ctrl.path);
}

pub fn spawn_server() -> tokio::sync::mpsc::UnboundedReceiver<Option<String>> {
    stop_server();
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let Some(path) = sock_path() else {
        return rx;
    };
    let stop = Arc::new(AtomicBool::new(false));
    let finished = Arc::new(AtomicBool::new(false));
    let stop_t = stop.clone();
    let finished_t = finished.clone();
    let path_t = path.clone();
    let handle = std::thread::spawn(move || {
        let _finish_guard = FinishGuard(finished_t);
        let _ = std::fs::remove_file(&path_t);
        let Ok(listener) = UnixListener::bind(&path_t) else {
            return;
        };
        if let Err(e) = std::fs::set_permissions(&path_t, std::fs::Permissions::from_mode(0o600))
        {
            tracing::error!("Failed to set IPC socket permissions to 0o600: {e}");
            let _ = std::fs::remove_file(&path_t);
            return;
        }
        for mut stream in listener.incoming().flatten() {
            if tx.is_closed() || stop_t.load(Ordering::SeqCst) {
                break;
            }
            let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(2)));
            let mut buf = String::new();
            if Read::by_ref(&mut stream)
                .take(16 * 1024)
                .read_to_string(&mut buf)
                .is_ok()
            {
                if tx.is_closed() || stop_t.load(Ordering::SeqCst) {
                    break;
                }
                let msg = buf.trim();
                if msg.is_empty() {
                    continue;
                }
                let event = msg
                    .strip_prefix("URL:")
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());
                if tx.send(event).is_err() {
                    break;
                }
            }
        }
        let _ = std::fs::remove_file(&path_t);
    });
    *SERVER_CONTROL.lock().unwrap_or_else(|e| e.into_inner()) = Some(ServerControl {
        stop,
        finished,
        path,
        handle: Some(handle),
    });
    rx
}
