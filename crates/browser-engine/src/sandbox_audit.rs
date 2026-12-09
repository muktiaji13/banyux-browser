// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RendererSandboxReport {
    pub pid: u32,
    pub process_type: String,
    pub seccomp_mode: u32,
    pub real_uid: u32,
    pub rss_kib: u64,
    pub pss_kib: u64,
}

fn parse_ppid_from_proc_stat(raw: &str) -> Option<u32> {
    // Format: "<pid> (<comm with possible spaces/parens>) <state> <ppid> ..."
    let close_paren = raw.rfind(')')?;
    let after = raw.get(close_paren + 1..)?.trim_start();
    let mut fields = after.split_whitespace();
    let _state = fields.next()?;
    fields.next()?.parse::<u32>().ok()
}

pub fn read_pid_rss_and_pss_kib(pid: u32) -> (u64, u64) {
    let status_path = format!("/proc/{pid}/status");
    let mut rss_kib = 0u64;
    if let Ok(status_txt) = fs::read_to_string(status_path) {
        for line in status_txt.lines() {
            if let Some(rest) = line.strip_prefix("VmRSS:") {
                if let Some(num) = rest.split_whitespace().next() {
                    rss_kib = num.parse::<u64>().unwrap_or(0);
                }
                break;
            }
        }
    }

    let smaps_path = format!("/proc/{pid}/smaps_rollup");
    let mut pss_kib = rss_kib;
    if let Ok(smaps_txt) = fs::read_to_string(smaps_path) {
        for line in smaps_txt.lines() {
            if let Some(rest) = line.strip_prefix("Pss:") {
                if let Some(num) = rest.split_whitespace().next() {
                    if let Ok(parsed) = num.parse::<u64>() {
                        pss_kib = parsed;
                    }
                }
                break;
            }
        }
    }

    (rss_kib, pss_kib)
}

fn read_seccomp_and_uid(pid: u32) -> Option<(u32, u32)> {
    let status_txt = fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    let mut seccomp: Option<u32> = None;
    let mut real_uid: Option<u32> = None;
    for line in status_txt.lines() {
        if let Some(rest) = line.strip_prefix("Seccomp:") {
            seccomp = rest.trim().parse::<u32>().ok();
        } else if let Some(rest) = line.strip_prefix("Uid:") {
            real_uid = rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse::<u32>().ok());
        }
    }
    Some((seccomp.unwrap_or(0), real_uid?))
}

pub fn parse_chromium_process_type_from_cmdline(raw: &[u8]) -> Option<String> {
    if raw.is_empty() {
        return None;
    }
    for segment in raw.split(|&b| b == 0) {
        if segment.is_empty() {
            continue;
        }
        let text = String::from_utf8_lossy(segment);
        if let Some(val) = text.strip_prefix("--type=") {
            let trimmed = val.split_whitespace().next().unwrap_or("");
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
        for token in text.split_whitespace() {
            if let Some(val) = token.strip_prefix("--type=") {
                if !val.is_empty() {
                    return Some(val.to_string());
                }
            }
        }
    }
    None
}

fn extract_chromium_process_type(pid: u32) -> Option<String> {
    let raw = fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    parse_chromium_process_type_from_cmdline(&raw)
}

pub fn inspect_process_tree_sandboxes(main_pid: u32) -> Vec<RendererSandboxReport> {
    let proc_dir = Path::new("/proc");
    let Ok(entries) = fs::read_dir(proc_dir) else {
        return Vec::new();
    };

    let mut children_by_ppid: HashMap<u32, Vec<u32>> = HashMap::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        let Ok(pid) = name_str.parse::<u32>() else {
            continue;
        };
        if let Ok(stat_raw) = fs::read_to_string(format!("/proc/{pid}/stat")) {
            if let Some(ppid) = parse_ppid_from_proc_stat(&stat_raw) {
                children_by_ppid.entry(ppid).or_default().push(pid);
            }
        }
    }

    let mut descendants = Vec::new();
    let mut visited = HashSet::new();
    let mut queue = VecDeque::new();
    visited.insert(main_pid);
    queue.push_back(main_pid);

    while let Some(cur) = queue.pop_front() {
        if let Some(kids) = children_by_ppid.get(&cur) {
            for &kid in kids {
                if visited.insert(kid) {
                    descendants.push(kid);
                    queue.push_back(kid);
                }
            }
        }
    }

    let mut reports = Vec::new();
    for pid in descendants {
        let Some(process_type) = extract_chromium_process_type(pid) else {
            continue;
        };
        let Some((seccomp_mode, real_uid)) = read_seccomp_and_uid(pid) else {
            continue;
        };
        let (rss_kib, pss_kib) = read_pid_rss_and_pss_kib(pid);
        reports.push(RendererSandboxReport {
            pid,
            process_type,
            seccomp_mode,
            real_uid,
            rss_kib,
            pss_kib,
        });
    }
    reports.sort_by_key(|a| a.pid);
    reports
}

#[cfg(test)]
mod tests {
    use super::{parse_chromium_process_type_from_cmdline, parse_ppid_from_proc_stat};

    #[test]
    fn parses_ppid_with_parens_and_spaces_in_comm() {
        let stat = "415425 (banyux-helper (1)) S 415287 415282 415282 0 -1 4194560";
        assert_eq!(parse_ppid_from_proc_stat(stat), Some(415287));
    }

    #[test]
    fn parses_both_execve_and_zygote_setproctitle_cmdlines() {
        let execve_cmd = b"/usr/lib/banyux-browser/banyux-browser-helper\0--type=utility\0--utility-sub-type=network.mojom.NetworkService\0";
        assert_eq!(
            parse_chromium_process_type_from_cmdline(execve_cmd).as_deref(),
            Some("utility")
        );

        let zygote_forked_cmd = b"/usr/lib/banyux-browser/banyux-browser-helper --type=renderer --change-stack-guard-on-fork=enable --lang=en-US\0\0\0";
        assert_eq!(
            parse_chromium_process_type_from_cmdline(zygote_forked_cmd).as_deref(),
            Some("renderer")
        );
    }
}
