// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProcessRole {
    BrowserMain,
    Renderer,
    GpuProcess,
    Utility,
    Zygote,
    HelperOther,
}

impl ProcessRole {
    pub fn from_type_flag(raw: &str) -> Self {
        match raw.trim() {
            "renderer" => Self::Renderer,
            "gpu-process" => Self::GpuProcess,
            "utility" => Self::Utility,
            "zygote" => Self::Zygote,
            _ => Self::HelperOther,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::BrowserMain => "browser-main",
            Self::Renderer => "renderer",
            Self::GpuProcess => "gpu-process",
            Self::Utility => "utility",
            Self::Zygote => "zygote",
            Self::HelperOther => "helper",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessMemoryEntry {
    pub pid: u32,
    pub role: ProcessRole,
    pub process_type: String,
    pub seccomp_mode: u32,
    pub real_uid: u32,
    pub rss_kib: u64,
    pub pss_kib: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessTreeSnapshot {
    pub main_pid: u32,
    pub total_processes: usize,
    pub renderer_processes: usize,
    pub all_renderers_seccomp_sandboxed: bool,
    pub total_rss_kib: u64,
    pub total_pss_kib: u64,
    pub entries: Vec<ProcessMemoryEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TabDiscardSignals {
    pub is_active: bool,
    pub is_pinned: bool,
    pub playing_audio: bool,
    pub capturing_media: bool,
    pub has_webrtc: bool,
    pub has_active_download: bool,
    pub has_unsaved_form: bool,
    pub pending_navigation: bool,
    pub recent_user_interaction_secs: u64,
    pub min_idle_secs_before_discard: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TabDiscardDecision {
    KeepResident { reason: &'static str },
    EligibleForConservativeDiscard,
}

pub fn evaluate_tab_discard(signals: &TabDiscardSignals) -> TabDiscardDecision {
    if signals.is_active {
        return TabDiscardDecision::KeepResident {
            reason: "active_foreground_tab",
        };
    }
    if signals.is_pinned {
        return TabDiscardDecision::KeepResident {
            reason: "pinned_tab",
        };
    }
    if signals.playing_audio {
        return TabDiscardDecision::KeepResident {
            reason: "audio_playback_active",
        };
    }
    if signals.capturing_media {
        return TabDiscardDecision::KeepResident {
            reason: "camera_or_microphone_capture_active",
        };
    }
    if signals.has_webrtc {
        return TabDiscardDecision::KeepResident {
            reason: "webrtc_peer_session_active",
        };
    }
    if signals.has_active_download {
        return TabDiscardDecision::KeepResident {
            reason: "active_download_in_progress",
        };
    }
    if signals.has_unsaved_form {
        return TabDiscardDecision::KeepResident {
            reason: "unsaved_form_state_present",
        };
    }
    if signals.pending_navigation {
        return TabDiscardDecision::KeepResident {
            reason: "pending_navigation_in_flight",
        };
    }
    let min_grace = signals.min_idle_secs_before_discard.max(300);
    if signals.recent_user_interaction_secs < min_grace {
        return TabDiscardDecision::KeepResident {
            reason: "recent_user_interaction_within_grace_window",
        };
    }
    TabDiscardDecision::EligibleForConservativeDiscard
}

fn parse_ppid_from_stat(raw: &str) -> Option<u32> {
    let close_paren = raw.rfind(')')?;
    let after = raw.get(close_paren + 1..)?.trim_start();
    let mut fields = after.split_whitespace();
    let _state = fields.next()?;
    fields.next()?.parse::<u32>().ok()
}

fn parse_process_type_from_cmdline(raw: &[u8]) -> Option<String> {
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

fn read_status_metrics(pid: u32) -> Option<(u32, u32, u64, u64)> {
    let status_txt = fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    let mut seccomp = 0u32;
    let mut real_uid: Option<u32> = None;
    let mut rss_kib = 0u64;

    for line in status_txt.lines() {
        if let Some(rest) = line.strip_prefix("Seccomp:") {
            seccomp = rest.trim().parse::<u32>().unwrap_or(0);
        } else if let Some(rest) = line.strip_prefix("Uid:") {
            real_uid = rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse::<u32>().ok());
        } else if let Some(rest) = line.strip_prefix("VmRSS:") {
            rss_kib = rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(0);
        }
    }

    let mut pss_kib = rss_kib;
    if let Ok(smaps_txt) = fs::read_to_string(format!("/proc/{pid}/smaps_rollup")) {
        for line in smaps_txt.lines() {
            if let Some(rest) = line.strip_prefix("Pss:") {
                if let Some(parsed) = rest
                    .split_whitespace()
                    .next()
                    .and_then(|v| v.parse::<u64>().ok())
                {
                    pss_kib = parsed;
                }
                break;
            }
        }
    }

    Some((seccomp, real_uid?, rss_kib, pss_kib))
}

pub fn sample_browser_process_tree(main_pid: u32) -> ProcessTreeSnapshot {
    let mut entries = Vec::new();

    if let Some((seccomp_mode, real_uid, rss_kib, pss_kib)) = read_status_metrics(main_pid) {
        entries.push(ProcessMemoryEntry {
            pid: main_pid,
            role: ProcessRole::BrowserMain,
            process_type: "browser-main".to_string(),
            seccomp_mode,
            real_uid,
            rss_kib,
            pss_kib,
        });
    }

    if let Ok(proc_entries) = fs::read_dir(Path::new("/proc")) {
        let mut children_by_ppid: HashMap<u32, Vec<u32>> = HashMap::new();
        for item in proc_entries.flatten() {
            let name = item.file_name();
            let Some(name_str) = name.to_str() else {
                continue;
            };
            let Ok(pid) = name_str.parse::<u32>() else {
                continue;
            };
            if let Ok(stat_raw) = fs::read_to_string(format!("/proc/{pid}/stat")) {
                if let Some(ppid) = parse_ppid_from_stat(&stat_raw) {
                    children_by_ppid.entry(ppid).or_default().push(pid);
                }
            }
        }

        let mut visited = HashSet::new();
        let mut queue = VecDeque::new();
        visited.insert(main_pid);
        queue.push_back(main_pid);

        let mut descendants = Vec::new();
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

        for pid in descendants {
            let Ok(cmdline) = fs::read(format!("/proc/{pid}/cmdline")) else {
                continue;
            };
            let Some(ptype) = parse_process_type_from_cmdline(&cmdline) else {
                continue;
            };
            let Some((seccomp_mode, real_uid, rss_kib, pss_kib)) = read_status_metrics(pid) else {
                continue;
            };
            entries.push(ProcessMemoryEntry {
                pid,
                role: ProcessRole::from_type_flag(&ptype),
                process_type: ptype,
                seccomp_mode,
                real_uid,
                rss_kib,
                pss_kib,
            });
        }
    }

    entries.sort_by_key(|e| e.pid);

    let renderers: Vec<&ProcessMemoryEntry> = entries
        .iter()
        .filter(|e| e.role == ProcessRole::Renderer)
        .collect();
    let renderer_processes = renderers.len();
    let all_renderers_seccomp_sandboxed = !renderers.is_empty()
        && renderers
            .iter()
            .all(|r| r.seccomp_mode == 2 && r.real_uid != 0);

    let total_rss_kib = entries.iter().map(|e| e.rss_kib).sum();
    let total_pss_kib = entries.iter().map(|e| e.pss_kib).sum();

    ProcessTreeSnapshot {
        main_pid,
        total_processes: entries.len(),
        renderer_processes,
        all_renderers_seccomp_sandboxed,
        total_rss_kib,
        total_pss_kib,
        entries,
    }
}
