// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use crate::private_session::PrivateSessionManager;
use browser_common::error::BrowserError;
use browser_storage::db::unix_timestamp_secs;
use browser_storage::StorageWorker;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabDescriptor {
    pub tab_id: u64,
    pub url: String,
    pub title: String,
    pub is_pinned: bool,
    pub is_muted: bool,
    pub is_loading: bool,
    pub is_crashed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowSession {
    pub window_id: u64,
    pub profile_id: i64,
    pub is_private: bool,
    pub active_tab_id: Option<u64>,
    pub tabs: Vec<TabDescriptor>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClosedTabRecord {
    pub id: i64,
    pub profile_id: i64,
    pub url: String,
    pub title: String,
    pub closed_at: i64,
}

#[derive(Default)]
struct TabSessionMemory {
    next_window_id: u64,
    next_tab_id: u64,
    windows: HashMap<u64, WindowSession>,
    window_order: Vec<u64>,
    last_active_normal_window: Option<u64>,
}

#[derive(Clone)]
pub struct TabSessionService {
    storage: StorageWorker,
    private_sessions: PrivateSessionManager,
    state: Arc<Mutex<TabSessionMemory>>,
}

impl TabSessionService {
    pub fn new(storage: StorageWorker, private_sessions: PrivateSessionManager) -> Self {
        Self {
            storage,
            private_sessions,
            state: Arc::new(Mutex::new(TabSessionMemory::default())),
        }
    }

    pub fn open_window(
        &self,
        profile_id: i64,
        is_private: bool,
        initial_url: &str,
    ) -> WindowSession {
        if is_private {
            self.private_sessions.open_window(profile_id);
        }

        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.next_window_id = guard.next_window_id.saturating_add(1);
        guard.next_tab_id = guard.next_tab_id.saturating_add(1);
        let window_id = guard.next_window_id;
        let tab_id = guard.next_tab_id;

        let initial_tab = TabDescriptor {
            tab_id,
            url: initial_url.to_string(),
            title: initial_url.to_string(),
            is_pinned: false,
            is_muted: false,
            is_loading: false,
            is_crashed: false,
        };

        let win = WindowSession {
            window_id,
            profile_id,
            is_private,
            active_tab_id: Some(tab_id),
            tabs: vec![initial_tab],
        };

        guard.windows.insert(window_id, win.clone());
        guard.window_order.push(window_id);
        if !is_private {
            guard.last_active_normal_window = Some(window_id);
        }
        win
    }

    pub fn focus_window(&self, window_id: u64) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(win) = guard.windows.get(&window_id) {
            if !win.is_private {
                guard.last_active_normal_window = Some(window_id);
            }
        }
    }

    pub fn resolve_external_url_target_window(&self, preferred_profile_id: i64) -> Option<u64> {
        let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(last_id) = guard.last_active_normal_window {
            if let Some(win) = guard.windows.get(&last_id) {
                if !win.is_private {
                    return Some(last_id);
                }
            }
        }
        for &wid in guard.window_order.iter().rev() {
            if let Some(win) = guard.windows.get(&wid) {
                if !win.is_private && win.profile_id == preferred_profile_id {
                    return Some(wid);
                }
            }
        }
        for &wid in guard.window_order.iter().rev() {
            if let Some(win) = guard.windows.get(&wid) {
                if !win.is_private {
                    return Some(wid);
                }
            }
        }
        None
    }

    pub fn open_tab(
        &self,
        window_id: u64,
        url: &str,
        title: &str,
    ) -> Result<TabDescriptor, BrowserError> {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.next_tab_id = guard.next_tab_id.saturating_add(1);
        let tab_id = guard.next_tab_id;
        let win = guard
            .windows
            .get_mut(&window_id)
            .ok_or_else(|| BrowserError::Engine(format!("Unknown window_id {window_id}")))?;

        let tab = TabDescriptor {
            tab_id,
            url: url.to_string(),
            title: if title.trim().is_empty() {
                url.to_string()
            } else {
                title.to_string()
            },
            is_pinned: false,
            is_muted: false,
            is_loading: false,
            is_crashed: false,
        };
        win.tabs.push(tab.clone());
        win.active_tab_id = Some(tab_id);
        Ok(tab)
    }

    pub fn set_tab_pinned(&self, window_id: u64, tab_id: u64, pinned: bool) -> bool {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let Some(win) = guard.windows.get_mut(&window_id) else {
            return false;
        };
        let Some(tab) = win.tabs.iter_mut().find(|t| t.tab_id == tab_id) else {
            return false;
        };
        tab.is_pinned = pinned;
        true
    }

    pub fn set_tab_muted(&self, window_id: u64, tab_id: u64, muted: bool) -> bool {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let Some(win) = guard.windows.get_mut(&window_id) else {
            return false;
        };
        let Some(tab) = win.tabs.iter_mut().find(|t| t.tab_id == tab_id) else {
            return false;
        };
        tab.is_muted = muted;
        true
    }

    pub fn mark_tab_crashed(&self, window_id: u64, tab_id: u64, crashed: bool) -> bool {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let Some(win) = guard.windows.get_mut(&window_id) else {
            return false;
        };
        let Some(tab) = win.tabs.iter_mut().find(|t| t.tab_id == tab_id) else {
            return false;
        };
        tab.is_crashed = crashed;
        if crashed {
            tab.is_loading = false;
        }
        true
    }

    pub fn update_tab_navigation(
        &self,
        window_id: u64,
        tab_id: u64,
        url: &str,
        title: &str,
        is_loading: bool,
    ) -> bool {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let Some(win) = guard.windows.get_mut(&window_id) else {
            return false;
        };
        let Some(tab) = win.tabs.iter_mut().find(|t| t.tab_id == tab_id) else {
            return false;
        };
        tab.url = url.to_string();
        if !title.trim().is_empty() {
            tab.title = title.to_string();
        }
        tab.is_loading = is_loading;
        if !is_loading {
            tab.is_crashed = false;
        }
        true
    }

    pub fn close_tab(
        &self,
        window_id: u64,
        tab_id: u64,
    ) -> Result<Option<TabDescriptor>, BrowserError> {
        let (removed, profile_id, is_private) = {
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            let Some(win) = guard.windows.get_mut(&window_id) else {
                return Ok(None);
            };
            let Some(pos) = win.tabs.iter().position(|t| t.tab_id == tab_id) else {
                return Ok(None);
            };
            let removed = win.tabs.remove(pos);
            if win.active_tab_id == Some(tab_id) {
                win.active_tab_id = win.tabs.last().map(|t| t.tab_id);
            }
            (removed, win.profile_id, win.is_private)
        };

        let should_persist = !is_private
            && !removed.url.is_empty()
            && removed.url != "about:blank"
            && removed.url != "banyux://newtab";

        if should_persist {
            let url_owned = removed.url.clone();
            let title_owned = removed.title.clone();
            self.storage.call(move |db| {
                db.conn()
                    .execute(
                        "INSERT INTO closed_tabs (profile_id, url, title, closed_at)
                         VALUES (?1, ?2, ?3, ?4)",
                        params![profile_id, url_owned, title_owned, unix_timestamp_secs()],
                    )
                    .map_err(|e| {
                        BrowserError::Storage(format!("Failed recording closed tab: {e}"))
                    })?;
                Ok(())
            })?;
        }

        Ok(Some(removed))
    }

    pub fn reopen_last_closed_tab(
        &self,
        window_id: u64,
    ) -> Result<Option<TabDescriptor>, BrowserError> {
        let (profile_id, is_private) = {
            let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            let win = guard
                .windows
                .get(&window_id)
                .ok_or_else(|| BrowserError::Engine(format!("Unknown window_id {window_id}")))?;
            (win.profile_id, win.is_private)
        };

        if is_private {
            return Ok(None);
        }

        let popped: Option<(String, String)> = self.storage.call(move |db| {
            let row: Option<(i64, String, String)> = db
                .conn()
                .query_row(
                    "SELECT id, url, title FROM closed_tabs
                     WHERE profile_id = ?1
                     ORDER BY closed_at DESC, id DESC LIMIT 1",
                    params![profile_id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()
                .map_err(|e| BrowserError::Storage(format!("Failed querying closed_tabs: {e}")))?;

            if let Some((row_id, url, title)) = row {
                db.conn()
                    .execute("DELETE FROM closed_tabs WHERE id = ?1", params![row_id])
                    .map_err(|e| {
                        BrowserError::Storage(format!("Failed popping closed_tabs row: {e}"))
                    })?;
                Ok(Some((url, title)))
            } else {
                Ok(None)
            }
        })?;

        if let Some((url, title)) = popped {
            let tab = self.open_tab(window_id, &url, &title)?;
            Ok(Some(tab))
        } else {
            Ok(None)
        }
    }

    pub fn list_closed_tabs(
        &self,
        profile_id: i64,
        limit: usize,
    ) -> Result<Vec<ClosedTabRecord>, BrowserError> {
        let capped = limit.clamp(1, 200) as i64;
        self.storage.call(move |db| {
            let mut stmt = db
                .conn()
                .prepare(
                    "SELECT id, profile_id, url, title, closed_at
                     FROM closed_tabs
                     WHERE profile_id = ?1
                     ORDER BY closed_at DESC, id DESC
                     LIMIT ?2",
                )
                .map_err(|e| {
                    BrowserError::Storage(format!("Failed preparing closed_tabs query: {e}"))
                })?;
            let rows = stmt
                .query_map(params![profile_id, capped], |r| {
                    Ok(ClosedTabRecord {
                        id: r.get(0)?,
                        profile_id: r.get(1)?,
                        url: r.get(2)?,
                        title: r.get(3)?,
                        closed_at: r.get(4)?,
                    })
                })
                .map_err(|e| BrowserError::Storage(format!("Failed querying closed_tabs: {e}")))?;
            let mut out = Vec::new();
            for item in rows {
                out.push(
                    item.map_err(|e| {
                        BrowserError::Storage(format!("Invalid closed_tab row: {e}"))
                    })?,
                );
            }
            Ok(out)
        })
    }

    pub fn close_window(&self, window_id: u64) -> Option<(i64, bool, bool)> {
        let removed = {
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            let removed = guard.windows.remove(&window_id)?;
            guard.window_order.retain(|&id| id != window_id);
            if guard.last_active_normal_window == Some(window_id) {
                guard.last_active_normal_window =
                    guard.window_order.iter().rev().copied().find(|wid| {
                        guard
                            .windows
                            .get(wid)
                            .map(|w| !w.is_private)
                            .unwrap_or(false)
                    });
            }
            removed
        };

        let should_purge = if removed.is_private {
            self.private_sessions.close_window(removed.profile_id)
        } else {
            false
        };
        Some((removed.profile_id, removed.is_private, should_purge))
    }

    pub fn list_windows(&self) -> Vec<WindowSession> {
        let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .window_order
            .iter()
            .filter_map(|id| guard.windows.get(id).cloned())
            .collect()
    }
}
