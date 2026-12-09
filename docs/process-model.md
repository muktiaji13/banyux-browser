# BANYUX Browser — Multi-Process Model & Linux Subprocess Lifecycle

## 1. Preserving Chromium's Multi-Process Isolation

BANYUX Browser preserves Chromium's native multi-process architecture without modification or single-process shortcuts:

1. **Main Browser Process (`banyux-browser-bin`):**
   - Coordinates application lifecycle, top-level `CefWindow` / `CefBrowserView` UI views, `WebUiRouter` (`banyux://*`), `StorageWorker` (`browser.db`), configuration (`config.toml`), and browser-level permission/download gates.
   - Never executes untrusted website JavaScript.
2. **Linux Zygote Processes (`banyux-browser-helper --type=zygote`):**
   - Pre-initialized fork servers spawned at startup (`seccomp_mode: 0` on coordinator zygote, transitioning forked children into user-namespace + `Seccomp-BPF` jails).
3. **Sandboxed Renderer Processes (`banyux-browser-helper --type=renderer`):**
   - Execute untrusted HTML parsing, CSS layout, Blink DOM, V8 JavaScript, WebAssembly, Web Workers, and Manifest V3 extension service workers / content scripts.
   - Isolated per site under Chromium **Site Isolation** and confined by **`Seccomp: 2`** + unprivileged user/PID/network namespaces.
4. **GPU Process (`banyux-browser-helper --type=gpu-process`):**
   - Isolates OpenGL/Vulkan/ANGLE/SwiftShader graphics drivers and hardware compositing from both the main browser process and web renderers.
5. **Utility Processes (`banyux-browser-helper --type=utility`):**
   - Host isolated Chromium services such as the Network Service, Storage Service, and Audio/Data Decoder services (with untrusted data decoders running under `Seccomp: 2`).

---

## 2. Why `banyux-browser-helper` Is a Dedicated Binary

Using a separate `banyux-browser-helper` binary configured via `CefSettings.browser_subprocess_path` provides three concrete benefits:

1. **Minimal Attack Surface:** `banyux-browser-helper` does not link `rusqlite`, `browser-storage`, `browser-core`, or `browser-ui`. Even before sandbox entry, subprocesses contain zero SQLite or control-plane code.
2. **Kernel Stack `argv` Preservation (`.init_array`):** Standard `cef::args::Args::new()` copies arguments onto the Rust heap, preventing Chromium's Linux zygote `SetProcessTitleFromCommandLine` from updating `/proc/<pid>/cmdline`. `banyux-browser-helper` captures the kernel stack `(argc, argv)` pointers in `.init_array` so `ps`, `htop`, `banyux://diagnostics`, and `sandbox_audit` accurately distinguish `--type=renderer`, `--type=gpu-process`, `--type=utility`, and `--type=zygote`.
3. **Crash Containment:** When a renderer process terminates (`SIGSEGV`, OOM, or `Seccomp` violation), `CefRequestHandler::OnRenderProcessTerminated` logs a sanitized entry to `crash.log` and redirects only the affected tab to `banyux://crash` while all other tabs and windows continue running normally.

---

## 3. Single-Instance Coordination (`root_cache_path`)

Chromium profiles cannot be safely shared by two independent main browser processes writing to the same `root_cache_path`. BANYUX Browser sets `CefSettings.root_cache_path = ~/.config/banyux-browser/profiles` and implements `CefBrowserProcessHandler::OnAlreadyRunningAppRelaunch`:
- Subsequent invocations (`banyux-browser https://example.org`, `banyux-browser --private`, `banyux-browser --profile work`, `banyux-browser --open-page downloads`) forward their command line over CEF's process singleton socket to the running main process.
- External URLs from `.desktop` handlers are routed strictly to the most recently active **non-private** window, never leaking external links into an active Private Browsing window.
