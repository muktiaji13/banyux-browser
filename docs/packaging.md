# BANYUX Browser — Linux Packaging, AppArmor & Measured Footprint Guide

## 1. Self-Contained `/usr/lib/banyux-browser` Installation Layout

BANYUX Browser bundles its exact pinned CEF `158.0.7` runtime inside `/usr/lib/banyux-browser/` and links both CEF binaries (`banyux-browser-bin` and `banyux-browser-helper`) with `-Wl,-rpath,$ORIGIN` so they never load an incompatible `libcef.so` from arbitrary system paths:

```text
/usr/bin/banyux-browser                                 (Zero-libcef.so CLI dispatcher, < 15 ms cold)
/usr/lib/banyux-browser/
 ├── banyux-browser-bin                                 (Main Rust + CEF Chrome-Runtime GUI binary, RUNPATH=$ORIGIN)
 ├── banyux-browser-helper                              (Zero-SQLite sandboxed subprocess helper, RUNPATH=$ORIGIN)
 ├── libcef.so                                          (Stripped via `strip --strip-unneeded`: 271.6 MiB)
 ├── libEGL.so, libGLESv2.so                            (ANGLE GLES compositing libraries)
 ├── libvk_swiftshader.so, libvulkan.so.1, vk_swiftshader_icd.json
 ├── icudtl.dat                                         (10.3 MiB ICU Unicode tables)
 ├── v8_context_snapshot.bin                            (692.9 KiB V8 snapshot)
 ├── resources.pak, chrome_100_percent.pak, chrome_200_percent.pak
 ├── locales/*.pak                                      (Localized Chromium UI strings)
 └── CREDITS.html                                       (Preserved Chromium & CEF third-party license notices)
/etc/apparmor.d/banyux-browser                          (Ubuntu 24.04 / BANYUX OS `userns,` AppArmor profile)
/usr/share/applications/org.banyux.Browser.desktop      (HTTP/HTTPS default browser & Private Window action)
/usr/share/icons/hicolor/{scalable,16x16..512x512}/apps/org.banyux.Browser.{svg,png}
```

---

## 2. Honest Measured Artifact Sizes (CEF `158.0.7` + Rust `0.1.0`)

Per Blueprint §18, BANYUX Browser reports exact measured sizes including the full Chromium runtime:

| Component | Unstripped Dev Cache | Stripped Installed Package (`--strip-cef`) |
|---|---:|---:|
| Upstream CEF Minimal `.tar.bz2` Download | `339,832,832 B` (`324.1 MiB`) | — |
| `libcef.so` | `1,493,488,856 B` (`1.39 GiB`, DWARF debug info) | `284,826,784 B` (`271.6 MiB`) |
| `resources.pak` + `chrome_{100,200}_percent.pak` | `27,834,539 B` (`26.5 MiB`) | `27,834,539 B` (`26.5 MiB`) |
| `icudtl.dat` + `v8_context_snapshot.bin` | `11,534,136 B` (`11.0 MiB`) | `11,534,136 B` (`11.0 MiB`) |
| ANGLE + SwiftShader + `locales/` + `CREDITS.html` | `~55 MiB` | `~26 MiB` (after `.so` strip) |
| Rust Binaries (`banyux-browser` `2.76 MiB` + `-bin` `3.86 MiB` + `-helper` `315.3 KiB`) | `~45 MiB` (debug) | `7,264,696 B` (`6.93 MiB`, LTO stripped release) |
| **Total Installed Footprint (`/usr/lib/banyux-browser`)** | **`~1.50 GiB`** | **`~345 MiB`** |

---

## 3. Cross-Distro `glibc` Strategy (Arch Linux vs. BANYUX OS / Ubuntu 24.04 LTS)

- **Local Development Host (Arch Linux, `glibc 2.44`):** Validates `packaging/arch/PKGBUILD`, `scripts/install.sh`, `scripts/uninstall.sh`, ELF `$ORIGIN` `DT_RUNPATH`, `--remap-path-prefix` release binary hygiene (zero `/home/` path leakage), `.desktop` validation, and headless Xvfb sandbox integration tests.
- **Official Release Artifacts (`.github/workflows/release.yml` on `ubuntu-24.04`, `glibc 2.39`):** Compiles and packages `banyux-browser_<ver>_amd64.deb` and `banyux-browser-<ver>-linux-x86_64.tar.gz` natively against `glibc 2.39`, installs the resulting `.deb` via `apt-get install`, and verifies `/usr/bin/banyux-browser --status-json` so published binaries run cleanly on BANYUX OS, Ubuntu 24.04 LTS, Debian Trixie+, and Arch Linux.

---

## 4. BANYUX OS & Control Center Integration

- **Desktop & Default Browser Registration:** `org.banyux.Browser.desktop` registers `x-scheme-handler/http`, `x-scheme-handler/https`, `text/html`, and `application/xhtml+xml`, plus quick desktop actions for **New Window** and **New Private Window**.
- **Control Center Probe (`banyux-browser --status-json`):** Returns machine-readable installation, version, sandbox support, default profile, search engine, `adblock_enabled`, and `https_first` status in `< 15 ms` without initializing X11 or loading `libcef.so`.
