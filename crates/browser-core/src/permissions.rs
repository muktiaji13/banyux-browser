// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use crate::private_session::PrivateSessionManager;
use browser_common::error::BrowserError;
use browser_storage::db::unix_timestamp_secs;
use browser_storage::StorageWorker;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionKind {
    Camera,
    Microphone,
    Geolocation,
    Notifications,
    Clipboard,
    Midi,
    UsbHid,
    ScreenCapture,
    Popups,
    ExternalProtocol(String),
}

impl PermissionKind {
    pub fn as_db_key(&self) -> String {
        match self {
            Self::Camera => "camera".to_string(),
            Self::Microphone => "microphone".to_string(),
            Self::Geolocation => "geolocation".to_string(),
            Self::Notifications => "notifications".to_string(),
            Self::Clipboard => "clipboard".to_string(),
            Self::Midi => "midi".to_string(),
            Self::UsbHid => "usb_hid".to_string(),
            Self::ScreenCapture => "screen_capture".to_string(),
            Self::Popups => "popups".to_string(),
            Self::ExternalProtocol(scheme) => {
                format!("external_protocol:{}", scheme.to_ascii_lowercase())
            }
        }
    }

    pub fn parse_db_key(raw: &str) -> Option<Self> {
        let lower = raw.trim().to_ascii_lowercase();
        if let Some(scheme) = lower.strip_prefix("external_protocol:") {
            if !scheme.is_empty() {
                return Some(Self::ExternalProtocol(scheme.to_string()));
            }
            return None;
        }
        match lower.as_str() {
            "camera" => Some(Self::Camera),
            "microphone" => Some(Self::Microphone),
            "geolocation" | "location" => Some(Self::Geolocation),
            "notifications" => Some(Self::Notifications),
            "clipboard" => Some(Self::Clipboard),
            "midi" => Some(Self::Midi),
            "usb_hid" => Some(Self::UsbHid),
            "screen_capture" => Some(Self::ScreenCapture),
            "popups" => Some(Self::Popups),
            _ => None,
        }
    }

    pub fn requires_secure_context(&self) -> bool {
        matches!(
            self,
            Self::Camera
                | Self::Microphone
                | Self::Geolocation
                | Self::Notifications
                | Self::Clipboard
                | Self::Midi
                | Self::UsbHid
                | Self::ScreenCapture
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PermissionDecision {
    Ask,
    Allow,
    Deny,
}

impl PermissionDecision {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::Allow => "allow",
            Self::Deny => "deny",
        }
    }

    pub fn parse_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "allow" => Self::Allow,
            "deny" => Self::Deny,
            _ => Self::Ask,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SitePermissionRecord {
    pub id: i64,
    pub profile_id: i64,
    pub origin: String,
    pub permission_type: String,
    pub decision: PermissionDecision,
    pub updated_at: i64,
}

pub fn normalize_permission_origin(raw: &str) -> Result<(String, bool), BrowserError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > 1024
        || trimmed
            .chars()
            .any(|c| c.is_control() || c.is_ascii_whitespace())
    {
        return Err(BrowserError::InvalidUrl(
            "Invalid or empty permission origin".to_string(),
        ));
    }

    let (scheme, after_scheme) = trimmed
        .split_once("://")
        .ok_or_else(|| BrowserError::InvalidUrl("Origin lacks scheme://".to_string()))?;
    let lower_scheme = scheme.to_ascii_lowercase();
    if lower_scheme != "https" && lower_scheme != "http" && lower_scheme != "banyux" {
        return Err(BrowserError::InvalidUrl(format!(
            "Unsupported permission origin scheme '{lower_scheme}'"
        )));
    }

    let authority_end = after_scheme
        .find(['/', '?', '#'])
        .unwrap_or(after_scheme.len());
    let authority = &after_scheme[..authority_end];
    if authority.is_empty() || authority.contains('@') {
        return Err(BrowserError::InvalidUrl(
            "Origin authority missing or contains userinfo".to_string(),
        ));
    }

    let lower_auth = authority.to_ascii_lowercase();
    let host_only = if let Some(stripped) = lower_auth.strip_prefix('[') {
        stripped
            .split_once(']')
            .map(|(h, _)| format!("[{h}]"))
            .unwrap_or_else(|| lower_auth.clone())
    } else {
        lower_auth
            .split_once(':')
            .map(|(h, _)| h.to_string())
            .unwrap_or_else(|| lower_auth.clone())
    };

    let is_loopback = matches!(host_only.as_str(), "localhost" | "127.0.0.1" | "[::1]")
        || host_only.ends_with(".localhost");
    let is_secure = lower_scheme == "https" || lower_scheme == "banyux" || is_loopback;

    Ok((format!("{lower_scheme}://{lower_auth}"), is_secure))
}

#[derive(Clone)]
pub struct PermissionService {
    storage: StorageWorker,
    private_sessions: PrivateSessionManager,
}

impl PermissionService {
    pub fn new(storage: StorageWorker, private_sessions: PrivateSessionManager) -> Self {
        Self {
            storage,
            private_sessions,
        }
    }

