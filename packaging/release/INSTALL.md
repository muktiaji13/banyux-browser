# BANYUX Browser - Release Installation Guide

**Application ID:** `org.banyux.Browser`  
**Version:** `v0.1.0` (CEF `158.0.7` / Chromium `158.0.8127.108`)  
**Supported Platforms:** BANYUX OS, Ubuntu 24.04 LTS (`x86_64`), Arch Linux (`x86_64`)

---

## 1. Before You Install - Linux Sandbox Requirement

BANYUX Browser enforces Chromium's multi-process User-Namespace + Seccomp-BPF sandbox (`no_sandbox = 0`) and **never** runs as `root` or disables sandboxing.

- **BANYUX OS / Ubuntu 24.04 LTS:** Our `.deb` package automatically installs `/etc/apparmor.d/banyux-browser` so Ubuntu's `kernel.apparmor_restrict_unprivileged_userns = 1` permits Chromium's user-namespace sandbox safely.
- **Arch Linux / Other Distros:** Ensure `sysctl kernel.unprivileged_userns_clone` is `1` (default on standard `linux` kernel; on `linux-hardened`, enable `kernel.unprivileged_userns_clone=1`).

---

## 2. Option A - Install `.deb` on BANYUX OS / Ubuntu 24.04 LTS (Recommended)

```bash
sha256sum -c SHA256SUMS --ignore-missing
sudo apt-get update
sudo apt-get install -y ./banyux-browser_0.1.0_amd64.deb
banyux-browser --doctor
```

---

## 3. Option B - Install Portable `.tar.gz` Bundle

```bash
sha256sum -c SHA256SUMS --ignore-missing
tar -xzf banyux-browser-0.1.0-linux-x86_64.tar.gz
cd banyux-browser-0.1.0-linux-x86_64
sudo cp -a usr/. /usr/
# On Ubuntu 24.04 / BANYUX OS with AppArmor userns restriction:
sudo cp -a etc/apparmor.d/banyux-browser /etc/apparmor.d/banyux-browser
sudo apparmor_parser -r /etc/apparmor.d/banyux-browser || true
banyux-browser --doctor
```

---

## 4. Option C - Build & Install on Arch Linux (`PKGBUILD`)

```bash
cd packaging/arch
makepkg -si
banyux-browser --doctor
```
