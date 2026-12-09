// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use crate::error::BrowserError;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SandboxPreflightInputs {
    pub unprivileged_userns_clone: Option<u8>,
    pub max_user_namespaces: Option<u64>,
    pub apparmor_restrict_unprivileged_userns: Option<u8>,
    pub apparmor_userns_permitted: bool,
}

impl SandboxPreflightInputs {
    pub fn probe_host() -> Self {
        let unprivileged_userns_clone =
            read_sysctl_u8("/proc/sys/kernel/unprivileged_userns_clone");
        let max_user_namespaces = read_sysctl_u64("/proc/sys/user/max_user_namespaces");
        let apparmor_restrict_unprivileged_userns =
            read_sysctl_u8("/proc/sys/kernel/apparmor_restrict_unprivileged_userns");

        let apparmor_userns_permitted = if apparmor_restrict_unprivileged_userns == Some(1) {
            detect_apparmor_userns_mediation()
        } else {
            true
        };

        Self {
            unprivileged_userns_clone,
            max_user_namespaces,
            apparmor_restrict_unprivileged_userns,
            apparmor_userns_permitted,
        }
    }
}

fn read_sysctl_u8(path: &str) -> Option<u8> {
    fs::read_to_string(path).ok()?.trim().parse::<u8>().ok()
}

fn read_sysctl_u64(path: &str) -> Option<u64> {
    fs::read_to_string(path).ok()?.trim().parse::<u64>().ok()
}

pub fn evaluate_apparmor_mediation_for_exe(
    self_attr_current: Option<&str>,
    exe_path: Option<&Path>,
    loaded_profiles_text: Option<&str>,
    profile_file_exists: bool,
) -> bool {
    // 1. If the running process itself is actively under an AppArmor profile
    // (e.g. `banyux_browser (unconfined)`), the kernel has granted its `userns,` rule.
    if let Some(attr) = self_attr_current {
        let trimmed = attr.trim();
        if !trimmed.is_empty() && trimmed != "unconfined" {
            return true;
        }
    }

    let Some(exe) = exe_path else {
        return false;
    };
    let file_name = exe.file_name().and_then(|n| n.to_str()).unwrap_or("");

    // 2. If `banyux-browser-bin` or `banyux-browser-helper` itself is executing and its
    // `/proc/self/attr/apparmor/current` is still `"unconfined"`, then either the AppArmor
    // profile was never loaded into the kernel or this is an unconfined binary path outside
    // `/usr/lib/banyux-browser/`. Fail closed rather than trusting file existence on disk.
    if matches!(file_name, "banyux-browser-bin" | "banyux-browser-helper") {
        return false;
    }

    // 3. When the `/usr/bin/banyux-browser` CLI dispatcher probes preflight (`--doctor` /
    // `--status-json`), verify it is the installed `/usr/bin/banyux-browser` path paired
    // with `/etc/apparmor.d/banyux-browser`, and check `/sys/kernel/security/apparmor/profiles`
    // whenever readable.
    if exe != Path::new("/usr/bin/banyux-browser") || !profile_file_exists {
        return false;
    }

    if let Some(profiles_txt) = loaded_profiles_text {
        let has_main = profiles_txt
            .lines()
            .any(|l| l.trim_start().starts_with("banyux_browser "));
        let has_helper = profiles_txt
            .lines()
            .any(|l| l.trim_start().starts_with("banyux_browser_helper "));
        return has_main && has_helper;
    }

    true
}

fn detect_apparmor_userns_mediation() -> bool {
    let self_attr = fs::read_to_string("/proc/self/attr/apparmor/current").ok();
    let exe = std::env::current_exe().ok();
    let loaded_profiles = fs::read_to_string("/sys/kernel/security/apparmor/profiles").ok();
    let profile_exists = Path::new("/etc/apparmor.d/banyux-browser").is_file();

    evaluate_apparmor_mediation_for_exe(
        self_attr.as_deref(),
        exe.as_deref(),
        loaded_profiles.as_deref(),
        profile_exists,
    )
}

pub fn current_effective_uid() -> u32 {
    // SAFETY: `geteuid` is an async-signal-safe POSIX syscall taking no arguments.
    unsafe { libc::geteuid() }
}

pub fn verify_not_root_and_linux_sandbox(
    euid: u32,
    inputs: &SandboxPreflightInputs,
) -> Result<(), BrowserError> {
    if euid == 0 {
        return Err(BrowserError::RootForbidden);
    }

    if inputs.unprivileged_userns_clone == Some(0) {
        return Err(BrowserError::SandboxUnavailable(
            "kernel.unprivileged_userns_clone is 0. Enable unprivileged user namespaces (`sudo sysctl -w kernel.unprivileged_userns_clone=1`); BANYUX Browser never runs with the Linux Chromium sandbox disabled.".to_string(),
        ));
    }

    if inputs.max_user_namespaces == Some(0) {
        return Err(BrowserError::SandboxUnavailable(
            "user.max_user_namespaces is 0. Increase user.max_user_namespaces (`sudo sysctl -w user.max_user_namespaces=15000`); BANYUX Browser never runs with the Linux Chromium sandbox disabled.".to_string(),
        ));
    }

    if inputs.apparmor_restrict_unprivileged_userns == Some(1) && !inputs.apparmor_userns_permitted
    {
        return Err(BrowserError::SandboxUnavailable(
            "Ubuntu/BANYUX AppArmor restricts unprivileged user namespaces (`kernel.apparmor_restrict_unprivileged_userns=1`) and `/etc/apparmor.d/banyux-browser` is not active for this executable. Install `/etc/apparmor.d/banyux-browser` under `/usr/lib/banyux-browser/` and run `sudo apparmor_parser -r /etc/apparmor.d/banyux-browser`.".to_string(),
        ));
    }

    Ok(())
}
