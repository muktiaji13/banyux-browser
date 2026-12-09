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
/* === LAYER 1: PRIMITIVE TOKENS (BANYUX Executive Cobalt & Graphite Slate) === */
:root {
  --bx-slate-950: #131720;
  --bx-slate-925: #171C26;
  --bx-slate-900: #1B212E;
  --bx-slate-850: #202736;
  --bx-slate-800: #273042;
  --bx-slate-750: #2E384D;
  --bx-slate-700: #333E54;
  --bx-slate-500: #64748B;
  --bx-slate-400: #94A3B8;
  --bx-slate-200: #CBD5E1;
  --bx-slate-100: #E2E8F0;
  --bx-slate-50:  #F1F5F9;

  --bx-white:     #FFFFFF;
  --bx-light-50:  #F8FAFC;
  --bx-light-100: #F1F5F9;
  --bx-light-200: #E2E8F0;
  --bx-light-300: #CBD5E1;
  --bx-light-600: #475569;
  --bx-light-900: #0F172A;

  --bx-blue-700:  #1D4ED8;
  --bx-blue-600:  #2563EB;
  --bx-blue-500:  #3B82F6;
  --bx-blue-400:  #60A5FA;
  --bx-blue-300:  #93C5FD;
  --bx-indigo-400:#818CF8;

  --bx-red-600:   #DC2626;
  --bx-red-500:   #EF4444;
  --bx-amber-600: #D97706;
  --bx-amber-500: #F59E0B;

  --space-1: 4px;
  --space-2: 8px;
  --space-3: 12px;
  --space-4: 16px;
  --space-5: 20px;
  --space-6: 24px;
  --space-8: 32px;

  --radius-sm: 6px;
  --radius-md: 8px;
  --radius-lg: 12px;
  --radius-xl: 14px;
  --radius-pill: 999px;
}

/* === LAYER 2: SEMANTIC TOKENS === */
:root {
  --bg: var(--bx-slate-925);
  --bg-top: var(--bx-slate-900);
  --surface: var(--bx-slate-850);
  --surface-alt: var(--bx-slate-800);
  --surface-recessed: var(--bx-slate-950);
  --border: var(--bx-slate-750);
  --border-strong: var(--bx-slate-700);
  --text: var(--bx-slate-50);
  --text-secondary: var(--bx-slate-200);
  --muted: var(--bx-slate-400);
  --accent: var(--bx-blue-600);
  --accent-hover: var(--bx-blue-700);
  --accent-border: var(--bx-blue-500);
  --accent-strong: var(--bx-blue-400);
  --accent-soft: rgba(37, 99, 235, 0.16);
  --focus-ring: rgba(59, 130, 246, 0.24);
  --private-accent: var(--bx-indigo-400);
  --danger: var(--bx-red-500);
  --warn: var(--bx-amber-500);
  --shadow-card: 0 2px 10px rgba(7, 10, 18, 0.24);
  --shadow-elevated: 0 8px 24px rgba(7, 10, 18, 0.32);
}

html[data-theme="light"] {
  --bg: var(--bx-light-50);
  --bg-top: var(--bx-light-100);
  --surface: var(--bx-white);
  --surface-alt: var(--bx-light-100);
  --surface-recessed: var(--bx-white);
  --border: var(--bx-light-200);
  --border-strong: var(--bx-light-300);
  --text: var(--bx-light-900);
  --text-secondary: var(--bx-light-900);
  --muted: var(--bx-light-600);
  --accent: var(--bx-blue-600);
  --accent-hover: var(--bx-blue-700);
  --accent-border: var(--bx-blue-600);
  --accent-strong: var(--bx-blue-700);
  --accent-soft: rgba(37, 99, 235, 0.10);
  --focus-ring: rgba(37, 99, 235, 0.20);
  --private-accent: #4F46E5;
  --danger: var(--bx-red-600);
  --warn: var(--bx-amber-600);
  --shadow-card: 0 1px 4px rgba(15, 23, 42, 0.06);
  --shadow-elevated: 0 6px 20px rgba(15, 23, 42, 0.09);
}

