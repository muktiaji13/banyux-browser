# BANYUX Browser - Architecture, Security & Implementation Design Specification

- **Project Name:** BANYUX Browser
- **Application ID:** `org.banyux.Browser`
- **Executables:** `banyux-browser` (main browser process) & `banyux-browser-helper` (lean CEF subprocess helper)
- **Repository Path:** `/home/mukti/Projects/SO/banyux-browser` (standalone Git repository; zero merge/push without explicit user approval)
- **Primary Target OS:** BANYUX OS (Ubuntu 24.04 LTS base, `glibc 2.39`) & Arch Linux (`x86_64`)
- **Development Host:** Arch Linux (`x86_64`, Intel Celeron N4020 2C/2T, `7.6 GiB` RAM, `0 B` swap - strict `CARGO_BUILD_JOBS=1`)
- **Language & Engine Stack:** Rust (`edition = "2021"`, `rust-version = "1.80"`), Chromium via **CEF3 Chrome Runtime** (`CEF_RUNTIME_STYLE_CHROME`), `tauri-apps/cef-rs` (`cef = "158.1.0+158.0.7"`), SQLite (`rusqlite` bundled, WAL mode), `toml`, `serde` / `serde_json`
- **License:** `GPL-3.0-or-later` for original BANYUX Browser code (`Copyright (C) 2026 Mukutist`), preserving BSD-3-Clause / Chromium third-party notices for bundled CEF runtime files
- **Date:** 2026-12-08

> [!IMPORTANT]
> **Hard Gate & Mandatory Stage 0 Rule:** No product implementation begins until this design specification is approved. Execution starts with **Stage 0 (Empirical PoC & Runtime Verification)** proving Rust + `cef 158.1` initialization, `CEF_RUNTIME_STYLE_CHROME` window creation, dedicated `banyux-browser-helper` subprocesses, active Linux User-Namespace + Seccomp-BPF sandbox (`no_sandbox = 0`), Manifest V3 extension loading (`service_worker` + `chrome.action` toolbar popup + `chrome.storage`), clean shutdown, and measured Celeron N4020 disk/RAM footprint. If any mandatory Stage 0 requirement fails, work stops immediately and reports exact empirical findings rather than silently disabling security or faking capability.

---

## 1. Intent, Why, Goals, Non-Goals & Anti-Goals

### 1.1 Intent & Why
BANYUX OS needs a native desktop web browser with full modern Chromium web rendering and Chrome Manifest V3 extension support, governed by an auditable, zero-telemetry **Rust** control plane for profile isolation, private browsing, bookmarks/history/downloads storage, permission gates, and ad/tracker filtering, without background updater daemons or weakened sandbox flags.

