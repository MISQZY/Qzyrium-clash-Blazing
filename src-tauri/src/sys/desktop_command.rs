use anyhow::{bail, Context, Result};
use std::{io::Read, process::{Command, Stdio}, time::{Duration, Instant}};

pub trait CommandRunner: Send + Sync {
    fn run(&self, program: &str, args: &[&str]) -> Result<String>;
}
pub struct NativeCommands;
impl CommandRunner for NativeCommands {
    fn run(&self, program: &str, args: &[&str]) -> Result<String> {
        let mut command = Command::new(program);
        command.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        #[cfg(windows)] { use std::os::windows::process::CommandExt; command.creation_flags(0x08000000); }
        let mut child = command.spawn().with_context(|| format!("Cannot run {program}"))?;
        let deadline = Instant::now() + Duration::from_secs(10);
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
                Ok(None) => { let _ = child.kill(); let _ = child.wait(); bail!("{program} timed out"); },
                Err(error) => { let _ = child.kill(); let _ = child.wait(); return Err(error.into()); }
            }
        };
        let mut stdout = Vec::new();
        if let Some(output) = child.stdout.take() { output.take(1024 * 1024 + 1).read_to_end(&mut stdout)?; }
        if stdout.len() > 1024 * 1024 { bail!("{program} output exceeded size limit"); }
        if !status.success() { bail!("{program} failed with exit code {:?}", status.code()); }
        Ok(String::from_utf8(stdout)?.trim_end_matches(['\r', '\n']).to_string())
    }
}
