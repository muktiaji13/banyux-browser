// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use browser_common::config::ThemeMode;

pub fn theme_attr(mode: ThemeMode) -> &'static str {
    match mode {
        ThemeMode::System => "system",
        ThemeMode::Dark => "dark",
        ThemeMode::Light => "light",
    }
}

pub const BANYUX_BASE_CSS: &str = r#"
:root {
  --bg: #0B1220;
  --surface: #111827;
  --surface-alt: #1E293B;
  --border: #1F2A44;
  --text: #F8FAFC;
  --muted: #94A3B8;
  --accent: #0EA5E9;
  --accent-strong: #38BDF8;
  --accent-soft: rgba(14, 165, 233, 0.15);
  --danger: #EF4444;
  --warn: #F59E0B;
}
html[data-theme="light"] {
  --bg: #F1F5F9;
  --surface: #FFFFFF;
  --surface-alt: #E2E8F0;
  --border: #CBD5E1;
  --text: #0F172A;
  --muted: #475569;
  --accent: #0284C7;
  --accent-strong: #0EA5E9;
  --accent-soft: rgba(2, 132, 199, 0.12);
  --danger: #DC2626;
  --warn: #D97706;
}
@media (prefers-color-scheme: light) {
  html[data-theme="system"] {
    --bg: #F1F5F9;
    --surface: #FFFFFF;
    --surface-alt: #E2E8F0;
    --border: #CBD5E1;
    --text: #0F172A;
    --muted: #475569;
    --accent: #0284C7;
    --accent-strong: #0EA5E9;
    --accent-soft: rgba(2, 132, 199, 0.12);
    --danger: #DC2626;
    --warn: #D97706;
  }
}
* { box-sizing: border-box; }
::-webkit-scrollbar {
  width: 8px;
  height: 8px;
}
::-webkit-scrollbar-track {
  background: var(--bg);
}
::-webkit-scrollbar-thumb {
  background: #1E3A5F;
  border-radius: 999px;
}
::-webkit-scrollbar-thumb:hover {
  background: var(--accent);
}
html {
  height: 100%;
}
body {
  margin: 0;
  min-height: 100%;
  font-family: system-ui, -apple-system, "Segoe UI", Roboto, Ubuntu, Cantarell, sans-serif;
  background: radial-gradient(ellipse 70% 42% at 50% 0%, rgba(14, 165, 233, 0.16), transparent 72%) no-repeat, var(--bg);
  color: var(--text);
  line-height: 1.5;
  font-size: 14px;
}
a {
  color: var(--accent-strong);
}
header.topbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 10px 20px;
  background: var(--surface);
  border-bottom: 1px solid var(--border);
}
.brand {
  display: inline-flex;
  align-items: center;
  gap: 9px;
  font-weight: 700;
  font-size: 15px;
  letter-spacing: 0.02em;
  color: var(--text);
  text-decoration: none;
}
.brand-dot {
  width: 11px;
  height: 11px;
  border-radius: 999px;
  background: linear-gradient(135deg, var(--accent-strong), var(--accent));
  box-shadow: 0 0 10px var(--accent-soft);
}
nav.navlinks {
  display: flex;
  flex-wrap: wrap;
  gap: 5px;
}
nav.navlinks a {
  color: var(--muted);
  text-decoration: none;
  padding: 5px 11px;
  border-radius: 7px;
  border: 1px solid transparent;
  font-size: 13px;
  font-weight: 500;
}
nav.navlinks a:hover,
nav.navlinks a:focus-visible {
  color: var(--text);
  background: var(--surface-alt);
  border-color: var(--border);
  outline: none;
}
nav.navlinks a.active {
  color: var(--accent-strong);
  background: var(--accent-soft);
  border-color: var(--accent);
}
main.container {
  max-width: 1000px;
  margin: 0 auto;
  padding: 24px 18px 42px;
}
.card {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: 12px;
  padding: 18px;
  margin-bottom: 16px;
  overflow: hidden;
}
.card h1, .card h2, .card h3 {
  margin-top: 0;
}
.ff-home {
  max-width: 760px;
  margin: 0 auto;
  padding: 6vh 12px 28px;
  text-align: center;
}
.ff-brand {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 13px;
  margin-bottom: 28px;
}
.ff-brand-mark {
  width: 42px;
  height: 42px;
  flex-shrink: 0;
  filter: drop-shadow(0 4px 14px rgba(14, 165, 233, 0.32));
}
.ff-brand-word {
  font-size: 27px;
  font-weight: 750;
  letter-spacing: 0.04em;
  color: var(--text);
}
.ff-brand-tag {
  font-size: 11px;
  font-weight: 600;
  letter-spacing: 0.08em;
  text-transform: uppercase;
  padding: 2px 8px;
  border-radius: 999px;
  background: var(--accent-soft);
  color: var(--accent-strong);
  border: 1px solid rgba(56, 189, 248, 0.28);
}
.ff-search-bar {
  display: flex;
  align-items: center;
  gap: 10px;
  max-width: 620px;
  margin: 0 auto;
  background: var(--surface);
  border: 1px solid #1E3A5F;
  border-radius: 14px;
  padding: 7px 9px 7px 16px;
  box-shadow: 0 10px 28px rgba(3, 8, 20, 0.42);
  transition: border-color 0.15s ease, box-shadow 0.15s ease;
}
.ff-search-bar:focus-within {
  border-color: var(--accent-strong);
  box-shadow: 0 10px 30px rgba(3, 8, 20, 0.5), 0 0 0 3px rgba(14, 165, 233, 0.22);
}
.ff-search-icon {
  width: 18px;
  height: 18px;
  color: var(--accent-strong);
  flex-shrink: 0;
}
.ff-search-bar input[type="search"] {
  border: none;
  background: transparent;
  color: var(--text);
  padding: 8px 4px;
  font-size: 15px;
  outline: none;
  flex: 1 1 auto;
}
.ff-search-bar input[type="search"]:focus-visible {
  outline: none;
}
.ff-search-submit {
  width: 34px;
  height: 34px;
  padding: 0;
  border-radius: 10px;
  border: 1px solid transparent;
  background: var(--accent-soft);
  color: var(--accent-strong);
  flex-shrink: 0;
}
.ff-search-submit:hover {
  background: var(--accent);
  color: #ffffff;
}
.ff-shortcuts {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(76px, 1fr));
  gap: 14px 10px;
  max-width: 720px;
  margin: 36px auto 0;
}
.ff-tile {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 9px;
  padding: 10px 4px;
  border-radius: 12px;
  text-decoration: none;
  color: var(--text);
  transition: background 0.14s ease, transform 0.14s ease;
}
.ff-tile:hover,
.ff-tile:focus-visible {
  background: rgba(30, 41, 59, 0.55);
  transform: translateY(-2px);
  outline: none;
}
.ff-tile-box {
  width: 54px;
  height: 54px;
  border-radius: 14px;
  background: var(--surface);
  border: 1px solid #1C2E4A;
  box-shadow: 0 6px 16px rgba(3, 8, 20, 0.34);
  color: var(--accent-strong);
  display: flex;
  align-items: center;
  justify-content: center;
  transition: border-color 0.14s ease, box-shadow 0.14s ease;
}
.ff-tile:hover .ff-tile-box,
.ff-tile:focus-visible .ff-tile-box {
  border-color: var(--accent);
  box-shadow: 0 8px 20px rgba(14, 165, 233, 0.22);
}
.ff-tile-box svg {
  width: 24px;
  height: 24px;
}
.ff-tile-label {
  font-size: 12px;
  font-weight: 500;
  color: var(--muted);
  max-width: 84px;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.ff-tile:hover .ff-tile-label {
  color: var(--text);
}
.ff-recent-sec {
  max-width: 720px;
  margin: 38px auto 0;
  text-align: left;
}
.ff-sec-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 10px;
}
.ff-sec-title {
  font-size: 12px;
  font-weight: 600;
  letter-spacing: 0.05em;
  text-transform: uppercase;
  color: var(--muted);
  margin: 0;
}
.ff-sec-link {
  font-size: 12px;
  color: var(--accent-strong);
  text-decoration: none;
}
.ff-chip-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(210px, 1fr));
  gap: 8px;
}
.ff-chip {
  display: flex;
  align-items: center;
  gap: 9px;
  padding: 9px 12px;
  border-radius: 10px;
  background: rgba(17, 24, 39, 0.72);
  border: 1px solid var(--border);
  text-decoration: none;
  color: var(--text);
  font-size: 13px;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.ff-chip:hover {
  border-color: var(--accent);
  background: var(--surface-alt);
}
.ff-chip-dot {
  width: 7px;
  height: 7px;
  border-radius: 999px;
  background: var(--accent-strong);
  flex-shrink: 0;
}
.badge {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 3px 10px;
  border-radius: 999px;
  font-size: 12px;
  font-weight: 500;
  background: var(--accent-soft);
  color: var(--accent-strong);
  border: 1px solid var(--border);
}
.split-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(300px, 1fr));
  gap: 16px;
}
.notice {
  border-left: 4px solid var(--accent);
  background: var(--surface-alt);
  padding: 12px 14px;
  border-radius: 8px;
  margin-bottom: 16px;
}
.notice.private {
  border-left-color: var(--accent-strong);
}
.notice.danger {
  border-left-color: var(--danger);
}
.warn {
  border-left: 4px solid var(--warn);
  background: var(--surface-alt);
  padding: 10px 13px;
  border-radius: 8px;
}
.row {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  align-items: center;
  margin-bottom: 10px;
}
input[type="text"], input[type="url"], input[type="search"], select, textarea {
  background: var(--bg);
  color: var(--text);
  border: 1px solid var(--border);
  border-radius: 8px;
  padding: 8px 11px;
  font-size: 14px;
  flex: 1 1 220px;
}
input:focus-visible, select:focus-visible, textarea:focus-visible, button:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 1px;
}
button, .btn {
  background: var(--surface-alt);
  color: var(--text);
  border: 1px solid var(--border);
  border-radius: 8px;
  padding: 7px 14px;
  font-size: 13px;
  font-weight: 500;
  cursor: pointer;
  text-decoration: none;
  display: inline-flex;
  align-items: center;
  justify-content: center;
}
button:hover, .btn:hover {
  border-color: var(--accent);
}
button.primary, .btn.primary {
  background: linear-gradient(135deg, var(--accent-strong), var(--accent));
  border-color: var(--accent);
  color: #ffffff;
  font-weight: 600;
}
button.danger {
  border-color: var(--danger);
  color: var(--danger);
}
table.list {
  width: 100%;
  table-layout: fixed;
  border-collapse: collapse;
}
table.list th.col-num {
  width: 92px;
}
table.list th.col-act {
  width: 112px;
}
table.list th.col-med {
  width: 165px;
}
table.list th.col-wide-act {
  width: 215px;
}
.flex-title {
  margin: 0;
  flex: 1 1 auto;
}
.brand-about-mark {
  width: 56px;
  height: 56px;
}
table.list th, table.list td {
  text-align: left;
  padding: 9px 6px;
  border-bottom: 1px solid var(--border);
  vertical-align: middle;
  overflow: hidden;
  text-overflow: ellipsis;
}
.trunc-line {
  display: block;
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
ul.clean-list {
  list-style: none;
  padding: 0;
  margin: 0;
}
ul.clean-list li {
  padding: 7px 0;
  border-bottom: 1px solid var(--border);
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 10px;
}
ul.clean-list li:last-child {
  border-bottom: none;
}
.muted { color: var(--muted); font-size: 12px; }
code {
  background: var(--surface-alt);
  padding: 2px 6px;
  border-radius: 5px;
  font-size: 12px;
}
"#;