### 1.2 Goals
1. **Modern Web & MV3 Extension Compatibility:** Render websites through Chromium (CEF 158 release branch, `CEF_RUNTIME_STYLE_CHROME`) with native multi-tab management, Find-in-Page, DevTools, PDF/media support, and honest, empirically verified Chrome Manifest V3 extension support.
2. **Uncompromised Chromium Security:** Keep multi-process isolation, **Linux User-Namespace + Seccomp-BPF Sandbox (`no_sandbox = 0`)**, **Site Isolation**, strict TLS certificate validation, external-protocol confirmation gates, and non-root execution (`geteuid() != 0`) active in all builds, shipping `/etc/apparmor.d/banyux-browser` so Ubuntu 24.04 / BANYUX OS (`kernel.apparmor_restrict_unprivileged_userns = 1`) runs full sandboxing out of the box without `--no-sandbox`.
3. **Single-Instance Rust Control Plane & WAL SQLite Storage:** Run one coordinated main browser process across profiles and private windows (via CEF's `root_cache_path` ProcessSingleton + `OnAlreadyRunningAppRelaunch`) backed by a single-writer WAL-mode SQLite worker (`~/.local/share/banyux-browser/browser.db`) off the UI/IO threads.
4. **Origin-Isolated `banyux://` Internal Pages:** Serve zero-telemetry local UI surfaces (`banyux://newtab`, `banyux://settings`, `banyux://bookmarks`, `banyux://history`, `banyux://downloads`, `banyux://extensions`, `banyux://privacy`, `banyux://profiles`, `banyux://diagnostics`, `banyux://crash`) in BANYUX dark-slate (`#0B1220` / `#111827`) and sky-cyan (`#38BDF8`) with light-theme support via an in-process `CefSchemeHandlerFactory`, exposing zero V8 bridges on untrusted web pages.
5. **Maintainable CEF Security Updates & Cross-Distro Packaging:** Pin exact CEF + Chromium versions in `cef-version.toml`, cache prebuilt CEF binaries via `CEF_PATH`, validate `.deb` / `.tar.gz` / `PKGBUILD` locally on Arch, and build Ubuntu 24.04 (`glibc 2.39`) release binaries via `.github/workflows/release.yml` on `ubuntu-24.04` runners.

### 1.3 Explicit Non-Goals (v0.1 MVP)
- Custom HTML/CSS/JS/TLS engine or compiling Chromium from source.
- Electron or WebKitGTK replacement.
- Mandatory cloud sync, user accounts, built-in VPN/proxy, AI assistant, or custom updater daemon.
- Plaintext or custom-crypto password manager (`chrome://password-manager` and internal password saving are disabled/redirected to an honest notice until `libsecret` / Secret Service portal integration is audited post-MVP).
- Naive timer-based tab killing or unmeasured benchmark claims.
- Windows/macOS packaging in MVP (Linux `x86_64` first).

### 1.4 Anti-Goals
- Passing `--no-sandbox`, `--single-process`, `--disable-site-isolation-trials`, or `--ignore-certificate-errors` in production.
- Allowing public websites (`http://`, `https://`, `file://`, or `chrome-extension://`) to access `banyux://api/*` or execute shell commands.
- Mixing storage/cookies/history across profiles, writing private-browsing history or private download rows to `browser.db`, or editing Chromium's internal SQLite files (`Cookies`, `Web Data`).

---

## 2. Architectural Approaches & Selected Path

Upstream CEF 128-158 enforces a C++ invariant (`include/internal/cef_types_runtime.h`):
> *A Chrome-style `CefWindow` (`CEF_RUNTIME_STYLE_CHROME`) can host at most **one** Chrome-style `CefBrowserView`, whereas Alloy-style `CefBrowserView`s allow multiple views per custom container but do **not** support Chrome Extensions (`chrome.action` toolbar popups, `chrome.tabs`, `chrome://extensions`).*

| Approach | Summary | Trade-offs | Decision |
|---|---|---|---|
| **Approach A (Selected)** | **Chrome-Runtime Native Multi-Tab Frame + Rust Control Plane & `banyux://` Pages** | Top-level windows use `CEF_RUNTIME_STYLE_CHROME` themed via `CefRequestContext::SetChromeColorScheme`. Chromium's native C++ `Browser` drives the multi-tab strip, omnibox/toolbar, `chrome.action` extension popups, Find-in-Page, and DevTools (`100%` compatibility with CEF's Chrome extension subsystem), while Rust intercepts commands (`CefCommandHandler`), enforces permissions/downloads/adblocking/protocols/omnibox search redirects, isolates profiles & private sessions via separate `CefRequestContext`s, and serves `banyux://*` pages backed by SQLite. | **Selected** |
| **Approach B** | **Custom Rust `CefViews` Tab Strip (`CefPanel`) + Multiple Alloy `CefBrowserView`s** | Custom Rust tab-strip buttons, but loses Chrome Runtime extension toolbar popups (`chrome.action`) and MV3 Chrome UI APIs. | Rejected |
| **Approach C** | **GTK4 Shell Embedding X11/Wayland CEF Subwindows** | Dual-toolkit Wayland/X11 focus/IME/DPI conflicts and incompatible with `CEF_RUNTIME_STYLE_CHROME` Views requirements. | Rejected |

---

## 3. Workspace, Directory Layout & Documentation Deliverables

To optimize compile times and RAM on the 0-swap Celeron N4020 (and run domain/SQLite/security tests in `< 2 s` without linking `libcef.so`), the repo uses a **5-crate + 2-binary Cargo workspace**:

