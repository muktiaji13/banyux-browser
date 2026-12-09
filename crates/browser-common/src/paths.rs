// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use crate::error::BrowserError;
use crate::fs_safe::ensure_dir_no_symlink;
use std::path::{Path, PathBuf};

pub fn validate_profile_slug(slug: &str) -> Result<(), BrowserError> {
    if slug.is_empty() || slug.len() > 32 {
        return Err(BrowserError::InvalidProfileSlug(slug.to_string()));
    }
    let bytes = slug.as_bytes();
    let first = bytes[0];
    if !(first.is_ascii_lowercase() || first.is_ascii_digit()) {
        return Err(BrowserError::InvalidProfileSlug(slug.to_string()));
    }
    for &b in &bytes[1..] {
        if !(b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_') {
            return Err(BrowserError::InvalidProfileSlug(slug.to_string()));
        }
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserPaths {
    pub config_dir: PathBuf,
    pub config_file: PathBuf,
    pub profiles_root_dir: PathBuf,
    pub data_dir: PathBuf,
    pub database_file: PathBuf,
    pub extensions_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub default_downloads_dir: PathBuf,
}

impl BrowserPaths {
    pub fn from_roots(
        config_base: &Path,
        data_base: &Path,
        cache_base: &Path,
        downloads_dir: &Path,
    ) -> Self {
        let config_dir = config_base.join("banyux-browser");
        let data_dir = data_base.join("banyux-browser");
        let cache_dir = cache_base.join("banyux-browser");

        Self {
            config_file: config_dir.join("config.toml"),
            profiles_root_dir: config_dir.join("profiles"),
            config_dir,
            database_file: data_dir.join("browser.db"),
            extensions_dir: data_dir.join("extensions"),
            logs_dir: data_dir.join("logs"),
            data_dir,
            cache_dir,
            default_downloads_dir: downloads_dir.to_path_buf(),
        }
    }

    pub fn from_env() -> Result<Self, BrowserError> {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .ok_or_else(|| {
                BrowserError::UnsafePath(
                    "HOME environment variable is missing or not absolute".to_string(),
                )
            })?;

        let config_base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join(".config"));

        let data_base = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join(".local/share"));

        let cache_base = std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join(".cache"));

        let downloads_dir = std::env::var_os("XDG_DOWNLOAD_DIR")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join("Downloads"));

        Ok(Self::from_roots(
            &config_base,
            &data_base,
            &cache_base,
            &downloads_dir,
        ))
    }

    pub fn ensure_layout(&self) -> Result<(), BrowserError> {
        for dir in [
            &self.config_dir,
            &self.profiles_root_dir,
            &self.data_dir,
            &self.extensions_dir,
            &self.logs_dir,
            &self.cache_dir,
        ] {
            ensure_dir_no_symlink(dir, 0o700)?;
        }
        let default_profile_dir = self.profile_cache_dir("default")?;
        ensure_dir_no_symlink(&default_profile_dir, 0o700)?;
        Ok(())
    }

    pub fn profile_cache_dir(&self, slug: &str) -> Result<PathBuf, BrowserError> {
        validate_profile_slug(slug)?;
        let candidate = self.profiles_root_dir.join(slug);
        if candidate.parent() != Some(self.profiles_root_dir.as_path()) {
            return Err(BrowserError::InvalidProfileSlug(slug.to_string()));
        }
        Ok(candidate)
    }

    pub fn extension_install_dir(&self, slug: &str) -> Result<PathBuf, BrowserError> {
        validate_profile_slug(slug)?;
        let candidate = self.extensions_dir.join(slug);
        if candidate.parent() != Some(self.extensions_dir.as_path()) {
            return Err(BrowserError::InvalidProfileSlug(slug.to_string()));
        }
        Ok(candidate)
    }
}

pub fn locate_packaged_binary(name: &str) -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sibling = dir.join(name);
            if sibling.is_file() {
                return Some(sibling);
            }
            if let Some(parent) = dir.parent() {
                let target_sibling = parent.join(name);
                if target_sibling.is_file() {
                    return Some(target_sibling);
                }
                let lib_bin = parent.join("lib/banyux-browser").join(name);
                if lib_bin.is_file() {
                    return Some(lib_bin);
                }
            }
        }
    }
    let sys_bin = PathBuf::from("/usr/lib/banyux-browser").join(name);
    if sys_bin.is_file() {
        return Some(sys_bin);
    }
    None
}

pub fn locate_cef_runtime_dir(helper_bin: Option<&Path>) -> Option<PathBuf> {
    if let Some(helper) = helper_bin {
        if let Some(dir) = helper.parent() {
            if dir.join("libcef.so").is_file() && dir.join("resources.pak").is_file() {
                return Some(dir.to_path_buf());
            }
        }
    }
    if let Ok(cef_env) = std::env::var("CEF_PATH") {
        let base = PathBuf::from(cef_env);
        if base.join("libcef.so").is_file() && base.join("resources.pak").is_file() {
            return Some(base);
        }
        let nested = base.join("158.0.7/cef_linux_x86_64");
        if nested.join("libcef.so").is_file() && nested.join("resources.pak").is_file() {
            return Some(nested);
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let cache = PathBuf::from(home).join(".local/share/cef/158.0.7/cef_linux_x86_64");
        if cache.join("libcef.so").is_file() && cache.join("resources.pak").is_file() {
            return Some(cache);
        }
    }
    let sys_dir = PathBuf::from("/usr/lib/banyux-browser");
    if sys_dir.join("libcef.so").is_file() && sys_dir.join("resources.pak").is_file() {
        return Some(sys_dir);
    }
    None
}
