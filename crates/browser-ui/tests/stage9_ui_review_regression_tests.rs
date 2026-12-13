// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use browser_common::paths::BrowserPaths;
use browser_core::permissions::{PermissionDecision, PermissionKind};
use browser_core::BrowserCore;
use browser_ui::csrf::CapabilityToken;
use browser_ui::router::{UiRequest, WebUiRouter};
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

#[test]
fn private_mode_history_and_permission_apis_never_mutate_normal_sqlite_and_privacy_has_protocol_grant_form(
) {
    let tmp = std::env::temp_dir().join(format!("banyux_s9_ui_priv_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let paths = BrowserPaths::from_roots(
        &tmp.join("cfg"),
        &tmp.join("data"),
        &tmp.join("cache"),
        &tmp.join("Downloads"),
    );

    let (core, default_prof) = BrowserCore::initialize(paths).expect("init core");
    core.history
        .record_visit(
            default_prof.id,
            false,
            "https://mukutist.my.id/docs",
            "Mukutist Docs",
        )
        .expect("record normal visit");
    core.permissions
        .set_decision(
            default_prof.id,
            false,
            "https://meet.example.com",
            &PermissionKind::Camera,
            PermissionDecision::Allow,
        )
        .expect("set normal camera allow");

    let tok = CapabilityToken::generate().expect("token");
    let tok_hex = tok.as_hex().to_string();
    let router = WebUiRouter::new(core.clone(), tok);

    // Private-mode `history/clear` MUST NOT wipe normal profile SQLite history!
    let clear_resp = router.handle(UiRequest {
        method: "POST".to_string(),
        url: "banyux://api/history/clear".to_string(),
        profile_id: default_prof.id,
        is_private: true,
        frame_origin: Some("banyux://history".to_string()),
        referrer: Some("banyux://history".to_string()),
        x_banyux_token: Some(tok_hex.clone()),
        body: b"{}".to_vec(),
    });
    assert_eq!(clear_resp.status_code, 200);
    let remaining_hist = core
        .history
        .list_recent(default_prof.id, 10)
        .expect("list normal history");
    assert_eq!(
        remaining_hist.len(),
        1,
        "Private-mode history/clear wiped normal profile SQLite history!"
    );

    // Private-mode `privacy/permission-revoke` MUST NOT delete normal profile SQLite permissions!
    let rev_resp = router.handle(UiRequest {
        method: "POST".to_string(),
        url: "banyux://api/privacy/permission-revoke".to_string(),
        profile_id: default_prof.id,
        is_private: true,
        frame_origin: Some("banyux://privacy".to_string()),
        referrer: Some("banyux://privacy".to_string()),
        x_banyux_token: Some(tok_hex),
        body: br#"{"origin":"https://meet.example.com","permission_type":"camera"}"#.to_vec(),
    });
    assert_eq!(rev_resp.status_code, 200);
    let remaining_perms = core
        .permissions
        .list_permissions(default_prof.id)
        .expect("list normal perms");
    assert_eq!(
        remaining_perms.len(),
        1,
        "Private-mode permission-revoke deleted normal profile SQLite site_permissions!"
    );

    // Live config update hook must fire whenever `settings/update` commits a new `AppConfig`
    let hook_hits = Arc::new(AtomicUsize::new(0));
    let hook_hits_cb = hook_hits.clone();
    core.set_on_config_updated_hook(Arc::new(move |_cfg| {
        hook_hits_cb.fetch_add(1, Ordering::SeqCst);
    }));
    let upd_resp = router.handle(UiRequest {
        method: "POST".to_string(),
        url: "banyux://api/settings/update".to_string(),
        profile_id: default_prof.id,
        is_private: false,
        frame_origin: Some("banyux://settings".to_string()),
        referrer: Some("banyux://settings".to_string()),
        x_banyux_token: Some(router.capability_token().as_hex().to_string()),
        body: br#"{"homepage":"banyux://newtab","default_profile":"default","default_search_engine":"duckduckgo","https_first":false,"theme":"dark","adblock_enabled":true,"restore_previous_session":false}"#.to_vec(),
    });
    assert_eq!(upd_resp.status_code, 200);
    assert_eq!(hook_hits.load(Ordering::SeqCst), 1);

    // `banyux://privacy?confirm_protocol=mailto&origin=https%3A%2F%2Fmukutist.my.id` must expose
    // a permission grant form wired to `privacy/permission-set` for `external_protocol:mailto`.
    let page_resp = router.handle(UiRequest {
        method: "GET".to_string(),
        url: "banyux://privacy?confirm_protocol=mailto&origin=https%3A%2F%2Fmukutist.my.id"
            .to_string(),
        profile_id: default_prof.id,
        is_private: false,
        frame_origin: None,
        referrer: None,
        x_banyux_token: None,
        body: Vec::new(),
    });
    assert_eq!(page_resp.status_code, 200);
    let html = String::from_utf8_lossy(&page_resp.body);
    assert!(
        html.contains("privacy/permission-set") && html.contains("external_protocol:mailto"),
        "banyux://privacy must render external_protocol confirmation/grant form"
    );

    core.shutdown();
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn newtab_omits_redundant_in_page_navbar_and_embeds_banyux_svg_favicon() {
    let tmp = std::env::temp_dir().join(format!("banyux_s9_ui_clean_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let paths = BrowserPaths::from_roots(
        &tmp.join("cfg"),
        &tmp.join("data"),
        &tmp.join("cache"),
        &tmp.join("Downloads"),
    );

    let (core, default_prof) = BrowserCore::initialize(paths).expect("init core");
    let tok = CapabilityToken::generate().expect("token");
    let router = WebUiRouter::new(core.clone(), tok);

    let newtab_resp = router.handle(UiRequest {
        method: "GET".to_string(),
        url: "banyux://newtab".to_string(),
        profile_id: default_prof.id,
        is_private: false,
        frame_origin: None,
        referrer: None,
        x_banyux_token: None,
        body: Vec::new(),
    });
    assert_eq!(newtab_resp.status_code, 200);
    let newtab_html = String::from_utf8_lossy(&newtab_resp.body);
    assert!(
        !newtab_html.contains("<nav class=\"navlinks\""),
        "banyux://newtab must not render a duplicate horizontal navbar now that all features live in the custom 3-dot (⋮) menu"
    );
    assert!(
        newtab_html.contains("<link rel=\"icon\" type=\"image/svg+xml\" href=\"data:image/svg+xml"),
        "banyux://* pages must embed the BANYUX Blue SVG data-URI favicon"
    );

    let settings_resp = router.handle(UiRequest {
        method: "GET".to_string(),
        url: "banyux://settings".to_string(),
        profile_id: default_prof.id,
        is_private: false,
        frame_origin: None,
        referrer: None,
        x_banyux_token: None,
        body: Vec::new(),
    });
    assert_eq!(settings_resp.status_code, 200);
    let settings_html = String::from_utf8_lossy(&settings_resp.body);
    assert!(
        !settings_html.contains("<nav class=\"navlinks\"")
            && settings_html.contains("banyux://newtab"),
        "Secondary banyux://* pages must render a compact back-to-newtab header instead of the 9-link navbar"
    );

    core.shutdown();
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn newtab_uses_banyux_blue_palette_speed_dial_and_same_origin_omnibox_fetch() {
    let css_lower = browser_ui::theme::BANYUX_BASE_CSS.to_ascii_lowercase();
    assert!(
        css_lower.contains("#2563eb")
            && css_lower.contains("#3b82f6")
            && css_lower.contains("#171c26"),
        "BANYUX_BASE_CSS must use BANYUX Executive Cobalt (#2563EB / #3B82F6) and architectural slate (#171C26)"
    );
    for forbidden_green in ["#2ea043", "#3fb950", "#1a7f37", "#116329"] {
        assert!(
            !css_lower.contains(forbidden_green),
            "BANYUX_BASE_CSS must not contain green accent token {forbidden_green}"
        );
    }

    let tmp = std::env::temp_dir().join(format!("banyux_s9_ui_blue_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let paths = BrowserPaths::from_roots(
        &tmp.join("cfg"),
        &tmp.join("data"),
        &tmp.join("cache"),
        &tmp.join("Downloads"),
    );

    let (core, default_prof) = BrowserCore::initialize(paths).expect("init core");
    let tok = CapabilityToken::generate().expect("token");
    let tok_hex = tok.as_hex().to_string();
    let router = WebUiRouter::new(core.clone(), tok);

    let newtab_resp = router.handle(UiRequest {
        method: "GET".to_string(),
        url: "banyux://newtab".to_string(),
        profile_id: default_prof.id,
        is_private: false,
        frame_origin: None,
        referrer: None,
        x_banyux_token: None,
        body: Vec::new(),
    });
    assert_eq!(newtab_resp.status_code, 200);
    let csp = newtab_resp
        .headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("Content-Security-Policy"))
        .map(|(_, v)| v.as_str())
        .expect("CSP header");
    assert!(
        csp.contains("connect-src banyux://api 'self'"),
        "CSP must allow same-origin 'self' fetch on banyux://* pages; got: {csp}"
    );

    let html = String::from_utf8_lossy(&newtab_resp.body);
    assert!(
        html.contains("fetch(\"/api/\"") && !html.contains("fetch(\"banyux://api/\""),
        "WebUI must use same-origin fetch(\"/api/...\") to avoid Blink cross-origin Failed to fetch"
    );
    assert!(
        css_lower.contains("table-layout: fixed") && css_lower.contains(".trunc-line"),
        "BANYUX_BASE_CSS must enforce fixed table layout and single-line ellipsis truncation"
    );
    assert!(
        html.contains("class=\"ff-home\"")
            && html.contains("class=\"ff-search-bar\"")
            && html.contains("class=\"ff-shortcuts\"")
            && html.contains("Search with Google or enter address")
            && !html.contains("Quick Access"),
        "banyux://newtab must render clean Firefox Home layout with Google default search"
    );
    for speed_dial_url in [
        "https://www.youtube.com",
        "https://www.google.com",
        "https://github.com",
        "https://www.wikipedia.org",
    ] {
        assert!(
            html.contains(speed_dial_url),
            "banyux://newtab must render Speed-Dial quick link {speed_dial_url}"
        );
    }

    let about_resp = router.handle(UiRequest {
        method: "GET".to_string(),
        url: "banyux://about".to_string(),
        profile_id: default_prof.id,
        is_private: false,
        frame_origin: None,
        referrer: None,
        x_banyux_token: None,
        body: Vec::new(),
    });
    assert_eq!(about_resp.status_code, 200);
    let about_html = String::from_utf8_lossy(&about_resp.body);
    assert!(
        about_html.contains("org.banyux.Browser")
            && about_html.contains("GPL-3.0-or-later")
            && about_html.contains("banyux://diagnostics"),
        "banyux://about must render dedicated About BANYUX Browser page"
    );

    // Same-origin POST `banyux://newtab/api/omnibox/resolve` for `youtube.com` must succeed (200 OK)
    let resolve_ok = router.handle(UiRequest {
        method: "POST".to_string(),
        url: "banyux://newtab/api/omnibox/resolve".to_string(),
        profile_id: default_prof.id,
        is_private: false,
        frame_origin: Some("banyux://newtab".to_string()),
        referrer: Some("banyux://newtab".to_string()),
        x_banyux_token: Some(tok_hex.clone()),
        body: br#"{"input":"youtube.com"}"#.to_vec(),
    });
    assert_eq!(
        resolve_ok.status_code,
        200,
        "Same-origin POST banyux://newtab/api/omnibox/resolve failed: {}",
        String::from_utf8_lossy(&resolve_ok.body)
    );
    let resolve_json = String::from_utf8_lossy(&resolve_ok.body);
    assert!(
        resolve_json.contains("\"target_url\":\"https://youtube.com\""),
        "Omnibox resolve for youtube.com must return https://youtube.com, got: {resolve_json}"
    );

    // Untrusted web origin or bad token against same-origin `/api/` path must STILL return 403!
    let resolve_evil_origin = router.handle(UiRequest {
        method: "POST".to_string(),
        url: "banyux://newtab/api/omnibox/resolve".to_string(),
        profile_id: default_prof.id,
        is_private: false,
        frame_origin: Some("https://evil.example".to_string()),
        referrer: Some("https://evil.example".to_string()),
        x_banyux_token: Some(tok_hex),
        body: br#"{"input":"youtube.com"}"#.to_vec(),
    });
    assert_eq!(resolve_evil_origin.status_code, 403);

    let resolve_bad_tok = router.handle(UiRequest {
        method: "POST".to_string(),
        url: "banyux://newtab/api/omnibox/resolve".to_string(),
        profile_id: default_prof.id,
        is_private: false,
        frame_origin: Some("banyux://newtab".to_string()),
        referrer: Some("banyux://newtab".to_string()),
        x_banyux_token: Some("f".repeat(64)),
        body: br#"{"input":"youtube.com"}"#.to_vec(),
    });
    assert_eq!(resolve_bad_tok.status_code, 403);

    // GET request on `/api/` must be rejected and Referrer-Policy must lock down to no-referrer
    let get_api = router.handle(UiRequest {
        method: "GET".to_string(),
        url: "banyux://api/bookmarks/list".to_string(),
        profile_id: default_prof.id,
        is_private: false,
        frame_origin: Some("banyux://bookmarks".to_string()),
        referrer: Some("banyux://bookmarks".to_string()),
        x_banyux_token: Some(router.capability_token().as_hex().to_string()),
        body: Vec::new(),
    });
    assert_eq!(get_api.status_code, 403);
    assert!(about_resp
        .headers
        .iter()
        .any(|(k, v)| k.eq_ignore_ascii_case("Referrer-Policy") && v == "no-referrer"));
    assert!(resolve_ok
        .headers
        .iter()
        .any(|(k, v)| k.eq_ignore_ascii_case("Referrer-Policy") && v == "no-referrer"));

    core.shutdown();
    let _ = fs::remove_dir_all(&tmp);
}
