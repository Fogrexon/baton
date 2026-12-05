#!/bin/bash
# WebDriver (tauri-driver + WebKitWebDriver) で win-dev-desktop を操作し、
# ダーク/ライト各 11 状態を撮る。座標・キー合成は使わない。
#
#   DS_BOT_LINK=~/.dsh/profiles/web/node_modules/ds-bot/link.js \
#     bash app/desktop/scripts/screenshots/shoot.sh dark light
set -u
THEMES=("$@"); [ ${#THEMES[@]} -eq 0 ] && THEMES=(dark light)
HERE=$(cd "$(dirname "$0")" && pwd)
APP=${APP:-$(cd "$HERE/../.." && pwd)/target/release/baton-desktop}
CLI=${CLI:-$(cd "$HERE/../.." && pwd)/../target/release/baton}
OUT=${OUT:-$HOME/work/win-dev/EVIDENCE}
WORK=${WORK:-/tmp/win-dev-shots}
export DISPLAY=:99
mkdir -p "$OUT" "$WORK"
node "$HERE/shoot.mjs" --themes "${THEMES[@]}" --app "$APP" --cli "$CLI" --out "$OUT" --work "$WORK" --prefix "${PREFIX:-design-0.5.0}"
