// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use browser_common::error::BrowserError;
use browser_common::fs_safe::ensure_dir_no_symlink;
use rusqlite::{params, Connection};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MIGRATION_0001_SQL: &str = include_str!("../../../migrations/0001_initial_schema.sql");

pub struct Database {
    conn: Connection,
}

pub fn unix_timestamp_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

impl Database {
    pub fn open(path: &Path) -> Result<Self, BrowserError> {
        let parent = path.parent().ok_or_else(|| {
            BrowserError::UnsafePath(format!("Database path '{}' has no parent", path.display()))
        })?;
        ensure_dir_no_symlink(parent, 0o700)?;

        if let Ok(meta) = fs::symlink_metadata(path) {
            if meta.file_type().is_symlink() {
                return Err(BrowserError::UnsafePath(format!(
                    "Database path '{}' is a symbolic link",
                    path.display()
                )));
            }
            if !meta.is_file() {
                return Err(BrowserError::UnsafePath(format!(
                    "Database path '{}' is not a regular file",
                    path.display()
                )));
            }
        }

        let conn = Connection::open(path)
            .map_err(|e| BrowserError::Storage(format!("Failed opening SQLite DB: {e}")))?;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));

        let mut db = Self { conn };
        db.configure_pragmas_and_migrate()?;
        Ok(db)
    }

    pub fn open_in_memory() -> Result<Self, BrowserError> {
        let conn = Connection::open_in_memory()
            .map_err(|e| BrowserError::Storage(format!("Failed opening in-memory SQLite: {e}")))?;
        let mut db = Self { conn };
        db.configure_pragmas_and_migrate()?;
        Ok(db)
    }

    fn configure_pragmas_and_migrate(&mut self) -> Result<(), BrowserError> {
        self.conn
            .busy_timeout(Duration::from_millis(5_000))
            .map_err(|e| {
                BrowserError::Storage(format!("Failed setting SQLite busy_timeout: {e}"))
            })?;

        self.conn
            .execute_batch(
                "PRAGMA journal_mode = WAL;\n\
                 PRAGMA synchronous = NORMAL;\n\
                 PRAGMA foreign_keys = ON;\n\
                 CREATE TABLE IF NOT EXISTS schema_migrations (\n\
                     version INTEGER PRIMARY KEY,\n\
                     applied_at INTEGER NOT NULL\n\
                 );",
            )
            .map_err(|e| {
                BrowserError::Storage(format!("Failed configuring SQLite pragmas: {e}"))
            })?;

        self.apply_migration(1, MIGRATION_0001_SQL)?;
        Ok(())
    }

    fn apply_migration(&mut self, version: i64, sql: &str) -> Result<(), BrowserError> {
        let already_applied: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM schema_migrations WHERE version = ?1",
                params![version],
                |row| row.get(0),
            )
            .map_err(|e| {
                BrowserError::Storage(format!("Failed querying schema_migrations: {e}"))
            })?;

        if already_applied > 0 {
            return Ok(());
        }

        let tx = self
            .conn
            .transaction()
            .map_err(|e| BrowserError::Storage(format!("Failed starting migration tx: {e}")))?;
        tx.execute_batch(sql).map_err(|e| {
            BrowserError::Storage(format!("Failed applying migration {version}: {e}"))
        })?;
        tx.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
            params![version, unix_timestamp_secs()],
        )
        .map_err(|e| BrowserError::Storage(format!("Failed recording migration {version}: {e}")))?;
        tx.commit().map_err(|e| {
            BrowserError::Storage(format!("Failed committing migration {version}: {e}"))
        })?;
        Ok(())
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    pub fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }

    pub fn journal_mode(&self) -> Result<String, BrowserError> {
        self.conn
            .query_row("PRAGMA journal_mode;", [], |row| row.get::<_, String>(0))
            .map_err(|e| BrowserError::Storage(format!("Failed reading journal_mode: {e}")))
    }

    pub fn applied_migration_versions(&self) -> Result<Vec<i64>, BrowserError> {
        let mut stmt = self
            .conn
            .prepare("SELECT version FROM schema_migrations ORDER BY version ASC")
            .map_err(|e| BrowserError::Storage(format!("Failed preparing migration list: {e}")))?;
        let rows = stmt
            .query_map([], |row| row.get::<_, i64>(0))
            .map_err(|e| BrowserError::Storage(format!("Failed querying migration list: {e}")))?;
        let mut out = Vec::new();
        for item in rows {
            out.push(item.map_err(|e| {
                BrowserError::Storage(format!("Failed reading migration row: {e}"))
            })?);
        }
        Ok(out)
    }
}