@media (prefers-color-scheme: light) {
  html[data-theme="system"] {
    --bg: var(--bx-light-50);
    --bg-top: var(--bx-light-100);
    --surface: var(--bx-white);
    --surface-alt: var(--bx-light-100);
    --surface-recessed: var(--bx-white);
    --border: var(--bx-light-200);
    --border-strong: var(--bx-light-300);
    --text: var(--bx-light-900);
    --text-secondary: var(--bx-light-900);
    --muted: var(--bx-light-600);
    --accent: var(--bx-blue-600);
    --accent-hover: var(--bx-blue-700);
    --accent-border: var(--bx-blue-600);
    --accent-strong: var(--bx-blue-700);
    --accent-soft: rgba(37, 99, 235, 0.10);
    --focus-ring: rgba(37, 99, 235, 0.20);
    --private-accent: #4F46E5;
    --danger: var(--bx-red-600);
    --warn: var(--bx-amber-600);
    --shadow-card: 0 1px 4px rgba(15, 23, 42, 0.06);
    --shadow-elevated: 0 6px 20px rgba(15, 23, 42, 0.09);
  }
}

/* === LAYER 3: COMPONENT TOKENS & STYLES === */
:root {
  --card-bg: var(--surface);
  --card-border: var(--border);
  --card-radius: var(--radius-lg);
  --input-bg: var(--surface-recessed);
  --input-border: var(--border-strong);
  --btn-primary-bg: var(--accent);
  --btn-primary-hover: var(--accent-hover);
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
  background: var(--border-strong);
  border-radius: var(--radius-pill);
}
::-webkit-scrollbar-thumb:hover {
  background: var(--bx-slate-500);
}
html {
  height: 100%;
}
body {
  margin: 0;
  min-height: 100%;
  font-family: system-ui, -apple-system, "Segoe UI", Roboto, Ubuntu, Cantarell, sans-serif;
  background: linear-gradient(180deg, var(--bg-top) 0%, var(--bg) 220px, var(--bg) 100%);
  color: var(--text);
  line-height: 1.5;
  font-size: 14px;
  -webkit-font-smoothing: antialiased;
}
a {
  color: var(--accent-strong);
  text-decoration: none;
}
a:hover {
  text-decoration: underline;
}

header.topbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-3);
  padding: 11px 24px;
  background: var(--surface);
  border-bottom: 1px solid var(--border);
}
.brand {
  display: inline-flex;
  align-items: center;
  gap: 10px;
  font-weight: 650;
  font-size: 14.5px;
  letter-spacing: -0.01em;
  color: var(--text);
  text-decoration: none;
}
.brand:hover {
  text-decoration: none;
}
.brand-dot {
  width: 10px;
  height: 10px;
  border-radius: 3px;
  background: var(--accent);
}

main.container {
  max-width: 1000px;
  margin: 0 auto;
  padding: 28px 20px 48px;
}
.card {
  background: var(--card-bg);
  border: 1px solid var(--card-border);
  border-radius: var(--card-radius);
  padding: 20px 22px;
  margin-bottom: 16px;
  box-shadow: var(--shadow-card);
  overflow: hidden;
}
.card h1, .card h2, .card h3 {
  margin-top: 0;
  letter-spacing: -0.015em;
}
.card h1 {
  font-size: 21px;
  font-weight: 650;
}

/* Firefox Home + BANYUX Executive New Tab */
.ff-home {
  max-width: 760px;
  margin: 0 auto;
  padding: 5.5vh 12px 28px;
  text-align: center;
}
.ff-brand {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 13px;
  margin-bottom: 26px;
}
.ff-brand-mark {
  width: 42px;
  height: 42px;
  flex-shrink: 0;
}
.ff-brand-text {
  display: inline-flex;
  align-items: baseline;
  gap: 7px;
}
.ff-brand-word {
  font-size: 25px;
  font-weight: 700;
  letter-spacing: -0.02em;
  color: var(--text);
}
.ff-brand-sub {
  font-size: 16px;
  font-weight: 450;
  letter-spacing: -0.01em;
  color: var(--muted);
}
.ff-brand-tag {
  font-size: 11px;
  font-weight: 600;
  letter-spacing: 0.05em;
  text-transform: uppercase;
  padding: 3px 9px;
  border-radius: var(--radius-sm);
  background: rgba(129, 140, 248, 0.14);
  color: var(--private-accent);
  border: 1px solid rgba(129, 140, 248, 0.30);
}

