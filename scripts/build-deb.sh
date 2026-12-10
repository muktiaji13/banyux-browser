#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Mukutist
#
# Builds `banyux-browser_<ver>_amd64.deb` with stripped CEF 158.0.7 runtime,
# Ubuntu 24.04 / BANYUX OS AppArmor profile, and preserved CREDITS.html notices.
set -euo pipefail
umask 022

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
VERSION="${1:-0.1.0}"
OUT_DIR="${2:-${REPO_ROOT}/dist}"
BIN_DIR="${BIN_DIR:-${REPO_ROOT}/target/release}"
CEF_SRC="${CEF_PATH:-${HOME}/.local/share/cef/158.0.7/cef_linux_x86_64}"

mkdir -p "${OUT_DIR}"
STAGE_DIR="$(mktemp -d)"
trap 'rm -rf "${STAGE_DIR}"' EXIT

PKG_ROOT="${STAGE_DIR}/banyux-browser_${VERSION}_amd64"
mkdir -p "${PKG_ROOT}/DEBIAN"

"${REPO_ROOT}/scripts/install.sh" \
    --prefix "${PKG_ROOT}/usr" \
    --etc-dir "${PKG_ROOT}/etc" \
    --bin-dir "${BIN_DIR}" \
    --cef-dir "${CEF_SRC}" \
    --strip-cef

# Normalize Exec= back to `/usr/bin/banyux-browser %U` inside staged .desktop
sed -i 's|^Exec=.*banyux-browser|Exec=/usr/bin/banyux-browser|g' \
    "${PKG_ROOT}/usr/share/applications/org.banyux.Browser.desktop"
sed -i 's|^TryExec=.*banyux-browser|TryExec=/usr/bin/banyux-browser|g' \
    "${PKG_ROOT}/usr/share/applications/org.banyux.Browser.desktop"

INSTALLED_KB="$(du -sk "${PKG_ROOT}/usr" "${PKG_ROOT}/etc" | awk '{s+=$1} END {print s}')"

sed "s/^Version:.*/Version: ${VERSION}/" "${REPO_ROOT}/packaging/debian/control" > "${PKG_ROOT}/DEBIAN/control"
echo "Installed-Size: ${INSTALLED_KB}" >> "${PKG_ROOT}/DEBIAN/control"
echo "/etc/apparmor.d/banyux-browser" > "${PKG_ROOT}/DEBIAN/conffiles"

install -m 0755 "${REPO_ROOT}/packaging/debian/postinst" "${PKG_ROOT}/DEBIAN/postinst"
install -m 0755 "${REPO_ROOT}/packaging/debian/postrm" "${PKG_ROOT}/DEBIAN/postrm"
install -m 0644 "${REPO_ROOT}/packaging/debian/copyright" "${PKG_ROOT}/usr/share/doc/banyux-browser/copyright"

DEB_OUT="${OUT_DIR}/banyux-browser_${VERSION}_amd64.deb"
rm -f "${DEB_OUT}"
if command -v dpkg-deb >/dev/null 2>&1; then
    dpkg-deb --root-owner-group --build "${PKG_ROOT}" "${DEB_OUT}"
else
    printf '2.0\n' > "${STAGE_DIR}/debian-binary"
    (cd "${PKG_ROOT}/DEBIAN" && tar --owner=0 --group=0 -czf "${STAGE_DIR}/control.tar.gz" .)
    (cd "${PKG_ROOT}" && tar --owner=0 --group=0 -czf "${STAGE_DIR}/data.tar.gz" ./usr ./etc)
    (cd "${STAGE_DIR}" && ar rcs "${DEB_OUT}" debian-binary control.tar.gz data.tar.gz)
fi
echo "[BANYUX Browser] Built Debian package: ${DEB_OUT}"
