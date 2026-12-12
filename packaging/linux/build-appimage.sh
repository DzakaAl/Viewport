#!/usr/bin/env bash
# Builds Viewport-<version>-x86_64.AppImage from an extracted release folder.
# usage: build-appimage.sh <release-folder> <output-dir> [appimagetool]
set -euo pipefail
SRC="$(cd "$1" && pwd)"; OUT="$(mkdir -p "$2" && cd "$2" && pwd)"; TOOL="${3:-appimagetool}"
VERSION="${VIEWPORT_VERSION:-dev}"
APPDIR="$(mktemp -d)/Viewport.AppDir"
mkdir -p "$APPDIR/usr/lib/viewport"
cp -R "$SRC"/. "$APPDIR/usr/lib/viewport/"
rm -f "$APPDIR/usr/lib/viewport/install.sh"
cp "$SRC/icons/viewport-256.png" "$APPDIR/viewport.png"
cat > "$APPDIR/viewport.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Viewport
Comment=Test a website on many devices at once
Exec=viewport
Icon=viewport
Categories=Development;WebDevelopment;
Terminal=false
DESKTOP
cat > "$APPDIR/AppRun" <<'RUN'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
exec "$HERE/usr/lib/viewport/viewport" "$@"
RUN
chmod +x "$APPDIR/AppRun"
ARCH=x86_64 "$TOOL" --no-appstream "$APPDIR" "$OUT/Viewport-$VERSION-x86_64.AppImage"
echo "$OUT/Viewport-$VERSION-x86_64.AppImage"
