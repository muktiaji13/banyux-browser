// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use browser_common::error::BrowserError;
use browser_common::fs_safe::{read_text_no_follow, write_atomic_no_follow};
use browser_storage::db::unix_timestamp_secs;
use browser_storage::StorageWorker;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

const DEFAULT_BLOCKLIST_TXT: &str =
    include_str!("../../../resources/filters/default-blocklist.txt");
const ALLOWLIST_SETTINGS_KEY: &str = "adblock_allowlisted_hosts";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResourceContext<'a> {
    pub request_url: &'a str,
    pub top_level_url: Option<&'a str>,
    pub is_main_frame: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlockDecision {
    Allow,
    Block { matched_rule: String },
}

#[derive(Default)]
struct FilterRuleset {
    blocked_domains: HashSet<String>,
    url_tokens: Vec<String>,
    allowlisted_hosts: HashSet<String>,
}

#[derive(Clone)]
pub struct PrivacyAdblockService {
    storage: StorageWorker,
    rules: Arc<RwLock<FilterRuleset>>,
    blocked_count: Arc<AtomicU64>,
}

fn parse_filter_lines(raw: &str, domains: &mut HashSet<String>, tokens: &mut Vec<String>) {
    for raw_line in raw.lines() {
        let line = raw_line.trim();
        if line.is_empty()
            || line.starts_with('!')
            || line.starts_with('#')
            || line.starts_with("@@")
        {
            continue;
        }
        if let Some(after_pipes) = line.strip_prefix("||") {
            let domain = after_pipes
                .split(['^', '/', '$', '*'])
                .next()
                .unwrap_or("")
                .trim()
                .trim_matches('.')
                .to_ascii_lowercase();
            if !domain.is_empty() && domain.contains('.') {
                domains.insert(domain);
            }
        } else if line.len() >= 4 {
            tokens.push(line.to_ascii_lowercase());
        }
    }
}

#[inline(always)]
fn has_ascii_upper(s: &str) -> bool {
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_uppercase() {
            return true;
        }
        i += 1;
    }
    false
}

fn extract_host_slice(url: &str) -> Option<&str> {
    let after = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .or_else(|| url.split_once("://").map(|(_, rest)| rest))?;
    let ab = after.as_bytes();
    let mut auth_end = ab.len();
    let mut idx = 0usize;
    while idx < ab.len() {
        let b = ab[idx];
        if b == b'/' || b == b'?' || b == b'#' {
            auth_end = idx;
            break;
        }
        idx += 1;
    }
    let authority = &after[..auth_end];
    let host_port = match authority.rfind('@') {
        Some(at) => &authority[at + 1..],
        None => authority,
    };
    if let Some(stripped) = host_port.strip_prefix('[') {
        let end_bracket = stripped.find(']')?;
        return Some(&host_port[..=end_bracket + 1]);
    }
    let host = match host_port.find(':') {
        Some(colon) => &host_port[..colon],
        None => host_port,
    }
    .trim_matches('.');
    if host.is_empty() {
        None
    } else {
        Some(host)
    }
}

fn extract_lower_host(url: &str) -> Option<String> {
    extract_host_slice(url).map(str::to_ascii_lowercase)
}

fn is_multi_label_public_suffix(last_two_labels: &str) -> bool {
    matches!(
        last_two_labels,
        "my.id"
            | "co.id"
            | "or.id"
            | "ac.id"
            | "go.id"
            | "sch.id"
            | "web.id"
            | "biz.id"
            | "desa.id"
            | "co.uk"
            | "org.uk"
            | "gov.uk"
            | "ac.uk"
            | "me.uk"
            | "net.uk"
            | "com.au"
            | "net.au"
            | "org.au"
            | "edu.au"
            | "gov.au"
            | "co.jp"
            | "ne.jp"
            | "or.jp"
            | "ac.jp"
            | "go.jp"
            | "com.br"
            | "org.br"
            | "net.br"
            | "gov.br"
            | "com.sg"
            | "edu.sg"
            | "org.sg"
            | "gov.sg"
            | "com.my"
            | "org.my"
            | "edu.my"
            | "gov.my"
            | "co.nz"
            | "org.nz"
            | "net.nz"
            | "co.kr"
            | "or.kr"
            | "co.in"
            | "org.in"
            | "net.in"
            | "com.cn"
            | "org.cn"
            | "net.cn"
            | "com.tw"
            | "org.tw"
            | "com.hk"
            | "co.za"
    )
}

