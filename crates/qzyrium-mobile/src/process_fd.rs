//! Native FD-inheriting process spawner for Android Direct Mihomo TUN mode.
//!
//! Java's `ProcessBuilder` closes all file descriptors > 2 (`O_CLOEXEC`), so
//! passing Android `VpnService`'s `tunFd` directly to child `libmihomo.so`
//! requires clearing `FD_CLOEXEC` (or `dup2`ing onto `target_fd`) inside a
//! strictly async-signal-safe `pre_exec` hook.

use serde_json::json;
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpawnRequest {
    pub binary_path: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub source_fd: i32,
    pub target_fd: i32,
}

pub fn parse_spawn_request(
    binary_path: &str,
    args_json: &str,
    env_json: &str,
    source_fd: i32,
    target_fd: i32,
) -> Result<SpawnRequest, String> {
    let binary = binary_path.trim();
    if binary.is_empty() {
        return Err("binary_path must not be empty".to_string());
    }
    if source_fd < 3 {
        return Err(format!("invalid source_fd (must be >= 3): {source_fd}"));
    }
    if target_fd < 3 {
        return Err(format!("invalid target_fd (must be >= 3): {target_fd}"));
    }

    let args: Vec<String> = if args_json.trim().is_empty() {
        Vec::new()
    } else {
        serde_json::from_str(args_json).map_err(|e| format!("invalid args JSON: {e}"))?
    };

    let env_map: BTreeMap<String, String> = if env_json.trim().is_empty() {
        BTreeMap::new()
    } else {
        serde_json::from_str(env_json).map_err(|e| format!("invalid env JSON: {e}"))?
    };

    Ok(SpawnRequest {
        binary_path: binary.to_string(),
        args,
        env: env_map.into_iter().collect(),
        source_fd,
        target_fd,
    })
}

