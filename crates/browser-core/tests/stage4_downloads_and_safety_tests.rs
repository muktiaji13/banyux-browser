// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use browser_common::download_safety::FileOpenRisk;
use browser_common::paths::BrowserPaths;
use browser_core::downloads::{DownloadControlAction, DownloadState, OpenDownloadResult};
use browser_core::BrowserCore;
use std::fs;
use std::path::PathBuf;

fn setup_core(tag: &str) -> (PathBuf, BrowserCore, i64, PathBuf) {
    let root =
        std::env::temp_dir().join(format!("banyux_browser_s5_{}_{}", tag, std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("create temp root");
    let dl_dir = root.join("Downloads");
    fs::create_dir_all(&dl_dir).expect("create Downloads dir");

    let paths = BrowserPaths::from_roots(
        &root.join("cfg"),
        &root.join("data"),
        &root.join("cache"),
        &dl_dir,
    );
    let (core, default_prof) = BrowserCore::initialize(paths).expect("init BrowserCore");
    (root, core, default_prof.id, dl_dir)
}

#[test]
fn normal_downloads_sanitize_traversal_prevent_overwrites_compute_sha256_and_gate_executables() {
    let (root, core, profile_id, dl_dir) = setup_core("normal_dl");

    // 1. Path traversal in suggested filename is neutralized inside Downloads
    let traversal = core
        .downloads
        .start_download(
            profile_id,
            false,
            "https://mirror.example/../../.bashrc",
            "../../.bashrc",
            &dl_dir,
            128,
        )
        .expect("start traversal download");
    assert_eq!(traversal.filename, "bashrc");
    assert_eq!(PathBuf::from(&traversal.destination), dl_dir.join("bashrc"));
    assert_eq!(
        traversal.sha256, None,
        "Checksum must be None until actually computed"
    );

    // 2. Collision numbering (`archive.tar.gz` -> `archive (1).tar.gz`)
    let d1 = core
        .downloads
        .start_download(
            profile_id,
            false,
            "https://releases.example/archive.tar.gz",
            "archive.tar.gz",
            &dl_dir,
            6,
        )
        .expect("start d1");
    fs::write(&d1.destination, b"banyux").expect("write d1 payload");
    core.downloads
        .update_progress(
            profile_id,
            false,
            d1.id,
            6,
            6,
            600,
            DownloadState::Completed,
            None,
        )
        .expect("complete d1");

    let d2 = core
        .downloads
        .start_download(
            profile_id,
            false,
            "https://releases.example/archive.tar.gz",
            "archive.tar.gz",
            &dl_dir,
            10,
        )
        .expect("start colliding d2");
    assert_eq!(d2.filename, "archive (1).tar.gz");

    // Pause / Resume / Cancel controls
    let paused = core
        .downloads
        .control_download(profile_id, false, d2.id, DownloadControlAction::Pause)
        .expect("pause d2")
        .expect("d2 exists");
    assert_eq!(paused.state, DownloadState::Paused);
    let cancelled = core
        .downloads
        .control_download(profile_id, false, d2.id, DownloadControlAction::Cancel)
        .expect("cancel d2")
        .expect("d2 exists");
    assert_eq!(cancelled.state, DownloadState::Cancelled);

    // 3. On-demand SHA-256 of "banyux" (`echo -n banyux | sha256sum`)
    let digest = core
        .downloads
        .compute_sha256_on_demand(profile_id, false, d1.id)
        .expect("compute sha256");
    assert_eq!(
        digest,
        "9b557f997330f851619a5bc0d98b58073d8487717eb17a19655529c4e2ee8948"
    );
    let listed = core
        .downloads
        .list_downloads(profile_id, false)
        .expect("list downloads");
    let found_d1 = listed.iter().find(|r| r.id == d1.id).expect("d1 in list");
    assert_eq!(found_d1.sha256.as_deref(), Some(digest.as_str()));

    // Safe non-executable `.tar.gz` opens directly without executable warning
    assert_eq!(
        core.downloads
            .prepare_open_downloaded_file(profile_id, false, d1.id, false)
            .expect("open safe archive"),
        OpenDownloadResult::ReadyToLaunchXdgOpen {
            target_path: PathBuf::from(&d1.destination)
        }
    );

    // 4. Executable `.AppImage` / `\x7fELF` MUST require `confirm_executable: true`
    let appimg = core
        .downloads
        .start_download(
            profile_id,
            false,
            "https://releases.example/tool.AppImage",
            "tool.AppImage",
            &dl_dir,
            16,
        )
        .expect("start appimage");
    fs::write(&appimg.destination, b"\x7fELF\x02\x01\x01\x00binary!!").expect("write elf");
    core.downloads
        .update_progress(
            profile_id,
            false,
            appimg.id,
            16,
            16,
            1600,
            DownloadState::Completed,
            None,
        )
        .expect("complete appimage");

    assert_eq!(
        core.downloads
            .prepare_open_downloaded_file(profile_id, false, appimg.id, false)
            .expect("unconfirmed executable open"),
        OpenDownloadResult::RequiresExecutableConfirmation {
            risk: FileOpenRisk::ExecutableRequiresConfirmation,
            filename: "tool.AppImage".to_string(),
        }
    );
    assert_eq!(
        core.downloads
            .prepare_open_downloaded_file(profile_id, false, appimg.id, true)
            .expect("confirmed executable open"),
        OpenDownloadResult::ReadyToLaunchXdgOpen {
            target_path: PathBuf::from(&appimg.destination)
        }
    );

    core.shutdown();
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn private_downloads_never_touch_sqlite_and_purge_metadata_on_last_private_window_close() {
    let (root, core, profile_id, dl_dir) = setup_core("private_dl");

    let priv_win_1 = core.tabs.open_window(profile_id, true, "banyux://newtab");
    let priv_win_2 = core.tabs.open_window(profile_id, true, "banyux://newtab");

    let pdl = core
        .downloads
        .start_download(
            profile_id,
            true,
            "https://private.example/confidential.pdf",
            "confidential.pdf",
            &dl_dir,
            9,
        )
        .expect("start private download");
    fs::write(&pdl.destination, b"%PDF-priv").expect("write private pdf");
    core.downloads
        .update_progress(
            profile_id,
            true,
            pdl.id,
            9,
            9,
            900,
            DownloadState::Completed,
            None,
        )
        .expect("complete private download");

    // Normal profile list sees 0 downloads; private list sees 1
    assert!(core
        .downloads
        .list_downloads(profile_id, false)
        .expect("normal list")
        .is_empty());
    assert_eq!(
        core.downloads
            .list_downloads(profile_id, true)
            .expect("private list")
            .len(),
        1
    );

    // Verify SQLite `downloads` table strictly has 0 rows
    let sqlite_rows: i64 = core
        .storage
        .call(|db| {
            Ok(db
                .conn()
                .query_row("SELECT COUNT(*) FROM downloads", [], |r| r.get(0))
                .unwrap_or(-1))
        })
        .expect("count sqlite downloads");
    assert_eq!(
        sqlite_rows, 0,
        "Private downloads must write 0 rows to SQLite"
    );

    // Close 1st private window (2 -> 1): private download metadata remains visible
    core.tabs.close_window(priv_win_1.window_id);
    assert_eq!(
        core.downloads
            .list_downloads(profile_id, true)
            .expect("private list after 2->1")
            .len(),
        1
    );

    // Close 2nd private window (1 -> 0): private download metadata is purged from RAM, while file on disk remains
    core.tabs.close_window(priv_win_2.window_id);
    assert!(core
        .downloads
        .list_downloads(profile_id, true)
        .expect("private list after 1->0")
        .is_empty());
    assert!(
        PathBuf::from(&pdl.destination).is_file(),
        "Explicitly downloaded file on disk remains in ~/Downloads"
    );

    core.shutdown();
    let _ = fs::remove_dir_all(&root);
}