.ff-search-bar {
  display: flex;
  align-items: center;
  gap: 10px;
  max-width: 636px;
  margin: 0 auto;
  background: var(--surface);
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-lg);
  padding: 6px 8px 6px 10px;
  box-shadow: var(--shadow-elevated);
  transition: border-color 0.15s ease, box-shadow 0.15s ease;
}
.ff-search-bar:focus-within {
  border-color: var(--accent-border);
  box-shadow: var(--shadow-elevated), 0 0 0 3px var(--focus-ring);
}
.ff-engine-pill {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 5px 10px;
  border-radius: var(--radius-md);
  background: var(--surface-alt);
  border: 1px solid var(--border);
  color: var(--text-secondary);
  font-size: 12px;
  font-weight: 600;
  flex-shrink: 0;
  user-select: none;
}
.ff-search-icon {
  width: 14px;
  height: 14px;
  color: var(--accent-strong);
  flex-shrink: 0;
}
.ff-search-bar input[type="search"] {
  border: none;
  background: transparent;
  color: var(--text);
  padding: 8px 4px;
  font-size: 14.5px;
  outline: none;
  flex: 1 1 auto;
}
.ff-search-bar input[type="search"]::placeholder {
  color: var(--muted);
}
.ff-search-bar input[type="search"]:focus-visible {
  outline: none;
}
.ff-search-submit {
  width: 36px;
  height: 36px;
  padding: 0;
  border-radius: var(--radius-md);
  border: 1px solid var(--btn-primary-bg);
  background: var(--btn-primary-bg);
  color: #FFFFFF;
  flex-shrink: 0;
  transition: background 0.14s ease, border-color 0.14s ease;
}
.ff-search-submit:hover {
  background: var(--btn-primary-hover);
  border-color: var(--btn-primary-hover);
}

.ff-shortcuts {
  display: grid;
  grid-template-columns: repeat(8, minmax(0, 1fr));
  gap: 12px 10px;
  max-width: 720px;
  margin: 34px auto 0;
}
@media (max-width: 720px) {
  .ff-shortcuts {
    grid-template-columns: repeat(4, minmax(0, 1fr));
  }
}
.ff-tile {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 8px;
  padding: 10px 4px;
  border-radius: var(--radius-lg);
  text-decoration: none;
  color: var(--text-secondary);
  transition: background 0.14s ease;
}
.ff-tile:hover,
.ff-tile:focus-visible {
  background: var(--surface);
  text-decoration: none;
  outline: none;
}
.ff-tile-box {
  width: 52px;
  height: 52px;
  border-radius: var(--radius-lg);
  background: var(--surface);
  border: 1px solid var(--border);
  box-shadow: var(--shadow-card);
  display: flex;
  align-items: center;
  justify-content: center;
  color: var(--text-secondary);
  transition: border-color 0.14s ease, color 0.14s ease, background 0.14s ease;
}
.ff-tile:hover .ff-tile-box,
.ff-tile:focus-visible .ff-tile-box {
  border-color: var(--accent-border);
  background: var(--surface-alt);
  color: var(--accent-strong);
}
.ff-tile-box svg {
  width: 21px;
  height: 21px;
}
.ff-tile-label {
  font-size: 12px;
  font-weight: 500;
  color: var(--text-secondary);
  max-width: 84px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.bx-status-strip {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: center;
  gap: 8px;
  max-width: 680px;
  margin: 26px auto 0;
}
.bx-status-pill {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  padding: 5px 12px;
  border-radius: var(--radius-pill);
  background: var(--surface);
  border: 1px solid var(--border);
  color: var(--muted);
  font-size: 12px;
  font-weight: 500;
  text-decoration: none;
  transition: border-color 0.14s ease, color 0.14s ease;
}
.bx-status-pill:hover {
  border-color: var(--border-strong);
  color: var(--text);
  text-decoration: none;
}
.bx-status-dot {
  width: 6px;
  height: 6px;
  border-radius: var(--radius-pill);
  background: var(--accent-border);
  flex-shrink: 0;
}

.ff-recent-sec {
  max-width: 700px;
  margin: 28px auto 0;
  text-align: left;
}
.ff-sec-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 10px;
  padding: 0 2px;
}
.ff-sec-title {
  font-size: 11.5px;
  font-weight: 650;
  letter-spacing: 0.06em;
  text-transform: uppercase;
  color: var(--muted);
  margin: 0;
}
.ff-sec-link {
  font-size: 12.5px;
  color: var(--accent-strong);
  text-decoration: none;
  font-weight: 500;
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
  border-radius: var(--radius-md);
  background: var(--surface);
  border: 1px solid var(--border);
  color: var(--text);
  text-decoration: none;
  font-size: 13px;
  overflow: hidden;
  transition: border-color 0.14s ease, background 0.14s ease;
}
.ff-chip:hover {
  border-color: var(--accent-border);
  background: var(--surface-alt);
  text-decoration: none;
}
.ff-chip span {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.ff-chip-dot {
  width: 7px;
  height: 7px;
  border-radius: var(--radius-pill);
  background: var(--accent-border);
  flex-shrink: 0;
}

.muted {
  color: var(--muted);
}
.badge {
  display: inline-flex;
  align-items: center;
  padding: 2px 9px;
  border-radius: var(--radius-pill);
  font-size: 11.5px;
  font-weight: 600;
  background: var(--accent-soft);
  color: var(--accent-strong);
  border: 1px solid rgba(59, 130, 246, 0.28);
}
.badge-priv {
  background: rgba(129, 140, 248, 0.14);
  color: var(--private-accent);
  border-color: rgba(129, 140, 248, 0.30);
}
.split-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(300px, 1fr));
  gap: 16px;
}
.notice {
  border-left: 3px solid var(--accent-border);
  background: var(--surface-alt);
  border-top: 1px solid var(--border);
  border-right: 1px solid var(--border);
  border-bottom: 1px solid var(--border);
  padding: 12px 15px;
  border-radius: var(--radius-md);
  margin-bottom: 16px;
}
.notice.private {
  border-left-color: var(--private-accent);
  max-width: 636px;
  margin-left: auto;
  margin-right: auto;
  margin-bottom: 24px;
  text-align: left;
}
.notice.danger {
  border-left-color: var(--danger);
}
.warn {
  border-left: 3px solid var(--warn);
  background: var(--surface-alt);
  padding: 10px 14px;
  border-radius: var(--radius-md);
}
.row {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  align-items: center;
  margin-bottom: 10px;
}
.row-tight {
  margin-bottom: 0;
}
.row-about-head {
  gap: 16px;
  margin-bottom: 16px;
}
.row-about-actions {
  margin-top: 18px;
  margin-bottom: 0;
}
.omnibox-status {
  margin: 10px 0 0;
}

