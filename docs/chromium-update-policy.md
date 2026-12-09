# BANYUX Browser — Chromium & CEF Security Update Policy

## 1. Why Engine Updates Are a Core Security Requirement

A web browser processes untrusted remote HTML, CSS, JavaScript, WebAssembly, fonts, images, and media streams on every navigation. Shipping an unmaintained Chromium build turns any browser into an accumulating vulnerability surface. BANYUX Browser therefore pins an exact upstream CEF stable release branch and enforces a repeatable update and regression-verification pipeline.

---

## 2. Version Pinning Manifest (`cef-version.toml`)

Every release records exact, auditable upstream provenance in `cef-version.toml`:

- **Rust Binding Crate:** `cef = "=158.1.0"` (`158.1.0+158.0.7`)
- **CEF Version:** `158.0.7+g8900448+chromium-158.0.8127.108` (Commit `8900448`)
- **Chromium Version & Stable Branch:** `158.0.8127.108` (Branch `8127`)
- **Distribution Archive (`linux64` minimal):** `339,832,832` bytes
  - SHA-1: `8254a68ce46a6eff19c76ad964dcab5f5d50b02d`
  - SHA-256: `c3000d1c405d083ecc8607908a1c211a1ea069c208a129de32d1fdf462381085`

BANYUX Browser **never** tracks CEF `master` in production and **never** mixes `libcef.so`, `.pak`, or `v8_context_snapshot.bin` files across different CEF versions.

---

## 3. Security Update Operational SLA & Workflow

### Target Operational Timelines (Once Upstream CEF Build Is Available)
- **Critical or Actively Exploited Chromium CVEs (0-day / in-the-wild):** Priority release target within **<= 7 days** of a viable upstream CEF branch build.
- **High-Severity Security Fixes:** Target release within **<= 14 days** of a viable upstream CEF branch build.
- **Routine Stable Branch Maintenance:** Synchronized with upstream CEF stable branch milestones (~4-week Chromium release cadence).

> *Note:* These timelines are internal operational targets contingent on upstream `chromiumembedded/cef` and `tauri-apps/cef-rs` publishing compatible stable branch artifacts. Security updates are never delayed for cosmetic UI changes.

### Mandatory Regression Gate on Every CEF Bump
1. Update `cef-version.toml`, `scripts/fetch-cef-runtime.sh` SHA-1/SHA-256 pins, and `Cargo.toml` `cef = "=..."`.
2. Run `cargo clippy --workspace --all-targets -- -D warnings`.
3. Run the full automated Xvfb regression suite (`cargo test --workspace`), which re-verifies:
   - CEF initialization & clean shutdown (`stage0_cef_poc_gate`)
   - Renderer `Seccomp: 2` sandboxing across all spawned renderer helpers
   - `banyux://` WebUI rendering & 256-bit `X-Banyux-Token` CSRF rejection
   - Isolated persistent profiles & zero-SQLite private windows (`stage6_full_browser_and_mv3_extensions_tests`)
   - Subresource ad/tracker blocking, safe downloads, and Manifest V3 extension service-worker execution
   - Multi-tab Celeron N4020 PSS/RSS telemetry (`stage7_resource_hygiene_and_benchmark_tests`)
4. Build and smoke-test `.deb` and `.tar.gz` packages on `ubuntu-24.04` (`glibc 2.39`) via `.github/workflows/release.yml`.

---

## 4. OS-Native Delivery (No Custom Background Auto-Updater Daemon)

BANYUX Browser intentionally ships **zero background updater daemons**:
- **BANYUX OS & Ubuntu-based distributions:** Delivered cleanly via `.deb` packages through **BANYUX App Hub** and APT repositories, atomically replacing `/usr/lib/banyux-browser/` as a single unit.
- **Arch Linux:** Built and upgraded atomically via `pacman` / `makepkg` (`packaging/arch/PKGBUILD`).
