#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use anyhow::{bail, Result};
use qzyrium_service::{installer, runner, security};
use std::path::PathBuf;

fn arg_value(args: &[String], flag: &str) -> Option<String> {
    args.windows(2)
        .find(|w| w[0] == flag)
        .map(|w| w[1].clone())
}

fn required_expected_sha256(args: &[String]) -> Result<String> {
    let Some(pos) = args.iter().position(|a| a == "--expected-sha256") else {
        bail!("Missing required --expected-sha256 <sha256>");
    };
    let Some(val) = args.get(pos + 1) else {
        bail!("Missing --expected-sha256 <sha256>");
    };
    let trimmed = val.trim();
    if !qzyrium_core::atomic::is_valid_sha256_hex(trimmed) {
        bail!("Invalid --expected-sha256 value: expected 64-character hex SHA-256");
    }
    Ok(trimmed.to_string())
}

fn run() -> Result<()> {
    security::harden_dll_search_order();
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("qzyrium_service=info,qzyrium_core=info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .try_init();

    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--run-service") {
        return runner::run_windows_service();
    }
    if args.iter().any(|a| a == "--run-console") {
        return runner::run_console();
    }
    if args.iter().any(|a| a == "--install") {
        let Some(mihomo) = arg_value(&args, "--source-mihomo") else {
            bail!("Missing --source-mihomo <path>");
        };
        let geo_dir = arg_value(&args, "--geo-dir").map(PathBuf::from);
        let owner_sid = arg_value(&args, "--owner-sid");
        let expected_sha256 = required_expected_sha256(&args)?;
        return installer::install_service(
            &PathBuf::from(mihomo),
            geo_dir.as_deref(),
            owner_sid.as_deref(),
            Some(expected_sha256.as_str()),
        );
    }
    if args.iter().any(|a| a == "--update-mihomo") {
        let Some(mihomo) = arg_value(&args, "--update-mihomo") else {
            bail!("Missing --update-mihomo <path>");
        };
        let expected_sha256 = required_expected_sha256(&args)?;
        return installer::update_mihomo(&PathBuf::from(mihomo), Some(expected_sha256.as_str()));
    }
    if args.iter().any(|a| a == "--uninstall") {
        return installer::uninstall_service();
    }
    if args.iter().any(|a| a == "--status") {
        let installed = installer::is_service_installed();
        let running = installer::is_service_running();
        println!("installed={} running={}", installed, running);
        return Ok(());
    }

    bail!("Usage: qzyrium-service [--run-service | --run-console | --install --source-mihomo <path> [--geo-dir <path>] [--owner-sid <sid>] [--expected-sha256 <sha256>] | --update-mihomo <path> [--expected-sha256 <sha256>] | --uninstall | --status]")
}

fn main() {
    if let Err(err) = run() {
        eprintln!("qzyrium-service error: {:#}", err);
        std::process::exit(1);
    }
}
