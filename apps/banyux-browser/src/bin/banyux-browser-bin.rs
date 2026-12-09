// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist
//
// Full CEF3 Chrome-Runtime GUI Browser Binary (`banyux-browser-bin`).

#[path = "../cli.rs"]
mod cli;

use browser_common::paths::BrowserPaths;
use browser_engine::runtime::{run_browser_app, LaunchOptions};
use cli::{parse_cli_args, CliCommand};
use std::process::ExitCode;

fn main() -> ExitCode {
    let parsed = match parse_cli_args(std::env::args()) {
        Ok(cmd) => cmd,
        Err(err) => {
            eprintln!("Error: {err}");
            return ExitCode::from(2);
        }
    };

    let CliCommand::Launch(args) = parsed else {
        eprintln!("Use 'banyux-browser' CLI wrapper for metadata commands.");
        return ExitCode::from(2);
    };

    let paths = match BrowserPaths::from_env() {
        Ok(p) => p,
        Err(err) => {
            eprintln!("Error resolving XDG paths: {err}");
            return ExitCode::from(1);
        }
    };

    let opts = LaunchOptions {
        profile_slug: args.profile_slug,
        is_private: args.is_private,
        open_page: args.open_page,
        extra_extension_dirs: args.extra_extension_dirs,
        initial_url_or_query: args.initial_url_or_query,
        helper_bin_override: None,
    };

    match run_browser_app(paths, opts) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("BANYUX Browser failed to launch: {err}");
            ExitCode::from(1)
        }
    }
}
