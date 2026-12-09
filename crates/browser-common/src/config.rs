// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use crate::error::BrowserError;
use crate::fs_safe::{read_text_no_follow, write_atomic_no_follow};
use crate::paths::validate_profile_slug;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

const MAX_CONFIG_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    System,
    Dark,
    Light,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SearchEnginePreset {
    Duckduckgo,
    Google,
    Bing,
    Custom,
}

impl SearchEnginePreset {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Duckduckgo => "duckduckgo",
            Self::Google => "google",
            Self::Bing => "bing",
            Self::Custom => "custom",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Duckduckgo => "DuckDuckGo",
            Self::Google => "Google",
            Self::Bing => "Bing",
            Self::Custom => "Search",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomSearchEngine {
    pub name: String,
    pub url_template: String,
}

pub fn validate_search_template(template: &str) -> Result<(), BrowserError> {
    let trimmed = template.trim();
    if trimmed != template || trimmed.is_empty() || trimmed.len() > 2048 {
        return Err(BrowserError::InvalidSearchTemplate(
            "Search template must be non-empty, <= 2048 bytes, and have no surrounding whitespace"
                .to_string(),
        ));
    }
    if trimmed
        .chars()
        .any(|c| c.is_control() || c.is_ascii_whitespace())
    {
        return Err(BrowserError::InvalidSearchTemplate(
            "Search template must not contain whitespace or control characters".to_string(),
        ));
    }
    let Some(after_scheme) = trimmed.strip_prefix("https://") else {
        return Err(BrowserError::InvalidSearchTemplate(
            "Custom search engine template must use https://".to_string(),
        ));
    };
    let host_end = after_scheme
        .find(['/', '?', '#'])
        .unwrap_or(after_scheme.len());
    let host = &after_scheme[..host_end];
    if host.is_empty() || host.contains('{') || host.contains('}') || host.contains('@') {
        return Err(BrowserError::InvalidSearchTemplate(
            "Custom search template has an invalid or dynamic host".to_string(),
        ));
    }
    if !trimmed.contains("{searchTerms}") {
        return Err(BrowserError::InvalidSearchTemplate(
            "Custom search template must contain '{searchTerms}' placeholder".to_string(),
        ));
    }
    Ok(())
}

pub fn percent_encode_query_component(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 16);
    for &b in raw.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            let hi = char::from_digit((b >> 4) as u32, 16)
                .unwrap_or('0')
                .to_ascii_uppercase();
            let lo = char::from_digit((b & 0x0f) as u32, 16)
                .unwrap_or('0')
                .to_ascii_uppercase();
            out.push('%');
            out.push(hi);
            out.push(lo);
        }
    }
    out
}

