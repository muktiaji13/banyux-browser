# Custom BANYUX Browser Shell Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task with strict TDD (`RED -> GREEN -> REFACTOR`).

**Goal:** Replace stock Chrome's `TYPE_NORMAL` window chrome with a custom Rust + CEF Views BANYUX Browser shell featuring a custom `⋮` 3-dot menu, true BANYUX window/taskbar icons (`org.banyux.Browser`), clean navbar-free `banyux://newtab`, and lower Chromium process memory overhead without weakening sandboxing or Site Isolation.

**Architecture:** `custom_shell.rs` builds a `CefWindow` hosting a top Command/Omnibox Deck (`CefPanel` + `CefLabelButton` + `CefTextfield` + `CefMenuButton` `⋮`), a second-row Pill Tab Rail (`CefPanel`), and a `FillLayout` content deck swapping `CefBrowserView` (`RuntimeStyle::CHROME`, `ChromeToolbarType::NONE`) instances per tab. `pages.rs` drops the duplicate in-page navbar on `banyux://newtab`, and `runtime.rs` disables idle background Chromium features (`SpareRendererForSitePerProcess`, `MediaRouter`, `OptimizationGuide`, `Prerender2`, `BackForwardCache`).

**Tech Stack:** Rust 2021, `cef = "=158.1.0"` (CEF Views C ABI), Chromium 158 (`CEF_RUNTIME_STYLE_CHROME`), SQLite WAL.

**Spec:** `docs/superpowers/specs/2026-12-09-custom-banyux-shell-design.md`

## Global Constraints

- `CARGO_BUILD_JOBS=1` and `CMAKE_BUILD_PARALLEL_LEVEL=1` on 0-swap Intel Celeron N4020.
- `0` `.unwrap()` and `0` `.expect(` in production `.rs` files (`crates/*/src/**`, `apps/*/src/**`).
- `no_sandbox = 0`, `0` `--no-sandbox` / `--single-process` / `--disable-site-isolation-trials` / `--ignore-certificate-errors`.
- `0` `/home/` path strings in stripped release binaries, `0` Clippy warnings.

## Review Focus

1. Closing 1 tab in a multi-tab `CefWindow` must keep the window and remaining tabs alive; closing the last tab must close the `CefWindow` and exit `run_message_loop()` without `CefShutdown` reference leaks.
2. Typing bare domains (`youtube.com`), full URLs (`https://youtube.com`), and search queries into the custom `CefTextfield` omnibox must navigate the active tab while blocking `javascript:` / `file:` schemes.
3. Linux X11/Wayland window properties (`org.banyux.Browser`) and both `32x32` + `128x128` PNG icons must be attached on every top-level `CefWindow` so panels never revert to Chromium's icon.
4. Clicking `<a target="_blank">` links must open as a new tab inside the BANYUX Pill Tab Rail, while `F12` DevTools opens its inspector window cleanly.
5. Disabling `SpareRendererForSitePerProcess` and unused background features must keep all active renderers at `Seccomp: 2` and MV3 service workers functional.

---

### Task 1: WebUI Navbar Cleanup, BANYUX Data-URI Favicon & 3-Dot Menu Spec Tests

**Files:**
- Modify: `crates/browser-ui/src/pages.rs`
- Modify: `crates/browser-ui/src/theme.rs`
- Test: `crates/browser-ui/tests/stage9_ui_review_regression_tests.rs`

- [x] Step 1: Add failing test asserting `banyux://newtab` has zero `<nav class="navlinks">` bar and embeds a `data:image/svg+xml` BANYUX Blue `<link rel="icon">`, while secondary pages (`banyux://settings`) render a compact `"banyux://newtab"` back link.
- [x] Step 2: Run `cargo test -p browser-ui --test stage9_ui_review_regression_tests` to verify RED failure.
- [x] Step 3: Update `pages.rs` and `theme.rs` to remove the redundant navbar from `banyux://newtab` and embed the BANYUX SVG favicon.
- [x] Step 4: Re-run `browser-ui` tests to verify GREEN.

### Task 2: Custom BANYUX CEF Views Shell (`custom_shell.rs`), Custom `⋮` Menu, Window Icons & Memory Flags

**Files:**
- Create: `crates/browser-engine/src/custom_shell.rs`
- Modify: `crates/browser-engine/src/lib.rs`
- Modify: `crates/browser-engine/src/window_manager.rs`
- Modify: `crates/browser-engine/src/client_handlers.rs`
- Modify: `crates/browser-engine/src/runtime.rs`
- Test: `crates/browser-engine/tests/stage9_live_cef_regression_tests.rs`

- [x] Step 1: Add failing live CEF assertions verifying custom BANYUX shell attachment (`has_custom_banyux_shell`, `window_icon_applied`, `linux_wm_class == "org.banyux.Browser"`, custom menu model items count `>= 14`, multi-tab creation & single-tab close inside the custom `CefWindow`, and active tab omnibox URL sync).
- [x] Step 2: Run `stage9_live_cef_regression_tests` under Xvfb to verify RED failure.
- [x] Step 3: Implement `custom_shell.rs`, wire `window_manager.rs` / `client_handlers.rs`, and add safe memory-saving Chromium switches in `runtime.rs`.
- [x] Step 4: Verify GREEN across `stage9_live_cef_regression_tests`, `stage6`, `stage7` (recording real measured PSS & VmRSS reduction), `stage8`, Clippy, rustfmt, stripped release build, local laptop installation, and `git push origin main`.
