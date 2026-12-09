// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use browser_common::config::{
    validate_search_template, AppConfig, ConfigStore, CustomSearchEngine, SearchEnginePreset,
    ThemeMode,
};
use browser_common::download_safety::{
    classify_file_open_risk, resolve_unique_download_path, sanitize_download_filename, FileOpenRisk,
};
use browser_common::error::BrowserError;
use browser_common::logging::{sanitize_url_for_log, LogLevel, RotatingLogger};
use browser_common::omnibox::{
    classify_omnibox_input, rewrite_chromium_omnibox_search, OmniboxResolution,
};
use browser_common::paths::{validate_profile_slug, BrowserPaths};
use browser_common::preflight::{verify_not_root_and_linux_sandbox, SandboxPreflightInputs};
use browser_common::protocol::{evaluate_external_protocol, ExternalProtocolAction};
use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::PathBuf;

fn make_temp_dir(tag: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("banyux_browser_s1_{}_{}", tag, std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

#[test]
fn preflight_rejects_root_and_disabled_linux_userns_or_unmediated_apparmor() {
    let healthy = SandboxPreflightInputs {
        unprivileged_userns_clone: Some(1),
        max_user_namespaces: Some(30459),
        apparmor_restrict_unprivileged_userns: Some(0),
        apparmor_userns_permitted: true,
    };

    assert_eq!(
        verify_not_root_and_linux_sandbox(0, &healthy),
        Err(BrowserError::RootForbidden)
    );
    assert_eq!(verify_not_root_and_linux_sandbox(1000, &healthy), Ok(()));

    let disabled_userns = SandboxPreflightInputs {
        unprivileged_userns_clone: Some(0),
        ..healthy.clone()
    };
    assert!(matches!(
        verify_not_root_and_linux_sandbox(1000, &disabled_userns),
        Err(BrowserError::SandboxUnavailable(_))
    ));

    let zero_ns_quota = SandboxPreflightInputs {
        max_user_namespaces: Some(0),
        ..healthy.clone()
    };
    assert!(matches!(
        verify_not_root_and_linux_sandbox(1000, &zero_ns_quota),
        Err(BrowserError::SandboxUnavailable(_))
    ));

    let blocked_ubuntu_apparmor = SandboxPreflightInputs {
        apparmor_restrict_unprivileged_userns: Some(1),
        apparmor_userns_permitted: false,
        ..healthy
    };
    match verify_not_root_and_linux_sandbox(1000, &blocked_ubuntu_apparmor) {
        Err(BrowserError::SandboxUnavailable(msg)) => {
            assert!(
                msg.contains("/etc/apparmor.d/banyux-browser"),
                "Diagnostic must mention AppArmor profile path: {msg}"
            );
        }
        other => panic!("Expected SandboxUnavailable for unmediated AppArmor, got {other:?}"),
    }
}

#[test]
fn profile_slug_validator_and_direct_child_paths_block_traversal() {
    for valid in ["default", "work", "personal-2", "profile_01", "a"] {
        assert_eq!(validate_profile_slug(valid), Ok(()));
    }
    for invalid in [
        "",
        ".hidden",
        "..",
        "../etc",
        "a/b",
        "a\\b",
        "-dashstart",
        "_understart",
        "WorkUpper",
        "has space",
        "this_profile_slug_is_longer_than_32_chars_limit",
    ] {
        assert!(
            matches!(
                validate_profile_slug(invalid),
                Err(BrowserError::InvalidProfileSlug(_))
            ),
            "Expected InvalidProfileSlug for '{invalid}'"
        );
    }

    let root = make_temp_dir("paths");
    let paths = BrowserPaths::from_roots(
        &root.join("cfg"),
        &root.join("data"),
        &root.join("cache"),
        &root.join("Downloads"),
    );
    paths.ensure_layout().expect("ensure_layout");

    let work_dir = paths.profile_cache_dir("work").expect("work profile dir");
    assert_eq!(work_dir.parent(), Some(paths.profiles_root_dir.as_path()));
    assert!(paths.profile_cache_dir("../etc").is_err());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn config_store_rejects_symlinks_and_self_heals_corrupt_toml() {
    let root = make_temp_dir("config");
    let cfg_path = root.join("config.toml");
    let store = ConfigStore::new(cfg_path.clone());

    let initial = store.load_or_init().expect("init default config");
    assert_eq!(initial.default_search_engine, SearchEnginePreset::Google);
    assert!(initial.https_first);
    assert!(initial.adblock_enabled);

    let mut updated = initial;
    updated.theme = ThemeMode::Dark;
    updated.default_search_engine = SearchEnginePreset::Custom;
    updated.custom_search_engine = Some(CustomSearchEngine {
        name: "Startpage".to_string(),
        url_template: "https://www.startpage.com/sp/search?query={searchTerms}".to_string(),
    });
    store.save(&updated).expect("save custom config");

    let reloaded = store.load_or_init().expect("reload config");
    assert_eq!(reloaded, updated);

    // Corrupt TOML must back up to .corrupt and self-heal to defaults
    fs::write(&cfg_path, b"this = [is not valid toml :::").expect("write corrupt toml");
    let healed = store.load_or_init().expect("self-heal corrupt config");
    assert_eq!(healed, AppConfig::default());
    assert!(root.join("config.toml.corrupt").is_file());

    // Symlink attack on config.toml must be rejected via O_NOFOLLOW / symlink check
    fs::remove_file(&cfg_path).expect("remove real config");
    let secret_target = root.join("victim.toml");
    fs::write(&secret_target, b"homepage = \"https://evil.example\"\n").expect("write victim");
    symlink(&secret_target, &cfg_path).expect("create symlink config");
    assert!(matches!(
        store.load_or_init(),
        Err(BrowserError::UnsafePath(_))
    ));
    assert!(matches!(
        store.save(&AppConfig::default()),
        Err(BrowserError::UnsafePath(_))
    ));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn omnibox_distinguishes_urls_from_searches_and_rewrites_generated_omnibox_queries() {
    let mut cfg = AppConfig::default();

    assert_eq!(
        classify_omnibox_input("localhost:8080/api", &cfg),
        OmniboxResolution::NavigateUrl("http://localhost:8080/api".to_string())
    );
    assert_eq!(
        classify_omnibox_input("mukutist.my.id", &cfg),
        OmniboxResolution::NavigateUrl("https://mukutist.my.id".to_string())
    );
    assert_eq!(
        classify_omnibox_input("banyux://settings", &cfg),
        OmniboxResolution::NavigateUrl("banyux://settings".to_string())
    );
    assert!(matches!(
        classify_omnibox_input("javascript:alert(1)", &cfg),
        OmniboxResolution::BlockedScheme(_)
    ));

    match classify_omnibox_input("rust cef tutorial", &cfg) {
        OmniboxResolution::SearchQuery { query, target_url } => {
            assert_eq!(query, "rust cef tutorial");
            assert_eq!(
                target_url,
                "https://www.google.com/search?q=rust%20cef%20tutorial"
            );
        }
        other => panic!("Expected SearchQuery, got {other:?}"),
    }

    assert!(validate_search_template("http://insecure.example/?q={searchTerms}").is_err());
    assert!(validate_search_template("https://missing-placeholder.example/search").is_err());
    assert!(validate_search_template("https://search.brave.com/search?q={searchTerms}").is_ok());

    // Chromium omnibox generated Google search rewrite -> DuckDuckGo when default == DuckDuckGo
    cfg.default_search_engine = SearchEnginePreset::Duckduckgo;
    let google_generated = "https://www.google.com/search?q=banyux+os+linux&ie=UTF-8";
    assert_eq!(
        rewrite_chromium_omnibox_search(google_generated, true, &cfg),
        Some("https://duckduckgo.com/?q=banyux%20os%20linux".to_string())
    );
    // Explicit user link click (is_generated_transition == false) is NOT rewritten
    assert_eq!(
        rewrite_chromium_omnibox_search(google_generated, false, &cfg),
        None
    );
    // When user chooses Google, no rewrite occurs
    cfg.default_search_engine = SearchEnginePreset::Google;
    assert_eq!(
        rewrite_chromium_omnibox_search(google_generated, true, &cfg),
        None
    );
}

#[test]
fn download_safety_blocks_traversal_symlinks_overwrites_and_flags_executables() {
    assert_eq!(sanitize_download_filename("../../.bashrc"), "bashrc");
    assert_eq!(sanitize_download_filename(".."), "download");
    assert_eq!(
        sanitize_download_filename("-oProxyCommand.txt"),
        "oProxyCommand.txt"
    );
    assert_eq!(sanitize_download_filename(". config\x00\n"), "config");

    let root = make_temp_dir("downloads");
    let dl_dir = root.join("Downloads");
    fs::create_dir_all(&dl_dir).expect("create Downloads");

    let first = resolve_unique_download_path(&dl_dir, "report.pdf").expect("first path");
    assert_eq!(first, dl_dir.join("report.pdf"));
    fs::write(&first, b"%PDF-1.7 safe pdf").expect("write first pdf");

    let second = resolve_unique_download_path(&dl_dir, "report.pdf").expect("second path");
    assert_eq!(second, dl_dir.join("report (1).pdf"));
    fs::write(&second, b"%PDF-1.7 second pdf").expect("write second pdf");

    let third = resolve_unique_download_path(&dl_dir, "report.pdf").expect("third path");
    assert_eq!(third, dl_dir.join("report (2).pdf"));

    // Symlinked download directory must be rejected
    let sym_dir = root.join("SymlinkDownloads");
    symlink(&dl_dir, &sym_dir).expect("symlink dir");
    assert!(matches!(
        resolve_unique_download_path(&sym_dir, "report.pdf"),
        Err(BrowserError::UnsafePath(_))
    ));

    // Risk classification: PDF is safe; .sh, .AppImage, +x, and \x7fELF require confirmation
    assert_eq!(classify_file_open_risk(&first), FileOpenRisk::SafeToOpen);

    let script_path = dl_dir.join("install.sh");
    fs::write(&script_path, b"echo hi\n").expect("write sh");
    assert_eq!(
        classify_file_open_risk(&script_path),
        FileOpenRisk::ExecutableRequiresConfirmation
    );

    let disguised_elf = dl_dir.join("picture.jpg");
    fs::write(&disguised_elf, b"\x7fELF\x02\x01\x01\x00payload").expect("write elf");
    assert_eq!(
        classify_file_open_risk(&disguised_elf),
        FileOpenRisk::ExecutableRequiresConfirmation
    );

    let chmod_exec = dl_dir.join("notes.txt");
    fs::write(&chmod_exec, b"plain text").expect("write txt");
    fs::set_permissions(&chmod_exec, fs::Permissions::from_mode(0o755)).expect("chmod +x");
    assert_eq!(
        classify_file_open_risk(&chmod_exec),
        FileOpenRisk::ExecutableRequiresConfirmation
    );

    let sym_file = dl_dir.join("link.pdf");
    symlink(&first, &sym_file).expect("symlink file");
    assert_eq!(
        classify_file_open_risk(&sym_file),
        FileOpenRisk::MissingOrUnsafePath
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn external_protocol_policy_blocks_script_file_and_option_injection_uris() {
    for forbidden in [
        "javascript:alert(document.cookie)",
        "vbscript:msgbox(1)",
        "data:text/html,<script>alert(1)</script>",
        "file:///etc/passwd",
        "mailto:-oProxyCommand=id",
        "ssh://-oProxyCommand=touch%20/tmp/pwn",
        "tel:--help",
        "mailto:user@example.com\nX-Injected:1",
        "https://mukutist.my.id",
    ] {
        assert!(
            matches!(
                evaluate_external_protocol(forbidden, Some("https://example.org")),
                ExternalProtocolAction::Block(_)
            ),
            "Expected Block for '{forbidden}'"
        );
    }

    assert_eq!(
        evaluate_external_protocol(
            "mailto:dev@mukutist.my.id?subject=BANYUX",
            Some("https://mukutist.my.id")
        ),
        ExternalProtocolAction::PromptOrCheckPermission {
            scheme: "mailto".to_string(),
            sanitized_uri: "mailto:dev@mukutist.my.id?subject=BANYUX".to_string(),
        }
    );
}

#[test]
fn rotating_logger_redacts_secrets_and_rotates_bounded_files() {
    assert_eq!(
        sanitize_url_for_log("https://mukti:supersecret@example.com/login?token=xyz123#hash"),
        "https://[REDACTED]@example.com/login?[REDACTED]"
    );

    let root = make_temp_dir("logs");
    let logger = RotatingLogger::with_limits(root.clone(), "browser.log", 256, 3)
        .expect("create rotating logger");

    for idx in 0..20 {
        logger
            .log(
                LogLevel::Info,
                "net",
                &format!(
                    "req #{idx} https://user:pw123@site.example/cb?code=secret999 Cookie: sid=abcdef X-Banyux-Token: deadbeef"
                ),
            )
            .expect("write log entry");
    }

    assert!(root.join("browser.log").is_file());
    assert!(root.join("browser.log.1").is_file());
    assert!(root.join("browser.log.3").is_file());
    assert!(
        !root.join("browser.log.4").exists(),
        "Backups beyond max_backups=3 must not accumulate"
    );

    for name in [
        "browser.log",
        "browser.log.1",
        "browser.log.2",
        "browser.log.3",
    ] {
        let content = fs::read_to_string(root.join(name)).unwrap_or_default();
        assert!(!content.contains("pw123"), "Password leaked into {name}");
        assert!(
            !content.contains("secret999"),
            "Query secret leaked into {name}"
        );
        assert!(!content.contains("sid=abcdef"), "Cookie leaked into {name}");
        assert!(
            !content.contains("deadbeef"),
            "X-Banyux-Token leaked into {name}"
        );
    }

    let _ = fs::remove_dir_all(&root);
}
