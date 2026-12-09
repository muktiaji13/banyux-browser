// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use crate::error::BrowserError;
use crate::fs_safe::ensure_dir_no_symlink;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

pub const DEFAULT_MAX_LOG_FILE_BYTES: u64 = 2 * 1024 * 1024;
pub const DEFAULT_MAX_LOG_BACKUPS: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LogLevel {
    Error,
    Warn,
    Info,
    Debug,
}

impl LogLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Error => "ERROR",
            Self::Warn => "WARN",
            Self::Info => "INFO",
            Self::Debug => "DEBUG",
        }
    }

    pub fn parse_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "error" => Self::Error,
            "warn" | "warning" => Self::Warn,
            "debug" => Self::Debug,
            _ => Self::Info,
        }
    }
}

pub fn sanitize_url_for_log(raw: &str) -> String {
    let trimmed = raw.trim();
    let without_frag = trimmed
        .split_once('#')
        .map(|(before, _)| before)
        .unwrap_or(trimmed);

    let (base, has_query) = match without_frag.split_once('?') {
        Some((b, _q)) => (b, true),
        None => (without_frag, false),
    };

    let scrubbed_base = if let Some((scheme, after_scheme)) = base.split_once("://") {
        let authority_end = after_scheme.find('/').unwrap_or(after_scheme.len());
        let authority = &after_scheme[..authority_end];
        let path = &after_scheme[authority_end..];
        if let Some((_userinfo, host_port)) = authority.rsplit_once('@') {
            format!("{scheme}://[REDACTED]@{host_port}{path}")
        } else {
            format!("{scheme}://{authority}{path}")
        }
    } else {
        base.to_string()
    };

    if has_query {
        format!("{scrubbed_base}?[REDACTED]")
    } else {
        scrubbed_base
    }
}

fn sanitize_embedded_urls(tok: &str) -> String {
    let lower = tok.to_ascii_lowercase();
    let start_opt = lower.find("https://").or_else(|| lower.find("http://"));
    let Some(start) = start_opt else {
        return tok.to_string();
    };
    let rest = &tok[start..];
    let end_rel = rest
        .find(['"', '\'', '>', ')', ']', ',', ';'])
        .unwrap_or(rest.len());
    let prefix = &tok[..start];
    let url_part = &rest[..end_rel];
    let suffix = &rest[end_rel..];
    format!("{prefix}{}{suffix}", sanitize_url_for_log(url_part))
}

fn redact_embedded_secret_kv(tok: &str) -> String {
    const SECRET_KEYS: [&str; 10] = [
        "x-banyux-token=",
        "refresh_token=",
        "access_token=",
        "password=",
        "api_key=",
        "apikey=",
        "passwd=",
        "secret=",
        "cookie=",
        "token=",
    ];

    let mut current = tok.to_string();
    for key in SECRET_KEYS {
        let lower = current.to_ascii_lowercase();
        if let Some(pos) = lower.find(key) {
            let valid_boundary = if pos == 0 {
                true
            } else {
                matches!(
                    current.as_bytes()[pos - 1],
                    b'"' | b'\'' | b'?' | b'&' | b';' | b',' | b'(' | b'[' | b'{'
                )
            };
            if valid_boundary {
                let val_start = pos + key.len();
                let after = &current[val_start..];
                let val_end_rel = after
                    .find(['"', '\'', '&', ';', ',', ')', ']', '}'])
                    .unwrap_or(after.len());
                let head = &current[..val_start];
                let tail = &after[val_end_rel..];
                current = format!("{head}[REDACTED]{tail}");
            }
        }
    }
    current
}

fn redact_token_sequence(msg: &str) -> String {
    let tokens: Vec<&str> = msg.split_whitespace().collect();
    let mut out = Vec::with_capacity(tokens.len());
    let mut redact_next = false;
    let mut auth_scheme_or_token_next = false;

    for tok in tokens {
        let clean_lower = tok
            .trim_matches(|c: char| matches!(c, '"' | '\'' | ',' | ';'))
            .to_ascii_lowercase();

        if auth_scheme_or_token_next {
            auth_scheme_or_token_next = false;
            if matches!(
                clean_lower.as_str(),
                "bearer" | "basic" | "digest" | "token" | "negotiate" | "aws4-hmac-sha256"
            ) {
                out.push(tok.to_string());
                redact_next = true;
            } else {
                out.push("[REDACTED]".to_string());
            }
            continue;
        }

        if redact_next {
            out.push("[REDACTED]".to_string());
            redact_next = false;
            continue;
        }

        if matches!(
            clean_lower.as_str(),
            "authorization:" | "proxy-authorization:"
        ) {
            out.push(tok.to_string());
            auth_scheme_or_token_next = true;
            continue;
        }

        if matches!(
            clean_lower.as_str(),
            "cookie:" | "set-cookie:" | "x-banyux-token:" | "password:" | "passwd:"
        ) {
            out.push(tok.to_string());
            redact_next = true;
            continue;
        }

        let url_scrubbed = sanitize_embedded_urls(tok);
        let kv_scrubbed = redact_embedded_secret_kv(&url_scrubbed);
        out.push(kv_scrubbed);
    }

    out.join(" ")
}

