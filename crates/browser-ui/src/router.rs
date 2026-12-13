// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use crate::csrf::{
    generate_csp_nonce, is_trusted_banyux_origin, verify_banyux_api_request, CapabilityToken,
};
use crate::pages;
use browser_common::config::{
    percent_decode_query_component, AppConfig, CustomSearchEngine, SearchEnginePreset, ThemeMode,
};
use browser_common::error::BrowserError;
use browser_common::omnibox::{classify_omnibox_input, OmniboxResolution};
use browser_core::downloads::{spawn_xdg_open_safe, DownloadControlAction, OpenDownloadResult};
use browser_core::permissions::{PermissionDecision, PermissionKind};
use browser_core::resource::sample_browser_process_tree;
use browser_core::BrowserCore;
use serde::Deserialize;

#[derive(Debug, Clone)]
pub struct UiRequest {
    pub method: String,
    pub url: String,
    pub profile_id: i64,
    pub is_private: bool,
    pub frame_origin: Option<String>,
    pub referrer: Option<String>,
    pub x_banyux_token: Option<String>,
    pub body: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct UiResponse {
    pub status_code: u16,
    pub status_text: &'static str,
    pub mime_type: &'static str,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl UiResponse {
    pub fn html_ok(nonce: &str, html: String) -> Self {
        let csp = format!(
            "default-src 'self'; script-src 'self' 'nonce-{nonce}'; style-src 'self' 'nonce-{nonce}'; img-src 'self' data:; connect-src banyux://api 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'"
        );
        Self {
            status_code: 200,
            status_text: "OK",
            mime_type: "text/html",
            headers: vec![
                ("Content-Security-Policy".to_string(), csp),
                ("X-Frame-Options".to_string(), "DENY".to_string()),
                ("X-Content-Type-Options".to_string(), "nosniff".to_string()),
                ("Referrer-Policy".to_string(), "no-referrer".to_string()),
                ("Cache-Control".to_string(), "no-store".to_string()),
            ],
            body: html.into_bytes(),
        }
    }

    pub fn json_ok<T: serde::Serialize>(payload: &T) -> Self {
        let body = serde_json::to_vec(payload).unwrap_or_else(|_| b"{\"ok\":true}".to_vec());
        Self {
            status_code: 200,
            status_text: "OK",
            mime_type: "application/json",
            headers: vec![
                ("X-Content-Type-Options".to_string(), "nosniff".to_string()),
                ("Referrer-Policy".to_string(), "no-referrer".to_string()),
                ("Cache-Control".to_string(), "no-store".to_string()),
            ],
            body,
        }
    }

    pub fn json_error(status_code: u16, status_text: &'static str, message: &str) -> Self {
        let body = serde_json::to_vec(&serde_json::json!({
            "ok": false,
            "error": message,
        }))
        .unwrap_or_else(|_| b"{\"ok\":false}".to_vec());
        Self {
            status_code,
            status_text,
            mime_type: "application/json",
            headers: vec![
                ("X-Content-Type-Options".to_string(), "nosniff".to_string()),
                ("Referrer-Policy".to_string(), "no-referrer".to_string()),
                ("Cache-Control".to_string(), "no-store".to_string()),
            ],
            body,
        }
    }
}

#[derive(Clone)]
pub struct WebUiRouter {
    core: BrowserCore,
    token: CapabilityToken,
}

#[derive(Deserialize)]
struct OmniboxResolvePayload {
    input: String,
}

#[derive(Deserialize)]
struct BookmarkAddPayload {
    parent_id: Option<i64>,
    title: String,
    url: String,
}

#[derive(Deserialize)]
struct BookmarkFolderPayload {
    parent_id: Option<i64>,
    title: String,
}

#[derive(Deserialize)]
struct IdPayload {
    id: i64,
}

#[derive(Deserialize)]
struct DownloadControlPayload {
    id: i64,
    action: DownloadControlAction,
}

#[derive(Deserialize)]
struct DownloadOpenPayload {
    id: i64,
    #[serde(default)]
    confirm_executable: bool,
    #[serde(default)]
    dry_run: bool,
}

#[derive(Deserialize)]
struct HostPayload {
    host: String,
}

#[derive(Deserialize)]
struct PermissionRevokePayload {
    origin: String,
    permission_type: String,
}

#[derive(Deserialize)]
struct PermissionSetPayload {
    origin: String,
    permission_type: String,
    decision: PermissionDecision,
}

#[derive(Deserialize)]
struct ExtensionInstallPayload {
    slug: String,
    source_dir: String,
}

#[derive(Deserialize)]
struct ExtensionTogglePayload {
    slug: String,
    enabled: bool,
}

#[derive(Deserialize)]
struct ExtensionPrivatePayload {
    slug: String,
    allow_in_private: bool,
}

#[derive(Deserialize)]
struct ExtensionSlugPayload {
    slug: String,
}

#[derive(Deserialize)]
struct ProfileCreatePayload {
    slug: String,
    name: String,
}

#[derive(Deserialize)]
struct ProfileDeletePayload {
    slug: String,
}

#[derive(Deserialize)]
struct SettingsUpdatePayload {
    homepage: String,
    default_profile: String,
    default_search_engine: SearchEnginePreset,
    #[serde(default)]
    custom_search_engine: Option<CustomSearchEngine>,
    https_first: bool,
    theme: ThemeMode,
    adblock_enabled: bool,
    restore_previous_session: bool,
}

fn parse_banyux_url(raw: &str) -> Option<(String, String, String)> {
    let without_frag = raw.split_once('#').map(|(b, _)| b).unwrap_or(raw);
    let after = without_frag
        .strip_prefix("banyux://")
        .or_else(|| without_frag.strip_prefix("BANYUX://"))?;
    let (host_and_path, query) = match after.split_once('?') {
        Some((hp, q)) => (hp, q),
        None => (after, ""),
    };
    let (host, path) = match host_and_path.split_once('/') {
        Some((h, p)) => (h.to_ascii_lowercase(), p.trim_matches('/').to_string()),
        None => (host_and_path.to_ascii_lowercase(), String::new()),
    };
    Some((host, path, query.to_string()))
}

fn query_param(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        if k == key {
            return Some(percent_decode_query_component(v));
        }
    }
    None
}

