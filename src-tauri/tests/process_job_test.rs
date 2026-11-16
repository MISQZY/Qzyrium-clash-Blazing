#![cfg(windows)]

use std::os::windows::{
    io::{FromRawHandle, OwnedHandle},
    process::CommandExt,
};
use std::process::{Child, Command};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::System::Threading::{
    OpenProcess, TerminateProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};

struct Helper(Child);
impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn child_exits_when_its_host_is_force_killed() {
    let dir = tempfile::tempdir().unwrap();
    let ready = dir.path().join("child-pid");
    let mut host = Helper(
        Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "job_host_helper", "--nocapture"])
            .env("QZYRIUM_JOB_HOST_READY", &ready)
            .creation_flags(0x08000000)
            .spawn()
            .unwrap(),
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    let pid = loop {
        if let Ok(pid) = std::fs::read_to_string(&ready) {
            if let Ok(pid) = pid.parse::<u32>() {
                break pid;
            }
        }
        assert!(
            host.0.try_wait().unwrap().is_none(),
            "host exited before handshake"
        );
        assert!(Instant::now() < deadline, "host handshake timed out");
        std::thread::sleep(Duration::from_millis(20));
    };
    // Retain a handle to this exact child, so PID reuse cannot produce a false pass.
    unsafe {
        let handle = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, false, pid).unwrap();
        let _owner = OwnedHandle::from_raw_handle(handle.0);
        assert_eq!(
            WaitForSingleObject(handle, 0),
            WAIT_TIMEOUT,
            "child was alive before killing host"
        );
        host.0.kill().unwrap();
        host.0.wait().unwrap();
        let result = WaitForSingleObject(handle, 5_000);
        if result != WAIT_OBJECT_0 {
            let _ = TerminateProcess(handle, 1);
        }
        assert_eq!(
            result, WAIT_OBJECT_0,
            "Windows must kill the child without Rust shutdown or Drop"
        );
    }
}

#[test]
fn restart_handover_waits_for_the_previous_owner() {
    assert!(qzyrium_clash_lib::sys::wait_for_parent_exit(0).is_err());
    assert!(qzyrium_clash_lib::sys::wait_for_parent_exit(std::process::id()).is_err());
    let dir = tempfile::tempdir().unwrap();
    let ready = dir.path().join("waiter-ready");
    let mut previous = Helper(
        Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "sleeping_child_helper", "--nocapture"])
            .env("QZYRIUM_JOB_SLEEP_CHILD", "1")
            .creation_flags(0x08000000)
            .spawn()
            .unwrap(),
    );
    let mut next = Helper(
        Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "handover_wait_helper", "--nocapture"])
            .env("QZYRIUM_HANDOVER_PARENT", previous.0.id().to_string())
            .env("QZYRIUM_HANDOVER_READY", &ready)
            .creation_flags(0x08000000)
            .spawn()
            .unwrap(),
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    while !ready.exists() {
        assert!(Instant::now() < deadline, "waiter handshake timed out");
        assert!(next.0.try_wait().unwrap().is_none());
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(100));
    assert!(
        next.0.try_wait().unwrap().is_none(),
        "replacement must wait while original owner is alive"
    );
    previous.0.kill().unwrap();
    previous.0.wait().unwrap();
    while next.0.try_wait().unwrap().is_none() {
        assert!(
            Instant::now() < deadline,
            "waiter did not finish after owner exited"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(next.0.wait().unwrap().success());
}

#[test]
fn handover_wait_helper() {
    let Ok(pid) = std::env::var("QZYRIUM_HANDOVER_PARENT") else {
        return;
    };
    std::fs::write(
        std::env::var_os("QZYRIUM_HANDOVER_READY").unwrap(),
        "waiting",
    )
    .unwrap();
    qzyrium_clash_lib::sys::wait_for_parent_exit(pid.parse().unwrap()).unwrap();
}

#[test]
fn job_host_helper() {
    let Some(ready) = std::env::var_os("QZYRIUM_JOB_HOST_READY") else {
        return;
    };
    qzyrium_clash_lib::sys::process_job::ensure_child_job().unwrap();
    qzyrium_clash_lib::sys::process_job::ensure_child_job().unwrap();
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "sleeping_child_helper", "--nocapture"])
        .env("QZYRIUM_JOB_SLEEP_CHILD", "1")
        .creation_flags(0x08000000)
        .spawn()
        .unwrap();
    std::fs::write(ready, child.id().to_string()).unwrap();
    std::thread::sleep(Duration::from_secs(60));
}

#[test]
fn sleeping_child_helper() {
    if std::env::var_os("QZYRIUM_JOB_SLEEP_CHILD").is_some() {
        std::thread::sleep(Duration::from_secs(60));
    }
}