pub fn percent_decode_query_component(encoded: &str) -> String {
    let bytes = encoded.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut idx = 0;
    while idx < bytes.len() {
        match bytes[idx] {
            b'+' => {
                out.push(b' ');
                idx += 1;
            }
            b'%' if idx + 2 < bytes.len() => {
                let hi = (bytes[idx + 1] as char).to_digit(16);
                let lo = (bytes[idx + 2] as char).to_digit(16);
                if let (Some(h), Some(l)) = (hi, lo) {
                    out.push(((h << 4) | l) as u8);
                    idx += 3;
                } else {
                    out.push(bytes[idx]);
                    idx += 1;
                }
            }
            other => {
                out.push(other);
                idx += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub homepage: String,
    pub default_profile: String,
    pub default_search_engine: SearchEnginePreset,
    pub custom_search_engine: Option<CustomSearchEngine>,
    pub https_first: bool,
    pub theme: ThemeMode,
    pub adblock_enabled: bool,
    pub restore_previous_session: bool,
    pub downloads_dir: Option<String>,
    pub log_level: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            homepage: "banyux://newtab".to_string(),
            default_profile: "default".to_string(),
            default_search_engine: SearchEnginePreset::Google,
            custom_search_engine: None,
            https_first: true,
            theme: ThemeMode::System,
            adblock_enabled: true,
            restore_previous_session: false,
            downloads_dir: None,
            log_level: "info".to_string(),
        }
    }
}

impl AppConfig {
    pub fn validate(&self) -> Result<(), BrowserError> {
        validate_profile_slug(&self.default_profile)?;
        if !(self.homepage.starts_with("banyux://")
            || self.homepage.starts_with("https://")
            || self.homepage.starts_with("http://"))
            || self
                .homepage
                .chars()
                .any(|c| c.is_control() || c.is_ascii_whitespace())
        {
            return Err(BrowserError::InvalidUrl(format!(
                "Invalid homepage URL '{}'",
                self.homepage
            )));
        }

        if let Some(custom) = &self.custom_search_engine {
            if custom.name.trim().is_empty() || custom.name.len() > 64 {
                return Err(BrowserError::InvalidSearchTemplate(
                    "Custom search engine name must be 1..=64 bytes".to_string(),
                ));
            }
            validate_search_template(&custom.url_template)?;
        } else if self.default_search_engine == SearchEnginePreset::Custom {
            return Err(BrowserError::InvalidSearchTemplate(
                "default_search_engine is 'custom' without custom_search_engine configuration"
                    .to_string(),
            ));
        }

        Ok(())
    }

    pub fn active_search_template(&self) -> &str {
        match self.default_search_engine {
            SearchEnginePreset::Duckduckgo => "https://duckduckgo.com/?q={searchTerms}",
            SearchEnginePreset::Google => "https://www.google.com/search?q={searchTerms}",
            SearchEnginePreset::Bing => "https://www.bing.com/search?q={searchTerms}",
            SearchEnginePreset::Custom => self
                .custom_search_engine
                .as_ref()
                .filter(|c| validate_search_template(&c.url_template).is_ok())
                .map(|c| c.url_template.as_str())
                .unwrap_or("https://www.google.com/search?q={searchTerms}"),
        }
    }

    pub fn search_url_for_query(&self, query: &str) -> String {
        let encoded = percent_encode_query_component(query);
        self.active_search_template()
            .replace("{searchTerms}", &encoded)
    }
}

#[derive(Debug, Clone)]
pub struct ConfigStore {
    path: PathBuf,
}

impl ConfigStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn load_or_init(&self) -> Result<AppConfig, BrowserError> {
        match fs::symlink_metadata(&self.path) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(BrowserError::UnsafePath(format!(
                        "Config path '{}' is a symbolic link",
                        self.path.display()
                    )));
                }
                if !meta.is_file() {
                    return Err(BrowserError::UnsafePath(format!(
                        "Config path '{}' is not a regular file",
                        self.path.display()
                    )));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let default_cfg = AppConfig::default();
                self.save(&default_cfg)?;
                return Ok(default_cfg);
            }
            Err(e) => return Err(BrowserError::Io(e.to_string())),
        }

        let raw = read_text_no_follow(&self.path, MAX_CONFIG_BYTES)?;
        match toml::from_str::<AppConfig>(&raw) {
            Ok(cfg) if cfg.validate().is_ok() => Ok(cfg),
            _ => {
                let backup = self.path.with_extension("toml.corrupt");
                let _ = write_atomic_no_follow(&backup, raw.as_bytes(), 0o600);
                let default_cfg = AppConfig::default();
                self.save(&default_cfg)?;
                Ok(default_cfg)
            }
        }
    }

    pub fn save(&self, cfg: &AppConfig) -> Result<(), BrowserError> {
        cfg.validate()?;
        let serialized = toml::to_string_pretty(cfg)
            .map_err(|e| BrowserError::Io(format!("Failed serializing config.toml: {e}")))?;
        write_atomic_no_follow(&self.path, serialized.as_bytes(), 0o600)
    }
}