impl WebUiRouter {
    pub fn new(core: BrowserCore, token: CapabilityToken) -> Self {
        Self { core, token }
    }

    pub fn capability_token(&self) -> &CapabilityToken {
        &self.token
    }

    pub fn handle(&self, req: UiRequest) -> UiResponse {
        let Some((host, path, query)) = parse_banyux_url(&req.url) else {
            return UiResponse::json_error(400, "Bad Request", "Malformed banyux:// URL");
        };

        if host == "api" {
            return self.handle_api(&path, req);
        }
        if is_trusted_banyux_origin(&req.url) {
            if let Some(api_subpath) = path.strip_prefix("api/") {
                return self.handle_api(api_subpath, req);
            }
        }

        if !req.method.eq_ignore_ascii_case("GET") {
            return UiResponse::json_error(405, "Method Not Allowed", "Only GET allowed on pages");
        }

        // Never embed X-Banyux-Token if an untrusted foreign frame ever attempted to embed us
        let allow_token_embed = match req.frame_origin.as_deref() {
            Some(fo) if !fo.trim().is_empty() => is_trusted_banyux_origin(fo),
            _ => true,
        };
        if !allow_token_embed {
            return UiResponse::json_error(
                403,
                "Forbidden",
                "Framing banyux:// pages is forbidden",
            );
        }
        let tok_opt = Some(&self.token);
        let nonce = generate_csp_nonce();
        let cfg = self.core.config();

        match host.as_str() {
            "newtab" => {
                let is_priv =
                    req.is_private || query_param(&query, "mode").as_deref() == Some("private");
                let bms = self
                    .core
                    .bookmarks
                    .list_all(req.profile_id)
                    .unwrap_or_default();
                let hist = if is_priv {
                    Vec::new()
                } else {
                    self.core
                        .history
                        .list_recent(req.profile_id, 8)
                        .unwrap_or_default()
                };
                UiResponse::html_ok(
                    &nonce,
                    pages::render_newtab_page(&cfg, is_priv, &bms, &hist, &nonce, tok_opt),
                )
            }
            "bookmarks" => {
                let bms = self
                    .core
                    .bookmarks
                    .list_all(req.profile_id)
                    .unwrap_or_default();
                UiResponse::html_ok(
                    &nonce,
                    pages::render_bookmarks_page(&cfg, &bms, &nonce, tok_opt),
                )
            }
            "history" => {
                let entries = if req.is_private {
                    Vec::new()
                } else {
                    self.core
                        .history
                        .list_recent(req.profile_id, 200)
                        .unwrap_or_default()
                };
                UiResponse::html_ok(
                    &nonce,
                    pages::render_history_page_scoped(
                        &cfg,
                        req.is_private,
                        &entries,
                        &nonce,
                        tok_opt,
                    ),
                )
            }
            "profiles" => {
                let list = self.core.profiles.list_profiles().unwrap_or_default();
                UiResponse::html_ok(
                    &nonce,
                    pages::render_profiles_page(&cfg, req.profile_id, &list, &nonce, tok_opt),
                )
            }
            "settings" => {
                UiResponse::html_ok(&nonce, pages::render_settings_page(&cfg, &nonce, tok_opt))
            }
            "crash" => {
                let target = query_param(&query, "url");
                let reason = query_param(&query, "reason");
                UiResponse::html_ok(
                    &nonce,
                    pages::render_crash_page(&cfg, target.as_deref(), reason.as_deref(), &nonce),
                )
            }
            "downloads" => {
                let list = self
                    .core
                    .downloads
                    .list_downloads(req.profile_id, req.is_private)
                    .unwrap_or_default();
                UiResponse::html_ok(
                    &nonce,
                    pages::render_downloads_page(&cfg, req.is_private, &list, &nonce, tok_opt),
                )
            }
            "privacy" => {
                let (domain_rules, _) = self.core.adblock.rule_counts();
                let blocked_cnt = self.core.adblock.blocked_requests_count();
                let allowlist = self.core.adblock.list_allowlisted_hosts();
                let perms = self
                    .core
                    .permissions
                    .list_permissions_scoped(req.profile_id, req.is_private)
                    .unwrap_or_default();
                let confirm_proto = query_param(&query, "confirm_protocol");
                let confirm_origin = query_param(&query, "origin");
                let pending = match (confirm_proto.as_deref(), confirm_origin.as_deref()) {
                    (Some(s), Some(o)) if !s.is_empty() && !o.is_empty() => Some((s, o)),
                    _ => None,
                };
                UiResponse::html_ok(
                    &nonce,
                    pages::render_privacy_page_with_prompt(
                        &cfg,
                        req.is_private,
                        domain_rules,
                        blocked_cnt,
                        &allowlist,
                        &perms,
                        pending,
                        &nonce,
                        tok_opt,
                    ),
                )
            }
            "extensions" => {
                let exts = self
                    .core
                    .extensions
                    .list_extensions(req.profile_id)
                    .unwrap_or_default();
                let matrix = self.core.extensions.supported_api_matrix();
                UiResponse::html_ok(
                    &nonce,
                    pages::render_extensions_page(&cfg, &exts, &matrix, &nonce, tok_opt),
                )
            }
            "diagnostics" => {
                let snap = sample_browser_process_tree(std::process::id());
                let db_bytes = std::fs::metadata(&self.core.paths.database_file)
                    .map(|m| m.len())
                    .unwrap_or(0);
                UiResponse::html_ok(
                    &nonce,
                    pages::render_diagnostics_page(&cfg, &snap, db_bytes, &nonce, tok_opt),
                )
            }
            "about" => UiResponse::html_ok(&nonce, pages::render_about_page(&cfg, &nonce, tok_opt)),
            _ => UiResponse::json_error(404, "Not Found", "Unknown banyux:// internal page"),
        }
    }

