# Contributing to BANYUX Browser

Thank you for contributing to **BANYUX Browser** (`org.banyux.Browser`). Every change must preserve Chromium's process isolation, Rust memory/error-handling hygiene, and empirical verification discipline.

---

## Development Setup

1. Install Rust (`>= 1.80`), `clang`, `cmake`, `ninja`, `xorg-server-xvfb` (`xvfb`), `dbus`, and GTK3/NSS/X11 headers.
2. Provision and verify the pinned CEF `158.0.7` minimal runtime:
   ```bash
   ./scripts/fetch-cef-runtime.sh
   ```
3. On low-memory or zero-swap development machines (<= 8 GiB RAM), always compile with single-job limits:
   ```bash
   export CEF_PATH="$HOME/.local/share/cef/158.0.7/cef_linux_x86_64"
   export CMAKE_BUILD_PARALLEL_LEVEL=1
   export CARGO_BUILD_JOBS=1
   ```

---

## Mandatory Engineering & Security Rules

1. **Test-Driven Development (`RED -> GREEN -> REFACTOR`):** Write the failing unit, security, or headless Xvfb integration test first, observe the expected failure, then implement the minimal clean fix.
2. **Zero Panic Primitives in Production Code:** `.unwrap()` and `.expect(` are strictly forbidden across all production files in `crates/*/src/**` and `apps/*/src/**` (enforced automatically by `stage7_resource_hygiene_and_benchmark_tests`).
3. **Never Weaken Chromium Isolation:** Pull requests that introduce `--no-sandbox`, `--single-process`, `--disable-site-isolation-trials`, `--ignore-certificate-errors`, or shell command assembly (`sh -c`) will be rejected.
4. **Honest Claims Only:** Never claim Chrome extension compatibility or RAM/startup metrics that have not been executed and recorded by an automated test on real hardware.

---

## Pre-Submission Verification Checklist

Every contribution must pass all three gates with zero warnings:

```bash
export CEF_PATH="$HOME/.local/share/cef/158.0.7/cef_linux_x86_64"
export LD_LIBRARY_PATH="$PWD/target/debug:$CEF_PATH"

cargo fmt --all -- --check
CMAKE_BUILD_PARALLEL_LEVEL=1 CARGO_BUILD_JOBS=1 cargo clippy --workspace --all-targets -- -D warnings
CMAKE_BUILD_PARALLEL_LEVEL=1 CARGO_BUILD_JOBS=1 dbus-run-session -- xvfb-run -a -s "-noreset -screen 0 1280x800x24" cargo test --workspace
```

All original code contributions are licensed under `GPL-3.0-or-later`.
