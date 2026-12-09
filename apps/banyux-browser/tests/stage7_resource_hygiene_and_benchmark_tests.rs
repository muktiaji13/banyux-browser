// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use browser_common::paths::BrowserPaths;
use browser_core::resource::{
    evaluate_tab_discard, sample_browser_process_tree, ProcessRole, TabDiscardDecision,
    TabDiscardSignals,
};
use browser_engine::runtime::run_stage7_headless_benchmarks;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_rs_files(&p, out);
        } else if p.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(p);
        }
    }
}

fn locate_profile_binary(name: &str) -> PathBuf {
    let exe = std::env::current_exe().expect("test exe");
    exe.parent()
        .and_then(|deps| deps.parent())
        .expect("target profile dir")
        .join(name)
}

fn main() {
    let workspace_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root");

    // 1. Live `/proc` Process-Tree Sampler Accuracy on Current Process
    let self_snap = sample_browser_process_tree(std::process::id());
    assert!(self_snap.total_processes >= 1);
    assert!(self_snap.total_rss_kib > 0);
    assert!(self_snap.total_pss_kib > 0);
    assert!(self_snap
        .entries
        .iter()
        .any(|e| e.role == ProcessRole::BrowserMain));

    // 2. Conservative `TabDiscardPolicy` Guard Verification
    let base_idle = TabDiscardSignals {
        is_active: false,
        is_pinned: false,
        playing_audio: false,
        capturing_media: false,
        has_webrtc: false,
        has_active_download: false,
        has_unsaved_form: false,
        pending_navigation: false,
        recent_user_interaction_secs: 900,
        min_idle_secs_before_discard: 600,
    };
    assert_eq!(
        evaluate_tab_discard(&base_idle),
        TabDiscardDecision::EligibleForConservativeDiscard
    );

    for guarded in [
        TabDiscardSignals {
            is_active: true,
            ..base_idle.clone()
        },
        TabDiscardSignals {
            is_pinned: true,
            ..base_idle.clone()
        },
        TabDiscardSignals {
            playing_audio: true,
            ..base_idle.clone()
        },
        TabDiscardSignals {
            capturing_media: true,
            ..base_idle.clone()
        },
        TabDiscardSignals {
            has_webrtc: true,
            ..base_idle.clone()
        },
        TabDiscardSignals {
            has_active_download: true,
            ..base_idle.clone()
        },
        TabDiscardSignals {
            has_unsaved_form: true,
            ..base_idle.clone()
        },
        TabDiscardSignals {
            pending_navigation: true,
            ..base_idle.clone()
        },
        TabDiscardSignals {
            recent_user_interaction_secs: 120,
            ..base_idle
        },
    ] {
        assert!(
            matches!(
                evaluate_tab_discard(&guarded),
                TabDiscardDecision::KeepResident { .. }
            ),
            "TabDiscardPolicy must keep tab resident for {guarded:?}"
        );
    }

    // 3. Static Production Code Hygiene Audit across `crates/*/src` and `apps/*/src`
    let mut prod_rs_files = Vec::new();
    if let Ok(crates_entries) = fs::read_dir(workspace_root.join("crates")) {
        for e in crates_entries.flatten() {
            collect_rs_files(&e.path().join("src"), &mut prod_rs_files);
        }
    }
    if let Ok(apps_entries) = fs::read_dir(workspace_root.join("apps")) {
        for e in apps_entries.flatten() {
            collect_rs_files(&e.path().join("src"), &mut prod_rs_files);
        }
    }
    assert!(
        prod_rs_files.len() >= 20,
        "Expected >= 20 production .rs files, found {}",
        prod_rs_files.len()
    );

    // Construct forbidden patterns dynamically so this test file itself remains clean too
    let pat_unwrap = concat!(".unwrap", "()");
    let pat_expect = concat!(".expect", "(");
    let pat_no_sandbox = concat!("--no-", "sandbox");
    let pat_single_proc = concat!("--single-", "process");
    let pat_no_site_iso = concat!("--disable-site-", "isolation");
    let pat_cmd_sh = concat!("Command::new(\"", "sh\")");
    let pat_cmd_bash = concat!("Command::new(\"", "bash\")");
    let pat_home = concat!("/ho", "me/");

    for rs_path in &prod_rs_files {
        let src = fs::read_to_string(rs_path).expect("read rs file");
        for forbidden in [
            pat_unwrap,
            pat_expect,
            pat_no_sandbox,
            pat_single_proc,
            pat_no_site_iso,
            pat_cmd_sh,
            pat_cmd_bash,
            pat_home,
        ] {
            assert!(
                !src.contains(forbidden),
                "Static hygiene violation in '{}': found forbidden token '{}'",
                rs_path.display(),
                forbidden
            );
        }
    }

    // 4. CLI `--status-json` & `--doctor` Latency (< 100 ms) and JSON Schema Check
    let browser_bin = locate_profile_binary("banyux-browser");
    let helper_bin = locate_profile_binary("banyux-browser-helper");
    assert!(browser_bin.is_file(), "banyux-browser binary must exist");
    assert!(
        helper_bin.is_file(),
        "banyux-browser-helper binary must exist"
    );

    let tmp_root =
        std::env::temp_dir().join(format!("banyux_browser_s8_bench_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp_root);
    fs::create_dir_all(&tmp_root).expect("create tmp root");

    // Warm ELF page cache once (unstripped dev libcef.so is 1.4 GiB on disk) before measuring steady-state CLI latency
    let warmup = Command::new(&browser_bin)
        .arg("--version")
        .output()
        .expect("run --version warmup");
    assert!(warmup.status.success());

    let t0 = Instant::now();
    let status_out = Command::new(&browser_bin)
        .arg("--status-json")
        .env("HOME", &tmp_root)
        .output()
        .expect("run --status-json");
    let status_ms = t0.elapsed().as_millis();
    assert!(status_out.status.success());
    assert!(
        status_ms < 100,
        "--status-json took {status_ms} ms (must be < 100 ms)"
    );
    let parsed_status: serde_json::Value =
        serde_json::from_slice(&status_out.stdout).expect("valid status json");
    assert_eq!(parsed_status["app_id"], "org.banyux.Browser");
    assert_eq!(parsed_status["sandbox_supported"], true);

    let t1 = Instant::now();
    let doctor_out = Command::new(&browser_bin)
        .arg("--doctor")
        .env("HOME", &tmp_root)
        .output()
        .expect("run --doctor");
    let doctor_ms = t1.elapsed().as_millis();
    assert!(doctor_out.status.success());
    assert!(
        doctor_ms < 100,
        "--doctor took {doctor_ms} ms (must be < 100 ms)"
    );

    // 5. Real Headless Xvfb Celeron N4020 Multi-Tab & Process-Tree PSS/RSS Benchmark
    let paths = BrowserPaths::from_roots(
        &tmp_root.join("cfg"),
        &tmp_root.join("data"),
        &tmp_root.join("cache"),
        &tmp_root.join("Downloads"),
    );
    let bench = run_stage7_headless_benchmarks(&helper_bin, paths)
        .expect("Headless Celeron N4020 multi-tab benchmark must succeed");

    println!(
        "[STAGE7-BENCHMARK-REPORT] {}",
        serde_json::to_string_pretty(&bench).unwrap_or_default()
    );

    assert!(bench.startup_to_newtab_ms > 0);
    assert!(bench.newtab_pss_kib > 0);
    assert!(bench.one_tab_pss_kib > 0);
    assert!(bench.five_tabs_pss_kib >= bench.one_tab_pss_kib);
    assert!(bench.post_close_idle_pss_kib > 0);
    assert!(bench.all_renderers_seccomp_sandboxed);

    let _ = fs::remove_dir_all(&tmp_root);
    println!("stage7_resource_hygiene_and_benchmark_tests: ALL PASSED");
}
