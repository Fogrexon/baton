#!/usr/bin/env bash
# Phase 0 の macOS 実証（egui 版の .app 差し替え）。
#
#   bash e2e/phase0/macos.sh --bundle <0.7.0-beta の Baton.app> --feed <latest.json と beta2 の tar.gz>
#       --work <作業 dir> --version-now 0.7.0-beta --version-next 0.7.0-beta.2 --port 8788
#
# 見るもの:
#   - Baton.app.tar.gz（beta2）を受け取って、~/Applications の .app を差し替えられるか
#   - 差し替え後の版（Info.plist と制御チャネル）
#   - 設定と鍵（config.json の sha256）が残るか
#   - 権限（0755）、quarantine、LSUIElement（Dock 非表示）
set -euo pipefail

BUNDLE=""; FEED=""; WORK=""; VERSION_NOW="0.7.0-beta"; VERSION_NEXT="0.7.0-beta.2"; PORT=8788
while [ $# -gt 0 ]; do
  case "$1" in
    --bundle) BUNDLE="$2"; shift 2 ;;
    --feed) FEED="$2"; shift 2 ;;
    --work) WORK="$2"; shift 2 ;;
    --version-now) VERSION_NOW="$2"; shift 2 ;;
    --version-next) VERSION_NEXT="$2"; shift 2 ;;
    --port) PORT="$2"; shift 2 ;;
    *) echo "unknown arg: $1" >&2; exit 2 ;;
  esac
done
[ -n "$BUNDLE" ] && [ -n "$FEED" ] && [ -n "$WORK" ] || { echo "usage: macos.sh --bundle ... --feed ... --work ..." >&2; exit 2; }

mkdir -p "$WORK"
RESULT="$WORK/macos-result.txt"
: > "$RESULT"
lines() { tee -a "$RESULT" >&2; }
show() { echo "    │ $*" | lines; }
fail() { echo "  FAIL: $*" | lines; exit 1; }

APP_DIR="$HOME/Applications"
APP="$APP_DIR/Baton.app"
CONFIG_DIR="$HOME/Library/Application Support/baton"
CONFIG="$CONFIG_DIR/config.json"

sha() { [ -e "$1" ] && shasum -a 256 "$1" | awk '{print $1}' || echo "<missing>"; }
plist_version() { /usr/libexec/PlistBuddy -c "Print :CFBundleShortVersionString" "$1/Contents/Info.plist" 2>/dev/null || echo "<none>"; }
control() { node "$(dirname "$0")/control.mjs" "$@" 2>/dev/null || true; }

kill_app() {
  pkill -f "Baton.app/Contents/MacOS/baton-desktop" 2>/dev/null || true
  osascript -e 'tell application "Baton" to quit' >/dev/null 2>&1 || true
  sleep 1
}

# ── 設定（更新前の鍵） ───────────────────────────────
mkdir -p "$CONFIG_DIR"
cat > "$CONFIG" <<JSON
{
  "version": 1,
  "identity": {
    "device_id": "d-phase0-mac",
    "public_key": "phase0-public-key-placeholder",
    "private_key": "phase0-private-key-placeholder"
  },
  "host": {
    "server": "wss://127.0.0.1:1/phase0/v1/link",
    "deviceId": "d-phase0-mac-host",
    "identityKey": "phase0-mac-host-key",
    "name": "mock-host"
  },
  "paired_at": 1765000000000,
  "theme": "dark",
  "language": "ja",
  "update_check": true,
  "update_apply": true
}
JSON
CONFIG_BEFORE="$(sha "$CONFIG")"
show "config: $CONFIG sha256=$CONFIG_BEFORE"

# ── 配信 ────────────────────────────────────────────
node "$(dirname "$0")/serve.mjs" "$FEED" "$PORT" > "$WORK/serve.log" 2>&1 &
SERVER_PID=$!
trap 'kill $SERVER_PID 2>/dev/null || true; kill_app' EXIT
sleep 1
show "feed: http://127.0.0.1:$PORT/latest.json"

# ── 0.7.0-beta を ~/Applications に入れる ──────────────
kill_app
mkdir -p "$APP_DIR"
rm -rf "$APP"
ditto "$BUNDLE" "$APP"
chmod +x "$APP/Contents/MacOS/baton-desktop" 2>/dev/null || true
show "installed: $APP version=$(plist_version "$APP")"
[ "$(plist_version "$APP")" = "$VERSION_NOW" ] || fail "入れた .app の版が $VERSION_NOW ではない"

