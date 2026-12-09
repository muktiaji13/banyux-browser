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
body {
  margin: 0;
  font-family: system-ui, -apple-system, "Segoe UI", Roboto, Ubuntu, Cantarell, sans-serif;
  background: var(--bg);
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
  margin: 24px auto;
  padding: 0 18px 42px;
}
.card {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: 12px;
  padding: 18px;
  margin-bottom: 16px;
}
.card h1, .card h2, .card h3 {
  margin-top: 0;
}
.hero-newtab {
  background: radial-gradient(circle at 50% 0%, var(--accent-soft), transparent 72%), var(--surface);
  border: 1px solid var(--border);
  border-radius: 16px;
  padding: 28px 22px 22px;
  margin-bottom: 18px;
  text-align: center;
}
.hero-title {
  margin: 0 0 6px;
  font-size: 24px;
  font-weight: 700;
  letter-spacing: 0.01em;
}
.hero-sub {
  margin: 0 0 18px;
  color: var(--muted);
  font-size: 13px;
}
.omnibox-pill {
  display: flex;
  align-items: center;
  gap: 8px;
  max-width: 680px;
  margin: 0 auto;
  background: var(--bg);
  border: 1px solid var(--border);
  border-radius: 999px;
  padding: 6px 8px 6px 18px;
}
.omnibox-pill:focus-within {
  border-color: var(--accent);
  box-shadow: 0 0 0 3px var(--accent-soft);
}
.omnibox-pill input[type="search"] {
  border: none;
  background: transparent;
  padding: 8px 4px;
  font-size: 15px;
  outline: none;
  flex: 1 1 auto;
}
.omnibox-pill input[type="search"]:focus-visible {
  outline: none;
}
.omnibox-pill button.primary {
  border-radius: 999px;
  padding: 9px 22px;
  font-size: 14px;
}
.badge-row {
  display: flex;
  flex-wrap: wrap;
  justify-content: center;
  gap: 8px;
  margin-top: 14px;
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
.speed-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(175px, 1fr));
  gap: 10px;
}
.speed-tile {
  display: flex;
  align-items: center;
  gap: 11px;
  padding: 11px 13px;
  background: var(--bg);
  border: 1px solid var(--border);
  border-radius: 10px;
  text-decoration: none;
  color: var(--text);
}
.speed-tile:hover,
.speed-tile:focus-visible {
  border-color: var(--accent);
  background: var(--surface-alt);
  outline: none;
}
.speed-icon {
  width: 34px;
  height: 34px;
  border-radius: 9px;
  background: var(--accent-soft);
  color: var(--accent-strong);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  font-weight: 700;
  font-size: 14px;
  flex-shrink: 0;
}
.speed-meta {
  min-width: 0;
}
.speed-name {
  font-weight: 600;
  font-size: 13px;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.speed-host {
  color: var(--muted);
  font-size: 11px;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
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
  border-collapse: collapse;
}
table.list th, table.list td {
  text-align: left;
  padding: 9px 6px;
  border-bottom: 1px solid var(--border);
  vertical-align: middle;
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
