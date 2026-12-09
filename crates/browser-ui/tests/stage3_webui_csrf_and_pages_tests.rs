// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use browser_common::config::SearchEnginePreset;
use browser_common::paths::BrowserPaths;
use browser_core::BrowserCore;
use browser_ui::csrf::CapabilityToken;
use browser_ui::router::{UiRequest, WebUiRouter};
use std::fs;
use std::path::PathBuf;

fn make_test_router(tag: &str) -> (PathBuf, BrowserCore, i64, CapabilityToken, WebUiRouter) {
    let root =
        std::env::temp_dir().join(format!("banyux_browser_s4_{}_{}", tag, std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("create temp dir");
    let paths = BrowserPaths::from_roots(
        &root.join("cfg"),
        &root.join("data"),
        &root.join("cache"),
        &root.join("Downloads"),
    );
    let (core, default_prof) = BrowserCore::initialize(paths).expect("init BrowserCore");
    let token = CapabilityToken::generate().expect("generate 256-bit capability token");
    let router = WebUiRouter::new(core.clone(), token.clone());
    (root, core, default_prof.id, token, router)
}

#[test]
fn csrf_rejects_cross_origin_extension_empty_origin_and_bad_tokens_with_zero_mutation() {
    let (root, core, profile_id, token, router) = make_test_router("csrf");
    let valid_hex = token.as_hex().to_string();
    let payload = br#"{"title":"Evil Bookmark","url":"https://evil.example"}"#.to_vec();

    // 1. Public web origin (`https://evil.example`) with leaked/guessed token -> 403
    let resp_web = router.handle(UiRequest {
        method: "POST".to_string(),
        url: "banyux://api/bookmarks/add".to_string(),
        profile_id,
        is_private: false,
        frame_origin: Some("https://evil.example".to_string()),
        referrer: Some("https://evil.example/attack.html".to_string()),
        x_banyux_token: Some(valid_hex.clone()),
        body: payload.clone(),
    });
    assert_eq!(resp_web.status_code, 403);

    // 2. Chrome extension origin (`chrome-extension://abcdefghijklmnop`) -> 403
    let resp_ext = router.handle(UiRequest {
        method: "POST".to_string(),
        url: "banyux://api/bookmarks/add".to_string(),
        profile_id,
        is_private: false,
        frame_origin: Some("chrome-extension://abcdefghijklmnop".to_string()),
        referrer: None,
        x_banyux_token: Some(valid_hex.clone()),
        body: payload.clone(),
    });
    assert_eq!(resp_ext.status_code, 403);

    // 3. Missing/empty frame_origin AND missing/empty referrer -> 403
    let resp_empty_origin = router.handle(UiRequest {
        method: "POST".to_string(),
        url: "banyux://api/bookmarks/add".to_string(),
        profile_id,
        is_private: false,
        frame_origin: None,
        referrer: Some(String::new()),
        x_banyux_token: Some(valid_hex),
        body: payload.clone(),
    });
    assert_eq!(resp_empty_origin.status_code, 403);

    // 4. Trusted `banyux://bookmarks` origin but wrong/missing X-Banyux-Token -> 403
    let resp_bad_tok = router.handle(UiRequest {
        method: "POST".to_string(),
        url: "banyux://api/bookmarks/add".to_string(),
        profile_id,
        is_private: false,
        frame_origin: Some("banyux://bookmarks".to_string()),
        referrer: Some("banyux://bookmarks/".to_string()),
        x_banyux_token: Some("0".repeat(64)),
        body: payload,
    });
    assert_eq!(resp_bad_tok.status_code, 403);

    // Zero database mutation occurred across all 4 attack attempts
    assert!(core
        .bookmarks
        .list_all(profile_id)
        .expect("list bookmarks")
        .is_empty());

    core.shutdown();
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn internal_pages_render_csp_locked_offline_html_and_honest_private_and_password_notices() {
    let (root, core, profile_id, _token, router) = make_test_router("pages");

    for url in [
        "banyux://newtab",
        "banyux://newtab?mode=private",
        "banyux://bookmarks",
        "banyux://history",
        "banyux://downloads",
        "banyux://extensions",
        "banyux://privacy",
        "banyux://profiles",
        "banyux://diagnostics",
        "banyux://settings#passwords",
        "banyux://crash?url=https%3A%2F%2Fexample.com&reason=renderer_terminated",
    ] {
        let resp = router.handle(UiRequest {
            method: "GET".to_string(),
            url: url.to_string(),
            profile_id,
            is_private: url.contains("mode=private"),
            frame_origin: None,
            referrer: None,
            x_banyux_token: None,
            body: Vec::new(),
        });
        assert_eq!(resp.status_code, 200, "Failed GET {url}");
        assert_eq!(resp.mime_type, "text/html");

        let csp = resp
            .headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("Content-Security-Policy"))
            .map(|(_, v)| v.as_str())
            .expect("CSP header must exist");
        assert!(csp.contains("default-src 'self'"));
        assert!(csp.contains("connect-src banyux://api"));
        assert!(csp.contains("object-src 'none'"));

        let html = String::from_utf8(resp.body).expect("utf-8 html");
        // Verify zero external CDN / remote asset fetches (`src="http` or `href="http` on stylesheet/script)
        assert!(
            !html.contains("<script src=\"http")
                && !html.contains("<link rel=\"stylesheet\" href=\"http"),
            "Internal page {url} must not fetch remote assets"
        );

        if url.contains("mode=private") {
            assert!(
                html.contains("does not make you anonymous") || html.contains("ISP"),
                "Private newtab must display honest non-anonymity disclosure"
            );
        }
        if url.contains("settings") {
            assert!(
                html.contains("Secret Service") || html.contains("libsecret"),
                "Settings #passwords must explain MVP disabled password storage honestly"
            );
        }
    }

    core.shutdown();
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn authenticated_webui_api_mutates_bookmarks_history_profiles_and_settings() {
    let (root, core, profile_id, token, router) = make_test_router("mutations");
    let tok = token.as_hex().to_string();

    // 1. Add bookmark via POST banyux://api/bookmarks/add
    let add_bm = router.handle(UiRequest {
        method: "POST".to_string(),
        url: "banyux://api/bookmarks/add".to_string(),
        profile_id,
        is_private: false,
        frame_origin: Some("banyux://bookmarks".to_string()),
        referrer: Some("banyux://bookmarks".to_string()),
        x_banyux_token: Some(tok.clone()),
        body: br#"{"title":"BANYUX Portal","url":"https://mukutist.my.id"}"#.to_vec(),
    });
    assert_eq!(add_bm.status_code, 200);
    assert_eq!(
        core.bookmarks
            .list_all(profile_id)
            .expect("bookmarks")
            .len(),
        1
    );

    // 2. Clear history via POST banyux://api/history/clear
    core.history
        .record_visit(profile_id, false, "https://archlinux.org", "Arch")
        .expect("seed history");
    let clr_hist = router.handle(UiRequest {
        method: "POST".to_string(),
        url: "banyux://api/history/clear".to_string(),
        profile_id,
        is_private: false,
        frame_origin: Some("banyux://history".to_string()),
        referrer: Some("banyux://history".to_string()),
        x_banyux_token: Some(tok.clone()),
        body: b"{}".to_vec(),
    });
    assert_eq!(clr_hist.status_code, 200);
    assert!(core
        .history
        .list_recent(profile_id, 10)
        .expect("history after clear")
        .is_empty());

    // 3. Create profile via POST banyux://api/profiles/create
    let create_prof = router.handle(UiRequest {
        method: "POST".to_string(),
        url: "banyux://api/profiles/create".to_string(),
        profile_id,
        is_private: false,
        frame_origin: Some("banyux://profiles".to_string()),
        referrer: Some("banyux://profiles".to_string()),
        x_banyux_token: Some(tok.clone()),
        body: br#"{"slug":"work","name":"Work Workspace"}"#.to_vec(),
    });
    assert_eq!(create_prof.status_code, 200);
    assert!(core
        .profiles
        .get_by_slug("work")
        .expect("get work")
        .is_some());

    // 4. Update config.toml search engine via POST banyux://api/settings/update
    let upd_cfg = router.handle(UiRequest {
        method: "POST".to_string(),
        url: "banyux://api/settings/update".to_string(),
        profile_id,
        is_private: false,
        frame_origin: Some("banyux://settings".to_string()),
        referrer: Some("banyux://settings".to_string()),
        x_banyux_token: Some(tok),
        body: br#"{"homepage":"banyux://newtab","default_profile":"default","default_search_engine":"bing","https_first":true,"theme":"dark","adblock_enabled":true,"restore_previous_session":false}"#.to_vec(),
    });
    assert_eq!(upd_cfg.status_code, 200);
    assert_eq!(
        core.config().default_search_engine,
        SearchEnginePreset::Bing
    );

    core.shutdown();
    let _ = fs::remove_dir_all(&root);
}
