# BANYUX Browser Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build **BANYUX Browser** (`org.banyux.Browser`, `v0.1.0`, `GPL-3.0-or-later`), a native Linux desktop web browser combining Chromium web rendering and Manifest V3 extension support via **CEF3 Chrome Runtime** (`cef = "158.1.0+158.0.7"`) with an auditable **Rust + WAL SQLite + TOML** control plane, active Linux User-Namespace/Seccomp-BPF sandboxing (`no_sandbox = 0`), origin-isolated `banyux://` internal pages, isolated profiles & zero-SQLite private sessions, and cross-distro packaging for **BANYUX OS / Ubuntu 24.04 LTS** and **Arch Linux**.

**Architecture:** A 5-crate + 2-binary Rust workspace (`browser-common`, `browser-storage`, `browser-core`, `browser-ui`, `browser-engine`, `banyux-browser`, and zero-SQLite `banyux-browser-helper`) drives a single coordinated main browser process (`CefSettings.root_cache_path` + `OnAlreadyRunningAppRelaunch`) hosting `CEF_RUNTIME_STYLE_CHROME` multi-tab windows. Domain services and WAL-mode SQLite persistence run off the UI/IO threads in pure Rust (testable in `< 2 s` without linking `libcef.so`), while internal pages (`banyux://newtab|settings|bookmarks|history|downloads|extensions|privacy|profiles|diagnostics|crash`) are served through a non-CORS `CefSchemeHandlerFactory` protected by a per-launch 256-bit in-memory `X-Banyux-Token` capability header with zero V8 bindings exposed to public websites.

**Tech Stack:** Rust (`edition = "2021"`, `rust-version = "1.80"`), `cef` (`158.1.0+158.0.7`, features `["sandbox"]`), `export-cef-dir` / `download-cef` (`158.0.7` Linux `x86_64` minimal runtime), `rusqlite` (`0.32`, `features = ["bundled"]`), `serde` + `serde_json` + `toml` (`0.8`), `sha2` (`0.10`), `libc` (`0.2`).

**Spec:** `/home/mukti/.gemini/antigravity/brain/28526a9d-40ef-4a12-9d21-2cc4811a3ba7/banyux-browser-design.md`

## Global Constraints