fn spawn_err(msg: impl AsRef<str>) -> String {
    serde_json::to_string(&json!({
        "ok": false,
        "error": msg.as_ref(),
    }))
    .unwrap_or_else(|_| r#"{"ok":false,"error":"Serialization failed"}"#.to_string())
}

#[cfg(unix)]
pub(crate) struct SpawnedInheritedFd {
    pub pid: i32,
    pub stdout_fd: std::os::unix::io::OwnedFd,
}

#[cfg(unix)]
pub(crate) fn spawn_process_with_inherited_fd_owned(
    binary_path: &str,
    args_json: &str,
    env_json: &str,
    source_fd: i32,
    target_fd: i32,
) -> Result<SpawnedInheritedFd, String> {
    use std::os::unix::io::{FromRawFd, OwnedFd};
    use std::os::unix::process::CommandExt;
    use std::process::Command;

    let req = parse_spawn_request(binary_path, args_json, env_json, source_fd, target_fd)?;

    // Validate source_fd is currently open before creating pipes so pipe2() cannot
    // reuse a closed source_fd slot.
    if unsafe { libc::fcntl(req.source_fd, libc::F_GETFD) } < 0 {
        return Err(format!(
            "source_fd {} is not an open file descriptor: {}",
            req.source_fd,
            std::io::Error::last_os_error()
        ));
    }

    let mut pipe_fds = [-1i32; 2];
    #[cfg(any(target_os = "linux", target_os = "android"))]
    let pipe_rc = unsafe { libc::pipe2(pipe_fds.as_mut_ptr(), libc::O_CLOEXEC) };
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    let pipe_rc = unsafe { libc::pipe(pipe_fds.as_mut_ptr()) };
    if pipe_rc != 0 {
        return Err(format!(
            "pipe() failed: {}",
            std::io::Error::last_os_error()
        ));
    }
    let pipe_read = unsafe { OwnedFd::from_raw_fd(pipe_fds[0]) };
    let pipe_write = unsafe { OwnedFd::from_raw_fd(pipe_fds[1]) };
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    unsafe {
        if libc::fcntl(pipe_fds[0], libc::F_SETFD, libc::FD_CLOEXEC) < 0
            || libc::fcntl(pipe_fds[1], libc::F_SETFD, libc::FD_CLOEXEC) < 0
        {
            return Err(format!(
                "fcntl(FD_CLOEXEC) failed: {}",
                std::io::Error::last_os_error()
            ));
        }
    }
    let read_raw = pipe_fds[0];
    let write_raw = pipe_fds[1];

    let mut cmd = Command::new(&req.binary_path);
    cmd.args(&req.args);
    for (k, v) in &req.env {
        cmd.env(k, v);
    }

    let src = req.source_fd;
    let dst = req.target_fd;
    unsafe {
        cmd.pre_exec(move || {
            // Async-signal-safe libc calls only (no allocations, no mutexes).
            libc::close(read_raw);

            let mut write_fd = write_raw;
            if write_fd == dst {
                let moved = libc::fcntl(write_fd, libc::F_DUPFD_CLOEXEC, dst + 1);
                if moved < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                libc::close(write_fd);
                write_fd = moved;
            }

            if libc::dup2(write_fd, 1) < 0 || libc::dup2(write_fd, 2) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            if write_fd > 2 {
                libc::close(write_fd);
            }

            let devnull = libc::open(c"/dev/null".as_ptr(), libc::O_RDONLY);
            if devnull >= 0 {
                let _ = libc::dup2(devnull, 0);
                if devnull > 2 {
                    libc::close(devnull);
                }
            }

            if src == dst {
                let flags = libc::fcntl(dst, libc::F_GETFD);
                if flags < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                if libc::fcntl(dst, libc::F_SETFD, flags & !libc::FD_CLOEXEC) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
            } else {
                if libc::dup2(src, dst) < 0 {
                    // POSIX dup2 clears FD_CLOEXEC on dst automatically.
                    return Err(std::io::Error::last_os_error());
                }
                // Close the original FD in the child so only target_fd is inherited.
                libc::close(src);
            }

            Ok(())
        });
    }

    let spawn_res = cmd.spawn();
    drop(pipe_write);

    match spawn_res {
        Ok(mut child) => {
            let Ok(pid) = i32::try_from(child.id()) else {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Spawned child PID exceeds i32 range".to_string());
            };
            Ok(SpawnedInheritedFd {
                pid,
                stdout_fd: pipe_read,
            })
        }
        Err(e) => Err(format!("spawn failed: {e}")),
    }
}

#[cfg(unix)]
pub fn bridge_spawn_process_with_inherited_fd(
    binary_path: &str,
    args_json: &str,
    env_json: &str,
    source_fd: i32,
    target_fd: i32,
) -> String {
    use std::os::unix::io::{AsRawFd, IntoRawFd};

    match spawn_process_with_inherited_fd_owned(
        binary_path,
        args_json,
        env_json,
        source_fd,
        target_fd,
    ) {
        Ok(spawned) => {
            // Serialize JSON before releasing ownership of `stdout_fd` so serialization failure never leaks the FD.
            let raw_fd = spawned.stdout_fd.as_raw_fd();
            match serde_json::to_string(&json!({
                "ok": true,
                "pid": spawned.pid,
                "stdoutFd": raw_fd,
            })) {
                Ok(json) => {
                    let _ = spawned.stdout_fd.into_raw_fd();
                    json
                }
                Err(_) => {
                    let _ = bridge_signal_process(spawned.pid, libc::SIGKILL);
                    let _ = bridge_wait_process_exit(spawned.pid);
                    spawn_err("Serialization failed")
                }
            }
        }
        Err(e) => spawn_err(e),
    }
}

#[cfg(not(unix))]
pub fn bridge_spawn_process_with_inherited_fd(
    binary_path: &str,
    args_json: &str,
    env_json: &str,
    source_fd: i32,
    target_fd: i32,
) -> String {
    if let Err(e) = parse_spawn_request(binary_path, args_json, env_json, source_fd, target_fd) {
        return spawn_err(e);
    }
    spawn_err("FD-inheriting spawn is only supported on Unix/Android")
}

#[cfg(unix)]
pub fn bridge_wait_process_exit(pid: i32) -> i32 {
    if pid <= 1 {
        return -1;
    }
    let mut status: libc::c_int = 0;
    loop {
        let res = unsafe { libc::waitpid(pid, &mut status, 0) };
        if res < 0 {
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() == Some(libc::EINTR) {
                continue;
            }
            return -1;
        }
        if libc::WIFEXITED(status) {
            return libc::WEXITSTATUS(status);
        }
        if libc::WIFSIGNALED(status) {
            return 128 + libc::WTERMSIG(status);
        }
        return -1;
    }
}

#[cfg(not(unix))]
pub fn bridge_wait_process_exit(_pid: i32) -> i32 {
    -1
}

#[cfg(unix)]
pub fn bridge_signal_process(pid: i32, sig: i32) -> bool {
    if pid <= 1 || sig < 0 {
        return false;
    }
    unsafe { libc::kill(pid, sig) == 0 }
}

#[cfg(not(unix))]
pub fn bridge_signal_process(_pid: i32, _sig: i32) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_spawn_request_validates_inputs() {
        let ok = parse_spawn_request(
            "/data/app/libmihomo.so",
            r#"["-d","/run","-f","/run/config.yaml"]"#,
            r#"{"GOGC":"100","GOMEMLIMIT":"96MiB"}"#,
            42,
            3,
        )
        .expect("valid request");
        assert_eq!(ok.binary_path, "/data/app/libmihomo.so");
        assert_eq!(ok.args, vec!["-d", "/run", "-f", "/run/config.yaml"]);
        assert_eq!(ok.source_fd, 42);
        assert_eq!(ok.target_fd, 3);
        assert!(ok
            .env
            .contains(&("GOGC".to_string(), "100".to_string())));

        assert!(parse_spawn_request("", "[]", "{}", 42, 3).is_err());
        assert!(parse_spawn_request("/bin/sh", "[]", "{}", -1, 3).is_err());
        assert!(parse_spawn_request("/bin/sh", "[]", "{}", 2, 3).is_err());
        assert!(parse_spawn_request("/bin/sh", "[]", "{}", 42, 2).is_err());
        assert!(parse_spawn_request("/bin/sh", "not-json", "{}", 42, 3).is_err());
        assert!(parse_spawn_request("/bin/sh", "[]", "not-json", 42, 3).is_err());

        let empty_collections = parse_spawn_request("/bin/sh", "", "", 5, 3).unwrap();
        assert!(empty_collections.args.is_empty());
        assert!(empty_collections.env.is_empty());
    }
}
