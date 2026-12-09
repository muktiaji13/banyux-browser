// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExternalProtocolAction {
    Block(String),
    PromptOrCheckPermission {
        scheme: String,
        sanitized_uri: String,
    },
}

const INTERNAL_OR_WEB_SCHEMES: &[&str] = &[
    "http",
    "https",
    "banyux",
    "about",
    "chrome",
    "chrome-extension",
    "devtools",
    "ws",
    "wss",
];

const FORBIDDEN_EXTERNAL_SCHEMES: &[&str] = &[
    "javascript",
    "vbscript",
    "data",
    "blob",
    "file",
    "filesystem",
    "jar",
    "view-source",
];

pub fn evaluate_external_protocol(
    uri: &str,
    _initiator_origin: Option<&str>,
) -> ExternalProtocolAction {
    if uri.is_empty() || uri.len() > 2048 || uri.starts_with('-') {
        return ExternalProtocolAction::Block(
            "Empty, oversized, or option-prefixed URI rejected".to_string(),
        );
    }

    if uri
        .chars()
        .any(|c| c.is_control() || c == '\u{7f}' || c.is_ascii_whitespace())
    {
        return ExternalProtocolAction::Block(
            "Control characters or raw whitespace in external protocol URI rejected".to_string(),
        );
    }

    let Some((raw_scheme, rest)) = uri.split_once(':') else {
        return ExternalProtocolAction::Block("URI has no scheme separator".to_string());
    };
    if raw_scheme.is_empty() || raw_scheme.len() > 32 {
        return ExternalProtocolAction::Block("Invalid scheme length".to_string());
    }

    let scheme_bytes = raw_scheme.as_bytes();
    if !scheme_bytes[0].is_ascii_alphabetic()
        || !scheme_bytes[1..]
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
    {
        return ExternalProtocolAction::Block("Invalid RFC 3986 scheme characters".to_string());
    }

    let scheme = raw_scheme.to_ascii_lowercase();
    if INTERNAL_OR_WEB_SCHEMES.contains(&scheme.as_str()) {
        return ExternalProtocolAction::Block(format!(
            "Scheme '{scheme}' is handled internally by the browser engine"
        ));
    }
    if FORBIDDEN_EXTERNAL_SCHEMES.contains(&scheme.as_str()) {
        return ExternalProtocolAction::Block(format!(
            "Scheme '{scheme}' is forbidden for external execution"
        ));
    }

    let payload = rest.strip_prefix("//").unwrap_or(rest);
    if payload.is_empty() || payload.starts_with('-') {
        return ExternalProtocolAction::Block(format!(
            "Rejected empty or CLI-option-prefixed payload in '{scheme}:' URI"
        ));
    }

    // Also guard the authority / recipient before '?' or '/' against leading '-'
    let head = payload.split(['/', '?', '#']).next().unwrap_or("");
    if head.starts_with('-') {
        return ExternalProtocolAction::Block(
            "Authority/recipient starts with CLI option prefix '-'".to_string(),
        );
    }

    ExternalProtocolAction::PromptOrCheckPermission {
        scheme,
        sanitized_uri: uri.to_string(),
    }
}
