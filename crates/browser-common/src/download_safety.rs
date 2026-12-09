// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use crate::error::BrowserError;
use crate::fs_safe::validate_no_symlink_dir;
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::Read;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

const DANGEROUS_EXTENSIONS: &[&str] = &[
    "sh", "bash", "zsh", "ksh", "csh", "fish", "py", "pl", "rb", "appimage", "deb", "rpm", "bin",
    "run", "elf", "so", "desktop", "exe", "msi", "bat", "cmd", "jar", "apk",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileOpenRisk {
    SafeToOpen,
    ExecutableRequiresConfirmation,
    MissingOrUnsafePath,
}

fn truncate_utf8_at_most(input: &str, max_bytes: usize) -> &str {
    if input.len() <= max_bytes {
        return input;
    }
    let mut end = max_bytes;
    while end > 0 && !input.is_char_boundary(end) {
        end -= 1;
    }
    &input[..end]
}

pub fn sanitize_download_filename(raw: &str) -> String {
    let normalized = raw.replace('\\', "/");
    let leaf = normalized
        .rsplit('/')
        .find(|seg| !seg.trim().is_empty())
        .unwrap_or("");

    let mut filtered = String::with_capacity(leaf.len());
    for ch in leaf.chars() {
        if ch.is_control() || ch == '\u{7f}' {
            continue;
        }
        if matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
            filtered.push('_');
        } else {
            filtered.push(ch);
        }
    }

    let trimmed = filtered
        .trim_start_matches(|c: char| c == '.' || c == '-' || c.is_whitespace())
        .trim_end_matches(|c: char| c == '.' || c.is_whitespace());

    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        return "download".to_string();
    }

    let bounded = truncate_utf8_at_most(trimmed, 180).trim();
    if bounded.is_empty() || bounded == "." || bounded == ".." {
        "download".to_string()
    } else {
        bounded.to_string()
    }
}

fn split_stem_and_ext(filename: &str) -> (&str, Option<&str>) {
    if let Some(stripped) = filename.strip_suffix(".tar.gz") {
        if !stripped.is_empty() {
            return (stripped, Some("tar.gz"));
        }
    }
    if let Some(stripped) = filename.strip_suffix(".pkg.tar.zst") {
        if !stripped.is_empty() {
            return (stripped, Some("pkg.tar.zst"));
        }
    }
    if let Some((stem, ext)) = filename.rsplit_once('.') {
        if !stem.is_empty() && !ext.is_empty() && ext.len() <= 24 {
            return (stem, Some(ext));
        }
    }
    (filename, None)
}

fn candidate_exists_or_in_flight(path: &Path) -> bool {
    if fs::symlink_metadata(path).is_ok() {
        return true;
    }
    let crdownload = PathBuf::from(format!("{}.crdownload", path.display()));
    if fs::symlink_metadata(&crdownload).is_ok() {
        return true;
    }
    let part = PathBuf::from(format!("{}.part", path.display()));
    fs::symlink_metadata(&part).is_ok()
}

pub fn resolve_unique_download_path(
    dir: &Path,
    raw_filename: &str,
) -> Result<PathBuf, BrowserError> {
    validate_no_symlink_dir(dir)?;
    let clean = sanitize_download_filename(raw_filename);
    let direct = dir.join(&clean);
    if direct.parent() != Some(dir) {
        return Err(BrowserError::UnsafePath(format!(
            "Resolved download path escaped destination directory '{}'",
            dir.display()
        )));
    }
    if !candidate_exists_or_in_flight(&direct) {
        return Ok(direct);
    }

    let (stem, ext_opt) = split_stem_and_ext(&clean);
    for idx in 1..=9_999u32 {
        let numbered = match ext_opt {
            Some(ext) => format!("{stem} ({idx}).{ext}"),
            None => format!("{stem} ({idx})"),
        };
        let candidate = dir.join(&numbered);
        if candidate.parent() == Some(dir) && !candidate_exists_or_in_flight(&candidate) {
            return Ok(candidate);
        }
    }

    Err(BrowserError::UnsafePath(
        "Unable to allocate unique non-colliding download filename after 9999 attempts".to_string(),
    ))
}

pub fn classify_file_open_risk(path: &Path) -> FileOpenRisk {
    if !path.is_absolute() {
        return FileOpenRisk::MissingOrUnsafePath;
    }
    let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
        return FileOpenRisk::MissingOrUnsafePath;
    };
    if file_name.is_empty() || file_name.starts_with('-') {
        return FileOpenRisk::MissingOrUnsafePath;
    }

    let Ok(meta) = fs::symlink_metadata(path) else {
        return FileOpenRisk::MissingOrUnsafePath;
    };
    if meta.file_type().is_symlink() || !meta.is_file() {
        return FileOpenRisk::MissingOrUnsafePath;
    }

    if (meta.permissions().mode() & 0o111) != 0 {
        return FileOpenRisk::ExecutableRequiresConfirmation;
    }

    let lower_name = file_name.to_ascii_lowercase();
    if lower_name.ends_with(".pkg.tar.zst") {
        return FileOpenRisk::ExecutableRequiresConfirmation;
    }
    if let Some((_, ext)) = lower_name.rsplit_once('.') {
        if DANGEROUS_EXTENSIONS.contains(&ext) {
            return FileOpenRisk::ExecutableRequiresConfirmation;
        }
    }

    let Ok(mut file) = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
    else {
        return FileOpenRisk::MissingOrUnsafePath;
    };

    let mut header = [0u8; 4];
    let n = file.read(&mut header).unwrap_or(0);
    if n >= 4 && header == [0x7f, b'E', b'L', b'F'] {
        return FileOpenRisk::ExecutableRequiresConfirmation;
    }
    if n >= 2 && header[..2] == *b"#!" {
        return FileOpenRisk::ExecutableRequiresConfirmation;
    }

    FileOpenRisk::SafeToOpen
}
