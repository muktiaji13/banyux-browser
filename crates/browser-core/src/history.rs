// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use browser_common::error::BrowserError;
use browser_storage::db::unix_timestamp_secs;
use browser_storage::StorageWorker;
use rusqlite::params;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub id: i64,
    pub profile_id: i64,
    pub url: String,
    pub title: String,
    pub visit_count: i64,
    pub last_visited_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HistoryDateRange {
    pub from_ts: Option<i64>,
    pub to_ts: Option<i64>,
}

#[derive(Clone)]
pub struct HistoryService {
    storage: StorageWorker,
}

fn should_record_url(url: &str, is_private: bool) -> bool {
    if is_private {
        return false;
    }
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.len() > 4096 {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://")
}

fn map_history_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<HistoryEntry> {
    Ok(HistoryEntry {
        id: row.get(0)?,
        profile_id: row.get(1)?,
        url: row.get(2)?,
        title: row.get(3)?,
        visit_count: row.get(4)?,
        last_visited_at: row.get(5)?,
    })
}

impl HistoryService {
    pub fn new(storage: StorageWorker) -> Self {
        Self { storage }
    }

    pub fn record_visit(
        &self,
        profile_id: i64,
        is_private: bool,
        url: &str,
        title: &str,
    ) -> Result<bool, BrowserError> {
        if !should_record_url(url, is_private) {
            return Ok(false);
        }
        let url_owned = url.trim().to_string();
        let clean_title = if title.trim().is_empty() {
            url_owned.clone()
        } else {
            title.trim().chars().take(256).collect()
        };

        self.storage.call(move |db| {
            upsert_history_row(db.conn(), profile_id, &url_owned, &clean_title)?;
            Ok(true)
        })
    }

    pub fn record_visit_async(
        &self,
        profile_id: i64,
        is_private: bool,
        url: String,
        title: String,
    ) -> Result<(), BrowserError> {
        if !should_record_url(&url, is_private) {
            return Ok(());
        }
        let url_owned = url.trim().to_string();
        let clean_title = if title.trim().is_empty() {
            url_owned.clone()
        } else {
            title.trim().chars().take(256).collect()
        };
        self.storage.execute_async(move |db| {
            upsert_history_row(db.conn(), profile_id, &url_owned, &clean_title)
        })
    }

    pub fn list_recent(
        &self,
        profile_id: i64,
        limit: usize,
    ) -> Result<Vec<HistoryEntry>, BrowserError> {
        let capped = limit.clamp(1, 500) as i64;
        self.storage.call(move |db| {
            let mut stmt = db
                .conn()
                .prepare(
                    "SELECT id, profile_id, url, title, visit_count, last_visited_at
                     FROM history
                     WHERE profile_id = ?1
                     ORDER BY last_visited_at DESC, id DESC
                     LIMIT ?2",
                )
                .map_err(|e| {
                    BrowserError::Storage(format!("Failed preparing history list: {e}"))
                })?;
            let rows = stmt
                .query_map(params![profile_id, capped], map_history_row)
                .map_err(|e| BrowserError::Storage(format!("Failed querying history: {e}")))?;
            let mut out = Vec::new();
            for item in rows {
                out.push(
                    item.map_err(|e| BrowserError::Storage(format!("Invalid history row: {e}")))?,
                );
            }
            Ok(out)
        })
    }

    pub fn search(
        &self,
        profile_id: i64,
        query: &str,
        range: HistoryDateRange,
        limit: usize,
    ) -> Result<Vec<HistoryEntry>, BrowserError> {
        let pattern = format!("%{}%", query.trim().to_ascii_lowercase());
        let from_ts = range.from_ts.unwrap_or(i64::MIN);
        let to_ts = range.to_ts.unwrap_or(i64::MAX);
        let capped = limit.clamp(1, 500) as i64;

        self.storage.call(move |db| {
            let mut stmt = db
                .conn()
                .prepare(
                    "SELECT id, profile_id, url, title, visit_count, last_visited_at
                     FROM history
                     WHERE profile_id = ?1
                       AND last_visited_at >= ?2
                       AND last_visited_at <= ?3
                       AND (LOWER(url) LIKE ?4 OR LOWER(title) LIKE ?4)
                     ORDER BY last_visited_at DESC, id DESC
                     LIMIT ?5",
                )
                .map_err(|e| {
                    BrowserError::Storage(format!("Failed preparing history search: {e}"))
                })?;
            let rows = stmt
                .query_map(
                    params![profile_id, from_ts, to_ts, pattern, capped],
                    map_history_row,
                )
                .map_err(|e| BrowserError::Storage(format!("Failed searching history: {e}")))?;
            let mut out = Vec::new();
            for item in rows {
                out.push(
                    item.map_err(|e| BrowserError::Storage(format!("Invalid history row: {e}")))?,
                );
            }
            Ok(out)
        })
    }

    pub fn delete_entry(&self, profile_id: i64, entry_id: i64) -> Result<bool, BrowserError> {
        self.storage.call(move |db| {
            let deleted = db
                .conn()
                .execute(
                    "DELETE FROM history WHERE id = ?1 AND profile_id = ?2",
                    params![entry_id, profile_id],
                )
                .map_err(|e| BrowserError::Storage(format!("Failed deleting history row: {e}")))?;
            Ok(deleted > 0)
        })
    }

    pub fn clear_range(
        &self,
        profile_id: i64,
        range: HistoryDateRange,
    ) -> Result<usize, BrowserError> {
        let from_ts = range.from_ts.unwrap_or(i64::MIN);
        let to_ts = range.to_ts.unwrap_or(i64::MAX);
        self.storage.call(move |db| {
            db.conn()
                .execute(
                    "DELETE FROM history
                     WHERE profile_id = ?1 AND last_visited_at >= ?2 AND last_visited_at <= ?3",
                    params![profile_id, from_ts, to_ts],
                )
                .map_err(|e| BrowserError::Storage(format!("Failed clearing history range: {e}")))
        })
    }

    pub fn update_title_async(
        &self,
        profile_id: i64,
        is_private: bool,
        url: String,
        title: String,
    ) -> Result<(), BrowserError> {
        if !should_record_url(&url, is_private) || title.trim().is_empty() {
            return Ok(());
        }
        let url_owned = url.trim().to_string();
        let clean_title: String = title.trim().chars().take(256).collect();
        if clean_title == url_owned {
            return Ok(());
        }
        self.storage.execute_async(move |db| {
            db.conn()
                .execute(
                    "UPDATE history SET title = ?1 WHERE profile_id = ?2 AND url = ?3",
                    params![clean_title, profile_id, url_owned],
                )
                .map_err(|e| {
                    BrowserError::Storage(format!("Failed updating history title: {e}"))
                })?;
            Ok(())
        })
    }

    pub fn clear_all(&self, profile_id: i64) -> Result<usize, BrowserError> {
        self.storage.call(move |db| {
            db.conn()
                .execute(
                    "DELETE FROM history WHERE profile_id = ?1",
                    params![profile_id],
                )
                .map_err(|e| BrowserError::Storage(format!("Failed clearing all history: {e}")))
        })
    }
}

fn upsert_history_row(
    conn: &rusqlite::Connection,
    profile_id: i64,
    url: &str,
    title: &str,
) -> Result<(), BrowserError> {
    let now = unix_timestamp_secs();
    conn.execute(
        "INSERT INTO history (profile_id, url, title, visit_count, last_visited_at)
         VALUES (?1, ?2, ?3, 1, ?4)
         ON CONFLICT(profile_id, url) DO UPDATE SET
             title = CASE
                 WHEN excluded.title = excluded.url AND history.title != history.url
                 THEN history.title
                 ELSE excluded.title
             END,
             visit_count = history.visit_count + 1,
             last_visited_at = excluded.last_visited_at",
        params![profile_id, url, title, now],
    )
    .map_err(|e| BrowserError::Storage(format!("Failed upserting history visit: {e}")))?;
    Ok(())
}
