// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use browser_common::error::BrowserError;
use std::fmt;
use std::fs::OpenOptions;
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::sync::atomic::{AtomicU64, Ordering};

static NONCE_FALLBACK_SEQ: AtomicU64 = AtomicU64::new(1);

const TRUSTED_BANYUX_PAGE_HOSTS: &[&str] = &[
    "newtab",
    "bookmarks",
    "history",
    "profiles",
    "settings",
    "downloads",
    "privacy",
    "extensions",
    "diagnostics",
    "about",
    "crash",
];

#[derive(Clone)]
pub struct CapabilityToken {
    hex: String,
}

impl fmt::Debug for CapabilityToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CapabilityToken([REDACTED])")
    }
}

fn read_urandom_bytes(buf: &mut [u8]) -> Result<(), BrowserError> {
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open("/dev/urandom")
        .map_err(|e| BrowserError::Io(format!("Failed opening /dev/urandom: {e}")))?;
    file.read_exact(buf)
        .map_err(|e| BrowserError::Io(format!("Failed reading /dev/urandom: {e}")))?;
    Ok(())
}

fn encode_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        let hi = char::from_digit((b >> 4) as u32, 16).unwrap_or('0');
        let lo = char::from_digit((b & 0x0f) as u32, 16).unwrap_or('0');
        out.push(hi);
        out.push(lo);
    }
    out
}

impl CapabilityToken {
    pub fn generate() -> Result<Self, BrowserError> {
        let mut raw = [0u8; 32];
        read_urandom_bytes(&mut raw)?;
        Ok(Self {
            hex: encode_hex(&raw),
        })
    }

    pub fn from_hex_checked(hex: &str) -> Result<Self, BrowserError> {
        if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(BrowserError::CsrfRejected);
        }
        Ok(Self {
            hex: hex.to_ascii_lowercase(),
        })
    }

    pub fn as_hex(&self) -> &str {
        &self.hex
    }
}

pub fn generate_csp_nonce() -> String {
    let mut raw = [0u8; 16];
    if read_urandom_bytes(&mut raw).is_ok() {
        encode_hex(&raw)
    } else {
        let seq = NONCE_FALLBACK_SEQ.fetch_add(1, Ordering::Relaxed);
        format!("{:016x}{:016x}", std::process::id(), seq)
    }
}

pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    let mut diff = a.len() ^ b.len();
    let max_len = a.len().max(b.len());
    for idx in 0..max_len {
        let x = a.get(idx).copied().unwrap_or(0);
        let y = b.get(idx).copied().unwrap_or(0);
        diff |= (x ^ y) as usize;
    }
    diff == 0
}

pub fn is_trusted_banyux_origin(raw: &str) -> bool {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    let Some(after_scheme) = lower.strip_prefix("banyux://") else {
        return false;
    };
    if after_scheme.is_empty() || after_scheme.contains('@') {
        return false;
    }
    let host_end = after_scheme
        .find(['/', '?', '#', ':'])
        .unwrap_or(after_scheme.len());
    let host = &after_scheme[..host_end];
    TRUSTED_BANYUX_PAGE_HOSTS.contains(&host)
}

fn is_valid_banyux_api_url(raw: &str) -> bool {
    let lower = raw.trim().to_ascii_lowercase();
    let without_frag = lower.split_once('#').map(|(b, _)| b).unwrap_or(&lower);
    let without_query = without_frag
        .split_once('?')
        .map(|(b, _)| b)
        .unwrap_or(without_frag);
    let Some(after_scheme) = without_query.strip_prefix("banyux://") else {
        return false;
    };
    if after_scheme.is_empty() || after_scheme.contains('@') {
        return false;
    }
    let Some((host, raw_path)) = after_scheme.split_once('/') else {
        return false;
    };
    let clean_path = raw_path.trim_matches('/');
    if host == "api" {
        return !clean_path.is_empty();
    }
    if TRUSTED_BANYUX_PAGE_HOSTS.contains(&host) {
        if let Some(sub) = clean_path.strip_prefix("api/") {
            return !sub.trim_matches('/').is_empty();
        }
    }
    false
}

pub fn verify_banyux_api_request(
    method: &str,
    url: &str,
    frame_origin: Option<&str>,
    referrer: Option<&str>,
    header_token: Option<&str>,
    expected: &CapabilityToken,
) -> Result<(), BrowserError> {
    if !method.eq_ignore_ascii_case("POST") && !method.eq_ignore_ascii_case("GET") {
        return Err(BrowserError::CsrfRejected);
    }
    if !is_valid_banyux_api_url(url) {
        return Err(BrowserError::CsrfRejected);
    }

    let mut saw_trusted_source = false;

    if let Some(fo) = frame_origin {
        if !fo.trim().is_empty() {
            if !is_trusted_banyux_origin(fo) {
                return Err(BrowserError::CsrfRejected);
            }
            saw_trusted_source = true;
        }
    }

    if let Some(rf) = referrer {
        if !rf.trim().is_empty() {
            if !is_trusted_banyux_origin(rf) {
                return Err(BrowserError::CsrfRejected);
            }
            saw_trusted_source = true;
        }
    }

    if !saw_trusted_source {
        return Err(BrowserError::CsrfRejected);
    }

    let Some(provided) = header_token else {
        return Err(BrowserError::CsrfRejected);
    };
    let clean_provided = provided.trim();
    if clean_provided.len() != 64
        || !constant_time_eq(clean_provided.as_bytes(), expected.as_hex().as_bytes())
    {
        return Err(BrowserError::CsrfRejected);
    }

    Ok(())
}