input[type="text"], input[type="url"], input[type="search"], select, textarea {
  background: var(--input-bg);
  color: var(--text);
  border: 1px solid var(--input-border);
  border-radius: var(--radius-md);
  padding: 8px 11px;
  font-size: 13.5px;
  flex: 1 1 220px;
}
input:focus-visible, select:focus-visible, textarea:focus-visible, button:focus-visible {
  outline: 2px solid var(--accent-border);
  outline-offset: 1px;
}
button, .btn {
  background: var(--surface-alt);
  color: var(--text);
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-md);
  padding: 7px 14px;
  font-size: 13px;
  font-weight: 500;
  cursor: pointer;
  text-decoration: none;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  transition: background 0.14s ease, border-color 0.14s ease;
}
button:hover, .btn:hover {
  border-color: var(--accent-border);
  background: var(--surface);
  text-decoration: none;
}
button.primary, .btn.primary {
  background: var(--btn-primary-bg);
  border-color: var(--btn-primary-bg);
  color: #FFFFFF;
  font-weight: 600;
}
button.primary:hover, .btn.primary:hover {
  background: var(--btn-primary-hover);
  border-color: var(--btn-primary-hover);
}
button.danger {
  border-color: rgba(239, 68, 68, 0.45);
  color: var(--danger);
  background: transparent;
}
button.danger:hover {
  border-color: var(--danger);
  background: rgba(239, 68, 68, 0.10);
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
  padding: 10px 8px;
  border-bottom: 1px solid var(--border);
  vertical-align: middle;
  overflow: hidden;
}
table.list th {
  font-size: 12px;
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 0.04em;
  color: var(--muted);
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
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 10px 0;
  border-bottom: 1px solid var(--border);
}
ul.clean-list li:last-child {
  border-bottom: none;
}
code {
  font-family: ui-monospace, "JetBrains Mono", "Cascadia Code", monospace;
  font-size: 12.5px;
  padding: 2px 6px;
  border-radius: 5px;
  background: var(--surface-recessed);
  border: 1px solid var(--border);
  color: var(--text-secondary);
}
@media (prefers-reduced-motion: reduce) {
  *, *::before, *::after {
    transition: none !important;
    animation: none !important;
  }
}
"#;
