// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use crate::config::{AppConfig, SearchEnginePreset};
use std::net::{Ipv4Addr, Ipv6Addr};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OmniboxResolution {
    NavigateUrl(String),
    SearchQuery { query: String, target_url: String },
    BlockedScheme(String),
}

fn has_blocked_scheme(lower: &str) -> Option<&'static str> {
    [
        "javascript:",
        "vbscript:",
        "data:",
        "blob:",
        "filesystem:",
        "jar:",
        "view-source:javascript:",
        "view-source:data:",
    ]
    .into_iter()
    .find(|scheme| lower.starts_with(scheme))
}

fn split_host_port_and_rest(input: &str) -> (&str, Option<u16>, &str) {
    let split_idx = input.find(['/', '?', '#']).unwrap_or(input.len());
    let authority = &input[..split_idx];
    let rest = &input[split_idx..];

    if let Some(stripped) = authority.strip_prefix('[') {
        if let Some(end_bracket) = stripped.find(']') {
            let ipv6_host = &authority[..=end_bracket + 1];
            let after_bracket = &stripped[end_bracket + 1..];
            if let Some(port_str) = after_bracket.strip_prefix(':') {
                if let Ok(port) = port_str.parse::<u16>() {
                    return (ipv6_host, Some(port), rest);
                }
            } else if after_bracket.is_empty() {
                return (ipv6_host, None, rest);
            }
        }
    }

    if let Some((host, port_str)) = authority.rsplit_once(':') {
        if !host.contains(':') {
            if let Ok(port) = port_str.parse::<u16>() {
                return (host, Some(port), rest);
            }
        }
    }

    (authority, None, rest)
}

fn is_local_or_ip_host(host: &str) -> Option<bool> {
    if host.eq_ignore_ascii_case("localhost") || host.ends_with(".localhost") {
        return Some(true);
    }
    if host.parse::<Ipv4Addr>().is_ok() {
        return Some(true);
    }
    if let Some(inner) = host.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        if inner.parse::<Ipv6Addr>().is_ok() {
            return Some(true);
        }
    }
    None
}

fn looks_like_valid_domain_host(host: &str) -> bool {
    if host.is_empty() || host.len() > 253 || !host.contains('.') {
        return false;
    }
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    for label in &labels {
        if label.is_empty()
            || label.len() > 63
            || label.starts_with('-')
            || label.ends_with('-')
            || !label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return false;
        }
    }
    let Some(tld) = labels.last() else {
        return false;
    };
    tld.len() >= 2 && (tld.bytes().all(|b| b.is_ascii_alphabetic()) || tld.starts_with("xn--"))
}

pub fn classify_omnibox_input(raw: &str, cfg: &AppConfig) -> OmniboxResolution {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return OmniboxResolution::NavigateUrl("banyux://newtab".to_string());
    }

    if let Some(forced_query) = trimmed.strip_prefix('?') {
        let q = forced_query.trim();
        let query = if q.is_empty() { "?" } else { q }.to_string();
        let target_url = cfg.search_url_for_query(&query);
        return OmniboxResolution::SearchQuery { query, target_url };
    }

    let lower = trimmed.to_ascii_lowercase();
    if let Some(scheme) = has_blocked_scheme(&lower) {
        return OmniboxResolution::BlockedScheme(scheme.to_string());
    }

    if trimmed
        .chars()
        .any(|c| c.is_control() || c.is_ascii_whitespace())
    {
        return OmniboxResolution::SearchQuery {
            query: trimmed.to_string(),
            target_url: cfg.search_url_for_query(trimmed),
        };
    }

    if lower == "about:blank" {
        return OmniboxResolution::NavigateUrl("about:blank".to_string());
    }

    for allowed_scheme in ["https://", "http://", "banyux://", "chrome://"] {
        if lower.starts_with(allowed_scheme) {
            let after = &trimmed[allowed_scheme.len()..];
            if !after.is_empty() {
                return OmniboxResolution::NavigateUrl(trimmed.to_string());
            }
        }
    }

    let (host, port, _rest) = split_host_port_and_rest(trimmed);
    if is_local_or_ip_host(host) == Some(true) {
        return OmniboxResolution::NavigateUrl(format!("http://{trimmed}"));
    }

    if looks_like_valid_domain_host(host)
        || (port.is_some() && !host.is_empty() && !host.contains('/'))
    {
        let scheme = if cfg.https_first { "https" } else { "http" };
        return OmniboxResolution::NavigateUrl(format!("{scheme}://{trimmed}"));
    }

    OmniboxResolution::SearchQuery {
        query: trimmed.to_string(),
        target_url: cfg.search_url_for_query(trimmed),
    }
}

fn percent_decode_form_value(encoded: &str) -> String {
    let bytes = encoded.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hi = (bytes[i + 1] as char).to_digit(16);
                let lo = (bytes[i + 2] as char).to_digit(16);
                if let (Some(h), Some(l)) = (hi, lo) {
                    out.push(((h << 4) | l) as u8);
                    i += 3;
                } else {
                    out.push(bytes[i]);
                    i += 1;
                }
            }
            other => {
                out.push(other);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn rewrite_chromium_omnibox_search(
    nav_url: &str,
    is_generated_transition: bool,
    cfg: &AppConfig,
) -> Option<String> {
    if !is_generated_transition || cfg.default_search_engine == SearchEnginePreset::Google {
        return None;
    }

    let after_scheme = nav_url
        .strip_prefix("https://")
        .or_else(|| nav_url.strip_prefix("http://"))?;
    let (host_and_path, query_and_frag) = after_scheme.split_once('?')?;
    let (host, path) = host_and_path.split_once('/')?;

    let is_google_search_host =
        host.eq_ignore_ascii_case("www.google.com") || host.eq_ignore_ascii_case("google.com");
    if !is_google_search_host || path != "search" {
        return None;
    }

    let query_part = query_and_frag
        .split_once('#')
        .map(|(q, _)| q)
        .unwrap_or(query_and_frag);

    for pair in query_part.split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        if k == "q" {
            let decoded = percent_decode_form_value(v);
            let trimmed = decoded.trim();
            if !trimmed.is_empty() {
                return Some(cfg.search_url_for_query(trimmed));
            }
        }
    }

    None
}
