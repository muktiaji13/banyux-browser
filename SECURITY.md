# Security Policy — BANYUX Browser (`org.banyux.Browser`)

## Non-Negotiable Security Invariants

1. **Mandatory Linux Chromium Sandbox (`no_sandbox = 0`):**
   - Release and development builds enforce `CefSettings.no_sandbox = 0`.
   - Running as `root` (`geteuid() == 0`) is rejected before `CefInitialize`.
   - If Linux unprivileged user namespaces are disabled or blocked by unmediated AppArmor (`kernel.apparmor_restrict_unprivileged_userns = 1` without `/etc/apparmor.d/banyux-browser`), startup fails closed with an explicit remediation diagnostic rather than degrading to an unsandboxed renderer.
2. **Site Isolation & TLS Verification:**
   - Chromium's default Site Isolation and strict X.509/TLS certificate verification remain active at all times.
   - BANYUX Browser never passes `--single-process`, `--disable-site-isolation-trials`, or `--ignore-certificate-errors`.
3. **Origin-Isolated Control Plane (`banyux://`):**
   - Public web pages receive **zero** privileged JavaScript or V8 bindings.
   - Internal `banyux://*` pages enforce `X-Frame-Options: DENY`, per-render CSP script/style nonces, and a per-launch 256-bit random capability token (`X-Banyux-Token`) verified in constant time alongside strict `banyux://` frame/referrer origin checks.
4. **Filesystem & Command Execution Hardening:**
   - Configuration, logs, extension copies, and download destinations enforce `O_NOFOLLOW` symlink checks and atomic temp-file writes (`0600` / `0700`).
   - External protocol launches and downloaded file opens never invoke `sh -c` or `bash -c`; option-prefixed payloads (`mailto:-oProxyCommand=...`) and executable files (`.sh`, `.AppImage`, `.deb`, `.desktop`, `\x7fELF`) are blocked or gated behind explicit user confirmation.

## Supported Versions & Chromium Security Updates

| Version | Pinned CEF / Chromium | Status |
|---|---|---|
| `0.1.x` | CEF `158.0.7` / Chromium `158.0.8127.108` | Active support |

Target operational SLA once an upstream CEF stable branch build is available:
- **Critical / actively exploited CVEs:** <= 7 days
- **High-severity CVEs:** <= 14 days

## Reporting a Vulnerability

Report security vulnerabilities privately to **banyux-dev@mukutist.my.id** with:
1. Affected BANYUX Browser version and `banyux-browser --doctor` output.
2. Minimal proof-of-concept reproduction steps.
3. Expected vs. observed security boundary behavior.

Please allow coordinated remediation before public disclosure.
