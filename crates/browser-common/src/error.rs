// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrowserError {
    RootForbidden,
    SandboxUnavailable(String),
    UnsafePath(String),
    InvalidProfileSlug(String),
    InvalidUrl(String),
    InvalidSearchTemplate(String),
    ForbiddenProtocol(String),
    CsrfRejected,
    Storage(String),
    Engine(String),
    Io(String),
}

impl fmt::Display for BrowserError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RootForbidden => write!(
                f,
                "Refusing to run BANYUX Browser as root (UID 0). Run as a regular desktop user."
            ),
            Self::SandboxUnavailable(msg) => {
                write!(f, "Linux Chromium sandbox unavailable: {msg}")
            }
            Self::UnsafePath(msg) => write!(f, "Unsafe filesystem path rejected: {msg}"),
            Self::InvalidProfileSlug(slug) => write!(
                f,
                "Invalid profile slug '{slug}': must match [a-z0-9][a-z0-9_-]{{0,31}}"
            ),
            Self::InvalidUrl(msg) => write!(f, "Invalid URL: {msg}"),
            Self::InvalidSearchTemplate(msg) => write!(f, "Invalid search template: {msg}"),
            Self::ForbiddenProtocol(msg) => write!(f, "Forbidden protocol: {msg}"),
            Self::CsrfRejected => write!(
                f,
                "Rejected unauthorized internal API request (origin or capability token mismatch)"
            ),
            Self::Storage(msg) => write!(f, "Storage error: {msg}"),
            Self::Engine(msg) => write!(f, "Browser engine error: {msg}"),
            Self::Io(msg) => write!(f, "I/O error: {msg}"),
        }
    }
}

impl std::error::Error for BrowserError {}

impl From<std::io::Error> for BrowserError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err.to_string())
    }
}
