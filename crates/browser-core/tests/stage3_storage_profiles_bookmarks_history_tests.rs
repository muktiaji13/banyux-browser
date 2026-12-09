// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use browser_common::paths::BrowserPaths;
use browser_core::bookmarks::BookmarkService;
use browser_core::history::{HistoryDateRange, HistoryService};
use browser_core::private_session::{EphemeralDownload, PrivateSessionManager};
use browser_core::profiles::ProfileService;
use browser_core::tabs::TabSessionService;
use browser_storage::{Database, StorageWorker};
use std::fs;
use std::path::PathBuf;

fn make_temp_paths(tag: &str) -> (PathBuf, BrowserPaths) {
    let root =
        std::env::temp_dir().join(format!("banyux_browser_s3_{}_{}", tag, std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("create temp root");
    let paths = BrowserPaths::from_roots(
        &root.join("cfg"),
        &root.join("data"),
        &root.join("cache"),
        &root.join("Downloads"),
    );
    paths.ensure_layout().expect("ensure_layout");
    (root, paths)
}

#[test]
fn wal_sqlite_migration_is_idempotent_and_creates_all_seven_tables() {
    let (root, paths) = make_temp_paths("wal");
    {
        let db = Database::open(&paths.database_file).expect("first open");
        assert_eq!(
            db.journal_mode()
                .expect("journal mode")
                .to_ascii_lowercase(),
            "wal"
        );
        assert_eq!(db.applied_migration_versions().expect("versions"), vec![1]);
    }
    {
        let db2 = Database::open(&paths.database_file).expect("reopen idempotent");
        assert_eq!(db2.applied_migration_versions().expect("versions"), vec![1]);
        for table in [
            "profiles",
            "bookmarks",
            "history",
            "downloads",
            "settings",
            "site_permissions",
            "closed_tabs",
        ] {
            let exists: i64 = db2
                .conn()
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
                    [table],
                    |r| r.get(0),
                )
                .expect("table count");
            assert_eq!(exists, 1, "Expected table '{table}' to exist");
        }
    }
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn profiles_isolate_bookmarks_history_and_closed_tabs_strictly() {
    let (root, paths) = make_temp_paths("isolation");
    let worker = StorageWorker::spawn(&paths.database_file).expect("spawn storage worker");
    let profiles = ProfileService::new(worker.clone(), paths.clone());
    let bookmarks = BookmarkService::new(worker.clone());
    let history = HistoryService::new(worker.clone());
    let private_mgr = PrivateSessionManager::default();
    let tabs = TabSessionService::new(worker.clone(), private_mgr);

    let default_prof = profiles.ensure_default_profile().expect("default profile");
    let work_prof = profiles
        .create_profile("work", "Work Profile")
        .expect("create work profile");
    assert_ne!(default_prof.id, work_prof.id);
    assert!(PathBuf::from(&work_prof.directory).is_dir());

    bookmarks
        .add_bookmark(
            default_prof.id,
            None,
            "Personal Site",
            "https://mukutist.my.id",
        )
        .expect("default bookmark");
    bookmarks
        .add_bookmark(work_prof.id, None, "Work Docs", "https://docs.rs")
        .expect("work bookmark");

    assert_eq!(
        bookmarks
            .list_all(default_prof.id)
            .expect("list default")
            .len(),
        1
    );
    assert_eq!(
        bookmarks.list_all(work_prof.id).expect("list work").len(),
        1
    );
    assert_eq!(
        bookmarks.list_all(work_prof.id).expect("list work")[0].title,
        "Work Docs"
    );

    history
        .record_visit(
            default_prof.id,
            false,
            "https://archlinux.org",
            "Arch Linux",
        )
        .expect("visit 1");
    history
        .record_visit(
            default_prof.id,
            false,
            "https://archlinux.org",
            "Arch Linux",
        )
        .expect("visit 2");
    let def_hist = history
        .list_recent(default_prof.id, 10)
        .expect("default history");
    assert_eq!(def_hist.len(), 1);
    assert_eq!(def_hist[0].visit_count, 2);
    assert!(history
        .list_recent(work_prof.id, 10)
        .expect("work history")
        .is_empty());

    let def_win = tabs.open_window(default_prof.id, false, "https://rust-lang.org");
    let tab_id = def_win.tabs[0].tab_id;
    tabs.close_tab(def_win.window_id, tab_id)
        .expect("close default tab");
    assert_eq!(
        tabs.list_closed_tabs(default_prof.id, 10)
            .expect("default closed")
            .len(),
        1
    );
    assert!(tabs
        .list_closed_tabs(work_prof.id, 10)
        .expect("work closed")
        .is_empty());

    worker.shutdown();
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn bookmarks_reject_folder_cycles_and_round_trip_netscape_html() {
    let (root, paths) = make_temp_paths("bookmarks");
    let worker = StorageWorker::spawn(&paths.database_file).expect("spawn storage worker");
    let profiles = ProfileService::new(worker.clone(), paths.clone());
    let bookmarks = BookmarkService::new(worker.clone());

    let prof = profiles.ensure_default_profile().expect("default profile");
    let parent = bookmarks
        .create_folder(prof.id, None, "Engineering")
        .expect("create Engineering");
    let child = bookmarks
        .create_folder(prof.id, Some(parent.id), "Rust & CEF")
        .expect("create child folder");
    bookmarks
        .add_bookmark(
            prof.id,
            Some(child.id),
            "CEF Builds",
            "https://cef-builds.spotifycdn.com",
        )
        .expect("add nested link");

    // Moving `parent` inside `child` (or into itself) must fail cycle detection
    assert!(bookmarks
        .move_node(prof.id, parent.id, Some(parent.id), 0)
        .is_err());
    assert!(bookmarks
        .move_node(prof.id, parent.id, Some(child.id), 0)
        .is_err());

    let exported_html = bookmarks
        .export_netscape_html(prof.id)
        .expect("export netscape html");
    assert!(exported_html.contains("<!DOCTYPE NETSCAPE-Bookmark-file-1>"));
    assert!(exported_html.contains("Rust &amp; CEF"));

    let target_prof = profiles
        .create_profile("imported", "Imported Profile")
        .expect("imported profile");
    let imported_count = bookmarks
        .import_netscape_html(target_prof.id, &exported_html)
        .expect("import netscape html");
    assert_eq!(imported_count, 3);

    let found = bookmarks
        .search(target_prof.id, "spotifycdn")
        .expect("search imported");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].title, "CEF Builds");

    worker.shutdown();
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn private_sessions_refcount_per_profile_write_zero_sqlite_rows_and_skip_external_routing() {
    let (root, paths) = make_temp_paths("private");
    let worker = StorageWorker::spawn(&paths.database_file).expect("spawn storage worker");
    let profiles = ProfileService::new(worker.clone(), paths);
    let history = HistoryService::new(worker.clone());
    let private_mgr = PrivateSessionManager::default();
    let tabs = TabSessionService::new(worker.clone(), private_mgr.clone());

    let work = profiles
        .create_profile("work", "Work")
        .expect("work profile");
    let personal = profiles
        .create_profile("personal", "Personal")
        .expect("personal profile");

    let normal_work_win = tabs.open_window(work.id, false, "banyux://newtab");
    let priv_work_1 = tabs.open_window(work.id, true, "https://secret-work-1.example");
    let priv_work_2 = tabs.open_window(work.id, true, "https://secret-work-2.example");
    let priv_personal_1 = tabs.open_window(personal.id, true, "https://secret-personal.example");

    // Focus private window, then check external .desktop URL routing -> MUST still route to normal_work_win
    tabs.focus_window(priv_work_2.window_id);
    assert_eq!(
        tabs.resolve_external_url_target_window(work.id),
        Some(normal_work_win.window_id)
    );

    // Private history visit & private closed tab must write 0 rows to SQLite
    assert!(!history
        .record_visit(work.id, true, "https://secret-work-1.example", "Secret")
        .expect("private visit"));
    let closed_priv_tab = priv_work_1.tabs[0].tab_id;
    tabs.close_tab(priv_work_1.window_id, closed_priv_tab)
        .expect("close private tab");

    // Record ephemeral downloads in both `work` and `personal` private sessions
    private_mgr.record_ephemeral_download(EphemeralDownload {
        id: 101,
        source_profile_id: work.id,
        url: "https://files.example/work.zip".to_string(),
        filename: "work.zip".to_string(),
        destination: "/tmp/work.zip".to_string(),
        total_bytes: 1024,
        received_bytes: 1024,
        state: "completed".to_string(),
        sha256: None,
        error_message: None,
        started_at: 1700000000,
        completed_at: Some(1700000005),
    });
    private_mgr.record_ephemeral_download(EphemeralDownload {
        id: 202,
        source_profile_id: personal.id,
        url: "https://files.example/personal.zip".to_string(),
        filename: "personal.zip".to_string(),
        destination: "/tmp/personal.zip".to_string(),
        total_bytes: 2048,
        received_bytes: 2048,
        state: "completed".to_string(),
        sha256: None,
        error_message: None,
        started_at: 1700000000,
        completed_at: Some(1700000005),
    });

    // Closing 1 of 2 `work` private windows (2 -> 1) MUST preserve `work` ephemeral state
    let (_, was_priv_1, should_purge_1) = tabs
        .close_window(priv_work_1.window_id)
        .expect("close priv_work_1");
    assert!(was_priv_1);
    assert!(
        !should_purge_1,
        "2 -> 1 private windows must NOT purge profile's private context"
    );
    assert_eq!(private_mgr.list_ephemeral_downloads(work.id).len(), 1);

    // Closing 2nd `work` private window (1 -> 0) MUST purge `work` ephemeral state while leaving `personal` untouched
    let (_, was_priv_2, should_purge_2) = tabs
        .close_window(priv_work_2.window_id)
        .expect("close priv_work_2");
    assert!(was_priv_2);
    assert!(
        should_purge_2,
        "1 -> 0 private windows MUST signal context purge"
    );
    assert!(private_mgr.list_ephemeral_downloads(work.id).is_empty());
    assert_eq!(
        private_mgr.list_ephemeral_downloads(personal.id).len(),
        1,
        "Personal profile's active private window must remain untouched"
    );

    let _ = tabs.close_window(priv_personal_1.window_id);
    assert!(private_mgr.list_ephemeral_downloads(personal.id).is_empty());

    // Verify ZERO rows leaked into SQLite history, closed_tabs, or downloads
    let (hist_cnt, closed_cnt, dl_cnt) = worker
        .call(|db| {
            let h: i64 = db
                .conn()
                .query_row("SELECT COUNT(*) FROM history", [], |r| r.get(0))
                .unwrap_or(0);
            let c: i64 = db
                .conn()
                .query_row("SELECT COUNT(*) FROM closed_tabs", [], |r| r.get(0))
                .unwrap_or(0);
            let d: i64 = db
                .conn()
                .query_row("SELECT COUNT(*) FROM downloads", [], |r| r.get(0))
                .unwrap_or(0);
            Ok((h, c, d))
        })
        .expect("count sqlite rows");
    assert_eq!(hist_cnt, 0);
    assert_eq!(closed_cnt, 0);
    assert_eq!(dl_cnt, 0);

    // Also verify date-range history delete on normal visits
    history
        .record_visit(work.id, false, "https://banyux.example/docs", "BANYUX Docs")
        .expect("normal visit");
    assert_eq!(
        history
            .search(
                work.id,
                "banyux",
                HistoryDateRange {
                    from_ts: None,
                    to_ts: None
                },
                10
            )
            .expect("search history")
            .len(),
        1
    );
    assert_eq!(history.clear_all(work.id).expect("clear all"), 1);

    worker.shutdown();
    let _ = fs::remove_dir_all(&root);
}
