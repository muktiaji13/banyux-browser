// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use browser_common::config::AppConfig;
use browser_common::paths::BrowserPaths;
use browser_core::adblock::{BlockDecision, PrivacyAdblockService, ResourceContext};
use browser_core::navigation_policy::{evaluate_frame_navigation, BrowseInterceptDecision};
use browser_core::permissions::{PermissionDecision, PermissionKind};
use browser_core::BrowserCore;
use std::fs;

#[test]
fn external_url_relaunch_never_leaks_across_distinct_profiles() {
    let tmp = std::env::temp_dir().join(format!("banyux_s9_core_prof_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let paths = BrowserPaths::from_roots(
        &tmp.join("cfg"),
        &tmp.join("data"),
        &tmp.join("cache"),
        &tmp.join("Downloads"),
    );

    let (core, default_prof) = BrowserCore::initialize(paths).expect("init core");
    let work_prof = core
        .profiles
        .create_profile("work", "Work Profile")
        .expect("create work profile");

    let default_win = core
        .tabs
        .open_window(default_prof.id, false, "https://default.example");
    core.tabs.focus_window(default_win.window_id);

    // Asking for an existing normal window belonging to `work_prof` MUST return `None`
    // when only `default_prof` has an open window!
    let target_for_work = core.tabs.resolve_external_url_target_window(work_prof.id);
    assert_eq!(
        target_for_work, None,
        "External URL launch for --profile work must NOT route into default profile's open window"
    );

    // Once `work_prof` opens its own normal window, routing for `work_prof` resolves to `work_win`,
    // while routing for `default_prof` still resolves to `default_win`.
    let work_win = core
        .tabs
        .open_window(work_prof.id, false, "https://work.example");
    assert_eq!(
        core.tabs.resolve_external_url_target_window(work_prof.id),
        Some(work_win.window_id)
    );
    assert_eq!(
        core.tabs
            .resolve_external_url_target_window(default_prof.id),
        Some(default_win.window_id)
    );

    core.shutdown();
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn adblock_blocks_third_party_trackers_on_multi_label_public_suffix_tlds() {
    let tmp = std::env::temp_dir().join(format!("banyux_s9_core_adb_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let paths = BrowserPaths::from_roots(
        &tmp.join("cfg"),
        &tmp.join("data"),
        &tmp.join("cache"),
        &tmp.join("Downloads"),
    );

    let (core, _) = BrowserCore::initialize(paths).expect("init core");
    core.adblock
        .load_additional_rules_text("||ads-tracker.my.id^\n||adnet.co.uk^\n");

    // Different registrable domains sharing `.my.id` or `.co.uk` are 3rd-party and MUST be blocked!
    let decision_id = core.adblock.should_block(
        true,
        ResourceContext {
            request_url: "https://ads-tracker.my.id/pixel.js",
            top_level_url: Some("https://mukutist.my.id/"),
            is_main_frame: false,
        },
    );
    assert!(
        matches!(decision_id, BlockDecision::Block { .. }),
        "3rd-party tracker sharing .my.id TLD must be blocked, got {decision_id:?}"
    );

    let decision_uk = core.adblock.should_block(
        true,
        ResourceContext {
            request_url: "https://adnet.co.uk/banner.js",
            top_level_url: Some("https://news.co.uk/"),
            is_main_frame: false,
        },
    );
    assert!(
        matches!(decision_uk, BlockDecision::Block { .. }),
        "3rd-party tracker sharing .co.uk TLD must be blocked, got {decision_uk:?}"
    );

    // Genuine first-party subdomains under `mukutist.my.id` remain allowed even if a rule existed
    core.adblock
        .load_additional_rules_text("||cdn.mukutist.my.id^\n");
    let first_party = core.adblock.should_block(
        true,
        ResourceContext {
            request_url: "https://cdn.mukutist.my.id/app.js",
            top_level_url: Some("https://www.mukutist.my.id/"),
            is_main_frame: false,
        },
    );
    assert_eq!(first_party, BlockDecision::Allow);

    // Persisted filter updates saved via `save_and_load_filter_list` must reload on startup!
    let cached_path = core.paths.cache_dir.join("updated-blocklist.txt");
    core.adblock
        .save_and_load_filter_list(&cached_path, "||persisted-tracker.my.id^\n")
        .expect("persist filter update");
    let reloaded =
        PrivacyAdblockService::with_cached_filter_path(core.storage.clone(), Some(cached_path))
            .expect("reload adblock with cached filters");
    assert!(matches!(
        reloaded.should_block(
            true,
            ResourceContext {
                request_url: "https://persisted-tracker.my.id/collect.js",
                top_level_url: Some("https://mukutist.my.id/"),
                is_main_frame: false,
            }
        ),
        BlockDecision::Block { .. }
    ));

    core.shutdown();
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cef_permission_bitmasks_and_subframe_navigation_prevent_escalation_and_bypass() {
    let tmp = std::env::temp_dir().join(format!("banyux_s9_core_perm_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let paths = BrowserPaths::from_roots(
        &tmp.join("cfg"),
        &tmp.join("data"),
        &tmp.join("cache"),
        &tmp.join("Downloads"),
    );

    let (core, default_prof) = BrowserCore::initialize(paths).expect("init core");
    let origin = "https://news.example.com";

    // Grant ONLY Notifications (`1 << 15`), leave Geolocation (`1 << 8`) and Clipboard (`1 << 4`) ungranted
    core.permissions
        .set_decision(
            default_prof.id,
            false,
            origin,
            &PermissionKind::Notifications,
            PermissionDecision::Allow,
        )
        .expect("grant notifications");

    assert_eq!(
        core.permissions.evaluate_cef_permission_prompt_mask(
            default_prof.id,
            false,
            origin,
            1 << 15,
            true
        ),
        PermissionDecision::Allow
    );
    assert_eq!(
        core.permissions.evaluate_cef_permission_prompt_mask(
            default_prof.id,
            false,
            origin,
            (1 << 15) | (1 << 8),
            true
        ),
        PermissionDecision::Ask,
        "Mixed Notifications=Allow + Geolocation=Ask bitmask must NOT auto-accept!"
    );
    assert_eq!(
        core.permissions.evaluate_cef_permission_prompt_mask(
            default_prof.id,
            false,
            origin,
            1 << 26, // unmapped LOCAL_NETWORK bit
            true
        ),
        PermissionDecision::Ask,
        "Unmapped Chromium permission bit must never auto-accept!"
    );

    // Media bitmask: granting Camera (`1 << 1`) must NOT auto-grant Microphone (`1 << 0`)
    core.permissions
        .set_decision(
            default_prof.id,
            false,
            origin,
            &PermissionKind::Camera,
            PermissionDecision::Allow,
        )
        .expect("grant camera");
    assert_eq!(
        core.permissions.evaluate_cef_media_permission_mask(
            default_prof.id,
            false,
            origin,
            1 << 1,
            true
        ),
        PermissionDecision::Allow
    );
    assert_eq!(
        core.permissions.evaluate_cef_media_permission_mask(
            default_prof.id,
            false,
            origin,
            (1 << 1) | (1 << 0),
            true
        ),
        PermissionDecision::Ask
    );

    // Sub-frame navigation (`is_main_frame = false`) blocks malicious external protocols & banyux:// framing
    let cfg = AppConfig::default();
    assert!(matches!(
        evaluate_frame_navigation(
            "mailto:-oProxyCommand=id",
            false,
            false,
            Some(origin),
            default_prof.id,
            false,
            &cfg,
            &core.permissions
        ),
        BrowseInterceptDecision::BlockNavigation(_)
    ));
    assert!(matches!(
        evaluate_frame_navigation(
            "zoommtg://zoom.us/join?confno=123",
            false,
            false,
            Some(origin),
            default_prof.id,
            false,
            &cfg,
            &core.permissions
        ),
        BrowseInterceptDecision::RequireExternalProtocolConfirmation { .. }
    ));
    assert!(matches!(
        evaluate_frame_navigation(
            "banyux://settings",
            false,
            false,
            Some(origin),
            default_prof.id,
            false,
            &cfg,
            &core.permissions
        ),
        BrowseInterceptDecision::BlockNavigation(_)
    ));

    // Main-frame navigation triggered by an external web page to internal URLs must also block!
    assert!(matches!(
        evaluate_frame_navigation(
            "banyux://settings",
            true,
            false,
            Some("https://evil.example"),
            default_prof.id,
            false,
            &cfg,
            &core.permissions
        ),
        BrowseInterceptDecision::BlockNavigation(_)
    ));
    assert!(matches!(
        evaluate_frame_navigation(
            "chrome://settings",
            true,
            false,
            Some("https://evil.example"),
            default_prof.id,
            false,
            &cfg,
            &core.permissions
        ),
        BrowseInterceptDecision::BlockNavigation(_)
    ));
    assert!(matches!(
        evaluate_frame_navigation(
            "devtools://devtools/bundled/inspector.html",
            false,
            false,
            Some("https://evil.example"),
            default_prof.id,
            false,
            &cfg,
            &core.permissions
        ),
        BrowseInterceptDecision::BlockNavigation(_)
    ));

    core.shutdown();
    let _ = fs::remove_dir_all(&tmp);
}
