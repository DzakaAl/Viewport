#!/usr/bin/env bash
# Builds viewport_<version>_amd64.deb from an extracted release folder.
# usage: build-deb.sh <release-folder> <output-dir>
set -euo pipefail
SRC="$(cd "$1" && pwd)"; OUT="$(mkdir -p "$2" && cd "$2" && pwd)"
VERSION="${VIEWPORT_VERSION:-0.0.0}"
ROOT="$(mktemp -d)"
trap 'rm -rf "$ROOT"' EXIT
chmod 755 "$ROOT"
mkdir -p "$ROOT/DEBIAN" "$ROOT/opt/viewport" "$ROOT/usr/bin" "$ROOT/usr/share/applications"
cp -R "$SRC"/. "$ROOT/opt/viewport/"
rm -rf "$ROOT/opt/viewport/install.sh" "$ROOT/opt/viewport/icons"
ln -s /opt/viewport/viewport "$ROOT/usr/bin/viewport"
for n in 64 128 256 512; do
  install -Dm644 "$SRC/icons/viewport-$n.png" "$ROOT/usr/share/icons/hicolor/${n}x${n}/apps/viewport.png"
done
cat > "$ROOT/usr/share/applications/viewport.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Viewport
Comment=Test a website on many devices at once
Exec=/opt/viewport/viewport
Icon=viewport
Categories=Development;WebDevelopment;
StartupWMClass=viewport
Terminal=false
DESKTOP
chmod -R u+rwX,go+rX,go-w "$ROOT"
# The `t64` names are the same libraries on Ubuntu 24.04+ and Debian 13+.
cat > "$ROOT/DEBIAN/control" <<CONTROL
Package: viewport
Version: $VERSION
Architecture: amd64
Maintainer: DzakaAl <DzakaAl@users.noreply.github.com>
Section: devel
Priority: optional
Homepage: https://github.com/DzakaAl/Viewport
Installed-Size: $(du -sk --exclude=DEBIAN "$ROOT" | cut -f1)
Depends: libc6, libglib2.0-0t64 | libglib2.0-0, libnss3, libnspr4, libatk1.0-0t64 | libatk1.0-0, libatk-bridge2.0-0t64 | libatk-bridge2.0-0, libatspi2.0-0t64 | libatspi2.0-0, libcups2t64 | libcups2, libdbus-1-3, libx11-6, libxcomposite1, libxdamage1, libxext6, libxfixes3, libxrandr2, libgbm1, libexpat1, libxcb1, libxkbcommon0, libcairo2, libpango-1.0-0, libudev1, libasound2t64 | libasound2
Description: Test a website on many devices at once
 Multi-device responsive testing on real Chromium, controllable by AI coding
 agents over MCP.
CONTROL
dpkg-deb -Zxz --root-owner-group --build "$ROOT" "$OUT/viewport_${VERSION}_amd64.deb"
