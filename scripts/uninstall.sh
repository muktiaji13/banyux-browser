#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Mukutist
set -euo pipefail

PREFIX="/usr"
ETC_DIR=""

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
        *)
            echo "Unknown option: $1" >&2
            exit 2
            ;;
    esac
done

rm -f "${PREFIX}/bin/banyux-browser"
rm -rf "${PREFIX}/lib/banyux-browser"
rm -f "${PREFIX}/share/applications/org.banyux.Browser.desktop"
rm -rf "${PREFIX}/share/doc/banyux-browser"
rm -f "${PREFIX}/share/icons/hicolor/scalable/apps/org.banyux.Browser.svg"

for sz in 16x16 24x24 32x32 48x48 64x64 128x128 256x256 512x512; do
    rm -f "${PREFIX}/share/icons/hicolor/${sz}/apps/org.banyux.Browser.png"
done

if [[ -n "${ETC_DIR}" ]]; then
    rm -f "${ETC_DIR}/apparmor.d/banyux-browser"
fi

echo "[BANYUX Browser] Uninstalled cleanly from prefix '${PREFIX}'"
