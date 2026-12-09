# Custom BANYUX Browser Shell, 3-Dot Menu, Window Icon & Memory Tuning - Design Spec

**Date:** 2026-12-09  
**Application ID:** `org.banyux.Browser`  
**Engine:** CEF `158.0.7` / Chromium `158.0.8127.108` (`RuntimeStyle::CHROME`)

## 1. Context & Problem Statement

Live desktop testing of `a3a5476` surfaced three UX and resource issues with stock `BrowserWindowInterface::TYPE_NORMAL` Chrome windows:

1. **Stock Chrome Look & Locked 3-Dot Menu (`⋮`):** `TYPE_NORMAL` renders stock Chromium's top tab strip and locks its internal C++ 3-dot app menu (`CefCommandHandler` cannot insert custom BANYUX menu items), forcing `banyux://*` pages to render an extra horizontal navigation bar inside web content.
2. **Taskbar / Panel Icon Reverting to Chromium:** `TYPE_NORMAL` bypasses `CefWindowDelegate::GetLinuxWindowProperties` and `CefWindow::SetWindowIcon` / `SetWindowAppIcon`, causing X11/XFCE and Wayland panels to display Chromium's default donut icon and `WM_CLASS="chromium"` after launch.
3. **Unnecessary Background Process Overhead (~750 MB VmRSS):** Stock Chrome runtime enables `SpareRendererForSitePerProcess`, `BackForwardCache`, `Prerender2`, `MediaRouter`, `Translate`, and `OptimizationGuide`, spawning 10–11 subprocesses for a single tab.

## 2. Approaches Considered

- **Approach A (Selected - Custom BANYUX CEF Views Shell + `CefMenuButton` + `LinuxWindowProperties` + Safe Memory Flags):** Host `CefBrowserView` (`RuntimeStyle::CHROME`, `ChromeToolbarType::NONE`) inside a custom Rust-managed `CefWindow` with a signature two-deck BANYUX layout (**Command & Omnibox Deck on top**, **Pill Tab Rail below**), a custom `CefMenuButton` (`⋮`) backed by `CefMenuModel`, embedded `32x32` + `128x128` PNG window/app icons, `LinuxWindowProperties` (`org.banyux.Browser`), clean navbar-free `banyux://newtab`, and safe Chromium feature flags that trim idle processes while keeping Seccomp-BPF sandbox (`no_sandbox = 0`) and Site Isolation 100% active.
- **Approach B (Keep `TYPE_NORMAL` Chrome Window):** Rejected because binary CEF distributions cannot add custom items to Chrome's internal C++ app menu, cannot change the look away from stock Chrome, and do not expose `CefWindowDelegate::GetLinuxWindowProperties`.
- **Approach C (External GTK4 Wrapper Window Hosting X11 Child XID):** Rejected by Product Spec Section 2.2 (mixing two UI toolkits breaks Wayland/X11 focus, IME, and CEF Chrome Runtime lifecycle).

## 3. Architecture & Visual Layout

```text
┌──────────────────────────────────────────────────────────────────────────┐
│ ◆ BANYUX   [ ← ] [ → ] [ ⟳ ] [ ⌂ ]  [ Cari atau ketik alamat... ] [☆] [🛡] [⋮] │  <- Command Deck (#0B1220)
├──────────────────────────────────────────────────────────────────────────┤
│  [ ● New Tab ] [×]   [ YouTube ] [×]   [ + ]                 [PRIVATE]   │  <- Pill Tab Rail (#111827)
├──────────────────────────────────────────────────────────────────────────┤
│                        Active Tab CefBrowserView                         │  <- FillLayout Content Deck
└──────────────────────────────────────────────────────────────────────────┘
```

1. **`crates/browser-engine/src/custom_shell.rs`:**
   - Manages per-window `BanyuxShellWindow` state (`Window`, command deck `Panel`, `Textfield` omnibox, Back/Forward/Reload/Home/Star/Shield buttons, `MenuButton` `⋮`, horizontal pill tab rail `Panel`, and `FillLayout` browser stack `Panel`).
   - Sets `LinuxWindowProperties` (`wayland_app_id = "org.banyux.Browser"`, `wm_class_class = "org.banyux.Browser"`, `wm_class_name = "banyux-browser"`, `wm_role_name = "browser"`) and sets `32x32` + `128x128` BANYUX Blue PNG icons via `CefImage::add_png`.
   - Registers standard keyboard accelerators (`Ctrl+T`, `Ctrl+W`, `Ctrl+Shift+T`, `Ctrl+Tab`, `Ctrl+Shift+Tab`, `Ctrl+L`, `Ctrl+R`, `F5`, `Ctrl+D`, `Ctrl+H`, `Ctrl+J`, `Ctrl+N`, `Ctrl+Shift+N`, `Ctrl+P`, `Ctrl++`, `Ctrl+-`, `Ctrl+0`, `F12`, `Alt+Left`, `Alt+Right`).
   - Intercepts non-DevTools popups (`on_popup_browser_view_created`) into new tabs in the same BANYUX window while letting DevTools (`is_devtools != 0`) open its inspector window.
   - Releases all `CefRefPtr` Views handles deterministically on `on_window_destroyed` and inside `EngineContext::release_all_cef_refs()` prior to `cef::shutdown()`.
2. **WebUI (`crates/browser-ui/src/pages.rs`, `theme.rs`):**
   - Removes the redundant 9-link horizontal `<header class="topbar">` from `banyux://newtab` (since all browser tools now live in the top-right `⋮` menu); secondary `banyux://*` pages show a compact `"← New Tab"` header + inline BANYUX SVG data-URI favicon.
3. **Safe Memory Optimization (`crates/browser-engine/src/runtime.rs`):**
   - Disables non-essential background subsystems (`SpareRendererForSitePerProcess`, `BackForwardCache`, `Prerender2`, `OptimizationGuideModelDownloading`, `OptimizationHintsFetching`, `OptimizationTargetPrediction`, `Translate`, `MediaRouter`, `DialMediaRouteProvider`, `AutofillServerCommunication`, `CertificateTransparencyComponentUpdater`), disables component updater/domain reliability/phishing model blobs, and sets `--renderer-process-limit=4` and `--class=org.banyux.Browser`.
   - Preserves `no_sandbox = 0`, full Linux Seccomp-BPF (`Seccomp: 2`), and full Chromium Site Isolation.
