// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use browser_engine::poc_smoke::run_stage0_headless_verification;
use std::fs;
use std::path::{Path, PathBuf};

fn locate_helper_binary() -> PathBuf {
    let exe = std::env::current_exe().expect("current test executable path");
    let target_profile_dir = exe
        .parent()
        .and_then(|deps| deps.parent())
        .expect("target/<profile> directory");
    target_profile_dir.join("banyux-browser-helper")
}

fn main() {
    let workspace_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root");
    let mv3_ext_dir = workspace_root.join("resources/extensions/banyux-mv3-test");
    assert!(
        mv3_ext_dir.join("manifest.json").is_file(),
        "MV3 fixture manifest.json missing"
    );

    let helper_bin = locate_helper_binary();
    assert!(
        helper_bin.is_file(),
        "banyux-browser-helper binary must be built before running Stage 0 gate: {}",
        helper_bin.display()
    );

    let tmp_root = std::env::temp_dir().join(format!("banyux_browser_s0_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp_root);
    let root_cache_dir = tmp_root.join("profiles");
    fs::create_dir_all(&root_cache_dir).expect("create root_cache_dir");

    let report = run_stage0_headless_verification(&helper_bin, &mv3_ext_dir, &root_cache_dir)
        .expect("Stage 0 CEF 158 Chrome-Runtime PoC must succeed");

    println!(
        "[STAGE0-REPORT] {}",
        serde_json::to_string_pretty(&report).unwrap_or_default()
    );

    assert!(
        report.chrome_runtime_active,
        "CEF_RUNTIME_STYLE_CHROME must be active"
    );
    assert!(report.page_rendered, "Chromium page must render");
    assert_eq!(
        report.js_eval_result, "BANYUX_STAGE0_OK",
        "JavaScript execution in renderer must propagate back cleanly"
    );
    assert!(
        report.renderer_count >= 1,
        "Multi-process Chromium must spawn at least 1 sandboxed renderer helper"
    );
    assert!(
        report.all_renderers_seccomp_sandboxed,
        "Every renderer process must run with Seccomp: 2 and non-root UID (no_sandbox = 0)"
    );
    assert!(
        report.mv3_content_script_active,
        "Manifest V3 content script must execute on target page"
    );
    assert!(
        report.mv3_service_worker_active,
        "Manifest V3 background service worker + chrome.storage.local + chrome.action must respond"
    );
    assert!(report.clean_shutdown, "CEF shutdown must complete cleanly");

    let _ = fs::remove_dir_all(&tmp_root);
    println!("stage0_cef_poc_gate: ALL STAGE 0 ACCEPTANCE CRITERIA PASSED");
}
