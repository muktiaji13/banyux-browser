# BANYUX Browser (`org.banyux.Browser`)

**BANYUX Browser** (`banyux-browser`, `v0.1.2`) adalah browser web desktop Linux berbasis **Chromium 158** melalui **CEF3 Chrome Runtime** (`158.0.7+g8900448+chromium-158.0.8127.108`) dengan app layer, manajemen profil, database WAL SQLite, config TOML, ad & tracker blocker, serta kebijakan keamanan yang ditulis sepenuhnya dengan **Rust**.

> **Catatan Arsitektur:** BANYUX Browser tidak membangun rendering engine web sendiri. Rendering HTML/CSS, eksekusi V8 JavaScript, network stack TLS, *Site Isolation*, dan process sandbox ditangani oleh Chromium/CEF, sedangkan Rust mengelola control plane browser secara ringan tanpa background telemetry daemon.

---

# ⚠️ REQUIREMENTS (WAJIB DIBACA TERLEBIH DAHULU!)

> ## 🛑 BACA PERSYARATAN SISTEM & SANDBOX INI SEBELUM MEMASANG!
>
> **BANYUX Browser MENOLAK berjalan sebagai `root` (`UID 0`) dan WAJIB mengaktifkan Linux Chromium Sandbox (`Seccomp-BPF` + *Unprivileged User Namespaces*, `no_sandbox = 0`). Browser TIDAK AKAN PERNAH diam-diam turun ke `--no-sandbox`!**
>
> ### 1. OS & Arsitektur
> - **Arsitektur:** Linux `x86_64` (`amd64`) dengan `glibc >= 2.39`
> - **Target Utama:** **BANYUX OS**, **Ubuntu 24.04 LTS (Noble)**, dan **Arch Linux**
> - **Sesi Grafis:** X11 atau XWayland (`GTK3`, `NSS`, `ALSA/PipeWire`, `Mesa/DRM`, `libsecret-1-0`, `xdg-utils`)
>
> ### 2. Persyaratan Kernel Sandbox Linux (KRITIS!)
> - **BANYUX OS & Ubuntu 24.04 LTS:** Ubuntu 24.04 mengaktifkan `kernel.apparmor_restrict_unprivileged_userns = 1`. Paket `.deb` resmi BANYUX Browser otomatis memasang profil `/etc/apparmor.d/banyux-browser` (`userns,`). Jika install manual lewat `.tar.gz`, **wajib** copy `/etc/apparmor.d/banyux-browser` lalu jalankan `sudo apparmor_parser -r /etc/apparmor.d/banyux-browser`.
> - **Arch Linux:** Pastikan `sysctl kernel.unprivileged_userns_clone` bernilai `1` (aktif secara bawaan di kernel `linux` standar; pada `linux-hardened` aktifkan via `sudo sysctl -w kernel.unprivileged_userns_clone=1`).
>
> ### 3. Ruang Disk & Memori (Ukuran Terukur Asli)
> - **Ukuran Paket Download (`.deb` / `.tar.gz`):** ~`130-160 MiB` terkompresi
> - **Ukuran Terpasang di Disk (`/usr/lib/banyux-browser` stripped):** ~`345 MiB` (`libcef.so` stripped `271.6 MiB` + `resources.pak` `25.1 MiB` + `icudtl.dat` `10.3 MiB` + locales + ANGLE/SwiftShader + binary Rust)
> - **Penggunaan RAM Aktual (Terukur PSS di Intel Celeron N4020):** `~352.3 MiB` pada `banyux://newtab`, `~381.7 MiB` pada 1 tab aktif, dan `~436.0 MiB` pada 5 tab aktif.

---

# 📦 TUTORIAL PASANG (INSTALLATION GUIDE)

## Metode 1 - Pasang Paket `.deb` di BANYUX OS / Ubuntu 24.04 LTS (Paling Direkomendasikan)

Download `banyux-browser_0.1.2_amd64.deb` dan `SHA256SUMS` dari halaman **GitHub Releases**, lalu jalankan:

```bash
sha256sum -c SHA256SUMS --ignore-missing
sudo apt-get update
sudo apt-get install -y ./banyux-browser_0.1.2_amd64.deb

# Verifikasi kesehatan sandbox, runtime CEF, dan SQLite WAL:
banyux-browser --doctor
```

## Metode 2 - Pasang Paket Portabel `.tar.gz` (Distro Linux `x86_64` Umum)

```bash
sha256sum -c SHA256SUMS --ignore-missing
tar -xzf banyux-browser-0.1.2-linux-x86_64.tar.gz
cd banyux-browser-0.1.2-linux-x86_64
sudo cp -a usr/. /usr/

# Khusus Ubuntu 24.04 / BANYUX OS (AppArmor userns):
sudo cp -a etc/apparmor.d/banyux-browser /etc/apparmor.d/banyux-browser
sudo apparmor_parser -r /etc/apparmor.d/banyux-browser || true

banyux-browser --doctor
```

## Metode 3 - Arch Linux (`PKGBUILD` atau Build dari Source)

Pastikan paket dependensi runtime dan build terpasang:

