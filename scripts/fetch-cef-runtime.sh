#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Mukutist
#
# Offline-first & Resumable CEF 158.0.7 Linux x86_64 Minimal Runtime Installer.
# Accepts a locally downloaded .tar.bz2 (from arguments, ~/Downloads, or ~/.local/share/cef/158.0.7),
# or downloads via resumable `curl -C -` in CI when online, verifies both SHA-1 and SHA-256 checksums,
# unpacks into the exact `cef_linux_x86_64` layout expected by `cef-dll-sys`, and writes `archive.json`.
set -euo pipefail
umask 022

CEF_INPUT="${CEF_PATH:-${HOME}/.local/share/cef}"
CEF_SHORT_VER="158.0.7"
CEF_FULL_VER="158.0.7+g8900448+chromium-158.0.8127.108"
ARCHIVE_NAME="cef_binary_${CEF_FULL_VER}_linux64_minimal.tar.bz2"
EXTRACT_STEM="cef_binary_${CEF_FULL_VER}_linux64_minimal"
ARCHIVE_URL="https://cef-builds.spotifycdn.com/cef_binary_158.0.7%2Bg8900448%2Bchromium-158.0.8127.108_linux64_minimal.tar.bz2"
EXPECTED_SHA1="8254a68ce46a6eff19c76ad964dcab5f5d50b02d"
EXPECTED_SHA256="c3000d1c405d083ecc8607908a1c211a1ea069c208a129de32d1fdf462381085"

if [[ "$(basename "${CEF_INPUT}")" == "cef_linux_x86_64" ]]; then
    TARGET_DIR="${CEF_INPUT}"
    VERSION_PARENT="$(dirname "${TARGET_DIR}")"
else
    VERSION_PARENT="${CEF_INPUT}/${CEF_SHORT_VER}"
    TARGET_DIR="${VERSION_PARENT}/cef_linux_x86_64"
fi

if [[ -f "${TARGET_DIR}/libcef.so" && -f "${TARGET_DIR}/archive.json" && -f "${TARGET_DIR}/icudtl.dat" && -f "${TARGET_DIR}/resources.pak" ]]; then
    echo "[CEF Runtime] Ready & verified at ${TARGET_DIR}"
    exit 0
fi

mkdir -p "${VERSION_PARENT}"

CANDIDATE="${1:-}"
if [[ -z "${CANDIDATE}" ]]; then
    for p in \
        "${VERSION_PARENT}/${ARCHIVE_NAME}" \
        "${HOME}/Downloads/${ARCHIVE_NAME}" \
        "${PWD}/${ARCHIVE_NAME}"; do
        if [[ -f "${p}" ]]; then
            CANDIDATE="${p}"
            break
        fi
    done
fi

if [[ -z "${CANDIDATE}" || ! -f "${CANDIDATE}" ]]; then
    if [[ "${BANYUX_OFFLINE_ONLY:-0}" == "1" ]]; then
        echo "Error: Archive ${ARCHIVE_NAME} not found in offline mode." >&2
        exit 1
    fi
    CANDIDATE="${VERSION_PARENT}/${ARCHIVE_NAME}"
    echo "[CEF Runtime] Downloading ${ARCHIVE_NAME} via resumable curl..."
    curl -fL --retry 5 --retry-delay 3 -C - -o "${CANDIDATE}" "${ARCHIVE_URL}"
fi

echo "[CEF Runtime] Verifying SHA-1 and SHA-256 of ${CANDIDATE}..."
ACTUAL_SHA1="$(sha1sum "${CANDIDATE}" | awk '{print $1}')"
ACTUAL_SHA256="$(sha256sum "${CANDIDATE}" | awk '{print $1}')"
if [[ "${ACTUAL_SHA1}" != "${EXPECTED_SHA1}" || "${ACTUAL_SHA256}" != "${EXPECTED_SHA256}" ]]; then
    CUR_BYTES="$(stat -c%s "${CANDIDATE}" 2>/dev/null || echo 0)"
    echo "Error: Archive incomplete or checksum mismatch!" >&2
    echo "  Current size    : ${CUR_BYTES} / 339832832 bytes" >&2
    echo "  Expected SHA1   : ${EXPECTED_SHA1} (got ${ACTUAL_SHA1})" >&2
    echo "  Expected SHA256 : ${EXPECTED_SHA256} (got ${ACTUAL_SHA256})" >&2
    exit 1
fi

echo "[CEF Runtime] Checksums verified. Extracting into ${TARGET_DIR}..."
WORK_EXTRACT="${VERSION_PARENT}/.extract_tmp_$$"
rm -rf "${WORK_EXTRACT}" "${TARGET_DIR}"
mkdir -p "${WORK_EXTRACT}"
trap 'rm -rf "${WORK_EXTRACT}"' EXIT

tar -xjf "${CANDIDATE}" -C "${WORK_EXTRACT}"
SRC="${WORK_EXTRACT}/${EXTRACT_STEM}"

mv "${SRC}/Release" "${TARGET_DIR}"
cp -a "${SRC}/Resources/." "${TARGET_DIR}/"
mv "${SRC}/CMakeLists.txt" "${TARGET_DIR}/CMakeLists.txt"
mv "${SRC}/cmake" "${TARGET_DIR}/cmake"
mv "${SRC}/include" "${TARGET_DIR}/include"
mv "${SRC}/libcef_dll" "${TARGET_DIR}/libcef_dll"
mv "${SRC}/CREDITS.html" "${TARGET_DIR}/CREDITS.html"

cat > "${TARGET_DIR}/archive.json" <<EOF
{
  "type": "minimal",
  "name": "${ARCHIVE_NAME}",
  "sha1": "${EXPECTED_SHA1}"
}
EOF

rm -rf "${WORK_EXTRACT}"
echo "[CEF Runtime] Successfully installed verified CEF runtime to ${TARGET_DIR}"
