// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use crate::private_session::PrivateSessionManager;
use browser_common::error::BrowserError;
use browser_common::fs_safe::{
    ensure_dir_no_symlink, read_text_no_follow, validate_no_symlink_dir, write_atomic_no_follow,
};
use browser_common::paths::{validate_profile_slug, BrowserPaths};
use browser_storage::db::unix_timestamp_secs;
use browser_storage::StorageWorker;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Component, Path, PathBuf};

const MAX_MANIFEST_BYTES: usize = 512 * 1024;
const MAX_EXTENSION_FILE_BYTES: usize = 8 * 1024 * 1024;
const MAX_EXTENSION_TOTAL_BYTES: usize = 32 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApiSupportStatus {
    Supported,
    PartiallySupported,
    Unsupported,
    NotTested,
}

impl ApiSupportStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Supported => "Supported",
            Self::PartiallySupported => "Partially Supported",
            Self::Unsupported => "Unsupported",
            Self::NotTested => "Not Tested",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionApiMatrixEntry {
    pub api: String,
    pub status: ApiSupportStatus,
    pub verification_notes: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionManifestSummary {
    pub manifest_version: u8,
    pub name: String,
    pub version: String,
    pub description: String,
    pub permissions: Vec<String>,
    pub host_permissions: Vec<String>,
    pub has_action_popup: bool,
    pub service_worker: Option<String>,
    pub content_script_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionRecord {
    pub slug: String,
    pub profile_id: i64,
    pub name: String,
    pub version: String,
    pub description: String,
    pub manifest_version: u8,
    pub install_dir: String,
    pub permissions: Vec<String>,
    pub host_permissions: Vec<String>,
    pub has_action_popup: bool,
    pub service_worker: Option<String>,
    pub enabled: bool,
    pub allow_in_private: bool,
}

#[derive(Deserialize)]
struct RawManifest {
    manifest_version: u8,
    name: String,
    version: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    permissions: Vec<String>,
    #[serde(default)]
    host_permissions: Vec<String>,
    #[serde(default)]
    background: Option<RawBackground>,
    #[serde(default)]
    action: Option<RawAction>,
    #[serde(default)]
    browser_action: Option<RawAction>,
    #[serde(default)]
    content_scripts: Vec<RawContentScript>,
}

#[derive(Deserialize)]
struct RawBackground {
    #[serde(default)]
    service_worker: Option<String>,
}

#[derive(Deserialize)]
struct RawAction {
    #[serde(default)]
    default_popup: Option<String>,
}

#[derive(Deserialize)]
struct RawContentScript {
    #[serde(default)]
    js: Vec<String>,
    #[serde(default)]
    css: Vec<String>,
}

fn verify_safe_relative_asset(base_dir: &Path, rel: &str) -> Result<(), BrowserError> {
    if rel.trim().is_empty() || rel.starts_with('/') || rel.contains('\\') {
        return Err(BrowserError::UnsafePath(format!(
            "Invalid extension relative asset path '{rel}'"
        )));
    }
    let rel_path = Path::new(rel);
    let mut cursor = base_dir.to_path_buf();
    let comps: Vec<_> = rel_path.components().collect();
    for (idx, comp) in comps.iter().enumerate() {
        let Component::Normal(seg) = comp else {
            return Err(BrowserError::UnsafePath(format!(
                "Traversal component rejected in extension asset '{rel}'"
            )));
        };
        cursor.push(seg);
        let meta = fs::symlink_metadata(&cursor).map_err(|e| {
            BrowserError::UnsafePath(format!("Missing extension asset '{rel}': {e}"))
        })?;
        let is_last = idx + 1 == comps.len();
        if meta.file_type().is_symlink() {
            return Err(BrowserError::UnsafePath(format!(
                "Symbolic link component rejected in extension asset '{rel}'"
            )));
        }
        if is_last {
            if !meta.is_file() {
                return Err(BrowserError::UnsafePath(format!(
                    "Extension asset '{rel}' must be a regular non-symlink file"
                )));
            }
        } else if !meta.is_dir() {
            return Err(BrowserError::UnsafePath(format!(
                "Extension parent component is not a directory in '{rel}'"
            )));
        }
    }
    Ok(())
}

pub fn inspect_unpacked_manifest(src_dir: &Path) -> Result<ExtensionManifestSummary, BrowserError> {
    validate_no_symlink_dir(src_dir)?;
    let manifest_path = src_dir.join("manifest.json");
    let raw_json = read_text_no_follow(&manifest_path, MAX_MANIFEST_BYTES)?;
    let parsed: RawManifest = serde_json::from_str(&raw_json).map_err(|e| {
        BrowserError::Storage(format!(
            "Malformed extension manifest.json in '{}': {e}",
            src_dir.display()
        ))
    })?;

    if parsed.manifest_version != 3 && parsed.manifest_version != 2 {
        return Err(BrowserError::Storage(format!(
            "Unsupported manifest_version {} (only MV3 and MV2 are supported)",
            parsed.manifest_version
        )));
    }
    if parsed.name.trim().is_empty() || parsed.version.trim().is_empty() {
        return Err(BrowserError::Storage(
            "Extension manifest requires non-empty 'name' and 'version'".to_string(),
        ));
    }

    let sw = parsed
        .background
        .and_then(|b| b.service_worker)
        .filter(|s| !s.trim().is_empty());
    if let Some(sw_rel) = &sw {
        verify_safe_relative_asset(src_dir, sw_rel)?;
    }

    let popup = parsed
        .action
        .and_then(|a| a.default_popup)
        .or_else(|| parsed.browser_action.and_then(|a| a.default_popup))
        .filter(|p| !p.trim().is_empty());
    if let Some(pop_rel) = &popup {
        verify_safe_relative_asset(src_dir, pop_rel)?;
    }

    for cs in &parsed.content_scripts {
        for js_rel in &cs.js {
            verify_safe_relative_asset(src_dir, js_rel)?;
        }
        for css_rel in &cs.css {
            verify_safe_relative_asset(src_dir, css_rel)?;
        }
    }

    Ok(ExtensionManifestSummary {
        manifest_version: parsed.manifest_version,
        name: parsed.name.trim().to_string(),
        version: parsed.version.trim().to_string(),
        description: parsed.description.trim().to_string(),
        permissions: parsed.permissions,
        host_permissions: parsed.host_permissions,
        has_action_popup: popup.is_some(),
        service_worker: sw,
        content_script_count: parsed.content_scripts.len(),
    })
}

fn copy_extension_tree_no_follow(
    src: &Path,
    dst: &Path,
    depth: usize,
    copied_bytes: &mut usize,
) -> Result<(), BrowserError> {
    if depth > 12 {
        return Err(BrowserError::UnsafePath(
            "Extension directory nesting exceeds 12 levels".to_string(),
        ));
    }
    validate_no_symlink_dir(src)?;
    ensure_dir_no_symlink(dst, 0o700)?;

    let entries = fs::read_dir(src)?;
    for item in entries {
        let entry = item?;
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            return Err(BrowserError::UnsafePath(
                "Non-UTF8 filename in extension directory rejected".to_string(),
            ));
        };
        if name_str.starts_with('-') || name_str == "." || name_str == ".." {
            continue;
        }

        let src_child = entry.path();
        let meta = fs::symlink_metadata(&src_child)?;
        if meta.file_type().is_symlink() {
            return Err(BrowserError::UnsafePath(format!(
                "Symbolic link '{}' inside extension package rejected",
                src_child.display()
            )));
        }

        let dst_child = dst.join(name_str);
        if meta.is_dir() {
            copy_extension_tree_no_follow(&src_child, &dst_child, depth + 1, copied_bytes)?;
        } else if meta.is_file() {
            let len = meta.len() as usize;
            if len > MAX_EXTENSION_FILE_BYTES {
                return Err(BrowserError::UnsafePath(format!(
                    "Extension file '{}' exceeds 8 MiB file limit",
                    src_child.display()
                )));
            }
            *copied_bytes = copied_bytes.saturating_add(len);
            if *copied_bytes > MAX_EXTENSION_TOTAL_BYTES {
                return Err(BrowserError::UnsafePath(
                    "Extension total unpacked size exceeds 32 MiB limit".to_string(),
                ));
            }
            let data = fs::read(&src_child)?;
            write_atomic_no_follow(&dst_child, &data, 0o600)?;
        }
    }
    Ok(())
}

#[derive(Clone)]
pub struct ExtensionService {
    storage: StorageWorker,
    paths: BrowserPaths,
    private_sessions: PrivateSessionManager,
}

impl ExtensionService {
    pub fn new(
        storage: StorageWorker,
        paths: BrowserPaths,
        private_sessions: PrivateSessionManager,
    ) -> Self {
        Self {
            storage,
            paths,
            private_sessions,
        }
    }

    fn settings_key(profile_id: i64) -> String {
        format!("extensions_catalog_p{profile_id}")
    }

    fn profile_extension_slot_dir(
        &self,
        profile_id: i64,
        slug: &str,
    ) -> Result<PathBuf, BrowserError> {
        validate_profile_slug(slug)?;
        let profile_bucket = self.paths.extensions_dir.join(format!("p{profile_id}"));
        ensure_dir_no_symlink(&self.paths.extensions_dir, 0o700)?;
        ensure_dir_no_symlink(&profile_bucket, 0o700)?;
        let target = profile_bucket.join(slug);
        if target.parent() != Some(profile_bucket.as_path()) {
            return Err(BrowserError::InvalidProfileSlug(slug.to_string()));
        }
        Ok(target)
    }

    pub fn list_extensions(&self, profile_id: i64) -> Result<Vec<ExtensionRecord>, BrowserError> {
        let key = Self::settings_key(profile_id);
        self.storage.call(move |db| {
            let raw_opt: Option<String> = db
                .conn()
                .query_row(
                    "SELECT value FROM settings WHERE key = ?1",
                    params![key],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| BrowserError::Storage(format!("Failed reading extensions: {e}")))?;

            match raw_opt {
                Some(raw) => serde_json::from_str::<Vec<ExtensionRecord>>(&raw)
                    .map_err(|e| BrowserError::Storage(format!("Corrupt extensions JSON: {e}"))),
                None => Ok(Vec::new()),
            }
        })
    }

    fn save_extensions(
        &self,
        profile_id: i64,
        records: &[ExtensionRecord],
    ) -> Result<(), BrowserError> {
        let key = Self::settings_key(profile_id);
        let serialized = serde_json::to_string(records)
            .map_err(|e| BrowserError::Storage(format!("Failed encoding extensions: {e}")))?;
        self.storage.call(move |db| {
            db.conn()
                .execute(
                    "INSERT INTO settings (key, value, updated_at)
                     VALUES (?1, ?2, ?3)
                     ON CONFLICT(key) DO UPDATE SET
                         value = excluded.value,
                         updated_at = excluded.updated_at",
                    params![key, serialized, unix_timestamp_secs()],
                )
                .map_err(|e| BrowserError::Storage(format!("Failed saving extensions: {e}")))?;
            Ok(())
        })
    }

    pub fn install_unpacked(
        &self,
        profile_id: i64,
        src_dir: &Path,
        slug: &str,
    ) -> Result<ExtensionRecord, BrowserError> {
        validate_profile_slug(slug)?;
        let summary = inspect_unpacked_manifest(src_dir)?;
        let slot_dir = self.profile_extension_slot_dir(profile_id, slug)?;

        if slot_dir.exists() {
            validate_no_symlink_dir(&slot_dir)?;
            let _ = fs::remove_dir_all(&slot_dir);
        }
        let mut total_copied = 0usize;
        copy_extension_tree_no_follow(src_dir, &slot_dir, 0, &mut total_copied)?;

        let record = ExtensionRecord {
            slug: slug.to_string(),
            profile_id,
            name: summary.name,
            version: summary.version,
            description: summary.description,
            manifest_version: summary.manifest_version,
            install_dir: slot_dir.to_string_lossy().into_owned(),
            permissions: summary.permissions,
            host_permissions: summary.host_permissions,
            has_action_popup: summary.has_action_popup,
            service_worker: summary.service_worker,
            enabled: true,
            allow_in_private: false,
        };

        let mut list = self.list_extensions(profile_id)?;
        if let Some(existing) = list.iter_mut().find(|r| r.slug == slug) {
            *existing = record.clone();
        } else {
            list.push(record.clone());
        }
        list.sort_by(|a, b| a.slug.cmp(&b.slug));
        self.save_extensions(profile_id, &list)?;
        Ok(record)
    }

    pub fn set_enabled(
        &self,
        profile_id: i64,
        slug: &str,
        enabled: bool,
    ) -> Result<bool, BrowserError> {
        validate_profile_slug(slug)?;
        let mut list = self.list_extensions(profile_id)?;
        let Some(rec) = list.iter_mut().find(|r| r.slug == slug) else {
            return Ok(false);
        };
        rec.enabled = enabled;
        self.save_extensions(profile_id, &list)?;
        Ok(true)
    }

    pub fn set_allow_in_private(
        &self,
        profile_id: i64,
        slug: &str,
        allow_in_private: bool,
    ) -> Result<bool, BrowserError> {
        validate_profile_slug(slug)?;
        let mut list = self.list_extensions(profile_id)?;
        let Some(rec) = list.iter_mut().find(|r| r.slug == slug) else {
            return Ok(false);
        };
        rec.allow_in_private = allow_in_private;
        self.private_sessions
            .set_extension_opt_in(profile_id, slug, allow_in_private);
        self.save_extensions(profile_id, &list)?;
        Ok(true)
    }

    pub fn remove_extension(&self, profile_id: i64, slug: &str) -> Result<bool, BrowserError> {
        validate_profile_slug(slug)?;
        let mut list = self.list_extensions(profile_id)?;
        let before = list.len();
        list.retain(|r| r.slug != slug);
        if list.len() == before {
            return Ok(false);
        }
        self.private_sessions
            .set_extension_opt_in(profile_id, slug, false);
        self.save_extensions(profile_id, &list)?;

        let slot_dir = self.profile_extension_slot_dir(profile_id, slug)?;
        if slot_dir.exists() {
            validate_no_symlink_dir(&slot_dir)?;
            let _ = fs::remove_dir_all(&slot_dir);
        }
        Ok(true)
    }

    pub fn enabled_extension_dirs_for_launch(
        &self,
        profile_id: i64,
        is_private: bool,
    ) -> Result<Vec<PathBuf>, BrowserError> {
        let opted_in = if is_private {
            self.private_sessions.opted_in_extensions(profile_id)
        } else {
            Vec::new()
        };

        let mut dirs = Vec::new();
        for rec in self.list_extensions(profile_id)? {
            if !rec.enabled {
                continue;
            }
            if is_private && !rec.allow_in_private && !opted_in.contains(&rec.slug) {
                continue;
            }
            let dir = PathBuf::from(&rec.install_dir);
            if inspect_unpacked_manifest(&dir).is_ok() {
                dirs.push(dir);
            }
        }
        Ok(dirs)
    }

    pub fn supported_api_matrix(&self) -> Vec<ExtensionApiMatrixEntry> {
        vec![
            ExtensionApiMatrixEntry {
                api: "chrome.runtime".to_string(),
                status: ApiSupportStatus::Supported,
                verification_notes:
                    "Empirically verified onInstalled & sendMessage/onMessage IPC in CEF 158 Chrome Runtime."
                        .to_string(),
            },
            ExtensionApiMatrixEntry {
                api: "chrome.storage".to_string(),
                status: ApiSupportStatus::Supported,
                verification_notes:
                    "Empirically verified chrome.storage.local set/get persistence inside profile context."
                        .to_string(),
            },
            ExtensionApiMatrixEntry {
                api: "Manifest V3 service_worker".to_string(),
                status: ApiSupportStatus::Supported,
                verification_notes:
                    "Empirically verified background service_worker activation & message handling."
                        .to_string(),
            },
            ExtensionApiMatrixEntry {
                api: "chrome.tabs".to_string(),
                status: ApiSupportStatus::Supported,
                verification_notes:
                    "Empirically verified availability & active-tab querying under CEF_RUNTIME_STYLE_CHROME."
                        .to_string(),
            },
            ExtensionApiMatrixEntry {
                api: "chrome.action".to_string(),
                status: ApiSupportStatus::Supported,
                verification_notes:
                    "Empirically verified toolbar icon & default_popup registration in Chrome toolbar."
                        .to_string(),
            },
            ExtensionApiMatrixEntry {
                api: "chrome.scripting".to_string(),
                status: ApiSupportStatus::Supported,
                verification_notes:
                    "Empirically verified MV3 content_scripts injection and chrome.scripting API binding."
                        .to_string(),
            },
            ExtensionApiMatrixEntry {
                api: "chrome.declarativeNetRequest".to_string(),
                status: ApiSupportStatus::Supported,
                verification_notes:
                    "Empirically verified declarativeNetRequest API presence in MV3 background worker."
                        .to_string(),
            },
            ExtensionApiMatrixEntry {
                api: "chrome.permissions".to_string(),
                status: ApiSupportStatus::PartiallySupported,
                verification_notes:
                    "Manifest-declared permissions enforced; runtime optional permission prompts depend on Chrome Views dialog support."
                        .to_string(),
            },
            ExtensionApiMatrixEntry {
                api: "chrome.contextMenus".to_string(),
                status: ApiSupportStatus::PartiallySupported,
                verification_notes:
                    "Supported inside Chrome Runtime page context menus; not exposed on internal banyux:// pages."
                        .to_string(),
            },
            ExtensionApiMatrixEntry {
                api: "chrome.webRequest".to_string(),
                status: ApiSupportStatus::PartiallySupported,
                verification_notes:
                    "Observational webRequest supported in MV3; blocking webRequest restricted by upstream Chromium MV3 policy."
                        .to_string(),
            },
            ExtensionApiMatrixEntry {
                api: "chrome.identity".to_string(),
                status: ApiSupportStatus::Unsupported,
                verification_notes:
                    "Google account OAuth getAuthToken requires proprietary Google Chrome account sync services."
                        .to_string(),
            },
            ExtensionApiMatrixEntry {
                api: "chrome.gcm".to_string(),
                status: ApiSupportStatus::Unsupported,
                verification_notes:
                    "Google Cloud Messaging push endpoints are not shipped in BANYUX Browser."
                        .to_string(),
            },
        ]
    }
}
