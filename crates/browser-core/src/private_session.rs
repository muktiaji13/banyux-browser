// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EphemeralDownload {
    pub id: u64,
    pub source_profile_id: i64,
    pub url: String,
    pub filename: String,
    pub destination: String,
    pub total_bytes: i64,
    pub received_bytes: i64,
    pub state: String,
    pub sha256: Option<String>,
    pub error_message: Option<String>,
    pub started_at: i64,
    pub completed_at: Option<i64>,
}

#[derive(Debug, Default)]
struct PrivateProfileState {
    active_windows: usize,
    opted_in_extensions: HashSet<String>,
    ephemeral_downloads: Vec<EphemeralDownload>,
    ephemeral_permissions: HashMap<(String, String), String>,
}

#[derive(Clone, Default)]
pub struct PrivateSessionManager {
    sessions: Arc<Mutex<HashMap<i64, PrivateProfileState>>>,
}

impl PrivateSessionManager {
    pub fn open_window(&self, source_profile_id: i64) -> usize {
        let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        let entry = guard.entry(source_profile_id).or_default();
        entry.active_windows = entry.active_windows.saturating_add(1);
        entry.active_windows
    }

    /// Decrements the active private window counter for `source_profile_id`.
    /// Returns `true` (`should_purge_context`) ONLY when `active_windows` drops from `1` -> `0`,
    /// immediately wiping all in-RAM ephemeral downloads, permissions, and session metadata
    /// for `source_profile_id` without affecting any other profile's active private windows.
    pub fn close_window(&self, source_profile_id: i64) -> bool {
        let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        let should_purge = match guard.get_mut(&source_profile_id) {
            Some(state) if state.active_windows <= 1 => true,
            Some(state) => {
                state.active_windows -= 1;
                false
            }
            None => false,
        };
        if should_purge {
            guard.remove(&source_profile_id);
        }
        should_purge
    }

    pub fn active_window_count(&self, source_profile_id: i64) -> usize {
        let guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .get(&source_profile_id)
            .map(|s| s.active_windows)
            .unwrap_or(0)
    }

    pub fn record_ephemeral_download(&self, dl: EphemeralDownload) {
        let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        let entry = guard.entry(dl.source_profile_id).or_default();
        if let Some(existing) = entry
            .ephemeral_downloads
            .iter_mut()
            .find(|item| item.id == dl.id)
        {
            *existing = dl;
        } else {
            entry.ephemeral_downloads.push(dl);
        }
    }

    pub fn update_ephemeral_download<F>(
        &self,
        source_profile_id: i64,
        download_id: u64,
        mut updater: F,
    ) -> bool
    where
        F: FnMut(&mut EphemeralDownload),
    {
        let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        let Some(state) = guard.get_mut(&source_profile_id) else {
            return false;
        };
        let Some(item) = state
            .ephemeral_downloads
            .iter_mut()
            .find(|d| d.id == download_id)
        else {
            return false;
        };
        updater(item);
        true
    }

    pub fn get_ephemeral_download(
        &self,
        source_profile_id: i64,
        download_id: u64,
    ) -> Option<EphemeralDownload> {
        let guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .get(&source_profile_id)?
            .ephemeral_downloads
            .iter()
            .find(|d| d.id == download_id)
            .cloned()
    }

    pub fn list_ephemeral_downloads(&self, source_profile_id: i64) -> Vec<EphemeralDownload> {
        let guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .get(&source_profile_id)
            .map(|s| s.ephemeral_downloads.clone())
            .unwrap_or_default()
    }

    pub fn set_ephemeral_permission(
        &self,
        source_profile_id: i64,
        origin: &str,
        permission_type: &str,
        decision: &str,
    ) {
        let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        let entry = guard.entry(source_profile_id).or_default();
        entry.ephemeral_permissions.insert(
            (origin.to_string(), permission_type.to_string()),
            decision.to_string(),
        );
    }

    pub fn get_ephemeral_permission(
        &self,
        source_profile_id: i64,
        origin: &str,
        permission_type: &str,
    ) -> Option<String> {
        let guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .get(&source_profile_id)?
            .ephemeral_permissions
            .get(&(origin.to_string(), permission_type.to_string()))
            .cloned()
    }

    pub fn revoke_ephemeral_permission(
        &self,
        source_profile_id: i64,
        origin: &str,
        permission_type: &str,
    ) -> bool {
        let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        let Some(state) = guard.get_mut(&source_profile_id) else {
            return false;
        };
        state
            .ephemeral_permissions
            .remove(&(origin.to_string(), permission_type.to_string()))
            .is_some()
    }

    pub fn list_ephemeral_permissions(
        &self,
        source_profile_id: i64,
    ) -> Vec<(String, String, String)> {
        let guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        let Some(state) = guard.get(&source_profile_id) else {
            return Vec::new();
        };
        let mut out: Vec<(String, String, String)> = state
            .ephemeral_permissions
            .iter()
            .map(|((origin, kind), dec)| (origin.clone(), kind.clone(), dec.clone()))
            .collect();
        out.sort();
        out
    }

    pub fn set_extension_opt_in(&self, source_profile_id: i64, ext_slug: &str, allowed: bool) {
        let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        let entry = guard.entry(source_profile_id).or_default();
        if allowed {
            entry.opted_in_extensions.insert(ext_slug.to_string());
        } else {
            entry.opted_in_extensions.remove(ext_slug);
        }
    }

    pub fn opted_in_extensions(&self, source_profile_id: i64) -> Vec<String> {
        let guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        let mut list: Vec<String> = guard
            .get(&source_profile_id)
            .map(|s| s.opted_in_extensions.iter().cloned().collect())
            .unwrap_or_default();
        list.sort();
        list
    }
}
