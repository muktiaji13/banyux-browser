// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

mod cli;

use browser_common::config::{AppConfig, ConfigStore};
use browser_common::paths::BrowserPaths;
use browser_common::preflight::{
    current_effective_uid, verify_not_root_and_linux_sandbox, SandboxPreflightInputs,
};
use browser_engine::runtime::{
    locate_cef_runtime_dir, locate_installed_helper_binary, run_browser_app,
};
use browser_storage::Database;
use cli::{help_text, parse_cli_args, CliCommand};
use serde::Serialize;
use std::process::ExitCode;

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

    let helper = locate_installed_helper_binary();
    let cef_dir = locate_cef_runtime_dir(helper.as_deref());
    let sandbox_inputs = SandboxPreflightInputs::probe_host();
    let sandbox_ok =
        verify_not_root_and_linux_sandbox(current_effective_uid(), &sandbox_inputs).is_ok();

    let payload = ControlCenterStatusJson {
        app_id: "org.banyux.Browser",
        app_name: "BANYUX Browser",
        version: APP_VERSION,
        cef_version: CEF_SHORT_VERSION,
        chromium_version: CHROMIUM_SHORT_VERSION,
        installed: true,
        cef_runtime_present: helper.is_some() && cef_dir.is_some(),
        sandbox_supported: sandbox_ok,
        default_profile: cfg.default_profile.clone(),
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

    let helper = locate_installed_helper_binary();
    let cef_dir = locate_cef_runtime_dir(helper.as_deref());
    match (&helper, &cef_dir) {
        (Some(h), Some(c)) => {
            println!("[OK] Helper binary    : {}", h.display());
            println!("[OK] CEF runtime dir  : {}", c.display());
        }
        _ => {
            eprintln!(
                "[FAIL] CEF Runtime    : Missing banyux-browser-helper or libcef.so/resources.pak"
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
    let parsed = match parse_cli_args(std::env::args()) {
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
        CliCommand::Launch(opts) => {
            let paths = match BrowserPaths::from_env() {
                Ok(p) => p,
                Err(err) => {
                    eprintln!("Error resolving XDG paths: {err}");
                    return ExitCode::from(1);
                }
            };
            match run_browser_app(paths, *opts) {
                Ok(()) => ExitCode::SUCCESS,
                Err(err) => {
                    eprintln!("BANYUX Browser failed to launch: {err}");
                    ExitCode::from(1)
                }
            }
        }
    }
}
