#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Mukutist
#
# Installs BANYUX Browser (`banyux-browser`, `banyux-browser-bin`, `banyux-browser-helper`),
# the pinned CEF 158.0.7 runtime, desktop metadata, icons, and optional AppArmor profile.
set -euo pipefail
umask 022

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

PREFIX="/usr"
ETC_DIR=""
BIN_SRC_DIR="${REPO_ROOT}/target/release"
CEF_SRC_DIR="${CEF_PATH:-${HOME}/.local/share/cef/158.0.7/cef_linux_x86_64}"
SKIP_CEF_COPY=0
STRIP_CEF=0

while [[ $# -gt 0 ]]; do
    case "$1" in
        --prefix)
            PREFIX="$2"
            shift 2
            ;;
        --etc-dir)
            ETC_DIR="$2"
            shift 2
            ;;
        --bin-dir)
            BIN_SRC_DIR="$2"
            shift 2
            ;;
        --cef-dir)
            CEF_SRC_DIR="$2"
            shift 2
            ;;
        --skip-cef-copy)
            SKIP_CEF_COPY=1
            shift
            ;;
        --strip-cef)
            STRIP_CEF=1
            shift
            ;;
        *)
            echo "Unknown option: $1" >&2
            exit 2
            ;;
    esac
done

if [[ -d "${CEF_SRC_DIR}/158.0.7/cef_linux_x86_64" ]]; then
    CEF_SRC_DIR="${CEF_SRC_DIR}/158.0.7/cef_linux_x86_64"
fi

for req_bin in banyux-browser banyux-browser-bin banyux-browser-helper; do
    if [[ ! -f "${BIN_SRC_DIR}/${req_bin}" ]]; then
        echo "Error: Missing compiled binary '${BIN_SRC_DIR}/${req_bin}'" >&2
        exit 1
    fi
done

DEST_BIN="${PREFIX}/bin"
DEST_LIB="${PREFIX}/lib/banyux-browser"
DEST_APPS="${PREFIX}/share/applications"
DEST_ICONS="${PREFIX}/share/icons/hicolor"
DEST_DOC="${PREFIX}/share/doc/banyux-browser"

install -d -m 0755 "${DEST_BIN}" "${DEST_LIB}" "${DEST_APPS}" "${DEST_DOC}"

install -m 0755 "${BIN_SRC_DIR}/banyux-browser" "${DEST_BIN}/banyux-browser"
install -m 0755 "${BIN_SRC_DIR}/banyux-browser-bin" "${DEST_LIB}/banyux-browser-bin"
install -m 0755 "${BIN_SRC_DIR}/banyux-browser-helper" "${DEST_LIB}/banyux-browser-helper"

if [[ "${SKIP_CEF_COPY}" -eq 0 ]]; then
    if [[ ! -f "${CEF_SRC_DIR}/libcef.so" || ! -f "${CEF_SRC_DIR}/resources.pak" ]]; then
        echo "Error: Missing CEF 158.0.7 runtime files in '${CEF_SRC_DIR}'" >&2
        exit 1
    fi

    for runtime_file in \
        libcef.so \
        libEGL.so \
        libGLESv2.so \
        libvk_swiftshader.so \
        libvulkan.so.1 \
        vk_swiftshader_icd.json \
        icudtl.dat \
        v8_context_snapshot.bin \
        resources.pak \
        chrome_100_percent.pak \
        chrome_200_percent.pak \
        CREDITS.html; do
        if [[ -f "${CEF_SRC_DIR}/${runtime_file}" ]]; then
            cp -a "${CEF_SRC_DIR}/${runtime_file}" "${DEST_LIB}/${runtime_file}"
        fi
    done

    if [[ -d "${CEF_SRC_DIR}/locales" ]]; then
        install -d -m 0755 "${DEST_LIB}/locales"
        cp -a "${CEF_SRC_DIR}/locales/." "${DEST_LIB}/locales/"
    fi

    if [[ "${STRIP_CEF}" -eq 1 ]] && command -v strip >/dev/null 2>&1; then
        for so_file in libcef.so libEGL.so libGLESv2.so libvk_swiftshader.so libvulkan.so.1; do
            if [[ -f "${DEST_LIB}/${so_file}" ]]; then
                strip --strip-unneeded "${DEST_LIB}/${so_file}"
            fi
        done
    fi
fi

install -m 0644 "${REPO_ROOT}/packaging/desktop/org.banyux.Browser.desktop" \
    "${DEST_APPS}/org.banyux.Browser.desktop"
if [[ "${PREFIX}" != "/usr" && "${PREFIX}" != */usr ]]; then
    sed -i "s|^Exec=banyux-browser|Exec=${DEST_BIN}/banyux-browser|g" \
        "${DEST_APPS}/org.banyux.Browser.desktop"
    sed -i "s|^TryExec=banyux-browser|TryExec=${DEST_BIN}/banyux-browser|g" \
        "${DEST_APPS}/org.banyux.Browser.desktop"
fi

install -d -m 0755 "${DEST_ICONS}/scalable/apps"
install -m 0644 "${REPO_ROOT}/resources/icons/hicolor/scalable/apps/org.banyux.Browser.svg" \
    "${DEST_ICONS}/scalable/apps/org.banyux.Browser.svg"

for sz in 16x16 24x24 32x32 48x48 64x64 128x128 256x256 512x512; do
    install -d -m 0755 "${DEST_ICONS}/${sz}/apps"
    install -m 0644 "${REPO_ROOT}/resources/icons/hicolor/${sz}/apps/org.banyux.Browser.png" \
        "${DEST_ICONS}/${sz}/apps/org.banyux.Browser.png"
done

install -m 0644 "${REPO_ROOT}/LICENSE" "${DEST_DOC}/LICENSE"

if [[ -n "${ETC_DIR}" ]]; then
    install -d -m 0755 "${ETC_DIR}/apparmor.d"
    install -m 0644 "${REPO_ROOT}/packaging/apparmor/banyux-browser" \
        "${ETC_DIR}/apparmor.d/banyux-browser"
fi

echo "[BANYUX Browser] Installed cleanly under prefix '${PREFIX}'"