fn trailing_n_labels(host: &str, required_dots: usize) -> &str {
    let bytes = host.as_bytes();
    let mut dots = 0usize;
    let mut idx = bytes.len();
    while idx > 0 {
        idx -= 1;
        if bytes[idx] == b'.' {
            dots += 1;
            if dots == required_dots {
                return &host[idx + 1..];
            }
        }
    }
    host
}

fn registrable_domain(host: &str) -> &str {
    let last_two = trailing_n_labels(host, 2);
    if is_multi_label_public_suffix(last_two) {
        if host.len() == last_two.len() {
            return "";
        }
        return trailing_n_labels(host, 3);
    }
    last_two
}

fn is_subdomain_of(child: &str, parent: &str) -> bool {
    child.len() > parent.len()
        && child.ends_with(parent)
        && child.as_bytes()[child.len() - parent.len() - 1] == b'.'
}

fn is_same_party(req_host: &str, top_host: &str) -> bool {
    if req_host == top_host
        || is_subdomain_of(req_host, top_host)
        || is_subdomain_of(top_host, req_host)
    {
        return true;
    }
    let req_reg = registrable_domain(req_host);
    let top_reg = registrable_domain(top_host);
    !req_reg.is_empty() && req_reg == top_reg
}

impl PrivacyAdblockService {
    pub fn new(storage: StorageWorker) -> Result<Self, BrowserError> {
        Self::with_cached_filter_path(storage, None)
    }

