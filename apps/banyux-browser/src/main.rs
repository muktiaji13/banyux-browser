// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist
//
// Lightweight zero-`libcef.so` CLI dispatcher (`banyux-browser`).
// Executes `--version`, `--help`, `--status-json`, and `--doctor` in < 10 ms without
// loading 1.4 GiB of Chromium/GTK libraries, and `execv`s into `banyux-browser-bin`
// for full GUI browser sessions.

mod cli;

use browser_common::config::{AppConfig, ConfigStore};
use browser_common::paths::BrowserPaths;
use browser_common::preflight::{
    current_effective_uid, verify_not_root_and_linux_sandbox, SandboxPreflightInputs,
};
use browser_storage::Database;
use cli::{help_text, parse_cli_args, CliCommand};
use serde::Serialize;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const CEF_SHORT_VERSION: &str = "158.0.7";
const CHROMIUM_SHORT_VERSION: &str = "158.0";
const CHROMIUM_FULL_VERSION: &str = "158.0.8127.108";

#[derive(Serialize)]
struct ControlCenterStatusJson {
    app_id: &'static str,
    app_name: &'static str,
    version: &'static str,
    cef_version: &'static str,
    chromium_version: &'static str,
    installed: bool,
    cef_runtime_present: bool,
    sandbox_supported: bool,
    default_profile: String,
    default_search_engine: String,
    adblock_enabled: bool,
    https_first: bool,
}

fn locate_engine_binary(name: &str) -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sibling = dir.join(name);
            if sibling.is_file() {
                return Some(sibling);
            }
            if let Some(parent) = dir.parent() {
                let target_sibling = parent.join(name);
                if target_sibling.is_file() {
                    return Some(target_sibling);
                }
                let lib_bin = parent.join("lib/banyux-browser").join(name);
                if lib_bin.is_file() {
                    return Some(lib_bin);
                }
            }
        }
    }
    let sys_bin = PathBuf::from("/usr/lib/banyux-browser").join(name);
    if sys_bin.is_file() {
        return Some(sys_bin);
    }
    None
}

