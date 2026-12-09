# BANYUX Browser - System Architecture

## 1. Architectural Overview

BANYUX Browser separates **web engine execution** (handled by Chromium 158 through CEF3 Chrome Runtime) from **browser application logic and user-data persistence** (handled in Rust with WAL-mode SQLite and `O_NOFOLLOW` TOML configuration).

```text
banyux-browser (Zero-libcef.so CLI Dispatcher: --version, --doctor, --status-json, execv launcher)
       │
       ▼
banyux-browser-bin (Main Rust + CEF Chrome-Runtime Process)
 ├── browser-common   (Preflight, XDG Paths, O_NOFOLLOW FS, TOML Config, Omnibox, Safe Downloads, Logger)
 ├── browser-storage  (WAL SQLite Migrations + Dedicated Single-Writer Background Worker)
 ├── browser-core     (Profiles, Ref-Counted Zero-SQLite Private Sessions, Tabs, Bookmarks, History,
 │                     Downloads, Site Permissions, O(1) Ad/Tracker Blocker, MV3 ExtensionService, /proc PSS)
 ├── browser-ui       (Origin-Isolated banyux://* HTML/CSS Renderer & 256-Bit X-Banyux-Token JSON Router)
 └── browser-engine   (CefApp, CefWindow/CefBrowserView Chrome Runtime, SchemeHandler, Client Callbacks)
       │
       ▼ (Multi-Process IPC / Linux Zygote + Seccomp-BPF Sandbox)
banyux-browser-helper (Zero-SQLite Subprocess Binary: renderer, gpu-process, utility, zygote)
```

---

## 2. Workspace Crate Boundaries

| Crate / Binary | Links `libcef.so`? | Primary Responsibility |
|---|:---:|---|
| `crates/browser-common` | No | Error taxonomy, Linux userns/AppArmor preflight, `[a-z0-9][a-z0-9_-]{0,31}` profile slug validation, `O_NOFOLLOW` atomic file I/O, `config.toml`, omnibox URL/search classifier, download filename sanitizer & ELF/executable detector, external protocol URI validator, rotating redacting logger. |
| `crates/browser-storage` | No | Embedded transactional SQLite schema migrations (`0001_initial_schema.sql`), WAL pragma configuration, and `StorageWorker` channel thread so SQLite I/O never blocks UI callbacks. |
| `crates/browser-core` | No | Domain services (`ProfileService`, `PrivateSessionManager`, `TabSessionService`, `BookmarkService`, `HistoryService`, `DownloadService`, `PermissionService`, `PrivacyAdblockService`, `ExtensionService`, `resource` `/proc` PSS monitor & conservative `TabDiscardPolicy`). Testable in `< 0.1 s`. |
| `crates/browser-ui` | No | Renders CSP-nonce-locked offline HTML pages (`banyux://newtab`, `bookmarks`, `history`, `downloads`, `extensions`, `privacy`, `profiles`, `settings`, `diagnostics`, `crash`) and authenticates `banyux://api/*` requests via constant-time 256-bit `X-Banyux-Token` + `banyux://` origin enforcement. |
| `crates/browser-engine` | Yes | Integrates `cef` `158.1.0+158.0.7` (`CEF_RUNTIME_STYLE_CHROME`), top-level `CefWindow`/`CefBrowserView`, `OnAlreadyRunningAppRelaunch`, `CefCommandHandler`, `CefRequestHandler`, `CefDownloadHandler`, `CefPermissionHandler`, and `/proc` renderer `Seccomp: 2` auditing. |
| `apps/banyux-browser` | `banyux-browser`: No<br>`banyux-browser-bin`: Yes | Lightweight CLI dispatcher (`banyux-browser`, `< 15 ms` cold for BANYUX Control Center `--status-json` and `--doctor`) plus full GUI executable (`banyux-browser-bin`). |
| `apps/banyux-browser-helper` | Yes | Dedicated minimal Chromium subprocess binary capturing raw kernel stack `argv` via `.init_array` for zygote `setproctitle` and running `cef::execute_process` with zero SQLite or WebUI router access. |

---

## 3. Data Ownership Boundary (Rust vs. Chromium)

- **Rust-Owned (`browser.db` & `config.toml`):** Bookmarks, browsing history, closed-tab stack, download ledger & on-demand SHA-256 checksums, profile metadata, site permission decisions, adblock allowlist, unpacked extension catalog, and browser settings.
- **Chromium-Owned (`~/.config/banyux-browser/profiles/<slug>/`):** HTTP cache, cookies, IndexedDB/localStorage, TLS session state, service worker caches, and internal extension storage. Rust **never** opens or mutates Chromium's internal SQLite databases (`Cookies`, `Web Data`, `History`).