# ── 起動して自動更新（beta2 の tar.gz）を受け取る ────────
run_app() {
  # runner のセッションでは `open` 経由だと env（BATON_E2E）が届かないことがある。
  # 直接実行して --show で窓を出し、フレームが回るようにする。
  BATON_E2E=1 \
  BATON_CONFIG_DIR="$CONFIG_DIR" \
  BATON_UPDATE_ENDPOINT="http://127.0.0.1:$PORT/latest.json" \
  "$APP/Contents/MacOS/baton-desktop" --show >> "$WORK/app.log" 2>&1 &
  sleep 3
}
run_app
sleep 8
control show >/dev/null 2>&1 || true
STATE="$(control state --wait 60)"
show "state(before): ${STATE:0:200}"
# wgpu が選んだアダプタ（backend / type / name）。Mesa の替わりは使っていない。
RENDERER="$(printf '%s' "$STATE" | node -e 'let s="";process.stdin.on("data",d=>s+=d).on("end",()=>{try{const j=JSON.parse(s);console.log(j.state.renderer||"<none>")}catch{console.log("<none>")}})')"
show "renderer: $RENDERER"
# 画面が出ていることの証跡（撮れなくても判定は state と renderer で行う）。
if command -v screencapture >/dev/null 2>&1; then
  screencapture -x "$WORK/macos-gui.png" 2>/dev/null || true
  [ -s "$WORK/macos-gui.png" ] && show "screenshot: $WORK/macos-gui.png" || show "screenshot: not captured"
fi
if [ -z "$STATE" ]; then
  pgrep -fl baton-desktop | lines || true
  tail -30 "$WORK/app.log" | lines || true
  fail "制御チャネルが上がらない（アプリが起動していない）"
fi

# egui 版は起動時に自動確認しない（UI か制御チャネルの check で始まる）。
control check >/dev/null 2>&1 || true
deadline=$((SECONDS + 90))
seen_available=0
while [ $SECONDS -lt $deadline ]; do
  sleep 2
  probe="$(control state 2>/dev/null || true)"
  if printf '%s' "$probe" | grep -q "\"version\":\"$VERSION_NEXT\""; then seen_available=1; break; fi
  case "$probe" in *'"phase":"error"'*) break ;; esac
done
show "check found ${VERSION_NEXT}: $seen_available"
if [ "$seen_available" = "1" ]; then
  control download >/dev/null 2>&1 || true
fi

# 差し替わるまで待つ（アプリは差し替え後に自分を起動し、終了する）
deadline=$((SECONDS + 240))
swapped=0
while [ $SECONDS -lt $deadline ]; do
  sleep 3
  if [ "$(plist_version "$APP")" = "$VERSION_NEXT" ]; then swapped=1; break; fi
done
show "swapped to $VERSION_NEXT: $swapped"
[ "$swapped" = "1" ] || { tail -40 "$WORK/app.log" | lines; fail "差し替わらない（$VERSION_NEXT にならない）"; }

kill_app

# ── 差し替え後の確認 ────────────────────────────────
BIN="$APP/Contents/MacOS/baton-desktop"
PERM="$(stat -f '%Lp' "$BIN")"
QUAR="$(xattr -p com.apple.quarantine "$APP" 2>/dev/null || echo '<none>')"
LSUI="$(/usr/libexec/PlistBuddy -c 'Print :LSUIElement' "$APP/Contents/Info.plist" 2>/dev/null || echo '<unset>')"
BUNDLE_VERSION="$(plist_version "$APP")"
CONFIG_AFTER="$(sha "$CONFIG")"
show "bundle version: $BUNDLE_VERSION / perm: $PERM / quarantine: $QUAR / LSUIElement: $LSUI"
show "config after: $CONFIG_AFTER"

run_app
sleep 8
control show >/dev/null 2>&1 || true
STATE_AFTER="$(control state --wait 60)"
show "state(after): ${STATE_AFTER:0:300}"
VERSION_RUNNING="$(printf '%s' "$STATE_AFTER" | node -e 'let s="";process.stdin.on("data",d=>s+=d).on("end",()=>{try{const j=JSON.parse(s);console.log(j.state.version)}catch{console.log("<none>")}})')"
show "running version: $VERSION_RUNNING"
node "$(dirname "$0")/control.mjs" quit >/dev/null 2>&1 || true
kill_app

checks_ok=1
[ "$BUNDLE_VERSION" = "$VERSION_NEXT" ] || { show "NG: bundle version"; checks_ok=0; }
[ "$VERSION_RUNNING" = "$VERSION_NEXT" ] || { show "NG: running version"; checks_ok=0; }
[ "$CONFIG_BEFORE" = "$CONFIG_AFTER" ] || { show "NG: config changed"; checks_ok=0; }
[ "$PERM" = "755" ] || { show "NG: permissions $PERM != 755"; checks_ok=0; }
{ [ -n "$RENDERER" ] && [ "$RENDERER" != "<none>" ]; } || { show "NG: wgpu renderer unknown"; checks_ok=0; }

{
  echo
  echo "bundle_version=$BUNDLE_VERSION"
  echo "running_version=$VERSION_RUNNING"
  echo "config_before=$CONFIG_BEFORE"
  echo "config_after=$CONFIG_AFTER"
  echo "permissions=$PERM"
  echo "renderer=$RENDERER"
  echo "quarantine=$QUAR"
  echo "lsui_element=$LSUI"
  echo "RESULT=$([ $checks_ok = 1 ] && echo PASS || echo FAIL)"
} >> "$RESULT"

[ $checks_ok = 1 ] && show "RESULT: PASS" || exit 1