fn locate_cef_dir(helper_bin: Option<&Path>) -> Option<PathBuf> {
    if let Some(h) = helper_bin {
        if let Some(dir) = h.parent() {
            if dir.join("libcef.so").is_file() && dir.join("resources.pak").is_file() {
                return Some(dir.to_path_buf());
            }
        }
    }
    if let Ok(cef_env) = std::env::var("CEF_PATH") {
        let base = PathBuf::from(cef_env);
        if base.join("libcef.so").is_file() && base.join("resources.pak").is_file() {
            return Some(base);
        }
        let nested = base.join("158.0.7/cef_linux_x86_64");
        if nested.join("libcef.so").is_file() && nested.join("resources.pak").is_file() {
            return Some(nested);
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let cache = PathBuf::from(home).join(".local/share/cef/158.0.7/cef_linux_x86_64");
        if cache.join("libcef.so").is_file() && cache.join("resources.pak").is_file() {
            return Some(cache);
        }
    }
    let sys_dir = PathBuf::from("/usr/lib/banyux-browser");
    if sys_dir.join("libcef.so").is_file() && sys_dir.join("resources.pak").is_file() {
        return Some(sys_dir);
    }
    None
}

fn load_config_readonly(paths: &BrowserPaths) -> AppConfig {
    if paths.config_file.is_file() {
        ConfigStore::new(paths.config_file.clone())
            .load_or_init()
            .unwrap_or_default()
    } else {
        AppConfig::default()
    }
}

fn print_status_json() -> ExitCode {
    let paths_opt = BrowserPaths::from_env().ok();
    let cfg = paths_opt
        .as_ref()
        .map(load_config_readonly)
        .unwrap_or_default();

    let engine_bin = locate_engine_binary("banyux-browser-bin");
    let helper_bin = locate_engine_binary("banyux-browser-helper");
    let cef_dir = locate_cef_dir(helper_bin.as_deref());
    let sandbox_inputs = SandboxPreflightInputs::probe_host();
    let sandbox_ok =
        verify_not_root_and_linux_sandbox(current_effective_uid(), &sandbox_inputs).is_ok();

    let payload = ControlCenterStatusJson {
        app_id: "org.banyux.Browser",
        app_name: "BANYUX Browser",
        version: APP_VERSION,
        cef_version: CEF_SHORT_VERSION,
        chromium_version: CHROMIUM_SHORT_VERSION,
        installed: engine_bin.is_some(),
        cef_runtime_present: engine_bin.is_some() && helper_bin.is_some() && cef_dir.is_some(),
        sandbox_supported: sandbox_ok,
        default_profile: cfg.default_profile,
        default_search_engine: cfg.default_search_engine.as_str().to_string(),
        adblock_enabled: cfg.adblock_enabled,
        https_first: cfg.https_first,
    };

    match serde_json::to_string_pretty(&payload) {
        Ok(json) => {
            println!("{json}");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("Failed serializing status JSON: {err}");
            ExitCode::from(1)
        }
    }
}

fn run_doctor() -> ExitCode {
    println!(
        "BANYUX Browser Doctor — v{APP_VERSION} (CEF {CEF_SHORT_VERSION} / Chromium {CHROMIUM_FULL_VERSION})"
    );

    let paths = match BrowserPaths::from_env() {
        Ok(p) => p,
        Err(err) => {
            eprintln!("[FAIL] XDG Paths: {err}");
            return ExitCode::from(1);
        }
    };
    println!("[OK] Config file      : {}", paths.config_file.display());
    println!(
        "[OK] Profiles root    : {}",
        paths.profiles_root_dir.display()
    );
    println!("[OK] SQLite database  : {}", paths.database_file.display());

    let sandbox_inputs = SandboxPreflightInputs::probe_host();
    if let Err(err) = verify_not_root_and_linux_sandbox(current_effective_uid(), &sandbox_inputs) {
        eprintln!("[FAIL] Linux Sandbox  : {err}");
        return ExitCode::from(1);
    }
    println!(
        "[OK] Linux Sandbox    : userns={:?}, apparmor_restrict={:?}, permitted={}",
        sandbox_inputs.unprivileged_userns_clone,
        sandbox_inputs.apparmor_restrict_unprivileged_userns,
        sandbox_inputs.apparmor_userns_permitted
    );

    let engine_bin = locate_engine_binary("banyux-browser-bin");
    let helper_bin = locate_engine_binary("banyux-browser-helper");
    let cef_dir = locate_cef_dir(helper_bin.as_deref());
    match (&engine_bin, &helper_bin, &cef_dir) {
        (Some(eb), Some(hb), Some(cd)) => {
            println!("[OK] Engine binary    : {}", eb.display());
            println!("[OK] Helper binary    : {}", hb.display());
            println!("[OK] CEF runtime dir  : {}", cd.display());
        }
        _ => {
            eprintln!(
                "[FAIL] CEF Runtime    : Missing banyux-browser-bin, banyux-browser-helper, or libcef.so/resources.pak"
            );
            return ExitCode::from(1);
        }
    }

    if let Err(err) = paths.ensure_layout() {
        eprintln!("[FAIL] Directory prep : {err}");
        return ExitCode::from(1);
    }
    match Database::open(&paths.database_file) {
        Ok(db) => {
            let mode = db.journal_mode().unwrap_or_else(|_| "unknown".to_string());
            let versions = db.applied_migration_versions().unwrap_or_default();
            println!("[OK] SQLite WAL health: journal_mode={mode}, migrations={versions:?}");
        }
        Err(err) => {
            eprintln!("[FAIL] SQLite health  : {err}");
            return ExitCode::from(1);
        }
    }

    println!("Result: HEALTHY");
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let raw_args: Vec<String> = std::env::args().collect();
    let parsed = match parse_cli_args(&raw_args) {
        Ok(cmd) => cmd,
        Err(err) => {
            eprintln!("Error: {err}");
            return ExitCode::from(2);
        }
    };

    match parsed {
        CliCommand::Version => {
            println!(
                "banyux-browser {APP_VERSION} (CEF {CEF_SHORT_VERSION} / Chromium {CHROMIUM_FULL_VERSION})"
            );
            ExitCode::SUCCESS
        }
        CliCommand::Help => {
            print!("{}", help_text());
            ExitCode::SUCCESS
        }
        CliCommand::StatusJson => print_status_json(),
        CliCommand::Doctor => run_doctor(),
        CliCommand::Launch(_) => {
            let Some(engine_bin) = locate_engine_binary("banyux-browser-bin") else {
                eprintln!("BANYUX Browser failed to launch: missing banyux-browser-bin executable");
                return ExitCode::from(1);
            };
            let helper_bin = locate_engine_binary("banyux-browser-helper");
            let mut cmd = Command::new(&engine_bin);
            if raw_args.len() > 1 {
                cmd.args(&raw_args[1..]);
            }
            if let Some(cef_dir) = locate_cef_dir(helper_bin.as_deref()) {
                let cef_str = cef_dir.to_string_lossy();
                let merged_ld = match std::env::var("LD_LIBRARY_PATH") {
                    Ok(cur) if !cur.is_empty() => format!("{cef_str}:{cur}"),
                    _ => cef_str.into_owned(),
                };
                cmd.env("LD_LIBRARY_PATH", merged_ld);
            }
            let err = cmd.exec();
            eprintln!("Failed executing '{}': {err}", engine_bin.display());
            ExitCode::from(1)
        }
    }
}
