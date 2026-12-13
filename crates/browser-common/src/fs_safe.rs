// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use crate::error::BrowserError;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(1);

pub fn ensure_dir_no_symlink(dir: &Path, mode: u32) -> Result<(), BrowserError> {
    if let Some(name) = dir.file_name().and_then(|n| n.to_str()) {
        if name.starts_with('-') {
            return Err(BrowserError::UnsafePath(format!(
                "Directory basename starts with '-': '{}'",
                dir.display()
            )));
        }
    }

    match fs::symlink_metadata(dir) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                return Err(BrowserError::UnsafePath(format!(
                    "Directory '{}' is a symbolic link",
                    dir.display()
                )));
            }
            if !meta.is_dir() {
                return Err(BrowserError::UnsafePath(format!(
                    "Path '{}' exists and is not a directory",
                    dir.display()
                )));
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let mut builder = DirBuilder::new();
            builder.recursive(true).mode(mode);
            builder.create(dir)?;
        }
        Err(e) => return Err(BrowserError::Io(e.to_string())),
    }

    validate_no_symlink_dir(dir)
}

pub fn validate_no_symlink_dir(dir: &Path) -> Result<(), BrowserError> {
    for ancestor in dir.ancestors() {
        if ancestor == Path::new("/") || ancestor.as_os_str().is_empty() {
            break;
        }
        if let Ok(anc_meta) = fs::symlink_metadata(ancestor) {
            if anc_meta.file_type().is_symlink() {
                return Err(BrowserError::UnsafePath(format!(
                    "Ancestor directory '{}' of '{}' is a symbolic link",
                    ancestor.display(),
                    dir.display()
                )));
            }
        }
    }

    let meta = fs::symlink_metadata(dir).map_err(|e| {
        BrowserError::UnsafePath(format!("Cannot inspect directory '{}': {e}", dir.display()))
    })?;
    if meta.file_type().is_symlink() {
        return Err(BrowserError::UnsafePath(format!(
            "Directory '{}' is a symbolic link",
            dir.display()
        )));
    }
    if !meta.is_dir() {
        return Err(BrowserError::UnsafePath(format!(
            "Path '{}' is not a directory",
            dir.display()
        )));
    }

    // Open with O_NOFOLLOW | O_DIRECTORY to reject TOCTOU symlink swaps
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY | libc::O_CLOEXEC)
        .open(dir)
        .map_err(|e| {
            BrowserError::UnsafePath(format!(
                "O_NOFOLLOW directory open failed for '{}': {e}",
                dir.display()
            ))
        })?;

    Ok(())
}

pub fn read_text_no_follow(path: &Path, max_bytes: usize) -> Result<String, BrowserError> {
    let meta = fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() {
        return Err(BrowserError::UnsafePath(format!(
            "Refusing to read symbolic link '{}'",
            path.display()
        )));
    }
    if !meta.is_file() {
        return Err(BrowserError::UnsafePath(format!(
            "Path '{}' is not a regular file",
            path.display()
        )));
    }
    if meta.len() > max_bytes as u64 {
        return Err(BrowserError::UnsafePath(format!(
            "File '{}' exceeds size cap ({} > {} bytes)",
            path.display(),
            meta.len(),
            max_bytes
        )));
    }

    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
        .map_err(|e| {
            BrowserError::UnsafePath(format!(
                "O_NOFOLLOW open rejected '{}': {e}",
                path.display()
            ))
        })?;

    let mut buf = Vec::new();
    file.take((max_bytes + 1) as u64).read_to_end(&mut buf)?;
    if buf.len() > max_bytes {
        return Err(BrowserError::UnsafePath(format!(
            "File '{}' grew past size cap during read",
            path.display()
        )));
    }

    String::from_utf8(buf)
        .map_err(|e| BrowserError::Io(format!("Invalid UTF-8 in '{}': {e}", path.display())))
}

pub fn write_atomic_no_follow(path: &Path, bytes: &[u8], mode: u32) -> Result<(), BrowserError> {
    let parent = path.parent().ok_or_else(|| {
        BrowserError::UnsafePath(format!("Path '{}' has no parent directory", path.display()))
    })?;
    ensure_dir_no_symlink(parent, 0o700)?;

    if let Ok(existing) = fs::symlink_metadata(path) {
        if existing.file_type().is_symlink() {
            return Err(BrowserError::UnsafePath(format!(
                "Refusing to overwrite symbolic link '{}'",
                path.display()
            )));
        }
        if !existing.is_file() {
            return Err(BrowserError::UnsafePath(format!(
                "Target '{}' exists and is not a regular file",
                path.display()
            )));
        }
    }

    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("banyux-atomic");
    let tmp_path = parent.join(format!(".{file_name}.tmp.{}.{seq}", std::process::id()));

    let mut tmp_file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(&tmp_path)
        .map_err(|e| {
            BrowserError::UnsafePath(format!(
                "Failed creating atomic temp file '{}': {e}",
                tmp_path.display()
            ))
        })?;

    if let Err(err) = tmp_file
        .write_all(bytes)
        .and_then(|()| tmp_file.sync_all())
        .and_then(|()| fs::set_permissions(&tmp_path, fs::Permissions::from_mode(mode)))
    {
        let _ = fs::remove_file(&tmp_path);
        return Err(BrowserError::Io(err.to_string()));
    }
    drop(tmp_file);

    // Re-verify destination is still not a symlink right before rename
    if let Ok(existing) = fs::symlink_metadata(path) {
        if existing.file_type().is_symlink() {
            let _ = fs::remove_file(&tmp_path);
            return Err(BrowserError::UnsafePath(format!(
                "Destination '{}' turned into a symbolic link before rename",
                path.display()
            )));
        }
    }

    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(BrowserError::Io(err.to_string()));
    }

    Ok(())
}