pub struct RotatingLogger {
    dir: PathBuf,
    file_name: String,
    max_file_bytes: u64,
    max_backups: usize,
    min_level: LogLevel,
    write_lock: Mutex<()>,
}

impl RotatingLogger {
    pub fn new(dir: PathBuf, file_name: &str, min_level: LogLevel) -> Result<Self, BrowserError> {
        let mut logger = Self::with_limits(
            dir,
            file_name,
            DEFAULT_MAX_LOG_FILE_BYTES,
            DEFAULT_MAX_LOG_BACKUPS,
        )?;
        logger.min_level = min_level;
        Ok(logger)
    }

    pub fn with_limits(
        dir: PathBuf,
        file_name: &str,
        max_file_bytes: u64,
        max_backups: usize,
    ) -> Result<Self, BrowserError> {
        if file_name.is_empty()
            || file_name.contains('/')
            || file_name.contains('\\')
            || file_name.starts_with('.')
            || file_name.starts_with('-')
        {
            return Err(BrowserError::UnsafePath(format!(
                "Invalid log file basename '{file_name}'"
            )));
        }
        ensure_dir_no_symlink(&dir, 0o700)?;
        Ok(Self {
            dir,
            file_name: file_name.to_string(),
            max_file_bytes: max_file_bytes.max(64),
            max_backups,
            min_level: LogLevel::Debug,
            write_lock: Mutex::new(()),
        })
    }

    pub fn active_log_path(&self) -> PathBuf {
        self.dir.join(&self.file_name)
    }

    fn reject_if_symlink(path: &Path) -> Result<(), BrowserError> {
        if let Ok(meta) = fs::symlink_metadata(path) {
            if meta.file_type().is_symlink() {
                return Err(BrowserError::UnsafePath(format!(
                    "Log target '{}' is a symbolic link",
                    path.display()
                )));
            }
        }
        Ok(())
    }

    fn rotate_locked(&self) -> Result<(), BrowserError> {
        let active = self.active_log_path();
        if self.max_backups == 0 {
            Self::reject_if_symlink(&active)?;
            let _ = fs::remove_file(&active);
            return Ok(());
        }

        let oldest = self
            .dir
            .join(format!("{}.{}", self.file_name, self.max_backups));
        Self::reject_if_symlink(&oldest)?;
        let _ = fs::remove_file(&oldest);

        for idx in (1..self.max_backups).rev() {
            let src = self.dir.join(format!("{}.{idx}", self.file_name));
            let dst = self.dir.join(format!("{}.{}", self.file_name, idx + 1));
            Self::reject_if_symlink(&src)?;
            Self::reject_if_symlink(&dst)?;
            if src.is_file() {
                let _ = fs::rename(&src, &dst);
            }
        }

        let first_backup = self.dir.join(format!("{}.1", self.file_name));
        Self::reject_if_symlink(&active)?;
        Self::reject_if_symlink(&first_backup)?;
        if active.is_file() {
            fs::rename(&active, &first_backup)?;
        }
        Ok(())
    }

    pub fn log(&self, level: LogLevel, target: &str, message: &str) -> Result<(), BrowserError> {
        if level > self.min_level {
            return Ok(());
        }
        let _guard = self.write_lock.lock().unwrap_or_else(|e| e.into_inner());
        ensure_dir_no_symlink(&self.dir, 0o700)?;

        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let safe_target: String = target
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ':'))
            .take(32)
            .collect();
        let safe_msg = redact_token_sequence(message);
        let line = format!("[{ts}] [{}] [{safe_target}] {safe_msg}\n", level.as_str());

        let active = self.active_log_path();
        Self::reject_if_symlink(&active)?;
        if let Ok(meta) = fs::symlink_metadata(&active) {
            if meta.len().saturating_add(line.len() as u64) > self.max_file_bytes {
                self.rotate_locked()?;
            }
        }

        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(&active)
            .map_err(|e| {
                BrowserError::UnsafePath(format!(
                    "O_NOFOLLOW open failed on log '{}': {e}",
                    active.display()
                ))
            })?;
        file.write_all(line.as_bytes())?;
        Ok(())
    }
}