```text
/home/mukti/Projects/SO/banyux-browser/
├── Cargo.toml
├── cef-version.toml                  # Pinned CEF/Chromium version, branch, URL & SHA-256
├── README.md                         # Giant # ⚠️ REQUIREMENTS + # 📦 TUTORIAL PASANG
├── LICENSE                           # GPL-3.0-or-later
├── SECURITY.md
├── CONTRIBUTING.md
├── migrations/
│   └── 0001_initial_schema.sql       # Transactional SQLite schema (7 tables + indexes)
├── resources/
│   ├── default-config/config.toml
│   ├── filters/default-blocklist.txt # Permissively licensed domain & tracker blocklist
│   ├── extensions/banyux-mv3-test/   # Unpacked MV3 extension fixture for Stage 0 & 6 tests
│   └── icons/hicolor/...             # org.banyux.Browser SVG + 16..512 PNG icons
├── crates/
│   ├── browser-common/               # Errors, XDG layout, O_NOFOLLOW TOML config, omnibox parser,
│   │                                 # safe filename sanitizer, protocol policy, rotating redacting logger
│   ├── browser-storage/              # WAL-mode SQLite worker thread + migrations + repositories
│   ├── browser-core/                 # Pure-Rust services: Profiles, PrivateSessions, Tabs/ClosedTabs,
│   │                                 # SearchEngines, Bookmarks (HTML/JSON), History, Downloads,
│   │                                 # Permissions, Adblock, Extensions, ResourceMonitor
│   ├── browser-ui/                   # banyux:// WebUI pages + CSRF-authenticated banyux://api/* router
│   └── browser-engine/               # CEF 158 Chrome-Runtime bindings, CefApp, CefClient handlers,
│                                     # banyux:// SchemeHandlerFactory, CommandHandler, sandbox verifier
├── apps/
│   ├── banyux-browser/               # Main process (CLI, root guard, sandbox preflight, CEF UI loop)
│   └── banyux-browser-helper/        # Lean zero-SQLite subprocess helper (cef::execute_process only)
├── scripts/
│   ├── fetch-cef-runtime.sh
│   ├── install.sh / uninstall.sh
│   ├── build-deb.sh
│   └── build-release-assets.sh
├── packaging/
│   ├── apparmor/banyux-browser       # Ubuntu 24.04 / BANYUX OS userns AppArmor profile
│   ├── arch/PKGBUILD
│   ├── debian/{control, copyright, postinst, postrm}
│   └── desktop/org.banyux.Browser.desktop
└── docs/                             # All 11 required engineering & audit documents:
    ├── architecture.md
    ├── engine-integration.md
    ├── process-model.md
    ├── security-model.md
    ├── extension-support.md
    ├── permissions.md
    ├── profiles.md
    ├── storage.md
    ├── performance.md
    ├── chromium-update-policy.md
    └── packaging.md
```