- **Single-Job Compilation (0-Swap Host):** Always set `CARGO_BUILD_JOBS=1` and never run two `cargo` / `cmake` jobs concurrently on the Intel Celeron N4020 (`7.6 GiB` RAM, `0 B` swap).
- **Zero Panic Primitives in Production Code:** `0` `.unwrap()` and `0` `.expect(` across all non-test `.rs` files in `crates/**` and `apps/**`.
- **Mandatory Chromium Security Invariants:** Never pass `--no-sandbox`, `--single-process`, `--disable-site-isolation-trials`, or `--ignore-certificate-errors` in production; `CefSettings.no_sandbox` must equal `0`, `geteuid() == 0` must exit `1` before `CefInitialize`, and missing Linux user-namespace / AppArmor sandbox support must fail closed with an actionable diagnostic.
- **Zero Shell Execution & `O_NOFOLLOW` Filesystem Safety:** Never invoke `sh -c` or `bash -c` on user/web inputs; all config (`~/.config/banyux-browser/config.toml`), log, and download directory checks must reject symlinks (`O_NOFOLLOW`) and leading `-` option injection.
- **CEF `root_cache_path` Direct-Child Invariant:** `CefSettings.root_cache_path` is `~/.config/banyux-browser/profiles` and every persistent profile `cache_path` is `~/.config/banyux-browser/profiles/<slug>` (direct single-level child; Rust never writes non-Chromium files inside `<slug>` or edits Chromium's internal `Cookies` / `Web Data` SQLite databases).
- **Zero-SQLite Private Browsing:** Private windows use per-source-profile in-memory `CefRequestContext` (`cache_path = ""`, `persist_session_cookies = 0`), write `0` rows to `browser.db` (`history`, `closed_tabs`, `downloads`), and purge ephemeral RAM/cache/cookies only when that profile's active private window count drops from `1` -> `0`.
- **Honest Claims & Git Gate:** Never claim universal Chrome Web Store compatibility or unmeasured RAM/startup numbers; commit per task on branch `feat/banyux-browser` inside `/home/mukti/Projects/SO/banyux-browser`, and **do not merge to `main` or `git push` without explicit user permission**.

## Review Focus

1. **Cross-Origin or Forged `banyux://api/*` Mutation (`Task 4` & `Task 6`):** Any `POST banyux://api/*` request whose frame/referrer origin is not `banyux://` (e.g. `https://attacker.example`, `chrome-extension://id`, or empty referrer) or whose `X-Banyux-Token` header mismatches the in-memory 256-bit token in constant time must return HTTP `403` with zero state or SQLite change.
2. **Malicious Download Filenames, Symlink Destinations, Silent Overwrites & Executable Auto-Open (`Task 2` & `Task 5`):** Filenames like `../../.bashrc`, `. config`, NUL/control bytes, symlinked download directories, colliding names (`invoice.pdf` -> `invoice (1).pdf`), and executable files (`.sh`, `.AppImage`, `.deb`, `.desktop`, `\x7fELF`) must be sanitized/blocked before write or require explicit `confirm_executable: true` before `xdg-open`.
3. **Private Session Multi-Window Premature Wipe vs. SQLite Leakage (`Task 3`, `Task 5` & `Task 6`):** With 2 private windows open in profile `work` and 1 in `personal`, closing 1 `work` private window must keep `work`'s ephemeral downloads/session intact; closing the 2nd `work` private window (`1 -> 0`) must wipe `work`'s ephemeral state without affecting `personal`; and `browser.db` row counts for `history`, `closed_tabs`, and `downloads` must remain unchanged throughout.
4. **External Protocol Injection & Unapproved Scheme Launch (`Task 2` & `Task 6`):** `javascript:`, `vbscript:`, remote-origin `file:///etc/passwd`, `mailto:-oProxyCommand=id`, or unapproved `zoommtg://...` URIs must never execute a shell or spawn `xdg-open` without a validated URI and stored/confirmed `Allow` decision for `(profile_id, origin, "external_protocol:<scheme>")`.
5. **Root Launch, Blocked Linux Sandbox Degradation & Invalid Profile Slugs (`Task 1`, `Task 2` & `Task 3`):** `ensure_not_root(0)` and sandbox preflight with `unprivileged_userns_clone = 0` (or unmediated `apparmor_restrict_unprivileged_userns = 1`) must fail closed before `CefInitialize`, and profile slugs like `../etc`, `.hidden`, or `a/b` must be rejected before path construction.

---

### Task 1: Repository Initialization & Stage 0 CEF 158 Chrome-Runtime PoC Gate (Stage 0)

**Files:**
- Create: `/home/mukti/Projects/SO/banyux-browser/{Cargo.toml, LICENSE, .gitignore, cef-version.toml}`
- Create: `docs/superpowers/specs/2026-12-08-banyux-browser-design.md` & `docs/superpowers/plans/2026-12-08-banyux-browser-plan.md` (committed on `main` before `git checkout -b feat/banyux-browser`)
- Create: `scripts/fetch-cef-runtime.sh`
- Create: `resources/extensions/banyux-mv3-test/{manifest.json, service_worker.js, popup.html, popup.js, content.js}`
- Create: `apps/banyux-browser-helper/{Cargo.toml, build.rs, src/main.rs}`
- Create: `crates/browser-engine/{Cargo.toml, build.rs, src/lib.rs, src/poc_smoke.rs, src/sandbox_audit.rs}`
- Test: `crates/browser-engine/tests/stage0_cef_poc_gate.rs`
- Create: `docs/engine-integration.md`

**Interfaces:**
- Produces:
  - `cef-version.toml` & `~/.local/share/cef` (`CEF_PATH`) containing verified CEF `158.0.7` Linux `x86_64` minimal runtime (`libcef.so`, `icudtl.dat`, `v8_context_snapshot.bin`, `*.pak`, `locales/`).
  - `banyux-browser-helper` binary: executes `cef::execute_process` with zero SQLite/UI dependencies and `-Wl,-rpath,$ORIGIN`.
  - `browser_engine::sandbox_audit::{RendererSandboxReport, inspect_process_tree_sandboxes(main_pid: u32) -> Vec<RendererSandboxReport>}` checking `/proc/<pid>/cmdline` (`--type=renderer`) and `/proc/<pid>/status` (`Seccomp: 2`, `Uid != 0`).
  - `browser_engine::poc_smoke::{Stage0Report, run_stage0_headless_verification(helper_bin: &Path, mv3_ext_dir: &Path, root_cache_dir: &Path) -> Result<Stage0Report, String>}` launching `CEF_RUNTIME_STYLE_CHROME` with `no_sandbox: 0`, loading a local HTML test page, executing JS (`document.title`), verifying MV3 extension `content.js` DOM marker + `service_worker.js` `chrome.storage.local` + `chrome.action` registration, inspecting renderer `Seccomp: 2` + process-tree PSS/RSS, and shutting down cleanly with exit `0`.

- [ ] **Step 1: Initialize `/home/mukti/Projects/SO/banyux-browser`, commit spec & plan on `main`, switch to `feat/banyux-browser`, and provision pinned CEF `158.0.7` runtime into `~/.local/share/cef` via `scripts/fetch-cef-runtime.sh`**
  - Verify `~/.local/share/cef/libcef.so`, `icudtl.dat`, `resources.pak`, and `archive.json` exist and record exact SHA-256 & sizes in `cef-version.toml`.

- [ ] **Step 2: Write failing Stage 0 PoC gate test in `crates/browser-engine/tests/stage0_cef_poc_gate.rs`**
  - Asserts `report.chrome_runtime_active`, `report.page_rendered`, `report.js_eval_result == "BANYUX_STAGE0_OK"`, `report.renderer_count >= 1`, `report.all_renderers_seccomp_sandboxed` (**Review Focus #5**), `report.mv3_content_script_active`, `report.mv3_service_worker_active`, and `report.clean_shutdown`.

- [ ] **Step 3: Run Stage 0 test under Xvfb to verify RED failure**
  - Run: `CEF_PATH="$HOME/.local/share/cef" LD_LIBRARY_PATH="$HOME/.local/share/cef" CARGO_BUILD_JOBS=1 dbus-run-session -- xvfb-run -a -s "-noreset -screen 0 1280x800x24" cargo test -p browser-engine --test stage0_cef_poc_gate`
  - Expected: FAIL (`unimplemented` / stub error).

- [ ] **Step 4: Implement `apps/banyux-browser-helper`, `resources/extensions/banyux-mv3-test`, `crates/browser-engine/src/{sandbox_audit.rs, poc_smoke.rs}`, and record real Celeron N4020 empirical results in `docs/engine-integration.md`**

- [ ] **Step 5: Run Stage 0 PoC gate under Xvfb, Clippy, and rustfmt, then commit Task 1**
  - Run: `CEF_PATH="$HOME/.local/share/cef" LD_LIBRARY_PATH="$HOME/.local/share/cef" CARGO_BUILD_JOBS=1 dbus-run-session -- xvfb-run -a -s "-noreset -screen 0 1280x800x24" cargo test -p browser-engine --test stage0_cef_poc_gate -- --nocapture && CEF_PATH="$HOME/.local/share/cef" CARGO_BUILD_JOBS=1 cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all -- --check`
  - Expected: PASS with printed renderer `Seccomp: 2` proof, MV3 extension proof, and measured runtime sizes/PSS.

---

### Task 2: `browser-common` - Security Preflight, XDG Paths, `O_NOFOLLOW` Config, Omnibox, Safe Filenames, Protocol Gate & Redacting Logger (Stage 1)

**Files:**
- Create: `resources/default-config/config.toml`
- Create: `crates/browser-common/{Cargo.toml, src/lib.rs, src/error.rs, src/paths.rs, src/fs_safe.rs, src/config.rs, src/omnibox.rs, src/download_safety.rs, src/protocol.rs, src/logging.rs, src/preflight.rs}`
- Modify: `Cargo.toml` (add `crates/browser-common`)
- Test: `crates/browser-common/tests/stage1_common_security_and_omnibox_tests.rs`

**Interfaces:**
- Produces:
  - `BrowserError` (`RootForbidden`, `SandboxUnavailable(String)`, `UnsafePath(String)`, `InvalidProfileSlug(String)`, `InvalidUrl(String)`, `InvalidSearchTemplate(String)`, `ForbiddenProtocol(String)`, `CsrfRejected`, `Storage(String)`, `Engine(String)`, `Io(String)`).
  - `preflight::{SandboxPreflightInputs, verify_not_root_and_linux_sandbox(euid: u32, inputs: &SandboxPreflightInputs) -> Result<(), BrowserError>}`.
  - `paths::{BrowserPaths, validate_profile_slug(slug: &str) -> Result<(), BrowserError>}` enforcing `[a-z0-9][a-z0-9_-]{0,31}` and direct-child `profiles/<slug>` layout (**Review Focus #5**).
  - `config::{AppConfig, ThemeMode, SearchEnginePreset, CustomSearchEngine, ConfigStore}` with `O_NOFOLLOW` atomic TOML read/write and corrupt-file self-healing.
  - `omnibox::{OmniboxResolution, classify_omnibox_input(raw: &str, cfg: &AppConfig) -> OmniboxResolution, rewrite_chromium_omnibox_search(nav_url: &str, is_generated_transition: bool, cfg: &AppConfig) -> Option<String>}`.
  - `download_safety::{FileOpenRisk, sanitize_download_filename(raw: &str) -> String, resolve_unique_download_path(dir: &Path, filename: &str) -> Result<PathBuf, BrowserError>, classify_file_open_risk(path: &Path) -> FileOpenRisk}` (**Review Focus #2**).
  - `protocol::{ExternalProtocolAction, evaluate_external_protocol(uri: &str, initiator_origin: Option<&str>) -> ExternalProtocolAction}` (**Review Focus #4**).
  - `logging::{RotatingLogger, sanitize_url_for_log(raw: &str) -> String}` (`2 MiB × 3` rotation, stripping query tokens, credentials, and cookies).

- [ ] **Step 1: Write failing unit & adversarial security tests in `crates/browser-common/tests/stage1_common_security_and_omnibox_tests.rs`**
  - Covers root & blocked-userns/AppArmor fail-closed preflight (**Review Focus #5**), `O_NOFOLLOW` symlink rejection on `config.toml` and download dirs, profile slug traversal rejection (`../etc`, `a/b`), URL vs search classification (`"localhost:8080"`, `"mukutist.my.id"`, `"rust cef tutorial"`, custom `{searchTerms}` validation, omnibox Google-to-DuckDuckGo rewrite), download filename traversal & `report (1).pdf` collision numbering & `\x7fELF`/`.AppImage`/`.sh` risk detection (**Review Focus #2**), `javascript:` / `mailto:-oProxyCommand=id` rejection (**Review Focus #4**), and log secret redaction.

- [ ] **Step 2: Run `CARGO_BUILD_JOBS=1 cargo test -p browser-common` to verify RED failure**

- [ ] **Step 3: Implement `crates/browser-common` and `resources/default-config/config.toml`**

- [ ] **Step 4: Run `CARGO_BUILD_JOBS=1 cargo test -p browser-common && CARGO_BUILD_JOBS=1 cargo clippy -p browser-common --all-targets -- -D warnings && cargo fmt --all -- --check` to verify GREEN**

- [ ] **Step 5: Commit Task 2 on `feat/banyux-browser`**

---

### Task 3: `browser-storage` & Core Domain Services - WAL SQLite Migrations, Profiles, Per-Profile Private Sessions, Tabs, Bookmarks & History (Stages 2 & 3)

**Files:**
- Create: `migrations/0001_initial_schema.sql`
- Create: `crates/browser-storage/{Cargo.toml, src/lib.rs, src/db.rs, src/worker.rs}`
- Create: `crates/browser-core/{Cargo.toml, src/lib.rs, src/profiles.rs, src/private_session.rs, src/tabs.rs, src/bookmarks.rs, src/history.rs}`
- Modify: `Cargo.toml`
- Test: `crates/browser-core/tests/stage3_storage_profiles_bookmarks_history_tests.rs`

**Interfaces:**
- Consumes: `BrowserError`, `BrowserPaths`, `validate_profile_slug`, `AppConfig`.
- Produces:
  - `browser_storage::{Database, StorageWorker}` applying `0001_initial_schema.sql` (`profiles`, `bookmarks`, `history`, `downloads`, `settings`, `site_permissions`, `closed_tabs` + indexes) in WAL mode on a dedicated background thread (`execute_Async` / `call` request-reply channel).
  - `profiles::{ProfileRecord, ProfileService}` creating `0700` `O_NOFOLLOW` `~/.config/banyux-browser/profiles/<slug>` directories and isolating SQLite queries by `profile_id`.
  - `private_session::{PrivateSessionManager, EphemeralDownload}` keyed by `source_profile_id` with window refcounting (`open_window(profile_id)`, `close_window(profile_id) -> bool /* should_purge_context */`) (**Review Focus #3**).
  - `tabs::{TabDescriptor, WindowSession, TabSessionService}` tracking open windows/tabs, pin/mute/crash flags, routing external `.desktop` URLs strictly to the last active **non-private** window, and recording/restoring `closed_tabs` only for non-private windows.
  - `bookmarks::{BookmarkNode, BookmarkService}` (nested folders with cycle rejection, reorder, search, Netscape HTML & JSON import/export).
  - `history::{HistoryEntry, HistoryDateRange, HistoryService}` (deduplicated `visit_count` upsert, search, date-range & single/all delete, strict no-op when `is_private == true`).

- [ ] **Step 1: Write failing tests in `crates/browser-core/tests/stage3_storage_profiles_bookmarks_history_tests.rs`**
  - Verifies WAL schema migration idempotence, strict cross-profile isolation (`default` vs `work` bookmarks/history/closed_tabs), nested bookmark folder cycle detection & Netscape HTML round-trip, external `.desktop` URL routing skipping private windows, and multi-window per-profile private session refcounting (`2 -> 1` preserves ephemeral state, `1 -> 0` purges it, `0` rows written to `browser.db` - **Review Focus #3**).

- [ ] **Step 2: Run `CARGO_BUILD_JOBS=1 cargo test -p browser-core` to verify RED failure**

- [ ] **Step 3: Implement `migrations/0001_initial_schema.sql`, `crates/browser-storage`, and `crates/browser-core/src/{profiles, private_session, tabs, bookmarks, history}.rs`**

- [ ] **Step 4: Run `CARGO_BUILD_JOBS=1 cargo test -p browser-storage -p browser-core && CARGO_BUILD_JOBS=1 cargo clippy -p browser-storage -p browser-core --all-targets -- -D warnings && cargo fmt --all -- --check` to verify GREEN**

- [ ] **Step 5: Commit Task 3 on `feat/banyux-browser`**

---

### Task 4: `browser-ui` - Origin-Isolated `banyux://` Internal Pages & CSRF-Authenticated API Router (Stages 1, 2, 3 & 6 UI)

**Files:**
- Create: `crates/browser-ui/{Cargo.toml, src/lib.rs, src/csrf.rs, src/theme.rs, src/pages.rs, src/router.rs}`
- Modify: `Cargo.toml`
- Test: `crates/browser-ui/tests/stage3_webui_csrf_and_pages_tests.rs`

**Interfaces:**
- Consumes: `BrowserCore` services (`ProfileService`, `PrivateSessionManager`, `BookmarkService`, `HistoryService`, `TabSessionService`), `ConfigStore`, `omnibox`.
- Produces:
  - `csrf::{CapabilityToken, verify_banyux_api_request(method: &str, url: &str, frame_origin: Option<&str>, referrer: Option<&str>, header_token: Option<&str>, expected: &CapabilityToken) -> Result<(), BrowserError>}` using constant-time byte comparison (**Review Focus #1**).
  - `router::{UiRequest, UiResponse, WebUiRouter}` serving `banyux://newtab` (including honest private-mode notice when `?mode=private`), `banyux://bookmarks`, `banyux://history`, `banyux://profiles`, `banyux://settings` (including `#passwords` MVP notice), and `banyux://crash`, plus `banyux://api/{newtab, bookmarks, history, profiles, settings}` JSON endpoints with zero external network URLs and CSP `default-src 'self'; script-src 'self' 'nonce-<per_render>'; connect-src banyux://api; object-src 'none'`.

- [ ] **Step 1: Write failing WebUI & CSRF adversarial tests in `crates/browser-ui/tests/stage3_webui_csrf_and_pages_tests.rs`**
  - Verifies `https://evil.example` and `chrome-extension://abcd` origins or missing/wrong `X-Banyux-Token` receive HTTP `403` with zero database mutation (**Review Focus #1**); verifies `banyux://newtab`, `bookmarks`, `history`, `profiles`, `settings`, and `crash` render valid CSP-locked HTML with zero `http(s)://` asset fetches; and verifies valid token + `banyux://` origin mutates bookmarks, clears history, creates profiles, and updates `config.toml` search engines.

- [ ] **Step 2: Run `CARGO_BUILD_JOBS=1 cargo test -p browser-ui` to verify RED failure**

- [ ] **Step 3: Implement `crates/browser-ui`**

- [ ] **Step 4: Run `CARGO_BUILD_JOBS=1 cargo test -p browser-ui && CARGO_BUILD_JOBS=1 cargo clippy -p browser-ui --all-targets -- -D warnings && cargo fmt --all -- --check` to verify GREEN**

- [ ] **Step 5: Commit Task 4 on `feat/banyux-browser`**

---

### Task 5: Download Manager, Safe File Opening, Checksums & `banyux://downloads` (Stage 4)

**Files:**
- Create: `crates/browser-core/src/downloads.rs`
- Modify: `crates/browser-core/src/lib.rs`
- Modify: `crates/browser-ui/src/{pages.rs, router.rs}`
- Test: `crates/browser-core/tests/stage4_downloads_and_safety_tests.rs`

**Interfaces:**
- Consumes: `StorageWorker`, `PrivateSessionManager`, `sanitize_download_filename`, `resolve_unique_download_path`, `classify_file_open_risk`.
- Produces:
  - `downloads::{DownloadState, DownloadRecord, OpenDownloadResult, DownloadService}`:
    - Normal profile: persists `InProgress` / `Paused` / `Completed` / `Cancelled` / `Failed` rows to SQLite `downloads`.
    - Private window (`is_private == true`): stores progress & records **exclusively** in `PrivateSessionManager::ephemeral_downloads` (`0` SQLite writes - **Review Focus #3**).
    - `compute_sha256_on_demand(download_id, ...)` calculates real SHA-256 from disk (`None` until requested).
    - `prepare_open_downloaded_file(download_id, confirm_executable: bool) -> Result<OpenDownloadResult, BrowserError>` returning `OpenDownloadResult::RequiresExecutableConfirmation { risk }` for `.sh`/`.AppImage`/`.deb`/`.desktop`/ELF when `!confirm_executable` (**Review Focus #2**).
  - `banyux://downloads` page & `banyux://api/downloads` endpoints (list, pause/resume/cancel callback dispatch, compute-sha256, open-file with confirmation modal, open-folder).

- [ ] **Step 1: Write failing download lifecycle & security tests in `crates/browser-core/tests/stage4_downloads_and_safety_tests.rs`**
  - Verifies path-traversal neutralization, collision numbering (`archive.tar.gz` -> `archive (1).tar.gz`), private-session download zero-SQLite guarantee & purge on last private window close (**Review Focus #3**), executable open gate blocking `.AppImage`/ELF without `confirm_executable: true` (**Review Focus #2**), and accurate on-demand SHA-256 calculation.

- [ ] **Step 2: Run `CARGO_BUILD_JOBS=1 cargo test -p browser-core --test stage4_downloads_and_safety_tests` to verify RED failure**

- [ ] **Step 3: Implement `crates/browser-core/src/downloads.rs` and `banyux://downloads` in `crates/browser-ui`**

- [ ] **Step 4: Run `CARGO_BUILD_JOBS=1 cargo test -p browser-core -p browser-ui && CARGO_BUILD_JOBS=1 cargo clippy -p browser-core -p browser-ui --all-targets -- -D warnings && cargo fmt --all -- --check` to verify GREEN**

- [ ] **Step 5: Commit Task 5 on `feat/banyux-browser`**

---

### Task 6: Permissions, External Protocol Policy, Ad/Tracker Blocker & Chrome Surface Lockdown (Stage 5)

**Files:**
- Create: `resources/filters/default-blocklist.txt`
- Create: `crates/browser-core/src/{permissions.rs, adblock.rs, navigation_policy.rs}`
- Modify: `crates/browser-core/src/lib.rs`
- Modify: `crates/browser-ui/src/{pages.rs, router.rs}` (add `banyux://privacy` & permission revocation UI)
- Test: `crates/browser-core/tests/stage5_privacy_permissions_and_adblock_tests.rs`

**Interfaces:**
- Consumes: `StorageWorker`, `evaluate_external_protocol`, `rewrite_chromium_omnibox_search`, `AppConfig`.
- Produces:
  - `permissions::{PermissionKind, PermissionDecision, SitePermissionRecord, PermissionService}` (per-profile, per-origin `Ask`/`Allow`/`Deny`, revocation, background/invalid-origin auto-deny).
  - `adblock::{ResourceContext, BlockDecision, PrivacyAdblockService}` parsing `default-blocklist.txt` (`||domain^` and substring/token rules), fast `O(1)` subresource domain-suffix lookup, never blocking top-level main-frame navigation, per-site allowlist, custom user rules, and `--proto =https --proto-redir =https` manual filter update.
  - `navigation_policy::{BrowseInterceptDecision, evaluate_main_frame_navigation(url: &str, is_generated_omnibox: bool, cfg: &AppConfig) -> BrowseInterceptDecision}` enforcing `chrome://newtab|history|downloads|bookmarks|settings|password-manager` -> `banyux://*` redirects, omnibox search-engine rewrites, and external-protocol permission checks (**Review Focus #4**).

- [ ] **Step 1: Write failing privacy, permission, adblock & surface-lockdown tests in `crates/browser-core/tests/stage5_privacy_permissions_and_adblock_tests.rs`**
  - Verifies per-profile permission isolation & revocation, subresource tracker blocking (`doubleclick.net`, analytics trackers) while preserving first-party & allowlisted sites (`< 50 µs` per lookup), `chrome://password-manager` & `chrome://settings` redirection to `banyux://settings`, omnibox search redirection to DuckDuckGo/custom engine, and external-protocol blocking/confirmation gating (**Review Focus #4**).

- [ ] **Step 2: Run `CARGO_BUILD_JOBS=1 cargo test -p browser-core --test stage5_privacy_permissions_and_adblock_tests` to verify RED failure**

- [ ] **Step 3: Implement `default-blocklist.txt`, `permissions.rs`, `adblock.rs`, `navigation_policy.rs`, and `banyux://privacy`**

- [ ] **Step 4: Run `CARGO_BUILD_JOBS=1 cargo test -p browser-core -p browser-ui && CARGO_BUILD_JOBS=1 cargo clippy -p browser-core -p browser-ui --all-targets -- -D warnings && cargo fmt --all -- --check` to verify GREEN**

- [ ] **Step 5: Commit Task 6 on `feat/banyux-browser`**

---

### Task 7: Full `browser-engine` Chrome-Runtime Wiring, Multi-Tab/Multi-Window Relaunch & MV3 Extension Manager (Stages 2 & 6)

**Files:**
- Create: `crates/browser-core/src/extensions.rs`
- Create: `crates/browser-engine/src/{scheme_handler.rs, client_handlers.rs, window_manager.rs, runtime.rs}`
- Create: `apps/banyux-browser/{Cargo.toml, build.rs, src/main.rs, src/cli.rs}`
- Modify: `crates/browser-core/src/lib.rs`, `crates/browser-ui/src/{pages.rs, router.rs}`, `crates/browser-engine/src/lib.rs`, `Cargo.toml`
- Create: `docs/extension-support.md`
- Test: `crates/browser-engine/tests/stage6_full_browser_and_mv3_extensions_tests.rs`

**Interfaces:**
- Consumes: All `browser-common`, `browser-storage`, `browser-core`, and `browser-ui` services.
- Produces:
  - `extensions::{ExtensionManifestSummary, ExtensionRecord, ApiSupportStatus, ExtensionService}` validating unpacked MV3/MV2 `manifest.json` (`permissions`, `host_permissions`, `action`, `background.service_worker`, `content_scripts`), storing per-profile state under `~/.local/share/banyux-browser/extensions/<slug>/`, enable/disable/remove controls, `banyux://extensions` WebUI, and `--load-extension` argument builder for enabled profile extensions (excluding private sessions unless explicitly allowed).
  - `browser_engine::runtime::run_browser_app(cli: LaunchOptions) -> Result<(), BrowserError>` wiring:
    - `CefApp::OnRegisterCustomSchemes` (`banyux://` non-CORS secure local scheme) & `CefSchemeHandlerFactory` -> `WebUiRouter`.
    - `CefBrowserProcessHandler::OnAlreadyRunningAppRelaunch` routing `--profile`, `--private`, `--open-page`, and `.desktop` URLs into `WindowManager`.
    - `CefCommandHandler` (`IDC_NEW_TAB`, `IDC_CLOSE_TAB`, `IDC_RESTORE_TAB`, `IDC_NEW_WINDOW`, `IDC_NEW_INCOGNITO_WINDOW`, `IDC_BOOKMARK_THIS_TAB`, `IDC_SHOW_HISTORY`, `IDC_SHOW_DOWNLOADS`, `IDC_SHOW_BOOKMARK_MANAGER`, `IDC_MANAGE_EXTENSIONS`, `IDC_OPTIONS`; hiding `CEF_CTBT_AVATAR` Google Sync button; Find-in-Page, Zoom, Print, on-demand DevTools).
    - `CefRequestHandler` / `CefResourceRequestHandler` (adblock, omnibox search redirect, `chrome://*` lockdown, external-protocol gate, `OnRenderProcessTerminated` -> `banyux://crash`), `CefDownloadHandler`, `CefPermissionHandler`, `SetChromeColorScheme`, and `credentials_enable_service = false`.
  - `apps/banyux-browser`: CLI (`--version`, `--help`, `--doctor`, `--status-json`, `--open-page <view>`, `--profile <slug>`, `--private`, `--load-extension <dir>`, `[URL]`).

- [ ] **Step 1: Write failing unit + headless Xvfb end-to-end browser & MV3 extension integration tests in `crates/browser-engine/tests/stage6_full_browser_and_mv3_extensions_tests.rs`**
  - Verifies MV3 manifest validation & permission extraction, launching the full `browser-engine` under Xvfb with `banyux://newtab` + isolated profiles + adblock subresource interception + SQLite history recording on normal tab vs `0` SQLite rows on private `CefRequestContext` + renderer crash handler safety + live MV3 `banyux-mv3-test` API matrix (`chrome.runtime`, `chrome.storage`, `chrome.tabs`, `chrome.action`, `chrome.scripting`, `declarativeNetRequest`, `service_worker`).

- [ ] **Step 2: Run Xvfb test to verify RED failure**

- [ ] **Step 3: Implement `extensions.rs`, `banyux://extensions`, `browser-engine/src/{scheme_handler, client_handlers, window_manager, runtime}.rs`, `apps/banyux-browser`, and honest empirical matrix in `docs/extension-support.md`**

- [ ] **Step 4: Run full workspace tests + Xvfb integration test + Clippy + rustfmt to verify GREEN**
  - Run: `CEF_PATH="$HOME/.local/share/cef" LD_LIBRARY_PATH="$HOME/.local/share/cef" CARGO_BUILD_JOBS=1 dbus-run-session -- xvfb-run -a -s "-noreset -screen 0 1280x800x24" cargo test --workspace && CEF_PATH="$HOME/.local/share/cef" CARGO_BUILD_JOBS=1 cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all -- --check`

- [ ] **Step 5: Commit Task 7 on `feat/banyux-browser`**

---

### Task 8: `/proc` Process-Tree Resource Diagnostics, Conservative Tab Discard, Static Hygiene Audit & Celeron N4020 Benchmarks (Stage 7)

**Files:**
- Create: `crates/browser-core/src/resource.rs`
- Modify: `crates/browser-core/src/lib.rs`
- Modify: `crates/browser-ui/src/{pages.rs, router.rs}` (add `banyux://diagnostics`)
- Create: `docs/performance.md`
- Test: `apps/banyux-browser/tests/stage7_resource_hygiene_and_benchmark_tests.rs`

**Interfaces:**
- Consumes: `sandbox_audit`, `BrowserCore`.
- Produces:
  - `resource::{ProcessRole, ProcessMemoryEntry, ProcessTreeSnapshot, TabDiscardSignals, TabDiscardDecision, sample_browser_process_tree(main_pid: u32) -> ProcessTreeSnapshot, evaluate_tab_discard(signals: &TabDiscardSignals) -> TabDiscardDecision}` summing real `/proc/<pid>/smaps_rollup` `Pss` and `Rss` across `banyux-browser` and all child `banyux-browser-helper` processes (`renderer`, `gpu-process`, `utility`, `zygote`) and refusing discard whenever `is_active || is_pinned || playing_audio || capturing_media || has_webrtc || has_active_download || has_unsaved_form || pending_navigation`.
  - `banyux://diagnostics` page displaying live process-tree PSS/RSS, renderer sandbox `Seccomp: 2` status, pinned CEF/Chromium versions, and SQLite DB size (zero background timers when closed).

- [ ] **Step 1: Write failing tests in `apps/banyux-browser/tests/stage7_resource_hygiene_and_benchmark_tests.rs`**
  - Verifies `/proc` process-tree sampler accuracy & `TabDiscardPolicy` conservative guards; statically audits every `.rs` file in `crates/**` and `apps/**` for `0` `.unwrap()`, `0` `.expect(`, `0` `--no-sandbox` / `--single-process` / `--disable-site-isolation`, `0` `Command::new("sh")` / `Command::new("bash")`, and `0` hardcoded `"/home/"` literals; verifies `banyux-browser --status-json` & `--doctor` execute in `< 100 ms`; and runs headless Xvfb Celeron N4020 benchmarks (startup, `banyux://newtab`, 1 tab, 5 tabs, MV3 extension enabled vs disabled, total process-tree PSS/RSS).

- [ ] **Step 2: Run test to verify RED failure**

- [ ] **Step 3: Implement `crates/browser-core/src/resource.rs`, `banyux://diagnostics`, and record strictly measured Celeron N4020 numbers in `docs/performance.md`**

- [ ] **Step 4: Run Xvfb benchmark & hygiene suite, Clippy, and rustfmt to verify GREEN**

- [ ] **Step 5: Commit Task 8 on `feat/banyux-browser`**

---

### Task 9: Linux Packaging (`.deb`, `.tar.gz`, `install.sh`, `PKGBUILD`, Ubuntu 24.04 AppArmor), Control Center Contract & Complete 11-Doc Suite (Stage 8)

**Files:**
- Create: `packaging/apparmor/banyux-browser`
- Create: `packaging/desktop/org.banyux.Browser.desktop`
- Create: `resources/icons/hicolor/scalable/apps/org.banyux.Browser.svg` and `{16x16,24x24,32x32,48x48,64x64,128x128,256x256,512x512}/apps/org.banyux.Browser.png`
- Create: `packaging/arch/PKGBUILD`
- Create: `packaging/debian/{control, copyright, postinst, postrm}`
- Create: `packaging/release/INSTALL.md`
- Create: `scripts/{install.sh, uninstall.sh, build-deb.sh, build-release-assets.sh}`
- Create: `.github/workflows/release.yml`
- Create: `README.md`, `SECURITY.md`, `CONTRIBUTING.md`, `docs/{architecture.md, process-model.md, security-model.md, permissions.md, profiles.md, storage.md, chromium-update-policy.md, packaging.md}` (completing all 11 `docs/*.md` files alongside `engine-integration.md`, `extension-support.md`, and `performance.md`)
- Test: `apps/banyux-browser/tests/stage8_packaging_apparmor_and_docs_tests.rs`

**Interfaces:**
- Consumes: Stripped path-remapped `banyux-browser` & `banyux-browser-helper` release binaries + pinned CEF `158.0.7` runtime (`$CEF_PATH`).
- Produces:
  - Self-contained `/usr/lib/banyux-browser/` layout (`$ORIGIN` `DT_RUNPATH` verified via `readelf -d`), `/usr/bin/banyux-browser` launcher, `/etc/apparmor.d/banyux-browser` (`abi <abi/4.0>,` + `userns,` mediation for Ubuntu 24.04 / BANYUX OS), validated `org.banyux.Browser.desktop` (`x-scheme-handler/http`, `x-scheme-handler/https`, `text/html`), all icon sizes, `PKGBUILD`, `build-deb.sh`, `build-release-assets.sh`, `.github/workflows/release.yml` (`ubuntu-24.04` `glibc 2.39` build + Xvfb sandbox `.deb` smoke test), giant `# ⚠️ REQUIREMENTS` + `# 📦 TUTORIAL PASANG` in `README.md`, and all 11 `docs/*.md` files quoting real measured package & runtime sizes.

- [ ] **Step 1: Write failing packaging, ELF `DT_RUNPATH`, binary path-hygiene, AppArmor, `.desktop`, Control Center `--status-json`, and 11-doc completeness tests in `apps/banyux-browser/tests/stage8_packaging_apparmor_and_docs_tests.rs`**

- [ ] **Step 2: Run test to verify RED failure**

- [ ] **Step 3: Implement icons, `.desktop`, AppArmor profile, `PKGBUILD`, Debian/tarball/installer scripts, `.github/workflows/release.yml`, and all remaining documentation**

- [ ] **Step 4: Build stripped path-remapped release binaries, verify packaging & full Stage 0–8 test suite under Xvfb, Clippy, and rustfmt**
  - Run: `CEF_PATH="$HOME/.local/share/cef" LD_LIBRARY_PATH="$HOME/.local/share/cef" CARGO_BUILD_JOBS=1 dbus-run-session -- xvfb-run -a -s "-noreset -screen 0 1280x800x24" cargo test --workspace && CEF_PATH="$HOME/.local/share/cef" CARGO_BUILD_JOBS=1 cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all -- --check`

- [ ] **Step 5: Commit Task 9 on `feat/banyux-browser` (proceeding to Stage 9 Whole-Branch Independent Review before any merge/push)**
