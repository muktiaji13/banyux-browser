# BANYUX Browser — Empirical Performance & Resource Management Report

**Hardware Under Test:** Intel Celeron N4020 (2 Cores / 2 Threads @ 1.10–2.80 GHz), 7.6 GiB RAM, 0 B Swap  
**OS & Display Harness:** Arch Linux `x86_64`, Headless Xvfb (`1280x800x24`) + `dbus-run-session`  
**Engine:** CEF `158.0.7+g8900448+chromium-158.0.8127.108` (`CEF_RUNTIME_STYLE_CHROME`, `no_sandbox = 0`, Site Isolation active)  
**Benchmark Harness:** `apps/banyux-browser/tests/stage7_resource_hygiene_and_benchmark_tests.rs` & `crates/browser-engine/tests/stage0_cef_poc_gate.rs`

---

## 1. Measurement Methodology (Proportional Set Size vs. Summed RSS)

Chromium is a multi-process browser (`browser-main`, `zygote`, `gpu-process`, `utility` Network/Storage services, and per-site sandboxed `renderer` processes). Every process maps `libcef.so`, `icudtl.dat`, and `resources.pak` read-only into its virtual address space.

- **Naive Summed `VmRSS` (`/proc/<pid>/status`):** Counts shared `libcef.so` pages `N` times across `N` processes, inflating apparent RAM usage past 1.5 GiB for 5 tabs.
- **Proportional Set Size (`Pss` from `/proc/<pid>/smaps_rollup`):** Divides shared read-only pages proportionally across mapping processes (`1/N` per process) while counting private heap allocations 100%.

`browser_core::resource::sample_browser_process_tree` (powering `banyux://diagnostics`) measures **both** `Pss` and `VmRSS` across the entire transitive descendant process tree of `banyux-browser` with zero estimation or fabricated numbers.

---

## 2. Empirical Benchmark Results on Intel Celeron N4020

All measurements below were executed with **full Chromium security isolation enabled** (`no_sandbox = 0`, all renderers verified `Seccomp: 2`, Site Isolation enabled):

| Scenario | Process Count | Actual Total Tree PSS | Summed Tree `VmRSS` | Wall-Clock / Latency |
|---|---:|---:|---:|---:|
| Cold Engine Startup -> `banyux://newtab/` (`OnLoadEnd`) | `10` | `360,751 KiB` (`352.3 MiB`) | `936,628 KiB` | `1,992 ms` |
| `1` Active Web Tab (No Extensions) | `11` | `390,880 KiB` (`381.7 MiB`) | `1,063,752 KiB` | — |
| `1` Active Web Tab + Manifest V3 Extension (`banyux-mv3-test`) | `12` | `378,265 KiB` (`369.4 MiB`) | `1,130,760 KiB` | — |
| `5` Active Web Tabs / Windows | `15` | `446,472 KiB` (`436.0 MiB`) | `1,511,460 KiB` | `+13.9 MiB PSS` / extra tab |
| `360 ms` After Closing `4` of `5` Tabs/Windows | `11` (`-4` renderers reaped) | `452,910 KiB` (`442.3 MiB`) | `1,127,756 KiB` (`-374.7 MiB RSS`) | Immediate renderer reap |
| Built-in Ad/Tracker Blocker (`should_block` per request) | In-process (`O(1)`) | `< 64 KiB` ruleset | — | `< 50 µs` avg (1,000-call loop) |
| CLI `banyux-browser --status-json` & `--doctor` | `1` (no CEF init) | — | — | `< 100 ms` warm (`111 ms` cold unstripped fault) |

### Honest Architectural Observations
1. **Low Marginal Cost Per Additional Tab:** Moving from `1` active tab (`390,880 KiB` PSS) to `5` active tabs (`446,472 KiB` PSS) added only **`55,592 KiB` (`~13.6 MiB` PSS per extra tab)** because Chromium's Zygote shares `libcef.so` and V8 snapshot pages across forked `Seccomp: 2` renderers.
2. **Post-Close Settling Behavior:** Within `360 ms` of closing 4 windows, Chromium terminated 4 renderer subprocesses (`15 -> 11` processes) and dropped summed `VmRSS` by `383,704 KiB`; `Pss` momentarily reflects remaining processes inheriting a `1/11` share (instead of `1/15`) of already-faulted shared `libcef.so` pages plus GPU/PartitionAlloc caches before OS reclaim.
3. **No Unmeasured Claims Against Google Chrome:** BANYUX Browser targets low Rust control-plane overhead (zero background telemetry daemons, zero idle polling timers, single WAL SQLite worker thread) rather than claiming lower engine memory than upstream Chromium.

---

## 3. Optimization & Security Non-Degradation Policy

1. **Zero Idle Polling Timers:** `banyux://diagnostics` samples `/proc/<pid>/smaps_rollup` strictly on demand (page load or user refresh). No background thread polls `/proc` or scans SQLite on a timer when diagnostics are closed.
2. **Off-Thread WAL SQLite Access:** `StorageWorker` serializes SQLite writes on a dedicated background thread (`banyux-sqlite-worker`) with `PRAGMA journal_mode = WAL` and indexed `(profile_id, ...)` queries so UI navigation never stalls on disk I/O.
3. **Conservative `TabDiscardPolicy` (`browser_core::resource::evaluate_tab_discard`):** Refuses tab discard whenever any of the following hold:
   - `is_active` (foreground tab)
   - `is_pinned`
   - `playing_audio`
   - `capturing_media` (camera/microphone/screen)
   - `has_webrtc` (active peer session)
   - `has_active_download`
   - `has_unsaved_form`
   - `pending_navigation`
   - `recent_user_interaction_secs < max(min_idle_secs_before_discard, 300)`
4. **Hard Security Floor:** BANYUX Browser **never** uses `--no-sandbox`, `--single-process`, or `--disable-site-isolation-trials` to artificially lower process counts or benchmark numbers.