### 3.1 Exact XDG & CEF `root_cache_path` Directory Layout
CEF enforces that every persistent `CefRequestContextSettings.cache_path` must be a **direct single-level child** of `CefSettings.root_cache_path` (which also holds CEF's single-instance `ProcessSingleton` lock). Therefore:
- **Config:** `~/.config/banyux-browser/config.toml` (`0600`, atomic `O_NOFOLLOW`)
- **CEF Root Cache & Profiles (`root_cache_path`):** `~/.config/banyux-browser/profiles/` (`0700`)
  - Per-profile Chromium context (`cache_path`): `~/.config/banyux-browser/profiles/<profile_slug>` (direct child of `root_cache_path`, owned exclusively by Chromium; Rust never writes non-Chromium files inside `<profile_slug>`).
- **App SQLite & Managed Extensions (`XDG_DATA_HOME`):**
  - SQLite DB: `~/.local/share/banyux-browser/browser.db`
  - Per-profile unpacked extensions: `~/.local/share/banyux-browser/extensions/<profile_slug>/<ext_id>/`
  - Structured rotating logs: `~/.local/share/banyux-browser/logs/{browser.log, crash.log}` (`0600`, max `2 MiB × 3` files, redacting URL query tokens/auth/cookies)
- **App Cache (`XDG_CACHE_HOME`):** `~/.cache/banyux-browser/` (optional filter-list update cache, download staging metadata; separate from Chromium profile data).

---

## 4. Process Model, Single-Instance Routing & Security Architecture

### 4.1 Single-Instance Main Process & `OnAlreadyRunningAppRelaunch`
- `banyux-browser` runs a **single main browser process** across all open windows, profiles, and private sessions, conserving `~150-250 MiB` of duplicate main/GPU process overhead on entry-level hardware while keeping `browser-storage` a clean single-writer SQLite worker.
- When a second `banyux-browser` invocation occurs (e.g. clicking an `https://` link in another app, running `banyux-browser --profile work`, `banyux-browser --private`, or `banyux-browser --open-page downloads` from BANYUX Control Center), CEF invokes `CefBrowserProcessHandler::OnAlreadyRunningAppRelaunch(command_line, current_directory)` in the primary process:
  - `--private [URL]`: opens/reuses an isolated Private Window (scoped to `--profile <slug>` or `default_profile`).
  - `--profile <slug> [URL]`: opens `[URL]` (or `banyux://newtab`) in a window belonging to `<slug>`.
  - `--open-page <view>`: opens `banyux://<view>` in the most recently active normal window (or creates a `default_profile` window).
  - Plain `[URL]` from `.desktop` handler (no `--profile` / `--private`): opens in the **most recently active normal (non-private) window**, or spawns a `default_profile` window if only private windows are open, never leaking external desktop clicks into a private session.
- Read-only CLI flags (`--version`, `--help`, `--doctor`, `--status-json`) execute directly in Rust and exit **before** `CefInitialize` so they work headlessly in `< 15 ms` even while a browser window is running.

### 4.2 Linux Sandbox Preflight, Helper Isolation & Live `/proc` Audit
- **Root Guard:** `geteuid() == 0` is rejected at `main()` startup before CLI or CEF initialization.
- **Helper (`banyux-browser-helper`):** Set in `CefSettings.browser_subprocess_path`, links only `cef` + `libc`, runs `cef::execute_process`, and hosts Chromium's sandboxed `renderer`, `gpu-process`, `utility`, and `zygote` processes.
- **Sandbox Enforcement (`CefSettings.no_sandbox = 0`):**
  - Preflight inspects `/proc/sys/kernel/unprivileged_userns_clone` (must be `1` if present) and `/proc/sys/kernel/apparmor_restrict_unprivileged_userns` (if `1` on Ubuntu 24.04 / BANYUX OS, verifies AppArmor allows `userns` or fails closed with exact remediation instructions, **never** enabling `--no-sandbox`).
  - Post-spawn verifier reads `/proc/<renderer_pid>/status` to confirm `Seccomp: 2` and isolated namespaces, surfacing real status in `banyux://diagnostics` and `--doctor`.
- **Site Isolation & TLS:** Chromium's strict Site Isolation and certificate validation remain enabled; `OnCertificateError` never auto-bypasses invalid certificates.

### 4.3 `banyux://` Custom Scheme, Chrome Surface Lockdown & Protocol Gate
1. **Origin-Isolated `banyux://` Scheme:**
   - Registered via `OnRegisterCustomSchemes` with `STANDARD | SECURE | LOCAL | FETCH_ENABLED` (no `CORS_ENABLED`, no `BYPASS_CSP_ALLOW_ALL_ORIGINS`).
   - Mutating `POST banyux://api/<action>` calls require: (a) `banyux://` scheme & `"api"` host, (b) `banyux://` referrer/frame origin, (c) constant-time match on per-launch 256-bit `X-Banyux-Token` held only in Rust RAM, and (d) strict `serde` input validation.
   - Public web pages get **zero** V8 JS bindings.
2. **Overlapping Built-In `chrome://*` & Toolbar Lockdown:**
   - `CefRequestHandler::OnBeforeBrowse` redirects `chrome://newtab` / `chrome://new-tab-page` -> `banyux://newtab`, `chrome://history` -> `banyux://history`, `chrome://downloads` -> `banyux://downloads`, `chrome://bookmarks` -> `banyux://bookmarks`, `chrome://settings` -> `banyux://settings`, and `chrome://password-manager` -> `banyux://settings#passwords` (honest MVP disabled-storage notice).
   - `chrome://extensions`, `chrome://version`, and `chrome://gpu` remain accessible for developer/extension inspection alongside `banyux://extensions`.
   - `CefCommandHandler::IsChromeToolbarButtonVisible` hides dead Google-account/Sync avatar controls (`CEF_CTBT_AVATAR` / Cast / Send-Tab-To-Self), and `CefRequestContext::SetPreference` disables Chromium's internal password-saving prompt (`credentials_enable_service = false`).
3. **External Protocol Gate:** Blocks `javascript:`/`vbscript:`/remote-triggered `file:`; prompts/checks `(profile_id, origin, "external_protocol:<scheme>")` before handing approved `mailto:`/`tel:`/custom URIs to `Command::new("xdg-open").arg(uri)` (zero shell execution).

---

## 5. Core Features, Omnibox Ownership, Profiles & Extensions

### 5.1 Omnibox, Search Engine Ownership & `https_first`
- **Rust Classifier (`browser-common::omnibox`):** Distinguishes valid URLs (`https://`, `http://`, `banyux://`, `chrome://extensions`, `localhost`, IPv4/IPv6, bare domains with valid TLD structure) from search queries (whitespace, single non-localhost words, question/operator prefixes). Powers `banyux://newtab`, CLI URL args, and address resolution tests directly.
- **Native Chrome Toolbar Omnibox Integration (Without Editing Chromium `Web Data`):**
  - `https_first`: Applied both via `CefRequestContext::SetPreference("https_only_mode_enabled", Value::from(cfg.https_first))` and bare-domain normalization in `browser-common::omnibox`.
  - **Search Engine Enforcement (DuckDuckGo default, Google, Bing, or validated custom `https://...{searchTerms}`):** When `default_search_engine` is not Google, `CefRequestHandler::OnBeforeBrowse` detects main-frame Chromium omnibox default-search navigations (`PAGE_TRANSITION_GENERATED` / omnibox search URL pattern) and redirects transparently before network transmission to the user's configured search template in `config.toml`. Zero mutation of Chromium's internal `Web Data` SQLite database is performed.

### 5.2 Tabs, Windows, Shortcuts & Crash Recovery
- Native Chrome multi-tab strip handles tab creation, closing, duplication, pinning, audio muting, cross-window tab dragging, Find-in-Page (`Ctrl+F`), Zoom (`Ctrl++`/`-`/`0`), Print (`Ctrl+P`), and on-demand DevTools (`Ctrl+Shift+I` / `F12`).
- `CefCommandHandler::OnChromeCommand` + `CefKeyboardHandler` wire `Ctrl+T` (`banyux://newtab`), `Ctrl+W` (records normal-profile tab into SQLite `closed_tabs`), `Ctrl+Shift+T` (restores from `closed_tabs`), `Ctrl+Tab` / `Ctrl+Shift+Tab`, `Ctrl+L`, `Ctrl+R`, `Ctrl+N`, `Ctrl+Shift+N` (Private Window), `Ctrl+D` (Bookmark current tab), `Ctrl+H` (`banyux://history`), and `Ctrl+J` (`banyux://downloads`).
- Renderer crashes (`OnRenderProcessTerminated`) log a sanitized event to `crash.log` and display `banyux://crash` with a Reload button without taking down other tabs or the main process.

### 5.3 Profile Isolation & Per-Profile Private Browsing
- **Persistent Profiles:** Each profile (`default`, `work`, `personal`, …) uses an isolated `CefRequestContext` (`cache_path = ~/.config/banyux-browser/profiles/<slug>`) and `profile_id`-scoped rows in `browser.db`.
- **Per-Profile Private Browsing (`PrivateSessionContext` keyed by `source_profile_id`):**
  - Pressing `Ctrl+Shift+N` inside profile `P` (or running `banyux-browser --private --profile P`) attaches to `P`'s ephemeral in-memory `CefRequestContext` (`cache_path = ""`, `persist_session_cookies = 0`), so private windows opened from `work` never share cookies or opted-in extensions with private windows opened from `personal`.
  - Reads `P`'s bookmarks and adblock rules **read-only**; writes **`0` rows** to SQLite `history`, `closed_tabs`, or `downloads`.
  - **Zero-SQLite Private Downloads:** Private download progress and session entries live **solely in Rust RAM (`PrivateSessionContext::ephemeral_downloads`)**, never touching `browser.db` even if the process crashes. Files explicitly saved to `~/Downloads` stay on disk if kept by the user, while in-app private download metadata, cache, and cookies are purged when `P`'s `active_private_windows` count drops from `1` -> `0`.

### 5.4 Bookmarks, History, Downloads, Permissions, Adblock & Extensions
- **Bookmarks & History:** Nested bookmark folders + Netscape HTML/JSON import-export (`banyux://bookmarks`); indexed history search, date filters, and selective/full clear (`banyux://history`).
- **Downloads (`CefDownloadHandler` + `banyux://downloads`):** `sanitize_download_filename` blocks traversal/control chars, checks `O_NOFOLLOW` destination directory, prevents overwrite via `name (1).ext`, streams real progress/speed/pause/resume/cancel, warns before opening executables (`.sh`, `.AppImage`, `.deb`, `.bin`, `.desktop`, ELF magic), and displays SHA-256 **only** when computed from disk.
- **Permissions & Ad/Tracker Blocker:** Per-profile, per-origin `Ask`/`Allow`/`Deny` in `site_permissions` synced with `CefPermissionHandler` & `SetContentSetting`; fast in-memory subresource domain/token blocker (`default-blocklist.txt` + per-site allowlist + optional HTTPS update).
- **Extensions (`ExtensionService` + `banyux://extensions`):** Validates unpacked `manifest.json` (MV3/MV2), displays permissions before enabling, isolates storage under `~/.local/share/banyux-browser/extensions/<slug>/`, loads enabled extensions into Chrome Runtime (`--load-extension` / profile launch), and documents the empirically tested API matrix (`chrome.runtime`, `chrome.tabs`, `chrome.storage`, `chrome.permissions`, `chrome.scripting`, `chrome.action`, `chrome.contextMenus`, `chrome.webRequest`, MV3 `service_worker`, `declarativeNetRequest`) in `docs/extension-support.md`.

---

## 6. SQLite Schema & BANYUX Control Center CLI Contract

### 6.1 SQLite Schema (`~/.local/share/banyux-browser/browser.db`, WAL Mode)
Transactional migration `migrations/0001_initial_schema.sql` creates all 7 required tables (`profiles`, `bookmarks`, `history`, `downloads`, `settings`, `site_permissions`, `closed_tabs`) with foreign keys and query indexes (exact columns as specified in Blueprint §16, scoped by `profile_id`).

### 6.2 BANYUX Control Center & CLI Contract
- `banyux-browser --version`: prints `banyux-browser 0.1.0 (CEF 158.0.7 / Chromium 158)`.
- `banyux-browser --doctor`: prints human-readable XDG paths, pinned CEF runtime validation, Linux userns/AppArmor sandbox status, and SQLite schema health.
- `banyux-browser --status-json`: prints read-only JSON for BANYUX Control Center:
  ```json
  {
    "app_id": "org.banyux.Browser",
    "app_name": "BANYUX Browser",
    "version": "0.1.0",
    "cef_version": "158.0.7",
    "chromium_version": "158.0",
    "installed": true,
    "cef_runtime_present": true,
    "sandbox_supported": true,
    "default_profile": "default",
    "default_search_engine": "duckduckgo",
    "adblock_enabled": true,
    "https_first": true
  }
  ```
- `banyux-browser --open-page <newtab|settings|bookmarks|history|downloads|extensions|privacy|profiles|diagnostics>`: opens directly to the requested `banyux://` page (forwarding to the running instance if already open).

---

## 7. Packaging, `glibc` Compatibility & Staged TDD Roadmap (Stages 0-9)

### 7.1 Cross-Distro Binary & CEF Runtime Packaging
- **ELF Isolation:** `banyux-browser-bin` and `banyux-browser-helper` install under `/usr/lib/banyux-browser/` with `-Wl,-rpath,$ORIGIN` alongside the pinned CEF runtime (`libcef.so`, `icudtl.dat`, `v8_context_snapshot.bin`, `*.pak`, `locales/`, ANGLE/SwiftShader libs), exposed via `/usr/bin/banyux-browser`, `/etc/apparmor.d/banyux-browser`, and `/usr/share/applications/org.banyux.Browser.desktop`.
- **Arch (`glibc 2.44`) vs Ubuntu 24.04 / BANYUX OS (`glibc 2.39`) Strategy:**
  - Local Arch builds verify `PKGBUILD`, `scripts/install.sh`, `.deb`/`.tar.gz` archive layout, AppArmor profile syntax, `$ORIGIN` `DT_RUNPATH`, zero `/home/` path leakage, and live Arch + Xvfb runtime tests.
  - `.github/workflows/release.yml` compiles and packages the official distributed `.deb` and `.tar.gz` natively on **`ubuntu-24.04` (`glibc 2.39`)**, verifying `sudo apt-get install ./banyux-browser_*.deb` and Xvfb sandbox startup so release artifacts execute cleanly on both Ubuntu 24.04 / BANYUX OS and newer distros.

### 7.2 Staged TDD Execution Roadmap
- **Stage 0:** CEF 158 Runtime Provisioning, Rust PoC, Chrome-Runtime Window, Helper Subprocess, Active Linux Sandbox (`Seccomp: 2`), MV3 Extension Smoke Test & Empirical Footprint Report (`docs/engine-integration.md`).
- **Stage 1:** Workspace Scaffold (`browser-common`, `browser-engine`), Root/Sandbox Preflight, Rotating Redacting Logger, `O_NOFOLLOW` TOML Config, Omnibox Classifier, `banyux://newtab` & `banyux://crash` Scheme Handler, and `CefCommandHandler` Navigation.
- **Stage 2:** Multi-Tab, Multi-Window, Single-Instance `OnAlreadyRunningAppRelaunch`, Keyboard Shortcuts (`Ctrl+T`/`W`/`Shift+T`/`Tab`/`L`/`R`/`N`/`Shift+N`/`D`/`H`/`J`), and Crash Isolation.
- **Stage 3:** WAL SQLite Engine (`0001_initial_schema.sql`), Async DB Worker, Isolated Persistent Profiles, Bookmarks (Folders + HTML/JSON), History, Closed Tabs, and CSRF-Protected `banyux://bookmarks`, `banyux://history`, `banyux://profiles`, `banyux://settings`.
- **Stage 4:** Download Manager (`CefDownloadHandler`, `O_NOFOLLOW` Safe Destination, Collision Naming, Executable Gate, Optional SHA-256, `banyux://downloads`), Find-in-Page, Zoom, Print & On-Demand DevTools.
- **Stage 5:** Permission Manager (`CefPermissionHandler` + `site_permissions`), External Protocol Gate, Per-Profile Zero-SQLite Private Browsing, Ad/Tracker Blocker (`default-blocklist.txt` + Allowlist), Chrome Surface Lockdown & Adversarial Security Suite.
- **Stage 6:** Extension Manager (`ExtensionService`, MV3 Validator, Permission Display, Per-Profile Enable/Disable/Remove, `banyux://extensions`) & Empirical MV3 API Matrix (`docs/extension-support.md`).
- **Stage 7:** `/proc` Process-Tree Resource Diagnostics (`banyux://diagnostics`), Conservative `TabDiscardPolicy`, Dark/Light Theme Sync (`SetChromeColorScheme`), Zero-Idle-Timer Audit & Real Celeron N4020 Multi-Tab Benchmarks (`docs/performance.md`).
- **Stage 8:** Linux Packaging (`.deb`, `.tar.gz`, `install.sh`, `PKGBUILD`, Ubuntu 24.04 AppArmor Profile, Default-Browser `.desktop`, Icons), Control Center `--status-json` Contract, `.github/workflows/release.yml` & Complete 11 `docs/*.md` + `# ⚠️ REQUIREMENTS` `README.md`.
- **Stage 9:** Independent Whole-Branch Security & Architecture Review, Single TDD Regression Fix Pass & Final Verification (stopping before `git push` until approved).
