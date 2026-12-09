// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use browser_common::config::{CustomSearchEngine, SearchEnginePreset};
use browser_common::paths::BrowserPaths;
use browser_core::adblock::{BlockDecision, ResourceContext};
use browser_core::navigation_policy::{evaluate_main_frame_navigation, BrowseInterceptDecision};
use browser_core::permissions::{PermissionDecision, PermissionKind};
use browser_core::BrowserCore;
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

fn setup_stage5(tag: &str) -> (PathBuf, BrowserCore, i64) {
    let root =
        std::env::temp_dir().join(format!("banyux_browser_s6_{}_{}", tag, std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("create temp dir");
    let paths = BrowserPaths::from_roots(
        &root.join("cfg"),
        &root.join("data"),
        &root.join("cache"),
        &root.join("Downloads"),
    );
    let (core, default_prof) = BrowserCore::initialize(paths).expect("init BrowserCore");
    (root, core, default_prof.id)
}

#[test]
fn permissions_isolate_by_profile_auto_deny_insecure_hardware_and_support_revocation() {
    let (root, core, def_id) = setup_stage5("perms");
    let work = core
        .profiles
        .create_profile("work", "Work")
        .expect("create work");

    // Default interactive request asks on HTTPS; unexpected background request without gesture denies
    assert_eq!(
        core.permissions.evaluate_permission(
            def_id,
            false,
            "https://meet.example.com/room",
            &PermissionKind::Camera,
            true
        ),
        PermissionDecision::Ask
    );
    assert_eq!(
        core.permissions.evaluate_permission(
            def_id,
            false,
            "https://meet.example.com/room",
            &PermissionKind::Camera,
            false
        ),
        PermissionDecision::Deny
    );

    // Non-loopback plain HTTP camera access auto-denies even with user gesture
    assert_eq!(
        core.permissions.evaluate_permission(
            def_id,
            false,
            "http://insecure.example.com",
            &PermissionKind::Camera,
            true
        ),
        PermissionDecision::Deny
    );

    // Grant Camera to `https://meet.example.com` in `default`; `work` must still see `Ask`
    core.permissions
        .set_decision(
            def_id,
            false,
            "https://meet.example.com/room",
            &PermissionKind::Camera,
            PermissionDecision::Allow,
        )
        .expect("grant camera");
    assert_eq!(
        core.permissions.evaluate_permission(
            def_id,
            false,
            "https://meet.example.com/other",
            &PermissionKind::Camera,
            true
        ),
        PermissionDecision::Allow
    );
    assert_eq!(
        core.permissions.evaluate_permission(
            work.id,
            false,
            "https://meet.example.com/other",
            &PermissionKind::Camera,
            true
        ),
        PermissionDecision::Ask
    );

    // Revocation resets back to Ask
    assert!(core
        .permissions
        .revoke_permission(def_id, "https://meet.example.com", "camera")
        .expect("revoke camera"));
    assert_eq!(
        core.permissions.evaluate_permission(
            def_id,
            false,
            "https://meet.example.com",
            &PermissionKind::Camera,
            true
        ),
        PermissionDecision::Ask
    );

    core.shutdown();
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn adblocker_blocks_trackers_under_50us_while_preserving_main_frame_and_allowlisted_sites() {
    let (root, core, _def_id) = setup_stage5("adblock");

    // 1. Subresource tracker domain is blocked
    assert!(matches!(
        core.adblock.should_block(
            true,
            ResourceContext {
                request_url: "https://stats.g.doubleclick.net/r/collect?id=123",
                top_level_url: Some("https://news.example.org/article"),
                is_main_frame: false,
            }
        ),
        BlockDecision::Block { .. }
    ));

    // 2. Top-level main-frame navigation is NEVER blocked even if domain is in list
    assert_eq!(
        core.adblock.should_block(
            true,
            ResourceContext {
                request_url: "https://doubleclick.net/",
                top_level_url: Some("https://doubleclick.net/"),
                is_main_frame: true,
            }
        ),
        BlockDecision::Allow
    );

    // 3. First-party subresources on `news.example.org` are allowed
    assert_eq!(
        core.adblock.should_block(
            true,
            ResourceContext {
                request_url: "https://cdn.news.example.org/app.js",
                top_level_url: Some("https://news.example.org/article"),
                is_main_frame: false,
            }
        ),
        BlockDecision::Allow
    );

    // 4. Per-site allowlist disables blocking on `news.example.org`
    core.adblock
        .add_allowlisted_host("news.example.org")
        .expect("allowlist host");
    assert_eq!(
        core.adblock.should_block(
            true,
            ResourceContext {
                request_url: "https://stats.g.doubleclick.net/r/collect",
                top_level_url: Some("https://news.example.org/article"),
                is_main_frame: false,
            }
        ),
        BlockDecision::Allow
    );
    core.adblock
        .remove_allowlisted_host("news.example.org")
        .expect("remove allowlisted host");

    // 5. Latency check on Celeron N4020: 1,000 lookups must average well under 50 µs each (< 50 ms total)
    let mut best_avg_us = u128::MAX;
    for _ in 0..4 {
        let start = Instant::now();
        for _ in 0..1_000 {
            let _ = core.adblock.should_block(
                true,
                ResourceContext {
                    request_url: "https://www.google-analytics.com/analytics.js",
                    top_level_url: Some("https://blog.example.org/post"),
                    is_main_frame: false,
                },
            );
        }
        best_avg_us = best_avg_us.min(start.elapsed().as_micros() / 1_000);
    }
    assert!(
        best_avg_us < 50,
        "Adblock lookup averaged {best_avg_us} µs (must be < 50 µs)"
    );

    core.shutdown();
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn navigation_policy_locks_down_chrome_surfaces_rewrites_omnibox_and_gates_external_protocols() {
    let (root, core, def_id) = setup_stage5("nav_policy");
    let mut cfg = core.config();

    // 1. Overlapping chrome://* pages redirect to banyux://*; chrome://extensions stays allowed
    assert_eq!(
        evaluate_main_frame_navigation(
            "chrome://password-manager/passwords",
            false,
            None,
            def_id,
            false,
            &cfg,
            &core.permissions
        ),
        BrowseInterceptDecision::RedirectInternal("banyux://settings#passwords".to_string())
    );
    assert_eq!(
        evaluate_main_frame_navigation(
            "chrome://newtab/",
            false,
            None,
            def_id,
            true,
            &cfg,
            &core.permissions
        ),
        BrowseInterceptDecision::RedirectInternal("banyux://newtab?mode=private".to_string())
    );
    assert_eq!(
        evaluate_main_frame_navigation(
            "chrome://extensions/",
            false,
            None,
            def_id,
            false,
            &cfg,
            &core.permissions
        ),
        BrowseInterceptDecision::Allow
    );

    // 2. Generated Chromium omnibox Google search redirects to custom search engine
    cfg.default_search_engine = SearchEnginePreset::Custom;
    cfg.custom_search_engine = Some(CustomSearchEngine {
        name: "Brave".to_string(),
        url_template: "https://search.brave.com/search?q={searchTerms}".to_string(),
    });
    assert_eq!(
        evaluate_main_frame_navigation(
            "https://www.google.com/search?q=banyux+browser",
            true,
            None,
            def_id,
            false,
            &cfg,
            &core.permissions
        ),
        BrowseInterceptDecision::RedirectInternal(
            "https://search.brave.com/search?q=banyux%20browser".to_string()
        )
    );

    // 3. Malicious external protocol option injection & remote file:// are blocked outright
    assert!(matches!(
        evaluate_main_frame_navigation(
            "mailto:-oProxyCommand=id",
            false,
            Some("https://attacker.example"),
            def_id,
            false,
            &cfg,
            &core.permissions
        ),
        BrowseInterceptDecision::BlockNavigation(_)
    ));
    assert!(matches!(
        evaluate_main_frame_navigation(
            "file:///etc/passwd",
            false,
            Some("https://attacker.example"),
            def_id,
            false,
            &cfg,
            &core.permissions
        ),
        BrowseInterceptDecision::BlockNavigation(_)
    ));

    // 4. Legitimate `zoommtg://` requires permission first, then launches once approved
    assert_eq!(
        evaluate_main_frame_navigation(
            "zoommtg://zoom.us/join?confno=12345",
            false,
            Some("https://company.example/meeting"),
            def_id,
            false,
            &cfg,
            &core.permissions
        ),
        BrowseInterceptDecision::RequireExternalProtocolConfirmation {
            scheme: "zoommtg".to_string(),
            uri: "zoommtg://zoom.us/join?confno=12345".to_string(),
            origin: "https://company.example".to_string(),
        }
    );

    core.permissions
        .set_decision(
            def_id,
            false,
            "https://company.example",
            &PermissionKind::ExternalProtocol("zoommtg".to_string()),
            PermissionDecision::Allow,
        )
        .expect("allow zoommtg");

    assert_eq!(
        evaluate_main_frame_navigation(
            "zoommtg://zoom.us/join?confno=12345",
            false,
            Some("https://company.example/meeting"),
            def_id,
            false,
            &cfg,
            &core.permissions
        ),
        BrowseInterceptDecision::LaunchApprovedExternalProtocol {
            scheme: "zoommtg".to_string(),
            uri: "zoommtg://zoom.us/join?confno=12345".to_string(),
        }
    );

    core.shutdown();
    let _ = fs::remove_dir_all(&root);
}