    pub fn evaluate_permission(
        &self,
        profile_id: i64,
        is_private: bool,
        raw_origin: &str,
        kind: &PermissionKind,
        has_user_gesture_or_foreground: bool,
    ) -> PermissionDecision {
        let Ok((origin, is_secure)) = normalize_permission_origin(raw_origin) else {
            return PermissionDecision::Deny;
        };

        if kind.requires_secure_context() && !is_secure {
            return PermissionDecision::Deny;
        }

        let perm_key = kind.as_db_key();

        if is_private {
            if let Some(ephemeral) = self
                .private_sessions
                .get_ephemeral_permission(profile_id, &origin, &perm_key)
            {
                let parsed = PermissionDecision::parse_lossy(&ephemeral);
                if parsed != PermissionDecision::Ask {
                    return parsed;
                }
            }
            return if has_user_gesture_or_foreground {
                PermissionDecision::Ask
            } else {
                PermissionDecision::Deny
            };
        }

        let origin_clone = origin;
        let key_clone = perm_key;
        let stored_opt = self
            .storage
            .call(move |db| {
                db.conn()
                    .query_row(
                        "SELECT decision FROM site_permissions
                         WHERE profile_id = ?1 AND origin = ?2 AND permission_type = ?3",
                        params![profile_id, origin_clone, key_clone],
                        |r| r.get::<_, String>(0),
                    )
                    .optional()
                    .map_err(|e| {
                        BrowserError::Storage(format!("Failed reading site_permissions: {e}"))
                    })
            })
            .ok()
            .flatten();

        if let Some(raw_dec) = stored_opt {
            let dec = PermissionDecision::parse_lossy(&raw_dec);
            if dec != PermissionDecision::Ask {
                return dec;
            }
        }

        if has_user_gesture_or_foreground {
            PermissionDecision::Ask
        } else {
            PermissionDecision::Deny
        }
    }

    pub fn set_decision(
        &self,
        profile_id: i64,
        is_private: bool,
        raw_origin: &str,
        kind: &PermissionKind,
        decision: PermissionDecision,
    ) -> Result<(), BrowserError> {
        let (origin, is_secure) = normalize_permission_origin(raw_origin)?;
        if decision == PermissionDecision::Allow && kind.requires_secure_context() && !is_secure {
            return Err(BrowserError::InvalidUrl(
                "Refusing to grant sensitive hardware permission to insecure HTTP origin"
                    .to_string(),
            ));
        }

        let perm_key = kind.as_db_key();
        if is_private {
            self.private_sessions.set_ephemeral_permission(
                profile_id,
                &origin,
                &perm_key,
                decision.as_str(),
            );
            return Ok(());
        }

        if decision == PermissionDecision::Ask {
            let _ = self.revoke_permission(profile_id, &origin, &perm_key)?;
            return Ok(());
        }

        let dec_str = decision.as_str().to_string();
        self.storage.call(move |db| {
            db.conn()
                .execute(
                    "INSERT INTO site_permissions
                     (profile_id, origin, permission_type, decision, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT(profile_id, origin, permission_type) DO UPDATE SET
                         decision = excluded.decision,
                         updated_at = excluded.updated_at",
                    params![profile_id, origin, perm_key, dec_str, unix_timestamp_secs()],
                )
                .map_err(|e| {
                    BrowserError::Storage(format!("Failed saving site_permission: {e}"))
                })?;
            Ok(())
        })
    }

    pub fn revoke_permission(
        &self,
        profile_id: i64,
        raw_origin: &str,
        permission_type: &str,
    ) -> Result<bool, BrowserError> {
        let (origin, _) = normalize_permission_origin(raw_origin)?;
        let key_owned = permission_type.trim().to_ascii_lowercase();
        self.storage.call(move |db| {
            let deleted = db
                .conn()
                .execute(
                    "DELETE FROM site_permissions
                     WHERE profile_id = ?1 AND origin = ?2 AND permission_type = ?3",
                    params![profile_id, origin, key_owned],
                )
                .map_err(|e| {
                    BrowserError::Storage(format!("Failed revoking site_permission: {e}"))
                })?;
            Ok(deleted > 0)
        })
    }

    pub fn list_permissions(
        &self,
        profile_id: i64,
    ) -> Result<Vec<SitePermissionRecord>, BrowserError> {
        self.storage.call(move |db| {
            let mut stmt = db
                .conn()
                .prepare(
                    "SELECT id, profile_id, origin, permission_type, decision, updated_at
                     FROM site_permissions
                     WHERE profile_id = ?1
                     ORDER BY origin ASC, permission_type ASC",
                )
                .map_err(|e| {
                    BrowserError::Storage(format!("Failed preparing permissions list: {e}"))
                })?;
            let rows = stmt
                .query_map(params![profile_id], |r| {
                    let dec_str: String = r.get(4)?;
                    Ok(SitePermissionRecord {
                        id: r.get(0)?,
                        profile_id: r.get(1)?,
                        origin: r.get(2)?,
                        permission_type: r.get(3)?,
                        decision: PermissionDecision::parse_lossy(&dec_str),
                        updated_at: r.get(5)?,
                    })
                })
                .map_err(|e| BrowserError::Storage(format!("Failed querying permissions: {e}")))?;
            let mut out = Vec::new();
            for item in rows {
                out.push(
                    item.map_err(|e| {
                        BrowserError::Storage(format!("Invalid permission row: {e}"))
                    })?,
                );
            }
            Ok(out)
        })
    }
}
