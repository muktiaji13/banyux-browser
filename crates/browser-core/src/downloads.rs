// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use crate::private_session::{EphemeralDownload, PrivateSessionManager};
use browser_common::download_safety::{
    classify_file_open_risk, resolve_unique_download_path, FileOpenRisk,
};
use browser_common::error::BrowserError;
use browser_common::fs_safe::{ensure_dir_no_symlink, validate_no_symlink_dir};
use browser_storage::db::unix_timestamp_secs;
use browser_storage::StorageWorker;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DownloadState {
    InProgress,
    Paused,
    Completed,
    Cancelled,
    Failed,
}

impl DownloadState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InProgress => "in_progress",
            Self::Paused => "paused",
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
            Self::Failed => "failed",
        }
    }

    pub fn parse_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "paused" => Self::Paused,
            "completed" => Self::Completed,
            "cancelled" | "canceled" => Self::Cancelled,
            "failed" => Self::Failed,
            _ => Self::InProgress,
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Cancelled | Self::Failed)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DownloadControlAction {
    Pause,
    Resume,
    Cancel,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DownloadRecord {
    pub id: i64,
    pub profile_id: i64,
    pub is_private: bool,
    pub url: String,
    pub filename: String,
    pub destination: String,
    pub total_bytes: i64,
    pub received_bytes: i64,
    pub speed_bytes_per_sec: i64,
    pub state: DownloadState,
    pub sha256: Option<String>,
    pub error_message: Option<String>,
    pub started_at: i64,
    pub completed_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum OpenDownloadResult {
    ReadyToLaunchXdgOpen {
        target_path: PathBuf,
    },
    RequiresExecutableConfirmation {
        risk: FileOpenRisk,
        filename: String,
    },
}

type DownloadControlHook =
    Arc<dyn Fn(i64, bool, DownloadControlAction) -> bool + Send + Sync + 'static>;

#[derive(Clone)]
pub struct DownloadService {
    storage: StorageWorker,
    private_sessions: PrivateSessionManager,
    ephemeral_seq: Arc<AtomicU64>,
    live_speeds: Arc<Mutex<HashMap<(bool, i64), i64>>>,
    control_hook: Arc<Mutex<Option<DownloadControlHook>>>,
}

fn from_ephemeral(e: EphemeralDownload, speed: i64) -> DownloadRecord {
    DownloadRecord {
        id: e.id as i64,
        profile_id: e.source_profile_id,
        is_private: true,
        url: e.url,
        filename: e.filename,
        destination: e.destination,
        total_bytes: e.total_bytes,
        received_bytes: e.received_bytes,
        speed_bytes_per_sec: speed,
        state: DownloadState::parse_lossy(&e.state),
        sha256: e.sha256,
        error_message: e.error_message,
        started_at: e.started_at,
        completed_at: e.completed_at,
    }
}

fn map_download_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<DownloadRecord> {
    let state_raw: String = row.get(7)?;
    Ok(DownloadRecord {
        id: row.get(0)?,
        profile_id: row.get(1)?,
        is_private: false,
        url: row.get(2)?,
        filename: row.get(3)?,
        destination: row.get(4)?,
        total_bytes: row.get(5)?,
        received_bytes: row.get(6)?,
        speed_bytes_per_sec: 0,
        state: DownloadState::parse_lossy(&state_raw),
        sha256: row.get(8)?,
        error_message: row.get(9)?,
        started_at: row.get(10)?,
        completed_at: row.get(11)?,
    })
}

fn encode_hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(char::from_digit((b >> 4) as u32, 16).unwrap_or('0'));
        out.push(char::from_digit((b & 0x0f) as u32, 16).unwrap_or('0'));
    }
    out
}

fn calculate_file_sha256_no_follow(path: &Path) -> Result<String, BrowserError> {
    let meta = fs::symlink_metadata(path).map_err(|e| {
        BrowserError::UnsafePath(format!(
            "Cannot inspect downloaded file '{}': {e}",
            path.display()
        ))
    })?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(BrowserError::UnsafePath(format!(
            "Refusing to checksum non-regular file '{}'",
            path.display()
        )));
    }

    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
        .map_err(|e| {
            BrowserError::UnsafePath(format!(
                "O_NOFOLLOW open failed on '{}': {e}",
                path.display()
            ))
        })?;

    let mut hasher = Sha256::new();
    let mut chunk = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        hasher.update(&chunk[..n]);
    }
    let digest = hasher.finalize();
    Ok(encode_hex_lower(&digest))
}

