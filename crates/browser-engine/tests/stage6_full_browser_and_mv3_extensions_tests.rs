// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use browser_common::paths::BrowserPaths;
use browser_core::extensions::ApiSupportStatus;
use browser_core::BrowserCore;
use browser_engine::runtime::run_stage6_headless_e2e_verification;
use std::fs;
use std::path::{Path, PathBuf};

fn locate_helper_binary() -> PathBuf {
    let exe = std::env::current_exe().expect("current test exe");
    exe.parent()
        .and_then(|deps| deps.parent())
        .expect("target profile dir")
        .join("banyux-browser-helper")
}

fn main() {
    let workspace_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root");
    let mv3_fixture = workspace_root.join("resources/extensions/banyux-mv3-test");
    assert!(mv3_fixture.join("manifest.json").is_file());

    let tmp_root =
        std::env::temp_dir().join(format!("banyux_browser_s7_e2e_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp_root);
    fs::create_dir_all(&tmp_root).expect("create temp root");

    let paths = BrowserPaths::from_roots(
        &tmp_root.join("cfg"),
        &tmp_root.join("data"),
        &tmp_root.join("cache"),
        &tmp_root.join("Downloads"),
    );

    // Part 1: Pure-Rust ExtensionService manifest validation, permission display, enable/disable/remove
    {
        let (core, default_prof) = BrowserCore::initialize(paths.clone()).expect("init core");

        // Reject invalid / missing manifest directory
        assert!(core
            .extensions
            .install_unpacked(default_prof.id, &tmp_root.join("nonexistent"), "bad")
            .is_err());

        // Install valid MV3 unpacked extension into app-managed `~/.local/share/banyux-browser/extensions/<slug>`
        let installed = core
            .extensions
            .install_unpacked(default_prof.id, &mv3_fixture, "banyux-mv3-test")
            .expect("install unpacked mv3");
        assert_eq!(installed.manifest_version, 3);
        assert!(installed.enabled);
        assert!(installed.permissions.contains(&"storage".to_string()));
        assert!(installed.permissions.contains(&"tabs".to_string()));
        assert!(installed
            .host_permissions
            .iter()
            .any(|h| h.contains("127.0.0.1")));

        // Normal profile gets `--load-extension`, whereas private session excludes it by default!
        let normal_dirs = core
            .extensions
            .enabled_extension_dirs_for_launch(default_prof.id, false)
            .expect("normal launch dirs");
        assert_eq!(normal_dirs.len(), 1);
        let private_dirs = core
            .extensions
            .enabled_extension_dirs_for_launch(default_prof.id, true)
            .expect("private launch dirs");
        assert!(
            private_dirs.is_empty(),
            "Extensions must be disabled by default in private sessions"
        );

        // Toggle disable -> 0 launch dirs; toggle enable -> 1 launch dir
        core.extensions
            .set_enabled(default_prof.id, "banyux-mv3-test", false)
            .expect("disable ext");
        assert!(core
            .extensions
            .enabled_extension_dirs_for_launch(default_prof.id, false)
            .expect("disabled dirs")
            .is_empty());
        core.extensions
            .set_enabled(default_prof.id, "banyux-mv3-test", true)
            .expect("re-enable ext");

        // Verify honest empirical API matrix includes Supported and Unsupported entries
        let matrix = core.extensions.supported_api_matrix();
        assert!(matrix
            .iter()
            .any(|m| m.api == "chrome.storage" && m.status == ApiSupportStatus::Supported));
        assert!(matrix
            .iter()
            .any(|m| m.api == "chrome.identity" && m.status == ApiSupportStatus::Unsupported));

        core.shutdown();
    }

    // Part 2: Full Headless Xvfb Chrome-Runtime Engine E2E Integration
    // Verifies `banyux://newtab` scheme handler, normal tab history persistence + adblock interception,
    // isolated private window zero-SQLite guarantee, Seccomp: 2 sandbox, and live MV3 extension execution.
    let helper_bin = locate_helper_binary();
    assert!(
        helper_bin.is_file(),
        "banyux-browser-helper binary missing at {}",
        helper_bin.display()
    );

    let e2e = run_stage6_headless_e2e_verification(&helper_bin, paths)
        .expect("Full Stage 6 Chrome-Runtime E2E verification must succeed");

    println!(
        "[STAGE6-E2E-REPORT] {}",
        serde_json::to_string_pretty(&e2e).unwrap_or_default()
    );

    assert!(
        e2e.webui_newtab_rendered,
        "banyux://newtab must render via SchemeHandlerFactory"
    );
    assert!(e2e.normal_page_rendered, "Normal HTTP page must render");
    assert!(
        e2e.adblock_blocked_subresources >= 1,
        "CefResourceRequestHandler must block 3rd-party tracker subresources"
    );
    assert!(
        e2e.normal_history_persisted,
        "Normal tab navigation must persist to WAL SQLite history"
    );
    assert!(
        e2e.private_window_rendered && e2e.private_history_zero_rows,
        "Private window must render with isolated CefRequestContext and write 0 rows to SQLite"
    );
    assert!(
        e2e.all_renderers_seccomp_sandboxed,
        "All renderer processes must remain Seccomp: 2 sandboxed"
    );
    assert!(
        e2e.mv3_extension_verified,
        "Installed MV3 extension must execute content_script and background service_worker"
    );

    let _ = fs::remove_dir_all(&tmp_root);
    println!("stage6_full_browser_and_mv3_extensions_tests: ALL PASSED");
}
