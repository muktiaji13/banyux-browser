# BANYUX Browser - Security Model & Threat Mitigations

## 1. Trust Boundaries

BANYUX Browser treats **all renderer processes, public web origins, downloaded files, external protocol URIs, and Chrome extensions as untrusted**.

| Boundary | Enforcement Mechanism |
|---|---|
| Renderer -> OS Kernel | Chromium Linux User-Namespace + `Seccomp-BPF` (`Seccomp: 2`) sandbox (`no_sandbox = 0`), verified empirically via `/proc/<pid>/status`. |
| Origin A -> Origin B | Chromium Site Isolation (separate renderer processes per site; never disabled). |
| Website / Extension -> `banyux://api/*` | Non-CORS custom scheme (`STANDARD \| SECURE \| LOCAL \| FETCH_ENABLED`), `X-Frame-Options: DENY`, `frame-ancestors 'none'`, strict `banyux://` frame/referrer origin verification, and constant-time 256-bit per-launch `X-Banyux-Token` capability header. |
| Website -> External Desktop Apps | `evaluate_external_protocol` blocks `javascript:`, `vbscript:`, `data:`, `file:`, control bytes, and leading `-` CLI option injection (`mailto:-oProxyCommand=...`), plus per-profile/per-origin `site_permissions` confirmation before `Command::new("xdg-open").arg(uri)` (zero shell). |
| Downloaded File -> Local Execution | `O_NOFOLLOW` directory check, `sanitize_download_filename` path-traversal stripping, `name (1).ext` anti-overwrite numbering, and `classify_file_open_risk` blocking unconfirmed launch of `+x`, `.sh`, `.AppImage`, `.deb`, `.desktop`, `#!`, and `\x7fELF` binaries. |
| Local Symlink / Config Tampering | `O_NOFOLLOW` open flags and `symlink_metadata` checks across `config.toml`, `browser.db`, log rotation, and extension installation. |

---

## 2. Linux Sandbox & Ubuntu 24.04 AppArmor Integration

1. **Root Prohibition:** `verify_not_root_and_linux_sandbox` aborts startup immediately when `geteuid() == 0`.
2. **Kernel User-Namespace Verification:** Preflight inspects `/proc/sys/kernel/unprivileged_userns_clone` and `/proc/sys/user/max_user_namespaces`. If disabled, startup fails closed with exact `sysctl` instructions.
3. **Ubuntu 24.04 / BANYUX OS AppArmor Mediation:** Ubuntu 24.04 restricts unprivileged user namespaces via `kernel.apparmor_restrict_unprivileged_userns = 1`. BANYUX Browser ships `/etc/apparmor.d/banyux-browser` granting `userns,` to `/usr/lib/banyux-browser/banyux-browser-bin`, preserving full Chromium renderer sandboxing without weakening system-wide kernel settings.

---

## 3. Why Zero V8 JS Bridges Are Exposed to Web Pages

Many embedded CEF applications inject custom `window.nativeBridge` V8 bindings into frames, creating high-severity renderer-to-browser RCE surfaces whenever an XSS or compromised page accesses the bridge.

BANYUX Browser injects **zero custom V8 bindings**. Privileged browser UI runs exclusively on `banyux://*` pages rendered by Rust (`browser-ui`), communicating over `POST banyux://api/<action>` requests validated on the browser process side by `verify_banyux_api_request`:
- Requests from `https://attacker.example`, `chrome-extension://<id>`, or missing/empty origin headers are rejected with HTTP `403` before JSON deserialization.
- The 256-bit `CapabilityToken` is generated fresh from `/dev/urandom` on every browser launch, held solely in Rust RAM, redacted in `Debug` impls and logs, and compared using constant-time bytewise XOR folding (`constant_time_eq`).
