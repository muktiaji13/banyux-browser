// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use browser_common::error::BrowserError;
use browser_common::fs_safe::{ensure_dir_no_symlink, validate_no_symlink_dir};
use browser_common::paths::{validate_profile_slug, BrowserPaths};
use browser_storage::db::unix_timestamp_secs;
use browser_storage::StorageWorker;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileRecord {
    pub id: i64,
    pub slug: String,
    pub name: String,
    pub directory: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone)]
pub struct ProfileService {
    storage: StorageWorker,
    paths: BrowserPaths,
}

impl ProfileService {
    pub fn new(storage: StorageWorker, paths: BrowserPaths) -> Self {
        Self { storage, paths }
    }

    pub fn paths(&self) -> &BrowserPaths {
        &self.paths
    }

    pub fn ensure_default_profile(&self) -> Result<ProfileRecord, BrowserError> {
        let dir = self.paths.profile_cache_dir("default")?;
        ensure_dir_no_symlink(&self.paths.profiles_root_dir, 0o700)?;
        ensure_dir_no_symlink(&dir, 0o700)?;
        let dir_str = dir.to_string_lossy().into_owned();

        self.storage.call(move |db| {
            let now = unix_timestamp_secs();
            db.conn()
                .execute(
                    "INSERT INTO profiles (slug, name, directory, created_at, updated_at)
                     VALUES ('default', 'Default Profile', ?1, ?2, ?2)
                     ON CONFLICT(slug) DO UPDATE SET directory = excluded.directory",
                    params![dir_str, now],
                )
                .map_err(|e| {
                    BrowserError::Storage(format!("Failed seeding default profile: {e}"))
                })?;

            db.conn()
                .query_row(
                    "SELECT id, slug, name, directory, created_at, updated_at
                     FROM profiles WHERE slug = 'default'",
                    [],
                    map_profile_row,
                )
                .map_err(|e| BrowserError::Storage(format!("Failed reading default profile: {e}")))
        })
    }

    pub fn create_profile(
        &self,
        slug: &str,
        display_name: &str,
    ) -> Result<ProfileRecord, BrowserError> {
        validate_profile_slug(slug)?;
        let clean_name = display_name.trim();
        if clean_name.is_empty() || clean_name.len() > 64 {
            return Err(BrowserError::Storage(
                "Profile display name must be 1..=64 bytes".to_string(),
            ));
        }

        let dir = self.paths.profile_cache_dir(slug)?;
        ensure_dir_no_symlink(&self.paths.profiles_root_dir, 0o700)?;
        ensure_dir_no_symlink(&dir, 0o700)?;

        let slug_owned = slug.to_string();
        let name_owned = clean_name.to_string();
        let dir_str = dir.to_string_lossy().into_owned();

        self.storage.call(move |db| {
            let now = unix_timestamp_secs();
            db.conn()
                .execute(
                    "INSERT INTO profiles (slug, name, directory, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?4)",
                    params![slug_owned, name_owned, dir_str, now],
                )
                .map_err(|e| {
                    BrowserError::Storage(format!("Failed creating profile '{slug_owned}': {e}"))
                })?;

            let id = db.conn().last_insert_rowid();
            Ok(ProfileRecord {
                id,
                slug: slug_owned,
                name: name_owned,
                directory: dir_str,
                created_at: now,
                updated_at: now,
            })
        })
    }

    pub fn list_profiles(&self) -> Result<Vec<ProfileRecord>, BrowserError> {
        self.storage.call(|db| {
            let mut stmt = db
                .conn()
                .prepare(
                    "SELECT id, slug, name, directory, created_at, updated_at
                     FROM profiles ORDER BY id ASC",
                )
                .map_err(|e| {
                    BrowserError::Storage(format!("Failed preparing profile list: {e}"))
                })?;
            let rows = stmt
                .query_map([], map_profile_row)
                .map_err(|e| BrowserError::Storage(format!("Failed querying profiles: {e}")))?;
            let mut out = Vec::new();
            for item in rows {
                out.push(
                    item.map_err(|e| BrowserError::Storage(format!("Invalid profile row: {e}")))?,
                );
            }
            Ok(out)
        })
    }

    pub fn get_by_slug(&self, slug: &str) -> Result<Option<ProfileRecord>, BrowserError> {
        validate_profile_slug(slug)?;
        let slug_owned = slug.to_string();
        self.storage.call(move |db| {
            db.conn()
                .query_row(
                    "SELECT id, slug, name, directory, created_at, updated_at
                     FROM profiles WHERE slug = ?1",
                    params![slug_owned],
                    map_profile_row,
                )
                .optional()
                .map_err(|e| BrowserError::Storage(format!("Failed querying profile by slug: {e}")))
        })
    }

    pub fn get_by_id(&self, profile_id: i64) -> Result<Option<ProfileRecord>, BrowserError> {
        self.storage.call(move |db| {
            db.conn()
                .query_row(
                    "SELECT id, slug, name, directory, created_at, updated_at
                     FROM profiles WHERE id = ?1",
                    params![profile_id],
                    map_profile_row,
                )
                .optional()
                .map_err(|e| BrowserError::Storage(format!("Failed querying profile by id: {e}")))
        })
    }

    pub fn delete_profile(&self, slug: &str) -> Result<(), BrowserError> {
        validate_profile_slug(slug)?;
        if slug == "default" {
            return Err(BrowserError::Storage(
                "Refusing to delete the primary 'default' profile".to_string(),
            ));
        }

        let dir = self.paths.profile_cache_dir(slug)?;
        let slug_owned = slug.to_string();
        self.storage.call(move |db| {
            let deleted = db
                .conn()
                .execute("DELETE FROM profiles WHERE slug = ?1", params![slug_owned])
                .map_err(|e| BrowserError::Storage(format!("Failed deleting profile row: {e}")))?;
            if deleted == 0 {
                return Err(BrowserError::Storage(format!(
                    "Profile '{slug_owned}' does not exist"
                )));
            }
            Ok(())
        })?;

        if PathBuf::from(&dir).exists() {
            validate_no_symlink_dir(&dir)?;
            let _ = fs::remove_dir_all(&dir);
        }
        Ok(())
    }
}

fn map_profile_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ProfileRecord> {
    Ok(ProfileRecord {
        id: row.get(0)?,
        slug: row.get(1)?,
        name: row.get(2)?,
        directory: row.get(3)?,
        created_at: row.get(4)?,
        updated_at: row.get(5)?,
    })
}
