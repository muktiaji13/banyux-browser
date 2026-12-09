# BANYUX Browser — Stage 0 Engine Integration & Architecture Decision Record

**Status:** Verified & Approved (Stage 0 Gate Passed)  
**Application ID:** `org.banyux.Browser` (`banyux-browser` + `banyux-browser-helper`)  
**CEF Release:** `158.0.7+g8900448+chromium-158.0.8127.108` (Chromium `158.0.8127.108`, Branch `8127`)  
**Rust Binding:** `cef = "=158.1.0"` (`158.1.0+158.0.7`, `default-features = false`, `features = ["sandbox"]`)  
**Verification Hardware:** Intel Celeron N4020 (2C/2T @ 1.10–2.80 GHz), 7.6 GiB RAM, 0 B Swap, Arch Linux `x86_64`

---

## 1. Architecture Decision Record (ADR-001): Chrome Runtime + CEF Views + Rust Control Plane

### Context
BANYUX Browser requires modern Chromium web compatibility, active Linux multi-process sandboxing (`Seccomp-BPF` + user namespaces with `no_sandbox = 0`), and honest Chrome Manifest V3 extension support (`chrome.runtime`, `chrome.storage`, `chrome.tabs`, `chrome.scripting`, `chrome.declarativeNetRequest`, and `chrome.action` toolbar popups) without maintaining a full source fork of Chromium.

### Verified CEF 158 Technical Findings
1. **Alloy vs. Chrome Runtime:** Upstream CEF 158 deprecates legacy `CefRequestContext::LoadExtension` and restricts full Manifest V3 extension UI (`chrome.action` toolbar icons/popups, `chrome.tabs`, and `chrome://extensions`) to **Chrome Runtime** (`CEF_RUNTIME_STYLE_CHROME`).
2. **CEF Views Top-Level Host Requirement:** A Chrome-style `CefWindow` (`RuntimeStyle::CHROME`) hosts a Chrome-style `CefBrowserView` (`ChromeToolbarType::NORMAL`), providing Chromium's native C++ multi-tab strip, extension action toolbar, Find-in-Page bar, and docked Developer Tools without mixing GTK4 into the browser window.
3. **Profile Storage Hierarchy Rule:** Every persistent `CefRequestContextSettings.cache_path` must be a single-level direct child of `CefSettings.root_cache_path` (`~/.config/banyux-browser/profiles/<slug>`).
4. **Linux Zygote `argv` Forwarding Discovery:** `cef::args::Args::new()` allocates heap copies of `std::env::args()`, preventing Chromium's Linux zygote `SetProcessTitleFromCommandLine` (`setproctitle`) from updating `/proc/<pid>/cmdline` on forked renderer and GPU children. `banyux-browser-helper` solves this by capturing the kernel stack `(argc, argv)` pointers in `.init_array` and passing them directly in `MainArgs`, so every forked subprocess accurately exposes `--type=renderer`, `--type=gpu-process`, or `--type=utility` in `/proc/<pid>/cmdline`.

### Decision
Adopt **Approach A**:
- Top-level windows run `CEF_RUNTIME_STYLE_CHROME` via CEF Views (`window_create_top_level` + `browser_view_create`).
- `banyux-browser` runs a Rust Control Plane managing configuration (`config.toml`), WAL-mode SQLite (`browser.db`), profile isolation, download safety, site permission policy, ad/tracker filtering, external protocol gating, resource diagnostics, and origin-isolated `banyux://` WebUI pages (`CEF_SCHEME_OPTION_STANDARD | SECURE | LOCAL | FETCH_ENABLED`) protected by a per-launch 256-bit `X-Banyux-Token` capability header.
- `banyux-browser-helper` is a dedicated zero-SQLite subprocess binary executing sandboxed renderer, GPU, utility, and zygote processes.

---

## 2. Empirical Stage 0 Gate Verification (`stage0_cef_poc_gate`)

Executed headlessly under `dbus-run-session -- xvfb-run -a -s "-noreset -screen 0 1280x800x24"` on the Intel Celeron N4020 development host with `Settings { no_sandbox: 0, .. }`.

### Recorded Stage 0 Telemetry Output
```json
{
  "chrome_runtime_active": true,
  "page_rendered": true,
  "js_eval_result": "BANYUX_STAGE0_OK",
  "renderer_count": 5,
  "all_renderers_seccomp_sandboxed": true,
  "mv3_content_script_active": true,
  "mv3_service_worker_active": true,
  "mv3_api_probe_json": "{\"ok\":true,\"has_tabs_api\":true,\"has_action_api\":true,\"has_scripting_api\":true,\"has_dnr_api\":true}",
  "total_process_tree_pss_kib": 378265,
  "total_process_tree_rss_kib": 1130760,
  "subprocesses": [
    { "pid": 415286, "process_type": "zygote",      "seccomp_mode": 0, "real_uid": 1000, "rss_kib": 71784,  "pss_kib": 17613 },
    { "pid": 415287, "process_type": "zygote",      "seccomp_mode": 0, "real_uid": 1000, "rss_kib": 71796,  "pss_kib": 11920 },
    { "pid": 415289, "process_type": "zygote",      "seccomp_mode": 0, "real_uid": 1000, "rss_kib": 19080,  "pss_kib": 2519  },
    { "pid": 415329, "process_type": "gpu-process", "seccomp_mode": 0, "real_uid": 1000, "rss_kib": 118304, "pss_kib": 58989 },
    { "pid": 415335, "process_type": "utility",     "seccomp_mode": 0, "real_uid": 1000, "rss_kib": 97660,  "pss_kib": 33648 },
    { "pid": 415398, "process_type": "utility",     "seccomp_mode": 2, "real_uid": 1000, "rss_kib": 44268,  "pss_kib": 6285  },
    { "pid": 415425, "process_type": "renderer",    "seccomp_mode": 2, "real_uid": 1000, "rss_kib": 125936, "pss_kib": 46359 },
    { "pid": 415433, "process_type": "renderer",    "seccomp_mode": 2, "real_uid": 1000, "rss_kib": 73660,  "pss_kib": 13919 },
    { "pid": 415434, "process_type": "renderer",    "seccomp_mode": 2, "real_uid": 1000, "rss_kib": 113324, "pss_kib": 30958 },
    { "pid": 415480, "process_type": "renderer",    "seccomp_mode": 2, "real_uid": 1000, "rss_kib": 87164,  "pss_kib": 19254 },
    { "pid": 415481, "process_type": "renderer",    "seccomp_mode": 2, "real_uid": 1000, "rss_kib": 89636,  "pss_kib": 20738 }
  ],
  "clean_shutdown": true
}
```

