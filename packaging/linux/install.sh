#!/usr/bin/env bash
# Adds Viewport to your application menu and puts `viewport` on your PATH.
# Run it from the extracted release folder. Nothing outside your home directory is touched.
set -euo pipefail
DIR="$(cd "$(dirname "$0")" && pwd)"
BIN="$HOME/.local/bin"
APPS="$HOME/.local/share/applications"
ICONS="$HOME/.local/share/icons/hicolor"
mkdir -p "$BIN" "$APPS"
ln -sfn "$DIR/viewport" "$BIN/viewport"
for n in 64 128 256 512; do
  mkdir -p "$ICONS/${n}x${n}/apps"
  cp "$DIR/icons/viewport-$n.png" "$ICONS/${n}x${n}/apps/viewport.png"
done
cat > "$APPS/viewport.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Viewport
Comment=Test a website on many devices at once
Exec=$DIR/viewport
Icon=viewport
Categories=Development;WebDevelopment;
StartupWMClass=viewport
Terminal=false
DESKTOP
update-desktop-database "$APPS" >/dev/null 2>&1 || true
echo "Installed. Open Viewport from your app menu, or run: viewport"
echo "Connect Claude Code with: claude mcp add viewport -- $DIR/viewport mcp"
