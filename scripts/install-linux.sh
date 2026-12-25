#!/usr/bin/env bash
# Build and install L.A.R.P.Y. for the current Linux user (no sudo required).
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

cargo build --release -p larpy-app --bin larpy

BIN_DIR="${HOME}/.local/bin"
APP_DIR="${HOME}/.local/share/larpy"
DESKTOP_DIR="${HOME}/.local/share/applications"
mkdir -p "$BIN_DIR" "$APP_DIR" "$DESKTOP_DIR"
install -m 0755 target/release/larpy "$BIN_DIR/larpy"
install -m 0644 assets/icon.png "$APP_DIR/icon.png"
cat > "$DESKTOP_DIR/larpy.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Version=1.0
Name=L.A.R.P.Y.
GenericName=Personal AI Companion
Comment=Native Rust desktop AI companion with local Reader and push-to-talk voice
Exec=${BIN_DIR}/larpy
Icon=${APP_DIR}/icon.png
Terminal=false
Categories=Utility;Office;Education;
StartupWMClass=larpy
DESKTOP
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database "$DESKTOP_DIR" >/dev/null 2>&1 || true
fi
echo "Installed L.A.R.P.Y. to ${BIN_DIR}/larpy"
echo "Launch it from your desktop app menu or run: ${BIN_DIR}/larpy"
