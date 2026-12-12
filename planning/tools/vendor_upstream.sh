#!/usr/bin/env bash
# Re-vendor upstream references at pinned commits (DPS-003).
# Usage: planning/tools/vendor_upstream.sh [work-dir]
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
WORK="${1:-$(mktemp -d)}"
DEST="$ROOT/vendor/upstream"
declare -A COMMITS=(
  [dekuNukem/duckyPad]=46dffb33a872035d59ab6c6367c4ac7e158a77e3
  [duckyPad/DuckStack]=ddcad20c3340ba5def67c73a8717ac4b5eb4be42
  [duckyPad/DPDS-Standard-Library]=e6cf8eaee0c8c99057a4ab05a074be051e300c2b
  [duckyPad/duckyPad-Profile-Autoswitcher]=4908a1c482f5208d24706ee9a5372f8b4eeac755
)
for repo in "${!COMMITS[@]}"; do
  name="$(basename "$repo")"
  if [ ! -d "$WORK/$name" ]; then
    git clone -q --filter=blob:none --no-checkout "https://github.com/$repo" "$WORK/$name"
  fi
  git -C "$WORK/$name" checkout -q "${COMMITS[$repo]}"
done
rm -rf "$DEST/duckyPad" "$DEST/DuckStack" "$DEST/DPDS-Standard-Library" "$DEST/autoswitcher"
mkdir -p "$DEST/duckyPad" "$DEST/DuckStack" "$DEST/autoswitcher"
cp -R "$WORK/duckyPad/sample_profiles" "$DEST/duckyPad/"
mkdir -p "$DEST/duckyPad/firmware-evo"
cp "$WORK/duckyPad/firmware/evo/Src/ds_vm.c" "$WORK/duckyPad/firmware/evo/Inc/ds_vm.h" "$DEST/duckyPad/firmware-evo/"
cp "$WORK/duckyPad/LICENSE" "$DEST/duckyPad/" 2>/dev/null || true
cp -R "$WORK/DuckStack/ds_compiler" "$DEST/DuckStack/"
cp "$WORK/DuckStack/LICENSE" "$DEST/DuckStack/" 2>/dev/null || true
cp -R "$WORK/DPDS-Standard-Library" "$DEST/DPDS-Standard-Library" && rm -rf "$DEST/DPDS-Standard-Library/.git"
cp "$WORK/duckyPad-Profile-Autoswitcher/HID_details.md" "$DEST/autoswitcher/"
cp "$WORK/duckyPad-Profile-Autoswitcher/LICENSE" "$DEST/autoswitcher/" 2>/dev/null || true
find "$DEST" -name '__pycache__' -prune -exec rm -rf {} +
echo "vendored into $DEST"