    pub fn with_cached_filter_path(
        storage: StorageWorker,
        cached_filter_path: Option<PathBuf>,
    ) -> Result<Self, BrowserError> {
        let mut domains = HashSet::new();
        let mut tokens = Vec::new();
        parse_filter_lines(DEFAULT_BLOCKLIST_TXT, &mut domains, &mut tokens);

        if let Some(cache_file) = cached_filter_path.as_deref() {
            if let Ok(meta) = std::fs::symlink_metadata(cache_file) {
                if meta.file_type().is_file() {
                    if let Ok(extra_txt) = read_text_no_follow(cache_file, 2 * 1024 * 1024) {
                        parse_filter_lines(&extra_txt, &mut domains, &mut tokens);
                    }
                }
            }
        }

        let allowlisted_hosts: HashSet<String> = storage
            .call(|db| {
                let raw_opt: Option<String> = db
                    .conn()
                    .query_row(
                        "SELECT value FROM settings WHERE key = ?1",
                        params![ALLOWLIST_SETTINGS_KEY],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(|e| {
                        BrowserError::Storage(format!("Failed loading adblock allowlist: {e}"))
                    })?;
                if let Some(raw) = raw_opt {
                    let list: Vec<String> = serde_json::from_str(&raw).unwrap_or_default();
                    Ok(list.into_iter().collect())
                } else {
                    Ok(HashSet::new())
                }
            })
            .unwrap_or_default();

        Ok(Self {
            storage,
            rules: Arc::new(RwLock::new(FilterRuleset {
                blocked_domains: domains,
                url_tokens: tokens,
                allowlisted_hosts,
            })),
            blocked_count: Arc::new(AtomicU64::new(0)),
        })
    }

    pub fn should_block(&self, adblock_enabled: bool, ctx: ResourceContext<'_>) -> BlockDecision {
        if !adblock_enabled || ctx.is_main_frame {
            return BlockDecision::Allow;
        }

        let lower_url: Cow<'_, str> = if has_ascii_upper(ctx.request_url) {
            Cow::Owned(ctx.request_url.to_ascii_lowercase())
        } else {
            Cow::Borrowed(ctx.request_url)
        };
        if !(lower_url.starts_with("https://") || lower_url.starts_with("http://")) {
            return BlockDecision::Allow;
        }

        let Some(req_host) = extract_host_slice(&lower_url) else {
            return BlockDecision::Allow;
        };
        let top_host_opt: Option<Cow<'_, str>> = ctx.top_level_url.and_then(|u| {
            let slice = extract_host_slice(u)?;
            if has_ascii_upper(slice) {
                Some(Cow::Owned(slice.to_ascii_lowercase()))
            } else {
                Some(Cow::Borrowed(slice))
            }
        });

        let guard = self.rules.read().unwrap_or_else(|e| e.into_inner());

        if let Some(top_host) = top_host_opt.as_deref() {
            // Check per-site allowlist on top-level host and its parent suffixes
            if !guard.allowlisted_hosts.is_empty() {
                let mut cursor = top_host;
                loop {
                    if guard.allowlisted_hosts.contains(cursor) {
                        return BlockDecision::Allow;
                    }
                    match cursor.split_once('.') {
                        Some((_, parent)) if parent.contains('.') => cursor = parent,
                        _ => break,
                    }
                }
            }

            // Never break first-party scripts/styles/APIs on the user's current website
            if is_same_party(req_host, top_host) {
                return BlockDecision::Allow;
            }
        }

        // O(1) domain-suffix HashSet walk (`a.b.doubleclick.net` -> `b.doubleclick.net` -> `doubleclick.net`)
        let mut domain_cursor = req_host;
        loop {
            if guard.blocked_domains.contains(domain_cursor) {
                self.blocked_count.fetch_add(1, Ordering::Relaxed);
                return BlockDecision::Block {
                    matched_rule: format!("||{domain_cursor}^"),
                };
            }
            match domain_cursor.split_once('.') {
                Some((_, parent)) if parent.contains('.') => domain_cursor = parent,
                _ => break,
            }
        }

        for tok in &guard.url_tokens {
            if lower_url.contains(tok) {
                self.blocked_count.fetch_add(1, Ordering::Relaxed);
                return BlockDecision::Block {
                    matched_rule: tok.clone(),
                };
            }
        }

        BlockDecision::Allow
    }

    pub fn blocked_requests_count(&self) -> u64 {
        self.blocked_count.load(Ordering::Relaxed)
    }

    pub fn rule_counts(&self) -> (usize, usize) {
        let guard = self.rules.read().unwrap_or_else(|e| e.into_inner());
        (guard.blocked_domains.len(), guard.url_tokens.len())
    }

    pub fn list_allowlisted_hosts(&self) -> Vec<String> {
        let guard = self.rules.read().unwrap_or_else(|e| e.into_inner());
        let mut out: Vec<String> = guard.allowlisted_hosts.iter().cloned().collect();
        out.sort();
        out
    }

    pub fn add_allowlisted_host(&self, raw_host: &str) -> Result<(), BrowserError> {
        let clean = normalize_host_input(raw_host)?;
        let snapshot = {
            let mut guard = self.rules.write().unwrap_or_else(|e| e.into_inner());
            guard.allowlisted_hosts.insert(clean);
            let mut vec: Vec<String> = guard.allowlisted_hosts.iter().cloned().collect();
            vec.sort();
            vec
        };
        self.persist_allowlist(&snapshot)
    }

    pub fn remove_allowlisted_host(&self, raw_host: &str) -> Result<(), BrowserError> {
        let clean = normalize_host_input(raw_host)?;
        let snapshot = {
            let mut guard = self.rules.write().unwrap_or_else(|e| e.into_inner());
            guard.allowlisted_hosts.remove(&clean);
            let mut vec: Vec<String> = guard.allowlisted_hosts.iter().cloned().collect();
            vec.sort();
            vec
        };
        self.persist_allowlist(&snapshot)
    }

    fn persist_allowlist(&self, sorted_hosts: &[String]) -> Result<(), BrowserError> {
        let json_str = serde_json::to_string(sorted_hosts)
            .map_err(|e| BrowserError::Storage(format!("Failed encoding allowlist: {e}")))?;
        self.storage.call(move |db| {
            db.conn()
                .execute(
                    "INSERT INTO settings (key, value, updated_at)
                     VALUES (?1, ?2, ?3)
                     ON CONFLICT(key) DO UPDATE SET
                         value = excluded.value,
                         updated_at = excluded.updated_at",
                    params![ALLOWLIST_SETTINGS_KEY, json_str, unix_timestamp_secs()],
                )
                .map_err(|e| BrowserError::Storage(format!("Failed saving allowlist: {e}")))?;
            Ok(())
        })
    }

    pub fn load_additional_rules_text(&self, filter_txt: &str) {
        let mut guard = self.rules.write().unwrap_or_else(|e| e.into_inner());
        let mut extra_domains = HashSet::new();
        let mut extra_tokens = Vec::new();
        parse_filter_lines(filter_txt, &mut extra_domains, &mut extra_tokens);
        guard.blocked_domains.extend(extra_domains);
        for tok in extra_tokens {
            if !guard.url_tokens.contains(&tok) {
                guard.url_tokens.push(tok);
            }
        }
    }

    pub fn update_filter_list_from_https(
        &self,
        https_url: &str,
        save_path: &Path,
    ) -> Result<usize, BrowserError> {
        let trimmed = https_url.trim();
        if !trimmed.starts_with("https://")
            || trimmed.starts_with('-')
            || trimmed
                .chars()
                .any(|c| c.is_control() || c.is_ascii_whitespace())
        {
            return Err(BrowserError::InvalidUrl(
                "Filter list update URL must be a valid https:// URL".to_string(),
            ));
        }

        let output = Command::new("curl")
            .args([
                "--proto",
                "=https",
                "--proto-redir",
                "=https",
                "-fsSL",
                "--max-time",
                "15",
                "--max-filesize",
                "2097152",
                trimmed,
            ])
            .output()
            .map_err(|e| BrowserError::Io(format!("Failed running curl for filter list: {e}")))?;

        if !output.status.success() {
            return Err(BrowserError::Io(
                "HTTPS filter list download failed".to_string(),
            ));
        }

        let body = String::from_utf8(output.stdout)
            .map_err(|e| BrowserError::Io(format!("Filter list is not valid UTF-8: {e}")))?;
        self.save_and_load_filter_list(save_path, &body)
    }

    pub fn save_and_load_filter_list(
        &self,
        save_path: &Path,
        filter_txt: &str,
    ) -> Result<usize, BrowserError> {
        write_atomic_no_follow(save_path, filter_txt.as_bytes(), 0o600)?;
        self.load_additional_rules_text(filter_txt);
        Ok(self.rule_counts().0)
    }
}

fn normalize_host_input(raw: &str) -> Result<String, BrowserError> {
    let trimmed = raw.trim();
    if let Some(host) = extract_lower_host(trimmed) {
        return Ok(host);
    }
    let clean = trimmed.trim_matches('.').to_ascii_lowercase();
    if clean.is_empty()
        || clean.len() > 253
        || !clean.contains('.')
        || clean
            .bytes()
            .any(|b| !(b.is_ascii_alphanumeric() || b == b'.' || b == b'-'))
    {
        return Err(BrowserError::InvalidUrl(format!(
            "Invalid hostname '{raw}' for adblock allowlist"
        )));
    }
    Ok(clean)
}
