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
    if source_fd < 0 {
        return Err(format!("invalid source_fd: {source_fd}"));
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
pub fn bridge_spawn_process_with_inherited_fd(
    binary_path: &str,
    args_json: &str,
    env_json: &str,
    source_fd: i32,
    target_fd: i32,
) -> String {
    use std::os::unix::process::CommandExt;
    use std::process::Command;

    let req = match parse_spawn_request(binary_path, args_json, env_json, source_fd, target_fd) {
        Ok(r) => r,
        Err(e) => return spawn_err(e),
    };

    let mut pipe_fds = [-1i32; 2];
    if unsafe { libc::pipe(pipe_fds.as_mut_ptr()) } != 0 {
        return spawn_err(format!(
            "pipe() failed: {}",
            std::io::Error::last_os_error()
        ));
    }
    let pipe_read = pipe_fds[0];
    let pipe_write = pipe_fds[1];

    unsafe {
        libc::fcntl(pipe_read, libc::F_SETFD, libc::FD_CLOEXEC);
        libc::fcntl(pipe_write, libc::F_SETFD, libc::FD_CLOEXEC);
    }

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
            libc::close(pipe_read);

            let mut write_fd = pipe_write;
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
            } else if libc::dup2(src, dst) < 0 {
                // POSIX dup2 clears FD_CLOEXEC on dst automatically.
                return Err(std::io::Error::last_os_error());
            }

            Ok(())
        });
    }

    let spawn_res = cmd.spawn();
    unsafe {
        libc::close(pipe_write);
    }

    match spawn_res {
        Ok(child) => {
            let pid = child.id() as i32;
            // Dropping Child does not kill the process; caller reaps via bridge_wait_process_exit(pid).
            serde_json::to_string(&json!({
                "ok": true,
                "pid": pid,
                "stdoutFd": pipe_read,
            }))
            .unwrap_or_else(|_| spawn_err("Serialization failed"))
        }
        Err(e) => {
            unsafe {
                libc::close(pipe_read);
            }
            spawn_err(format!("spawn failed: {e}"))
        }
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
        assert!(parse_spawn_request("/bin/sh", "[]", "{}", 42, 2).is_err());
        assert!(parse_spawn_request("/bin/sh", "not-json", "{}", 42, 3).is_err());
        assert!(parse_spawn_request("/bin/sh", "[]", "not-json", 42, 3).is_err());

        let empty_collections = parse_spawn_request("/bin/sh", "", "", 5, 3).unwrap();
        assert!(empty_collections.args.is_empty());
        assert!(empty_collections.env.is_empty());
    }
}