```bash
sudo pacman -S --needed rust clang cmake ninja curl bzip2 gtk3 nss nspr alsa-lib \
  libcups libdrm libxkbcommon libxcomposite libxdamage libxfixes libxrandr \
  mesa pango cairo libsecret xdg-utils

# Download & verifikasi runtime CEF 158.0.7 minimal ke ~/.local/share/cef:
./scripts/fetch-cef-runtime.sh

# Build release binary (gunakan CARGO_BUILD_JOBS=1 bila sistem tanpa swap / RAM <= 8 GiB):
CEF_PATH="$HOME/.local/share/cef/158.0.7/cef_linux_x86_64" \
CMAKE_BUILD_PARALLEL_LEVEL=1 \
CARGO_BUILD_JOBS=1 \
  cargo build --release --bins

# Pasang ke sistem (/usr/bin/banyux-browser & /usr/lib/banyux-browser):
sudo CEF_PATH="$HOME/.local/share/cef/158.0.7/cef_linux_x86_64" \
  ./scripts/install.sh --prefix /usr --bin-dir "$PWD/target/release" --strip-cef

banyux-browser --doctor
```

---

## Fitur Utama (`v0.1.2`)

- **Rendering Chromium 158 & Multi-Tab Native (`CEF_RUNTIME_STYLE_CHROME`):** Kompatibilitas standar web modern, multi-tab strip, multi-window, Find-in-Page (`Ctrl+F`), Zoom, Print (`Ctrl+P`), dan Developer Tools (`F12` / `Ctrl+Shift+I`).
- **Dukungan Extension Manifest V3 (`banyux://extensions`):** Memvalidasi `manifest.json`, menampilkan izin sebelum diaktifkan, menonaktifkan extension secara default di mode Private, dan mencatat matriks API hasil uji nyata di [`docs/extension-support.md`](docs/extension-support.md).
- **Profil Terisolasi & Private Browsing Bebas Jejak SQLite (`banyux://profiles`):** Setiap profil punya folder konteks Chromium sendiri (`~/.config/banyux-browser/profiles/<slug>`) dan cakupan `profile_id` terpisah di WAL SQLite. Window Private memakai `CefRequestContext` in-memory per-profil dan menulis **0 baris** ke database SQLite (`history`, `closed_tabs`, `downloads`).
- **Keamanan Berlapis:** Sandbox renderer `Seccomp: 2`, proteksi symlink `O_NOFOLLOW`, dialog konfirmasi download executable/ELF, dialog protokol eksternal bebas shell, ad & tracker blocker `O(1)` (`< 50 µs`), serta halaman internal `banyux://` bertoken anti-CSRF 256-bit constant-time (`X-Banyux-Token`).
- **Integrasi BANYUX OS & Control Center:** Kontrak cepat `< 15 ms` melalui `banyux-browser --status-json`, `banyux-browser --doctor`, dan `banyux-browser --open-page <halaman>`.

---

## Shortcut Keyboard & CLI

| Shortcut / Perintah | Fungsi |
|---|---|
| `Ctrl+T` / `Ctrl+W` / `Ctrl+Shift+T` | Tab baru (`banyux://newtab`) / Tutup tab / Buka kembali tab tertutup |
| `Ctrl+N` / `Ctrl+Shift+N` | Window baru / Window Private Browsing baru |
| `Ctrl+L` / `Ctrl+R` | Fokus address bar / Reload halaman |
| `Ctrl+D` / `Ctrl+H` / `Ctrl+J` | Simpan bookmark / Buka `banyux://history` / Buka `banyux://downloads` |
| `banyux-browser --doctor` | Audit jalur XDG, runtime CEF, sandbox Linux, dan skema WAL SQLite |
| `banyux-browser --status-json` | Output status JSON read-only untuk BANYUX Control Center |

---

## Dokumentasi Arsitektur & Teknis Lengkap (`docs/`)

1. [`docs/architecture.md`](docs/architecture.md) - Arsitektur workspace Rust 5-crate + 3-binary dan batas modul
2. [`docs/engine-integration.md`](docs/engine-integration.md) - ADR CEF 158.0.7 Chrome Runtime & laporan bukti Stage 0
3. [`docs/process-model.md`](docs/process-model.md) - Model multiproses Chromium, Zygote Linux, dan helper subprocess
4. [`docs/security-model.md`](docs/security-model.md) - Sandbox `Seccomp: 2`, Site Isolation, isolasi skema `banyux://`, dan CSRF
5. [`docs/extension-support.md`](docs/extension-support.md) - Matriks API Manifest V3 yang diuji empiris & batas kompatibilitas
6. [`docs/permissions.md`](docs/permissions.md) - Kebijakan izin situs per-profil/per-origin dan protokol eksternal
7. [`docs/profiles.md`](docs/profiles.md) - Isolasi profil persisten dan sesi Private Browsing multi-window
8. [`docs/storage.md`](docs/storage.md) - Skema WAL SQLite 7 tabel, single-writer worker, dan tata letak XDG
9. [`docs/performance.md`](docs/performance.md) - Hasil benchmark PSS/RSS terukur di hardware Intel Celeron N4020
10. [`docs/chromium-update-policy.md`](docs/chromium-update-policy.md) - Kebijakan pembaruan keamanan CEF/Chromium (SLA 7/14 hari)
11. [`docs/packaging.md`](docs/packaging.md) - Pemaketan `.deb`, `.tar.gz`, `PKGBUILD`, AppArmor Ubuntu 24.04, dan ukuran artefak

---

## Lisensi

Kode asli aplikasi **BANYUX Browser** dilisensikan di bawah **GNU General Public License v3.0 or later (`GPL-3.0-or-later`)** (`Copyright (C) 2026 Mukutist`). Distribusi binary Chromium Embedded Framework (CEF) dan komponen Chromium menyertakan pemberitahuan lisensi pihak ketiga lengkap pada `CREDITS.html` (`/usr/lib/banyux-browser/CREDITS.html`).
