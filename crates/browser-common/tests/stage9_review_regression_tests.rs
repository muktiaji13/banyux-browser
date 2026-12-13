// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use browser_common::logging::{LogLevel, RotatingLogger};
use browser_common::preflight::evaluate_apparmor_mediation_for_exe;
use std::fs;
use std::path::Path;

#[test]
fn apparmor_preflight_rejects_unconfined_engine_binary_even_when_profile_file_exists() {
    // Unloaded profile or uninstalled dev binary whose `/proc/self/attr/apparmor/current` is `unconfined`
    // MUST fail closed even if `/etc/apparmor.d/banyux-browser` sits on disk!
    assert!(!evaluate_apparmor_mediation_for_exe(
        Some("unconfined\n"),
        Some(Path::new("/usr/lib/banyux-browser/banyux-browser-bin")),
        None,
        true
    ));
    assert!(!evaluate_apparmor_mediation_for_exe(
        Some("unconfined\n"),
        Some(Path::new("/usr/lib/banyux-browser/banyux-browser-helper")),
        None,
        true
    ));
    assert!(!evaluate_apparmor_mediation_for_exe(
        Some("unconfined\n"),
        Some(Path::new("/tmp/target/debug/banyux-browser")),
        None,
        true
    ));

    // Actively mediated engine binary (`banyux_browser (unconfined)`) succeeds
    assert!(evaluate_apparmor_mediation_for_exe(
        Some("banyux_browser (unconfined)\n"),
        Some(Path::new("/usr/lib/banyux-browser/banyux-browser-bin")),
        None,
        true
    ));

    // Installed `/usr/bin/banyux-browser` CLI probe checks loaded profiles when readable
    assert!(evaluate_apparmor_mediation_for_exe(
        Some("unconfined\n"),
        Some(Path::new("/usr/bin/banyux-browser")),
        Some("banyux_browser (unconfined)\nbanyux_browser_helper (unconfined)\n"),
        true
    ));
    assert!(!evaluate_apparmor_mediation_for_exe(
        Some("unconfined\n"),
        Some(Path::new("/usr/bin/banyux-browser")),
        Some("banyux_browser (unconfined)\n"), // missing helper!
        true
    ));
}

#[test]
fn logger_redacts_authorization_bearer_tokens_and_quoted_credential_urls() {
    let tmp = std::env::temp_dir().join(format!("banyux_s9_common_log_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).expect("mkdir");

    let logger = RotatingLogger::new(tmp.clone(), "browser.log", LogLevel::Debug)
        .expect("init rotating logger");
    logger
        .log(
            LogLevel::Info,
            "net",
            "Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.supersecret99 payload=\"token=mysecret88\" url=\"https://alice:hunter2@api.example.com/v1/callback?access_token=abc123xyz\"",
        )
        .expect("write log");

    let content = fs::read_to_string(logger.active_log_path()).expect("read log");
    assert!(
        !content.contains("eyJhbGciOiJIUzI1NiJ9"),
        "Bearer JWT token leaked into log: {content}"
    );
    assert!(
        !content.contains("supersecret99"),
        "Bearer token suffix leaked into log: {content}"
    );
    assert!(
        !content.contains("mysecret88"),
        "Quoted token=... value leaked into log: {content}"
    );
    assert!(
        !content.contains("hunter2"),
        "Quoted URL userinfo password leaked into log: {content}"
    );
    assert!(
        !content.contains("abc123xyz"),
        "Quoted URL query access_token leaked into log: {content}"
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn validate_no_symlink_dir_blocks_symlinked_ancestors() {
    use browser_common::fs_safe::validate_no_symlink_dir;
    use std::os::unix::fs::symlink;

    let tmp = std::env::temp_dir().join(format!("banyux_s9_common_anc_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let real_parent = tmp.join("real_parent");
    fs::create_dir_all(real_parent.join("nested")).expect("mkdir nested");
    let link_parent = tmp.join("link_parent");
    symlink(&real_parent, &link_parent).expect("symlink parent");

    assert!(
        validate_no_symlink_dir(&link_parent.join("nested")).is_err(),
        "must reject directory reached through symlinked ancestor"
    );
    assert!(validate_no_symlink_dir(&real_parent.join("nested")).is_ok());

    let _ = fs::remove_dir_all(&tmp);
}
