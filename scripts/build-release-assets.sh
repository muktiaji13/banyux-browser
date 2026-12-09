#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Mukutist
#
# Produces complete GitHub Release deliverables in `dist/`:
# - banyux-browser_<ver>_amd64.deb (when dpkg-deb is available)
# - banyux-browser-<ver>-linux-x86_64.tar.gz (portable self-contained bundle with stripped CEF)
# - install.sh
# - INSTALL.md
# - SHA256SUMS
set -euo pipefail
umask 022

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
VERSION="${1:-0.1.0}"
OUT_DIR="${REPO_ROOT}/dist"
CEF_SRC="${CEF_PATH:-${HOME}/.local/share/cef/158.0.7/cef_linux_x86_64}"

if [[ -d "${CEF_SRC}/158.0.7/cef_linux_x86_64" ]]; then
    CEF_SRC="${CEF_SRC}/158.0.7/cef_linux_x86_64"
fi

rm -rf "${OUT_DIR}"
mkdir -p "${OUT_DIR}"

CEF_PATH="${CEF_SRC}" \
CMAKE_BUILD_PARALLEL_LEVEL=1 \
CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-1}" \
RUSTFLAGS="--remap-path-prefix=${REPO_ROOT}=/build/banyux-browser --remap-path-prefix=${HOME}=/build/user" \
    cargo build --release --bins

if command -v dpkg-deb >/dev/null 2>&1; then
    CEF_PATH="${CEF_SRC}" BIN_DIR="${REPO_ROOT}/target/release" \
        "${REPO_ROOT}/scripts/build-deb.sh" "${VERSION}" "${OUT_DIR}"
fi

TAR_STAGE="$(mktemp -d)"
trap 'rm -rf "${TAR_STAGE}"' EXIT
BUNDLE_DIR="${TAR_STAGE}/banyux-browser-${VERSION}-linux-x86_64"
mkdir -p "${BUNDLE_DIR}"

"${REPO_ROOT}/scripts/install.sh" \
    --prefix "${BUNDLE_DIR}/usr" \
    --etc-dir "${BUNDLE_DIR}/etc" \
    --bin-dir "${REPO_ROOT}/target/release" \
    --cef-dir "${CEF_SRC}" \
    --strip-cef

sed -i 's|^Exec=.*banyux-browser|Exec=banyux-browser|g' \
    "${BUNDLE_DIR}/usr/share/applications/org.banyux.Browser.desktop"
sed -i 's|^TryExec=.*banyux-browser|TryExec=banyux-browser|g' \
    "${BUNDLE_DIR}/usr/share/applications/org.banyux.Browser.desktop"

cp -a "${REPO_ROOT}/packaging/release/INSTALL.md" "${BUNDLE_DIR}/INSTALL.md"
cp -a "${REPO_ROOT}/LICENSE" "${BUNDLE_DIR}/LICENSE"

TAR_OUT="${OUT_DIR}/banyux-browser-${VERSION}-linux-x86_64.tar.gz"
tar -C "${TAR_STAGE}" -czf "${TAR_OUT}" "banyux-browser-${VERSION}-linux-x86_64"

cp -a "${REPO_ROOT}/scripts/install.sh" "${OUT_DIR}/install.sh"
cp -a "${REPO_ROOT}/packaging/release/INSTALL.md" "${OUT_DIR}/INSTALL.md"

(
    cd "${OUT_DIR}"
    sha256sum ./* > SHA256SUMS
)

echo "[BANYUX Browser] Release assets ready in ${OUT_DIR}"
