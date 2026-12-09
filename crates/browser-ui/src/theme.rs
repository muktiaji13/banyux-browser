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
  --bg: #0f1419;
  --surface: #171f27;
  --surface-alt: #1f2a35;
  --border: #2c3a48;
  --text: #e6edf3;
  --muted: #93a4b5;
  --accent: #2ea043;
  --accent-strong: #3fb950;
  --danger: #f85149;
  --warn: #d29922;
}
html[data-theme="light"] {
  --bg: #f6f8fa;
  --surface: #ffffff;
  --surface-alt: #eef2f6;
  --border: #d0d7de;
  --text: #1f2328;
  --muted: #57606a;
  --accent: #1a7f37;
  --accent-strong: #116329;
  --danger: #cf222e;
  --warn: #9a6700;
}
@media (prefers-color-scheme: light) {
  html[data-theme="system"] {
    --bg: #f6f8fa;
    --surface: #ffffff;
    --surface-alt: #eef2f6;
    --border: #d0d7de;
    --text: #1f2328;
    --muted: #57606a;
    --accent: #1a7f37;
    --accent-strong: #116329;
    --danger: #cf222e;
    --warn: #9a6700;
  }
}
* { box-sizing: border-box; }
body {
  margin: 0;
  font-family: system-ui, -apple-system, "Segoe UI", Roboto, Ubuntu, Cantarell, sans-serif;
  background: var(--bg);
  color: var(--text);
  line-height: 1.45;
  font-size: 14px;
}
header.topbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 10px 18px;
  background: var(--surface);
  border-bottom: 1px solid var(--border);
}
.brand {
  font-weight: 700;
  letter-spacing: 0.02em;
  color: var(--text);
  text-decoration: none;
}
nav.navlinks {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
nav.navlinks a {
  color: var(--muted);
  text-decoration: none;
  padding: 5px 10px;
  border-radius: 6px;
  border: 1px solid transparent;
  font-size: 13px;
}
nav.navlinks a.active,
nav.navlinks a:hover,
nav.navlinks a:focus-visible {
  color: var(--text);
  background: var(--surface-alt);
  border-color: var(--border);
  outline: none;
}
main.container {
  max-width: 960px;
  margin: 22px auto;
  padding: 0 18px 36px;
}
.card {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: 8px;
  padding: 16px;
  margin-bottom: 16px;
}
.card h1, .card h2, .card h3 {
  margin-top: 0;
}
.notice {
  border-left: 4px solid var(--warn);
  background: var(--surface-alt);
  padding: 12px 14px;
  border-radius: 6px;
  margin-bottom: 16px;
}
.notice.private {
  border-left-color: var(--accent);
}
.notice.danger {
  border-left-color: var(--danger);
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
  border-radius: 6px;
  padding: 7px 10px;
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
  border-radius: 6px;
  padding: 7px 13px;
  font-size: 13px;
  cursor: pointer;
  text-decoration: none;
}
button.primary {
  background: var(--accent);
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
  padding: 8px 6px;
  border-bottom: 1px solid var(--border);
  vertical-align: middle;
}
.muted { color: var(--muted); font-size: 12px; }
code {
  background: var(--surface-alt);
  padding: 2px 5px;
  border-radius: 4px;
  font-size: 12px;
}
"#;