### Key Takeaways from Empirical Measurements
1. **Linux Sandbox Proof (`Seccomp: 2`):** Every single `--type=renderer` subprocess (5/5, including the target page renderer, MV3 extension background service worker renderer, and spare/UI renderers) plus the storage/audio `--type=utility` subprocess executes under strict `Seccomp-BPF` filter mode (`Seccomp: 2` in `/proc/<pid>/status`) and non-root user namespace isolation (`Uid: 1000`) with `no_sandbox = 0`.
2. **PSS vs. Summed RSS Accuracy:** Naive summation of `VmRSS` across the 12-process Chromium tree reports `1,130,760 KiB` (~1.08 GiB) because `libcef.so` and ICU/pak mappings are counted 12 times. Proportional Set Size (`Pss` from `/proc/<pid>/smaps_rollup`) measures the true physical memory footprint at **`378,265 KiB` (~369.4 MiB)** with 1 active tab + 1 active Manifest V3 extension loaded.
3. **Manifest V3 Extension Capabilities:** Unpacked MV3 loading via `--load-extension` in Chrome Runtime verified `content_scripts` DOM execution, background `service_worker.js` message passing (`chrome.runtime.sendMessage` / `onMessage`), `chrome.storage.local` persistence, and availability of `chrome.tabs`, `chrome.action`, `chrome.scripting`, and `chrome.declarativeNetRequest`.

---

## 3. Runtime Footprint & Distribution Metrics

| Artifact | Size (Bytes) | Size (Human) | Integrity / Packaging Notes |
|---|---:|---:|---|
| `cef_binary_158.0.7..._linux64_minimal.tar.bz2` | `339,832,832` | `324.1 MiB` | SHA-256 `c3000d1c405d083ecc8607908a1c211a1ea069c208a129de32d1fdf462381085` |
| Extracted `cef_linux_x86_64/` total (unstripped) | `1,612,881,140` | `1.50 GiB` | Includes C/C++ headers, `libcef_dll` wrapper sources, and DWARF debug info |
| `libcef.so` (upstream unstripped) | `1,493,488,856` | `1.39 GiB` | Contains DWARF debug symbols; Stage 8 packaging strips staged copy via `strip --strip-unneeded` |
| `resources.pak` | `26,322,500` | `25.1 MiB` | SHA-256 `1eac497d3ba10e67280490ad1d2fb10aa3a9ce71341bae79e64481556c8ea204` |
| `icudtl.dat` | `10,824,576` | `10.3 MiB` | SHA-256 `e1ed8f674bb8449731b79cae956042da59f9ecbd37c8d3f86586a22b4836e5b2` |
| `v8_context_snapshot.bin` | `709,560` | `692.9 KiB` | SHA-256 `5bdabaf06c9f17cb318ed361cfbfc8cdaf9d22460f4f8e7d71dbc3b37446e64d` |
| `chrome-sandbox` | `32,080` | `31.3 KiB` | Fallback setuid sandbox binary (primary isolation uses Linux unprivileged user namespaces + Seccomp-BPF) |

---

## 4. Known Platform Limitations & Mitigations

1. **Ubuntu 24.04 / BANYUX OS AppArmor Userns Restriction:** Systems with `kernel.apparmor_restrict_unprivileged_userns = 1` block Chromium's unprivileged user-namespace sandbox unless an AppArmor profile grants `userns,`. Stage 8 ships `/etc/apparmor.d/banyux-browser` in the Debian package and fails closed with clear remediation instructions in `banyux-browser --doctor` rather than ever falling back to `--no-sandbox`.
2. **Chrome Web Store Proprietary APIs:** Extensions relying on Google account identity (`chrome.identity.getAuthToken`), Google Cloud Messaging (`chrome.gcm`), or proprietary Widevine DRM are outside open-source CEF Chrome Runtime scope and are documented transparently as `Unsupported` in `docs/extension-support.md`.
3. **Command-Line `--load-extension` Scope:** In CEF 158 Chrome Runtime, `--load-extension` applies at browser-process startup across active Chrome profiles unless managed per-profile via `chrome://extensions` or launch-time profile selection; `banyux://extensions` therefore records enabled unpacked extensions cleanly and communicates when a browser relaunch is required to activate or unload command-line extension directories.
