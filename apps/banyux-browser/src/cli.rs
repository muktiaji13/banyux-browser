// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use std::path::PathBuf;

pub const ALLOWED_INTERNAL_PAGES: &[&str] = &[
    "newtab",
    "settings",
    "bookmarks",
    "history",
    "downloads",
    "extensions",
    "privacy",
    "profiles",
    "diagnostics",
    "about",
    "crash",
];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedLaunchArgs {
    pub profile_slug: Option<String>,
    pub is_private: bool,
    pub open_page: Option<String>,
    pub extra_extension_dirs: Vec<PathBuf>,
    pub initial_url_or_query: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliCommand {
    Version,
    Help,
    Doctor,
    StatusJson,
    Launch(Box<ParsedLaunchArgs>),
}

pub fn parse_cli_args<I, S>(args: I) -> Result<CliCommand, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut iter = args.into_iter().map(|s| s.as_ref().to_string());
    let _program = iter.next();

    let mut opts = ParsedLaunchArgs::default();

    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--version" | "-V" => return Ok(CliCommand::Version),
            "--help" | "-h" => return Ok(CliCommand::Help),
            "--doctor" => return Ok(CliCommand::Doctor),
            "--status-json" => return Ok(CliCommand::StatusJson),
            "--private" | "--incognito" => {
                opts.is_private = true;
            }
            "--profile" => {
                let val = iter
                    .next()
                    .ok_or_else(|| "Missing profile slug after --profile".to_string())?;
                opts.profile_slug = Some(val);
            }
            "--open-page" => {
                let page = iter
                    .next()
                    .ok_or_else(|| "Missing page name after --open-page".to_string())?;
                let clean = page.trim().to_ascii_lowercase();
                if !ALLOWED_INTERNAL_PAGES.contains(&clean.as_str()) {
                    return Err(format!(
                        "Unknown --open-page '{page}'. Expected one of: {}",
                        ALLOWED_INTERNAL_PAGES.join(", ")
                    ));
                }
                opts.open_page = Some(clean);
            }
            "--load-extension" => {
                let dir = iter
                    .next()
                    .ok_or_else(|| "Missing directory after --load-extension".to_string())?;
                opts.extra_extension_dirs.push(PathBuf::from(dir));
            }
            other if other.starts_with("--open-page=") => {
                let clean = other
                    .trim_start_matches("--open-page=")
                    .trim()
                    .to_ascii_lowercase();
                if !ALLOWED_INTERNAL_PAGES.contains(&clean.as_str()) {
                    return Err(format!("Unknown --open-page '{clean}'"));
                }
                opts.open_page = Some(clean);
            }
            other if other.starts_with("--profile=") => {
                opts.profile_slug = Some(other.trim_start_matches("--profile=").to_string());
            }
            other if other.starts_with("--load-extension=") => {
                opts.extra_extension_dirs
                    .push(PathBuf::from(other.trim_start_matches("--load-extension=")));
            }
            other if other.starts_with('-') => {
                return Err(format!("Unknown CLI option '{other}'. Try --help."));
            }
            positional => {
                if opts.initial_url_or_query.is_none() {
                    opts.initial_url_or_query = Some(positional.to_string());
                }
            }
        }
    }

    Ok(CliCommand::Launch(Box::new(opts)))
}

#[allow(dead_code)]
pub fn help_text() -> &'static str {
    concat!(
        "BANYUX Browser (org.banyux.Browser) v",
        env!("CARGO_PKG_VERSION"),
        "\n",
        "Rust-first Chromium Desktop Web Browser for BANYUX OS & Linux\n\n",
        "USAGE:\n",
        "  banyux-browser [OPTIONS] [URL]\n\n",
        "OPTIONS:\n",
        "  -V, --version                 Print BANYUX Browser, CEF, and Chromium versions\n",
        "  -h, --help                    Print this help message\n",
        "      --doctor                  Verify XDG paths, CEF runtime, Linux sandbox, and SQLite schema\n",
        "      --status-json             Print BANYUX Control Center status JSON\n",
        "      --profile <slug>          Launch using an isolated profile slug (default: default)\n",
        "      --private                 Open an isolated zero-SQLite private browsing window\n",
        "      --open-page <page>        Open banyux://<page> (newtab|settings|bookmarks|history|downloads|extensions|privacy|profiles|diagnostics)\n",
        "      --load-extension <dir>    Load an unpacked Manifest V3 extension directory\n"
    )
}