    fn handle_api(&self, path: &str, req: UiRequest) -> UiResponse {
        if verify_banyux_api_request(
            &req.method,
            &req.url,
            req.frame_origin.as_deref(),
            req.referrer.as_deref(),
            req.x_banyux_token.as_deref(),
            &self.token,
        )
        .is_err()
        {
            return UiResponse::json_error(
                403,
                "Forbidden",
                "Rejected by BANYUX capability-token and origin policy",
            );
        }

        match self.dispatch_authenticated_api(path, &req) {
            Ok(resp) => resp,
            Err(BrowserError::CsrfRejected) => {
                UiResponse::json_error(403, "Forbidden", "CSRF verification failed")
            }
            Err(err) => UiResponse::json_error(400, "Bad Request", &err.to_string()),
        }
    }

    fn dispatch_authenticated_api(
        &self,
        path: &str,
        req: &UiRequest,
    ) -> Result<UiResponse, BrowserError> {
        match path {
            "omnibox/resolve" => {
                let payload: OmniboxResolvePayload = parse_json(&req.body)?;
                let cfg = self.core.config();
                match classify_omnibox_input(&payload.input, &cfg) {
                    OmniboxResolution::NavigateUrl(target_url) => {
                        Ok(UiResponse::json_ok(&serde_json::json!({
                            "ok": true,
                            "kind": "url",
                            "target_url": target_url
                        })))
                    }
                    OmniboxResolution::SearchQuery { query, target_url } => {
                        Ok(UiResponse::json_ok(&serde_json::json!({
                            "ok": true,
                            "kind": "search",
                            "query": query,
                            "target_url": target_url
                        })))
                    }
                    OmniboxResolution::BlockedScheme(scheme) => {
                        Err(BrowserError::ForbiddenProtocol(scheme))
                    }
                }
            }
            "bookmarks/list" => {
                let items = self.core.bookmarks.list_all(req.profile_id)?;
                Ok(UiResponse::json_ok(
                    &serde_json::json!({ "ok": true, "items": items }),
                ))
            }
            "bookmarks/add" => {
                let payload: BookmarkAddPayload = parse_json(&req.body)?;
                let node = self.core.bookmarks.add_bookmark(
                    req.profile_id,
                    payload.parent_id,
                    &payload.title,
                    &payload.url,
                )?;
                Ok(UiResponse::json_ok(
                    &serde_json::json!({ "ok": true, "node": node }),
                ))
            }
            "bookmarks/create-folder" => {
                let payload: BookmarkFolderPayload = parse_json(&req.body)?;
                let node = self.core.bookmarks.create_folder(
                    req.profile_id,
                    payload.parent_id,
                    &payload.title,
                )?;
                Ok(UiResponse::json_ok(
                    &serde_json::json!({ "ok": true, "node": node }),
                ))
            }
            "bookmarks/remove" => {
                let payload: IdPayload = parse_json(&req.body)?;
                let removed = self
                    .core
                    .bookmarks
                    .remove_node(req.profile_id, payload.id)?;
                Ok(UiResponse::json_ok(
                    &serde_json::json!({ "ok": true, "removed": removed }),
                ))
            }
            "bookmarks/export-html" => {
                let html = self.core.bookmarks.export_netscape_html(req.profile_id)?;
                Ok(UiResponse::json_ok(
                    &serde_json::json!({ "ok": true, "html": html }),
                ))
            }
            "history/list" => {
                let items = if req.is_private {
                    Vec::new()
                } else {
                    self.core.history.list_recent(req.profile_id, 200)?
                };
                Ok(UiResponse::json_ok(
                    &serde_json::json!({ "ok": true, "items": items }),
                ))
            }
            "history/delete" => {
                let payload: IdPayload = parse_json(&req.body)?;
                let deleted = if req.is_private {
                    false
                } else {
                    self.core.history.delete_entry(req.profile_id, payload.id)?
                };
                Ok(UiResponse::json_ok(
                    &serde_json::json!({ "ok": true, "deleted": deleted }),
                ))
            }
            "history/clear" => {
                let cleared = if req.is_private {
                    0
                } else {
                    self.core.history.clear_all(req.profile_id)?
                };
                Ok(UiResponse::json_ok(
                    &serde_json::json!({ "ok": true, "cleared": cleared }),
                ))
            }
            "profiles/list" => {
                let items = self.core.profiles.list_profiles()?;
                Ok(UiResponse::json_ok(
                    &serde_json::json!({ "ok": true, "items": items }),
                ))
            }
            "profiles/create" => {
                let payload: ProfileCreatePayload = parse_json(&req.body)?;
                let created = self
                    .core
                    .profiles
                    .create_profile(&payload.slug, &payload.name)?;
                Ok(UiResponse::json_ok(
                    &serde_json::json!({ "ok": true, "profile": created }),
                ))
            }
            "profiles/delete" => {
                let payload: ProfileDeletePayload = parse_json(&req.body)?;
                self.core.profiles.delete_profile(&payload.slug)?;
                Ok(UiResponse::json_ok(&serde_json::json!({ "ok": true })))
            }
            "profiles/launch" => {
                let payload: ProfileDeletePayload = parse_json(&req.body)?;
                let prof = self
                    .core
                    .profiles
                    .get_by_slug(&payload.slug)?
                    .ok_or_else(|| {
                        BrowserError::Storage(format!("Profile '{}' does not exist", payload.slug))
                    })?;
                let launched = self.core.launch_profile_window(prof.id);
                Ok(UiResponse::json_ok(
                    &serde_json::json!({ "ok": true, "launched": launched }),
                ))
            }
            "settings/get" => {
                let cfg = self.core.config();
                Ok(UiResponse::json_ok(
                    &serde_json::json!({ "ok": true, "settings": cfg }),
                ))
            }
            "settings/update" => {
                let payload: SettingsUpdatePayload = parse_json(&req.body)?;
                let current = self.core.config();
                let next = AppConfig {
                    homepage: payload.homepage,
                    default_profile: payload.default_profile,
                    default_search_engine: payload.default_search_engine,
                    custom_search_engine: payload.custom_search_engine,
                    https_first: payload.https_first,
                    theme: payload.theme,
                    adblock_enabled: payload.adblock_enabled,
                    restore_previous_session: payload.restore_previous_session,
                    downloads_dir: current.downloads_dir,
                    log_level: current.log_level,
                };
                let saved = self.core.update_config(next)?;
                Ok(UiResponse::json_ok(
                    &serde_json::json!({ "ok": true, "settings": saved }),
                ))
            }
            "downloads/list" => {
                let items = self
                    .core
                    .downloads
                    .list_downloads(req.profile_id, req.is_private)?;
                Ok(UiResponse::json_ok(
                    &serde_json::json!({ "ok": true, "items": items }),
                ))
            }
            "downloads/control" => {
                let payload: DownloadControlPayload = parse_json(&req.body)?;
                let updated = self.core.downloads.control_download(
                    req.profile_id,
                    req.is_private,
                    payload.id,
                    payload.action,
                )?;
                Ok(UiResponse::json_ok(
                    &serde_json::json!({ "ok": true, "download": updated }),
                ))
            }
            "downloads/compute-sha256" => {
                let payload: IdPayload = parse_json(&req.body)?;
                let sha256 = self.core.downloads.compute_sha256_on_demand(
                    req.profile_id,
                    req.is_private,
                    payload.id,
                )?;
                Ok(UiResponse::json_ok(
                    &serde_json::json!({ "ok": true, "sha256": sha256 }),
                ))
            }
            "downloads/open-file" => {
                let payload: DownloadOpenPayload = parse_json(&req.body)?;
                match self.core.downloads.prepare_open_downloaded_file(
                    req.profile_id,
                    req.is_private,
                    payload.id,
                    payload.confirm_executable,
                )? {
                    OpenDownloadResult::RequiresExecutableConfirmation { risk, filename } => {
                        Ok(UiResponse::json_ok(&serde_json::json!({
                            "ok": true,
                            "requires_confirmation": true,
                            "risk": risk,
                            "filename": filename
                        })))
                    }
                    OpenDownloadResult::ReadyToLaunchXdgOpen { target_path } => {
                        if !payload.dry_run {
                            spawn_xdg_open_safe(&target_path)?;
                        }
                        Ok(UiResponse::json_ok(&serde_json::json!({
                            "ok": true,
                            "requires_confirmation": false,
                            "opened": true
                        })))
                    }
                }
            }
            "downloads/open-folder" => {
                let payload: DownloadOpenPayload = parse_json(&req.body)?;
                let folder = self.core.downloads.prepare_open_destination_folder(
                    req.profile_id,
                    req.is_private,
                    payload.id,
                )?;
                if !payload.dry_run {
                    spawn_xdg_open_safe(&folder)?;
                }
                Ok(UiResponse::json_ok(&serde_json::json!({
                    "ok": true,
                    "opened_folder": true
                })))
            }
            "privacy/permissions-list" => {
                let items = self
                    .core
                    .permissions
                    .list_permissions_scoped(req.profile_id, req.is_private)?;
                Ok(UiResponse::json_ok(
                    &serde_json::json!({ "ok": true, "items": items }),
                ))
            }
            "privacy/permission-set" => {
                let payload: PermissionSetPayload = parse_json(&req.body)?;
                let kind =
                    PermissionKind::parse_db_key(&payload.permission_type).ok_or_else(|| {
                        BrowserError::Storage(format!(
                            "Unknown permission_type '{}'",
                            payload.permission_type
                        ))
                    })?;
                self.core.permissions.set_decision(
                    req.profile_id,
                    req.is_private,
                    &payload.origin,
                    &kind,
                    payload.decision,
                )?;
                Ok(UiResponse::json_ok(&serde_json::json!({ "ok": true })))
            }
            "privacy/permission-revoke" => {
                let payload: PermissionRevokePayload = parse_json(&req.body)?;
                let revoked = self.core.permissions.revoke_permission_scoped(
                    req.profile_id,
                    req.is_private,
                    &payload.origin,
                    &payload.permission_type,
                )?;
                Ok(UiResponse::json_ok(
                    &serde_json::json!({ "ok": true, "revoked": revoked }),
                ))
            }
            "privacy/allowlist-add" => {
                let payload: HostPayload = parse_json(&req.body)?;
                self.core.adblock.add_allowlisted_host(&payload.host)?;
                Ok(UiResponse::json_ok(&serde_json::json!({ "ok": true })))
            }
            "privacy/allowlist-remove" => {
                let payload: HostPayload = parse_json(&req.body)?;
                self.core.adblock.remove_allowlisted_host(&payload.host)?;
                Ok(UiResponse::json_ok(&serde_json::json!({ "ok": true })))
            }
            "extensions/list" => {
                let items = self.core.extensions.list_extensions(req.profile_id)?;
                let matrix = self.core.extensions.supported_api_matrix();
                Ok(UiResponse::json_ok(&serde_json::json!({
                    "ok": true,
                    "items": items,
                    "api_matrix": matrix
                })))
            }
            "extensions/install-unpacked" => {
                let payload: ExtensionInstallPayload = parse_json(&req.body)?;
                let rec = self.core.extensions.install_unpacked(
                    req.profile_id,
                    std::path::Path::new(&payload.source_dir),
                    &payload.slug,
                )?;
                Ok(UiResponse::json_ok(
                    &serde_json::json!({ "ok": true, "extension": rec, "relaunch_recommended": true }),
                ))
            }
            "extensions/toggle" => {
                let payload: ExtensionTogglePayload = parse_json(&req.body)?;
                let changed = self.core.extensions.set_enabled(
                    req.profile_id,
                    &payload.slug,
                    payload.enabled,
                )?;
                Ok(UiResponse::json_ok(
                    &serde_json::json!({ "ok": true, "changed": changed, "relaunch_recommended": true }),
                ))
            }
            "extensions/allow-private" => {
                let payload: ExtensionPrivatePayload = parse_json(&req.body)?;
                let changed = self.core.extensions.set_allow_in_private(
                    req.profile_id,
                    &payload.slug,
                    payload.allow_in_private,
                )?;
                Ok(UiResponse::json_ok(
                    &serde_json::json!({ "ok": true, "changed": changed }),
                ))
            }
            "extensions/remove" => {
                let payload: ExtensionSlugPayload = parse_json(&req.body)?;
                let removed = self
                    .core
                    .extensions
                    .remove_extension(req.profile_id, &payload.slug)?;
                Ok(UiResponse::json_ok(
                    &serde_json::json!({ "ok": true, "removed": removed }),
                ))
            }
            "diagnostics/snapshot" => {
                let snap = sample_browser_process_tree(std::process::id());
                Ok(UiResponse::json_ok(
                    &serde_json::json!({ "ok": true, "snapshot": snap }),
                ))
            }
            _ => Ok(UiResponse::json_error(
                404,
                "Not Found",
                "Unknown banyux://api endpoint",
            )),
        }
    }
}

fn parse_json<T: serde::de::DeserializeOwned>(raw: &[u8]) -> Result<T, BrowserError> {
    if raw.len() > 512 * 1024 {
        return Err(BrowserError::Io(
            "API JSON payload exceeds 512 KiB".to_string(),
        ));
    }
    serde_json::from_slice(raw)
        .map_err(|e| BrowserError::Io(format!("Invalid JSON request payload: {e}")))
}
