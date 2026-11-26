#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
PLATFORM="${PLATFORM:-}"
WITH_WEB_UI="${WITH_WEB_UI:-0}"
WEB_ARCHIVE="${WEB_ARCHIVE:-}"
OUT_DIR="${OUT_DIR:-}"

if [[ -z "$PLATFORM" ]]; then
  case "$(uname -s)-$(uname -m)" in
    Linux-x86_64) PLATFORM=linux-x86_64 ;;
    Linux-aarch64) PLATFORM=linux-aarch64 ;;
    Darwin-arm64|Darwin-aarch64) PLATFORM=macos-aarch64 ;;
    Darwin-x86_64) PLATFORM=macos-x86_64 ;;
    *) echo "set PLATFORM=..."; exit 1 ;;
  esac
fi

if [[ -z "$OUT_DIR" ]]; then
  OUT_DIR="$ROOT/dist/acowork/gridcraft-$PLATFORM"
fi

echo "Building gridcraft-acowork (release)..."
(
  cd "$ROOT"
  cargo build -p gridcraft-acowork --release
)
TARGET_DIR="$(cd "$ROOT" && cargo metadata --format-version 1 --no-deps | python -c "import json,sys; print(json.load(sys.stdin)['target_directory'])")"
BIN_SRC="$TARGET_DIR/release/gridcraft-acowork"
[[ -f "$BIN_SRC" ]] || { echo "missing $BIN_SRC (target_directory=$TARGET_DIR)"; exit 1; }

rm -rf "$OUT_DIR"
mkdir -p "$OUT_DIR/bin" "$OUT_DIR/ui" "$OUT_DIR/assets"
cp "$BIN_SRC" "$OUT_DIR/bin/gridcraft-acowork"
chmod +x "$OUT_DIR/bin/gridcraft-acowork"

ENTRY="bin/gridcraft-acowork"
sed -e "s|platforms = \[[^]]*\]|platforms = [\"$PLATFORM\"]|" \
    -e "s|entry = \"[^\"]*\"|entry = \"$ENTRY\"|" \
    "$ROOT/packaging/acowork/app.toml" > "$OUT_DIR/app.toml"

if [[ -n "$WEB_ARCHIVE" && "$WITH_WEB_UI" == "1" ]]; then
  echo "pass either WITH_WEB_UI=1 or WEB_ARCHIVE, not both" >&2
  exit 1
fi
if [[ -n "$WEB_ARCHIVE" ]]; then
  [[ -f "$WEB_ARCHIVE" ]] || { echo "missing web archive: $WEB_ARCHIVE" >&2; exit 1; }
  echo "Unpacking prebuilt web UI from $WEB_ARCHIVE"
  tmp="$(mktemp -d)"
  unzip -q "$WEB_ARCHIVE" -d "$tmp"
  index="$(find "$tmp" -name index.html -print -quit)"
  [[ -n "$index" ]] || { echo "web archive has no index.html" >&2; exit 1; }
  cp -R "$(dirname "$index")/." "$OUT_DIR/ui/"
  rm -rf "$tmp"
elif [[ "$WITH_WEB_UI" == "1" ]]; then
  # A hosted build that can show a Chinese interface needs the faces: craft-fonts for Japanese and
  # Korean, and a subset of the Chinese face cut from this repository's own catalog — the full face
  # is 13.3 MB, which is exactly what the web allowlist exists to keep out. Without a checkout the
  # build still succeeds and offers only the languages its fonts cover, as everywhere else in this
  # pipeline treats craft-fonts as optional input.
  fonts="${CRAFT_FONTS_DIR:-$(cd "$ROOT/.." && pwd)/craft-fonts}"
  if [[ -f "$fonts/fonts/manifest.txt" ]]; then
    export CRAFT_FONTS_DIR="$fonts"
    hans="$ROOT/dist/fonts/gridcraft-ui-hans.ttf"
    python3 "$ROOT/packaging/acowork/subset-ui-font.py" --fonts-dir "$fonts" --out "$hans"
    export GRIDCRAFT_UI_HANS="$hans"
    echo "gridcraft-web: craft-fonts $fonts, interface Chinese $hans"
  else
    echo "warning: no craft-fonts checkout at $fonts (set CRAFT_FONTS_DIR): the web build carries no CJK face" >&2
  fi
  echo "Building gridcraft-web via trunk..."
  (cd "$ROOT/apps/gridcraft-web" && trunk build --release)
  cp -R "$ROOT/dist/web/." "$OUT_DIR/ui/"
else
  cp -R "$ROOT/packaging/acowork/ui/." "$OUT_DIR/ui/"
fi

if [[ -f "$ROOT/assets/app-icon/hicolor/512x512/apps/ai.storyteller.gridcraft.png" ]]; then
  cp "$ROOT/assets/app-icon/hicolor/512x512/apps/ai.storyteller.gridcraft.png" "$OUT_DIR/assets/icon.png"
elif [[ -f "$ROOT/assets/icon/icon_512.png" ]]; then
  cp "$ROOT/assets/icon/icon_512.png" "$OUT_DIR/assets/icon.png"
elif [[ -f "$ROOT/assets/app-icon/gridcraft-512.png" ]]; then
  cp "$ROOT/assets/app-icon/gridcraft-512.png" "$OUT_DIR/assets/icon.png"
elif [[ -f "$ROOT/assets/app-icon/gridcraft-macos-512.png" ]]; then
  cp "$ROOT/assets/app-icon/gridcraft-macos-512.png" "$OUT_DIR/assets/icon.png"
fi

cp "$ROOT/LICENSE-MIT" "$OUT_DIR/LICENSE-MIT"
cp "$ROOT/LICENSE-APACHE" "$OUT_DIR/LICENSE-APACHE"
cp "$ROOT/packaging/acowork/NOTICE" "$OUT_DIR/NOTICE"
if [[ -f "$ROOT/assets/app-icon/LICENSE.txt" ]]; then
  cp "$ROOT/assets/app-icon/LICENSE.txt" "$OUT_DIR/assets/ICON-LICENSE.txt"
fi

echo "Staged unsigned app tree at $OUT_DIR"
echo "Next: acowork-pack-app --app-dir \"$OUT_DIR\" --output \"$OUT_DIR.app\""
