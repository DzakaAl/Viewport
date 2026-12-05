#!/usr/bin/env bash
# Links CEF runtime files next to the built binary so it can run from target/<profile>.
set -euo pipefail
PROFILE="${1:-debug}"
CEF_PATH="${CEF_PATH:-$HOME/.local/share/cef}"
OUT="$(dirname "$0")/../target/$PROFILE"
mkdir -p "$OUT"
for f in "$CEF_PATH"/*; do
  case "$(basename "$f")" in include|cmake|libcef_dll|CMakeLists.txt|archive.json|CREDITS.html|*.txt) continue;; esac
  ln -sfn "$f" "$OUT/"
done
