// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use crate::permissions::{
    normalize_permission_origin, PermissionDecision, PermissionKind, PermissionService,
};
use browser_common::config::AppConfig;
use browser_common::omnibox::rewrite_chromium_omnibox_search;
use browser_common::protocol::{evaluate_external_protocol, ExternalProtocolAction};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrowseInterceptDecision {
    Allow,
    RedirectInternal(String),
    LaunchApprovedExternalProtocol {
        scheme: String,
        uri: String,
    },
    RequireExternalProtocolConfirmation {
        scheme: String,
        uri: String,
        origin: String,
    },
    BlockNavigation(String),
}

fn map_chrome_internal_redirect(lower_url: &str, is_private: bool) -> Option<String> {
    let after = lower_url.strip_prefix("chrome://")?;
    if after.starts_with("settings/help") {
        return Some("banyux://about".to_string());
    }
    let host_end = after.find(['/', '?', '#']).unwrap_or(after.len());
    let host = &after[..host_end];

    match host {
        "newtab" | "new-tab-page" | "new-tab-page-third-party" => Some(if is_private {
            "banyux://newtab?mode=private".to_string()
        } else {
            "banyux://newtab".to_string()
        }),
        "history" => Some("banyux://history".to_string()),
        "downloads" => Some("banyux://downloads".to_string()),
        "bookmarks" => Some("banyux://bookmarks".to_string()),
        "settings" => Some("banyux://settings".to_string()),
        "password-manager" => Some("banyux://settings#passwords".to_string()),
        "about" | "help" => Some("banyux://about".to_string()),
        _ => None,
    }
}

pub fn evaluate_main_frame_navigation(
    url: &str,
    is_generated_omnibox: bool,
    initiator_origin: Option<&str>,
    profile_id: i64,
    is_private: bool,
    cfg: &AppConfig,
    permissions: &PermissionService,
) -> BrowseInterceptDecision {
    evaluate_frame_navigation(
        url,
        true,
        is_generated_omnibox,
        initiator_origin,
        profile_id,
        is_private,
        cfg,
        permissions,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn evaluate_frame_navigation(
    url: &str,
    is_main_frame: bool,
    is_generated_omnibox: bool,
    initiator_origin: Option<&str>,
    profile_id: i64,
    is_private: bool,
    cfg: &AppConfig,
    permissions: &PermissionService,
) -> BrowseInterceptDecision {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return BrowseInterceptDecision::Allow;
    }

    let lower = trimmed.to_ascii_lowercase();

    if !is_main_frame {
        if lower.starts_with("banyux://")
            || lower.starts_with("chrome://")
            || lower.starts_with("devtools://")
            || lower.starts_with("chrome-devtools://")
        {
            return BrowseInterceptDecision::BlockNavigation(
                "Framing internal browser scheme in sub-frame is forbidden".to_string(),
            );
        }
        for sub_allowed in ["https://", "http://", "chrome-extension://", "about:blank"] {
            if lower.starts_with(sub_allowed) {
                return BrowseInterceptDecision::Allow;
            }
        }
    } else {
        if (lower.starts_with("banyux://")
            || lower.starts_with("chrome://")
            || lower.starts_with("devtools://")
            || lower.starts_with("chrome-devtools://"))
            && !is_generated_omnibox
        {
            if let Some(raw_init) = initiator_origin {
                let init_lower = raw_init.trim().to_ascii_lowercase();
                if !init_lower.is_empty()
                    && !init_lower.starts_with("banyux://")
                    && !init_lower.starts_with("chrome://")
                    && !init_lower.starts_with("devtools://")
                {
                    return BrowseInterceptDecision::BlockNavigation(
                        "External origins cannot navigate to internal browser URLs".to_string(),
                    );
                }
            }
        }

        if let Some(banyux_target) = map_chrome_internal_redirect(&lower, is_private) {
            return BrowseInterceptDecision::RedirectInternal(banyux_target);
        }

        if let Some(rewritten_search) =
            rewrite_chromium_omnibox_search(trimmed, is_generated_omnibox, cfg)
        {
            return BrowseInterceptDecision::RedirectInternal(rewritten_search);
        }

        for internal_prefix in [
            "https://",
            "http://",
            "banyux://",
            "chrome://extensions",
            "chrome://version",
            "chrome://gpu",
            "chrome://inspect",
            "chrome-extension://",
            "devtools://",
            "about:blank",
        ] {
            if lower.starts_with(internal_prefix) {
                return BrowseInterceptDecision::Allow;
            }
        }

        if lower.starts_with("chrome://") {
            return BrowseInterceptDecision::RedirectInternal("banyux://settings".to_string());
        }
    }

    match evaluate_external_protocol(trimmed, initiator_origin) {
        ExternalProtocolAction::Block(reason) => BrowseInterceptDecision::BlockNavigation(reason),
        ExternalProtocolAction::PromptOrCheckPermission {
            scheme,
            sanitized_uri,
        } => {
            let Some(raw_init) = initiator_origin else {
                return BrowseInterceptDecision::BlockNavigation(
                    "External protocol launch without valid initiator origin blocked".to_string(),
                );
            };
            let Ok((canonical_origin, _)) = normalize_permission_origin(raw_init) else {
                return BrowseInterceptDecision::BlockNavigation(
                    "External protocol launch from invalid initiator origin blocked".to_string(),
                );
            };

            let kind = PermissionKind::ExternalProtocol(scheme.clone());
            match permissions.evaluate_permission(
                profile_id,
                is_private,
                &canonical_origin,
                &kind,
                true,
            ) {
                PermissionDecision::Allow => {
                    BrowseInterceptDecision::LaunchApprovedExternalProtocol {
                        scheme,
                        uri: sanitized_uri,
                    }
                }
                PermissionDecision::Deny => BrowseInterceptDecision::BlockNavigation(format!(
                    "External protocol '{scheme}:' denied by site permission policy"
                )),
                PermissionDecision::Ask => {
                    BrowseInterceptDecision::RequireExternalProtocolConfirmation {
                        scheme,
                        uri: sanitized_uri,
                        origin: canonical_origin,
                    }
                }
            }
        }
    }
}
