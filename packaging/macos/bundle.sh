#!/usr/bin/env bash
# Builds Viewport.app and its .dmg installer from the release binary and an exported CEF directory.
# usage: bundle.sh <viewport-binary> <cef-dir> <output-dir>
set -euo pipefail
BIN="$1"; CEF="$2"; OUT="$(mkdir -p "$3" && cd "$3" && pwd)"
VERSION="${VIEWPORT_VERSION:-0.0.0}"
APP="$OUT/Viewport.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Frameworks" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/viewport"
cp -R "$CEF/Chromium Embedded Framework.framework" "$APP/Contents/Frameworks/"

# App icon: macOS wants one .icns holding every size.
ICONS="$(cd "$(dirname "$0")/../../app/assets/icons" && pwd)"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
SET="$TMP/Viewport.iconset"
mkdir -p "$SET"
for n in 16 32 128 256 512; do
  for scale in 1 2; do
    px=$((n * scale))
    [ "$px" -gt 512 ] && continue
    suffix=""; [ "$scale" = 2 ] && suffix="@2x"
    sips -z "$px" "$px" "$ICONS/viewport-512.png" --out "$SET/icon_${n}x${n}$suffix.png" > /dev/null
  done
done
iconutil -c icns "$SET" -o "$APP/Contents/Resources/Viewport.icns"

plist() { # <path> <executable> <bundle id> <ui-element 0|1>
  cat > "$1" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>$2</string>
<key>CFBundleIdentifier</key><string>$3</string>
<key>CFBundleName</key><string>$2</string>
<key>CFBundleDisplayName</key><string>Viewport</string>
<key>CFBundleIconFile</key><string>Viewport</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$VERSION</string>
<key>CFBundleVersion</key><string>$VERSION</string>
<key>LSMinimumSystemVersion</key><string>12.0</string>
<key>NSHighResolutionCapable</key><true/>
<key>NSSupportsAutomaticGraphicsSwitching</key><true/>
$( [ "$4" = 1 ] && echo '<key>LSUIElement</key><true/>' )
</dict></plist>
PLIST
}
plist "$APP/Contents/Info.plist" viewport dev.viewport.app 0

for kind in "" " (GPU)" " (Renderer)" " (Plugin)" " (Alerts)"; do
  NAME="viewport Helper$kind"
  H="$APP/Contents/Frameworks/$NAME.app/Contents"
  mkdir -p "$H/MacOS"
  cp "$BIN" "$H/MacOS/$NAME"
  id="dev.viewport.app.helper$(echo "$kind" | tr -d ' ()' | tr 'A-Z' 'a-z')"
  plist "$H/Info.plist" "$NAME" "$id" 1
done
# Ad-hoc signature so Apple Silicon accepts the bundle (users still allow it once in System Settings).
codesign --force --deep --sign - "$APP" || true
# The usual installer window: drag Viewport onto Applications.
mkdir "$TMP/dmg"
ditto "$APP" "$TMP/dmg/Viewport.app"
ln -s /Applications "$TMP/dmg/Applications"
DMG="$OUT/viewport-$VERSION-macos-arm64.dmg"
hdiutil create -volname Viewport -srcfolder "$TMP/dmg" -fs HFS+ -format UDZO -ov "$DMG"
echo "$DMG"