pub fn spawn_xdg_open_safe(target: &Path) -> Result<(), BrowserError> {
    if !target.is_absolute() {
        return Err(BrowserError::UnsafePath(
            "xdg-open target must be an absolute path".to_string(),
        ));
    }
    if let Some(name) = target.file_name().and_then(|n| n.to_str()) {
        if name.starts_with('-') {
            return Err(BrowserError::UnsafePath(
                "Refusing to launch xdg-open on option-prefixed basename".to_string(),
            ));
        }
    }
    Command::new("xdg-open")
        .arg(target)
        .spawn()
        .map_err(|e| BrowserError::Io(format!("Failed spawning xdg-open: {e}")))?;
    Ok(())
}

impl DownloadService {
    pub fn new(storage: StorageWorker, private_sessions: PrivateSessionManager) -> Self {
        Self {
            storage,
            private_sessions,
            ephemeral_seq: Arc::new(AtomicU64::new(1_000_000)),
            live_speeds: Arc::new(Mutex::new(HashMap::new())),
            control_hook: Arc::new(Mutex::new(None)),
        }
    }

    pub fn set_control_hook(&self, hook: DownloadControlHook) {
        let mut guard = self.control_hook.lock().unwrap_or_else(|e| e.into_inner());
        *guard = Some(hook);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn start_download(
        &self,
        profile_id: i64,
        is_private: bool,
        source_url: &str,
        suggested_filename: &str,
        downloads_dir: &Path,
        total_bytes: i64,
    ) -> Result<DownloadRecord, BrowserError> {
        if fs::symlink_metadata(downloads_dir).is_err() {
            ensure_dir_no_symlink(downloads_dir, 0o700)?;
        }
        let dest_path = resolve_unique_download_path(downloads_dir, suggested_filename)?;
        let final_filename = dest_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("download")
            .to_string();
        let dest_str = dest_path.to_string_lossy().into_owned();
        let url_owned = source_url.trim().to_string();
        let safe_total = total_bytes.max(0);
        let now = unix_timestamp_secs();

        if is_private {
            let id = self.ephemeral_seq.fetch_add(1, Ordering::Relaxed);
            let eph = EphemeralDownload {
                id,
                source_profile_id: profile_id,
                url: url_owned,
                filename: final_filename,
                destination: dest_str,
                total_bytes: safe_total,
                received_bytes: 0,
                state: DownloadState::InProgress.as_str().to_string(),
                sha256: None,
                error_message: None,
                started_at: now,
                completed_at: None,
            };
            self.private_sessions.record_ephemeral_download(eph.clone());
            return Ok(from_ephemeral(eph, 0));
        }

        let filename_clone = final_filename.clone();
        let dest_clone = dest_str.clone();
        let url_clone = url_owned.clone();

        let id = self.storage.call(move |db| {
            db.conn()
                .execute(
                    "INSERT INTO downloads
                     (profile_id, url, filename, destination, total_bytes, received_bytes, state, sha256, error_message, started_at, completed_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, 0, 'in_progress', NULL, NULL, ?6, NULL)",
                    params![
                        profile_id,
                        url_clone,
                        filename_clone,
                        dest_clone,
                        safe_total,
                        now
                    ],
                )
                .map_err(|e| BrowserError::Storage(format!("Failed inserting download: {e}")))?;
            Ok(db.conn().last_insert_rowid())
        })?;

        Ok(DownloadRecord {
            id,
            profile_id,
            is_private: false,
            url: url_owned,
            filename: final_filename,
            destination: dest_str,
            total_bytes: safe_total,
            received_bytes: 0,
            speed_bytes_per_sec: 0,
            state: DownloadState::InProgress,
            sha256: None,
            error_message: None,
            started_at: now,
            completed_at: None,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_progress(
        &self,
        profile_id: i64,
        is_private: bool,
        download_id: i64,
        received_bytes: i64,
        total_bytes: i64,
        speed_bytes_per_sec: i64,
        state: DownloadState,
        error_message: Option<&str>,
    ) -> Result<Option<DownloadRecord>, BrowserError> {
        let safe_recv = received_bytes.max(0);
        let safe_total = total_bytes.max(safe_recv);
        let safe_speed = if state == DownloadState::InProgress {
            speed_bytes_per_sec.max(0)
        } else {
            0
        };

        {
            let mut sp = self.live_speeds.lock().unwrap_or_else(|e| e.into_inner());
            if state.is_terminal() {
                sp.remove(&(is_private, download_id));
            } else {
                sp.insert((is_private, download_id), safe_speed);
            }
        }

        let now = unix_timestamp_secs();
        let err_owned = error_message.map(ToString::to_string);

        if is_private {
            let Ok(eph_id) = u64::try_from(download_id) else {
                return Ok(None);
            };
            let updated =
                self.private_sessions
                    .update_ephemeral_download(profile_id, eph_id, |item| {
                        item.received_bytes = safe_recv;
                        item.total_bytes = safe_total;
                        item.state = state.as_str().to_string();
                        if err_owned.is_some() {
                            item.error_message.clone_from(&err_owned);
                        }
                        if state.is_terminal() && item.completed_at.is_none() {
                            item.completed_at = Some(now);
                        }
                    });
            if !updated {
                return Ok(None);
            }
            return Ok(self
                .private_sessions
                .get_ephemeral_download(profile_id, eph_id)
                .map(|e| from_ephemeral(e, safe_speed)));
        }

        let state_str = state.as_str().to_string();
        let completed_ts = if state.is_terminal() { Some(now) } else { None };
        let mut rec_opt = self.storage.call(move |db| {
            db.conn()
                .execute(
                    "UPDATE downloads
                     SET received_bytes = ?1,
                         total_bytes = ?2,
                         state = ?3,
                         error_message = COALESCE(?4, error_message),
                         completed_at = COALESCE(completed_at, ?5)
                     WHERE id = ?6 AND profile_id = ?7",
                    params![
                        safe_recv,
                        safe_total,
                        state_str,
                        err_owned,
                        completed_ts,
                        download_id,
                        profile_id
                    ],
                )
                .map_err(|e| BrowserError::Storage(format!("Failed updating download: {e}")))?;

            db.conn()
                .query_row(
                    "SELECT id, profile_id, url, filename, destination, total_bytes, received_bytes,
                            state, sha256, error_message, started_at, completed_at
                     FROM downloads WHERE id = ?1 AND profile_id = ?2",
                    params![download_id, profile_id],
                    map_download_row,
                )
                .optional()
                .map_err(|e| BrowserError::Storage(format!("Failed reading download: {e}")))
        })?;

        if let Some(rec) = &mut rec_opt {
            rec.speed_bytes_per_sec = safe_speed;
        }
        Ok(rec_opt)
    }

    pub fn get_download(
        &self,
        profile_id: i64,
        is_private: bool,
        download_id: i64,
    ) -> Result<Option<DownloadRecord>, BrowserError> {
        let speed = {
            let guard = self.live_speeds.lock().unwrap_or_else(|e| e.into_inner());
            guard.get(&(is_private, download_id)).copied().unwrap_or(0)
        };

        if is_private {
            let Ok(eph_id) = u64::try_from(download_id) else {
                return Ok(None);
            };
            return Ok(self
                .private_sessions
                .get_ephemeral_download(profile_id, eph_id)
                .map(|e| from_ephemeral(e, speed)));
        }

        let mut rec_opt = self.storage.call(move |db| {
            db.conn()
                .query_row(
                    "SELECT id, profile_id, url, filename, destination, total_bytes, received_bytes,
                            state, sha256, error_message, started_at, completed_at
                     FROM downloads WHERE id = ?1 AND profile_id = ?2",
                    params![download_id, profile_id],
                    map_download_row,
                )
                .optional()
                .map_err(|e| BrowserError::Storage(format!("Failed fetching download: {e}")))
        })?;

        if let Some(rec) = &mut rec_opt {
            rec.speed_bytes_per_sec = speed;
        }
        Ok(rec_opt)
    }

    pub fn list_downloads(
        &self,
        profile_id: i64,
        is_private: bool,
    ) -> Result<Vec<DownloadRecord>, BrowserError> {
        let speeds_snapshot = {
            let guard = self.live_speeds.lock().unwrap_or_else(|e| e.into_inner());
            guard.clone()
        };

        if is_private {
            let mut list: Vec<DownloadRecord> = self
                .private_sessions
                .list_ephemeral_downloads(profile_id)
                .into_iter()
                .map(|e| {
                    let sp = speeds_snapshot
                        .get(&(true, e.id as i64))
                        .copied()
                        .unwrap_or(0);
                    from_ephemeral(e, sp)
                })
                .collect();
            list.sort_by(|a, b| b.started_at.cmp(&a.started_at).then(b.id.cmp(&a.id)));
            return Ok(list);
        }

        let mut list = self.storage.call(move |db| {
            let mut stmt = db
                .conn()
                .prepare(
                    "SELECT id, profile_id, url, filename, destination, total_bytes, received_bytes,
                            state, sha256, error_message, started_at, completed_at
                     FROM downloads
                     WHERE profile_id = ?1
                     ORDER BY started_at DESC, id DESC
                     LIMIT 300",
                )
                .map_err(|e| BrowserError::Storage(format!("Failed preparing downloads list: {e}")))?;
            let rows = stmt
                .query_map(params![profile_id], map_download_row)
                .map_err(|e| BrowserError::Storage(format!("Failed querying downloads: {e}")))?;
            let mut out = Vec::new();
            for item in rows {
                out.push(
                    item.map_err(|e| BrowserError::Storage(format!("Invalid download row: {e}")))?,
                );
            }
            Ok(out)
        })?;

        for rec in &mut list {
            rec.speed_bytes_per_sec = speeds_snapshot.get(&(false, rec.id)).copied().unwrap_or(0);
        }
        Ok(list)
    }

    pub fn control_download(
        &self,
        profile_id: i64,
        is_private: bool,
        download_id: i64,
        action: DownloadControlAction,
    ) -> Result<Option<DownloadRecord>, BrowserError> {
        let Some(existing) = self.get_download(profile_id, is_private, download_id)? else {
            return Ok(None);
        };
        if existing.state.is_terminal() {
            return Ok(Some(existing));
        }

        let hook_opt = {
            let guard = self.control_hook.lock().unwrap_or_else(|e| e.into_inner());
            guard.clone()
        };
        if let Some(hook) = hook_opt {
            let _ = hook(download_id, is_private, action);
        }

        let next_state = match action {
            DownloadControlAction::Pause => DownloadState::Paused,
            DownloadControlAction::Resume => DownloadState::InProgress,
            DownloadControlAction::Cancel => DownloadState::Cancelled,
        };

        self.update_progress(
            profile_id,
            is_private,
            download_id,
            existing.received_bytes,
            existing.total_bytes,
            0,
            next_state,
            None,
        )
    }

    pub fn compute_sha256_on_demand(
        &self,
        profile_id: i64,
        is_private: bool,
        download_id: i64,
    ) -> Result<String, BrowserError> {
        let rec = self
            .get_download(profile_id, is_private, download_id)?
            .ok_or_else(|| BrowserError::Storage(format!("Download {download_id} not found")))?;

        if rec.state != DownloadState::Completed {
            return Err(BrowserError::Storage(
                "Checksum can only be calculated after download completes".to_string(),
            ));
        }

        let digest = calculate_file_sha256_no_follow(Path::new(&rec.destination))?;

        if is_private {
            if let Ok(eph_id) = u64::try_from(download_id) {
                let d_clone = digest.clone();
                self.private_sessions
                    .update_ephemeral_download(profile_id, eph_id, |item| {
                        item.sha256 = Some(d_clone.clone());
                    });
            }
            return Ok(digest);
        }

        let d_clone = digest.clone();
        self.storage.call(move |db| {
            db.conn()
                .execute(
                    "UPDATE downloads SET sha256 = ?1 WHERE id = ?2 AND profile_id = ?3",
                    params![d_clone, download_id, profile_id],
                )
                .map_err(|e| {
                    BrowserError::Storage(format!("Failed saving download sha256: {e}"))
                })?;
            Ok(())
        })?;

        Ok(digest)
    }

    pub fn prepare_open_downloaded_file(
        &self,
        profile_id: i64,
        is_private: bool,
        download_id: i64,
        confirm_executable: bool,
    ) -> Result<OpenDownloadResult, BrowserError> {
        let rec = self
            .get_download(profile_id, is_private, download_id)?
            .ok_or_else(|| BrowserError::Storage(format!("Download {download_id} not found")))?;
        if rec.state != DownloadState::Completed {
            return Err(BrowserError::Storage(
                "Cannot open an incomplete download".to_string(),
            ));
        }

        let dest = PathBuf::from(&rec.destination);
        match classify_file_open_risk(&dest) {
            FileOpenRisk::MissingOrUnsafePath => Err(BrowserError::UnsafePath(format!(
                "Downloaded file '{}' is missing or unsafe",
                dest.display()
            ))),
            FileOpenRisk::ExecutableRequiresConfirmation if !confirm_executable => {
                Ok(OpenDownloadResult::RequiresExecutableConfirmation {
                    risk: FileOpenRisk::ExecutableRequiresConfirmation,
                    filename: rec.filename,
                })
            }
            FileOpenRisk::SafeToOpen | FileOpenRisk::ExecutableRequiresConfirmation => {
                Ok(OpenDownloadResult::ReadyToLaunchXdgOpen { target_path: dest })
            }
        }
    }

    pub fn prepare_open_destination_folder(
        &self,
        profile_id: i64,
        is_private: bool,
        download_id: i64,
    ) -> Result<PathBuf, BrowserError> {
        let rec = self
            .get_download(profile_id, is_private, download_id)?
            .ok_or_else(|| BrowserError::Storage(format!("Download {download_id} not found")))?;
        let dest = PathBuf::from(&rec.destination);
        let parent = dest.parent().ok_or_else(|| {
            BrowserError::UnsafePath("Download destination has no parent folder".to_string())
        })?;
        validate_no_symlink_dir(parent)?;
        Ok(parent.to_path_buf())
    }

    pub fn has_active_downloads(&self, profile_id: i64, is_private: bool) -> bool {
        self.list_downloads(profile_id, is_private)
            .map(|list| {
                list.iter()
                    .any(|d| matches!(d.state, DownloadState::InProgress | DownloadState::Paused))
            })
            .unwrap_or(false)
    }
}
