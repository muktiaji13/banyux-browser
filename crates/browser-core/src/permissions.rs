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
        self.revoke_permission_scoped(profile_id, false, raw_origin, permission_type)
    }

    pub fn revoke_permission_scoped(
        &self,
        profile_id: i64,
        is_private: bool,
        raw_origin: &str,
        permission_type: &str,
    ) -> Result<bool, BrowserError> {
        let (origin, _) = normalize_permission_origin(raw_origin)?;
        let key_owned = permission_type.trim().to_ascii_lowercase();
        if is_private {
            return Ok(self
                .private_sessions
                .revoke_ephemeral_permission(profile_id, &origin, &key_owned));
        }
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
        self.list_permissions_scoped(profile_id, false)
    }

    pub fn list_permissions_scoped(
        &self,
        profile_id: i64,
        is_private: bool,
    ) -> Result<Vec<SitePermissionRecord>, BrowserError> {
        if is_private {
            let items = self.private_sessions.list_ephemeral_permissions(profile_id);
            let mut out = Vec::with_capacity(items.len());
            for (idx, (origin, permission_type, dec_raw)) in items.into_iter().enumerate() {
                let dec = PermissionDecision::parse_lossy(&dec_raw);
                if dec != PermissionDecision::Ask {
                    out.push(SitePermissionRecord {
                        id: (idx + 1) as i64,
                        profile_id,
                        origin,
                        permission_type,
                        decision: dec,
                        updated_at: unix_timestamp_secs(),
                    });
                }
            }
            return Ok(out);
        }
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

    pub fn evaluate_permission_bundle(
        &self,
        profile_id: i64,
        is_private: bool,
        raw_origin: &str,
        kinds: &[PermissionKind],
        has_unmapped_bits: bool,
        has_user_gesture_or_foreground: bool,
    ) -> PermissionDecision {
        let Ok((_, is_secure)) = normalize_permission_origin(raw_origin) else {
            return PermissionDecision::Deny;
        };
        if kinds.is_empty() && !has_unmapped_bits {
            return PermissionDecision::Deny;
        }
        if has_unmapped_bits && !is_secure {
            return PermissionDecision::Deny;
        }

        let mut any_ask = has_unmapped_bits;
        for kind in kinds {
            match self.evaluate_permission(
                profile_id,
                is_private,
                raw_origin,
                kind,
                has_user_gesture_or_foreground,
            ) {
                PermissionDecision::Deny => return PermissionDecision::Deny,
                PermissionDecision::Ask => any_ask = true,
                PermissionDecision::Allow => {}
            }
        }

        if any_ask {
            if has_user_gesture_or_foreground {
                PermissionDecision::Ask
            } else {
                PermissionDecision::Deny
            }
        } else {
            PermissionDecision::Allow
        }
    }

    /// Evaluates CEF `cef_media_access_permission_types_t` bitmask (`OnRequestMediaAccessPermission`).
    pub fn evaluate_cef_media_permission_mask(
        &self,
        profile_id: i64,
        is_private: bool,
        raw_origin: &str,
        requested_permissions: u32,
        has_user_gesture_or_foreground: bool,
    ) -> PermissionDecision {
        const MEDIA_DEVICE_AUDIO: u32 = 1 << 0;
        const MEDIA_DEVICE_VIDEO: u32 = 1 << 1;
        const MEDIA_DESKTOP_AUDIO: u32 = 1 << 2;
        const MEDIA_DESKTOP_VIDEO: u32 = 1 << 3;
        const KNOWN_MEDIA_MASK: u32 =
            MEDIA_DEVICE_AUDIO | MEDIA_DEVICE_VIDEO | MEDIA_DESKTOP_AUDIO | MEDIA_DESKTOP_VIDEO;

        if requested_permissions == 0 {
            return PermissionDecision::Deny;
        }

        let mut kinds = Vec::with_capacity(3);
        if (requested_permissions & MEDIA_DEVICE_AUDIO) != 0 {
            kinds.push(PermissionKind::Microphone);
        }
        if (requested_permissions & MEDIA_DEVICE_VIDEO) != 0 {
            kinds.push(PermissionKind::Camera);
        }
        if (requested_permissions & (MEDIA_DESKTOP_AUDIO | MEDIA_DESKTOP_VIDEO)) != 0 {
            kinds.push(PermissionKind::ScreenCapture);
        }
        let has_unmapped = (requested_permissions & !KNOWN_MEDIA_MASK) != 0;

        self.evaluate_permission_bundle(
            profile_id,
            is_private,
            raw_origin,
            &kinds,
            has_unmapped,
            has_user_gesture_or_foreground,
        )
    }

    /// Evaluates CEF `cef_permission_request_types_t` bitmask (`OnShowPermissionPrompt`).
    pub fn evaluate_cef_permission_prompt_mask(
        &self,
        profile_id: i64,
        is_private: bool,
        raw_origin: &str,
        requested_permissions: u32,
        has_user_gesture_or_foreground: bool,
    ) -> PermissionDecision {
        const PERM_CAMERA_PTZ: u32 = 1 << 1;
        const PERM_CAMERA_STREAM: u32 = 1 << 2;
        const PERM_CLIPBOARD: u32 = 1 << 4;
        const PERM_GEOLOCATION: u32 = 1 << 8;
        const PERM_MIC_STREAM: u32 = 1 << 12;
        const PERM_MIDI_SYSEX: u32 = 1 << 13;
        const PERM_NOTIFICATIONS: u32 = 1 << 15;
        const PERM_WINDOW_MANAGEMENT: u32 = 1 << 23;
        const KNOWN_PROMPT_MASK: u32 = PERM_CAMERA_PTZ
            | PERM_CAMERA_STREAM
            | PERM_CLIPBOARD
            | PERM_GEOLOCATION
            | PERM_MIC_STREAM
            | PERM_MIDI_SYSEX
            | PERM_NOTIFICATIONS
            | PERM_WINDOW_MANAGEMENT;

        if requested_permissions == 0 {
            return PermissionDecision::Deny;
        }

        let mut kinds = Vec::with_capacity(4);
        if (requested_permissions & (PERM_CAMERA_PTZ | PERM_CAMERA_STREAM)) != 0 {
            kinds.push(PermissionKind::Camera);
        }
        if (requested_permissions & PERM_CLIPBOARD) != 0 {
            kinds.push(PermissionKind::Clipboard);
        }
        if (requested_permissions & PERM_GEOLOCATION) != 0 {
            kinds.push(PermissionKind::Geolocation);
        }
        if (requested_permissions & PERM_MIC_STREAM) != 0 {
            kinds.push(PermissionKind::Microphone);
        }
        if (requested_permissions & PERM_MIDI_SYSEX) != 0 {
            kinds.push(PermissionKind::Midi);
        }
        if (requested_permissions & PERM_NOTIFICATIONS) != 0 {
            kinds.push(PermissionKind::Notifications);
        }
        if (requested_permissions & PERM_WINDOW_MANAGEMENT) != 0 {
            kinds.push(PermissionKind::ScreenCapture);
        }
        let has_unmapped = (requested_permissions & !KNOWN_PROMPT_MASK) != 0;

        self.evaluate_permission_bundle(
            profile_id,
            is_private,
            raw_origin,
            &kinds,
            has_unmapped,
            has_user_gesture_or_foreground,
        )
    }
}
