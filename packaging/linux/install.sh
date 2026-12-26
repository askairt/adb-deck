#!/usr/bin/env bash
set -euo pipefail

PREFIX="${PREFIX:-$HOME/.local}"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

install -Dm755 "${SCRIPT_DIR}/adb-deck" "${PREFIX}/bin/adb-deck"
install -Dm644 "${SCRIPT_DIR}/adb-deck.png" "${PREFIX}/share/icons/hicolor/256x256/apps/adb-deck.png"

mkdir -p "${PREFIX}/share/applications"
sed "s|Exec=/usr/bin/adb-deck|Exec=${PREFIX}/bin/adb-deck|g" "${SCRIPT_DIR}/adb-deck.desktop" \
    > "${PREFIX}/share/applications/adb-deck.desktop"

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "${PREFIX}/share/applications" 2>/dev/null || true
fi

echo "Installed AdbDeck to ${PREFIX}/bin/adb-deck"
