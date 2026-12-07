#!/usr/bin/env bash
# Linux: egui 版の自己更新（AppImage の差し替え）。
#
#   bash e2e/phase0/egui-update-linux.sh --old-app <old.AppImage> --new-app <new.AppImage> \
#       --feed <latest.json を置く dir> --work <作業 dir> --port 8792 \
#       --old-version 0.7.1 --new-version 0.7.2
#
# 見るもの:
#   - 古い版が latest.json（linux-x86_64）を読み、署名を検証して $APPIMAGE を差し替えるか
#   - 差し替え後の AppImage が新しい版として起動して応答するか（制御チャネル）
#   - 設定と鍵（config.json）の sha256 が前後で一致するか
set -euo pipefail

OLD=""; NEW=""; FEED=""; WORK=""; PORT=8792; DISPLAY_NUM=":99"
OLD_VERSION=""; NEW_VERSION=""
while [ $# -gt 0 ]; do
  case "$1" in
    --old-app) OLD="$2"; shift 2 ;;
    --new-app) NEW="$2"; shift 2 ;;
    --feed) FEED="$2"; shift 2 ;;
    --work) WORK="$2"; shift 2 ;;
    --port) PORT="$2"; shift 2 ;;
    --display) DISPLAY_NUM="$2"; shift 2 ;;
    --old-version) OLD_VERSION="$2"; shift 2 ;;
    --new-version) NEW_VERSION="$2"; shift 2 ;;
    *) echo "unknown arg: $1" >&2; exit 2 ;;
  esac
done
[ -n "$OLD" ] && [ -n "$NEW" ] && [ -n "$FEED" ] && [ -n "$WORK" ] && [ -n "$OLD_VERSION" ] && [ -n "$NEW_VERSION" ] || {
  echo "usage: egui-update-linux.sh --old-app ... --new-app ... --feed ... --work ... --old-version ... --new-version ..." >&2
  exit 2
}

HERE="$(cd "$(dirname "$0")" && pwd)"
mkdir -p "$WORK" "$FEED"
RESULT="$WORK/egui-linux-result.txt"
: > "$RESULT"
show() { echo "    │ $*" | tee -a "$RESULT" >&2; }
fail() { echo "  FAIL: $*" | tee -a "$RESULT" >&2; echo "RESULT=FAIL" >> "$RESULT"; exit 1; }
sha() { [ -e "$1" ] && sha256sum "$1" | awk '{print $1}' || echo "<missing>"; }
version_of_state() {
  node -e 'const fs=require("fs");try{const j=JSON.parse(fs.readFileSync(process.argv[1],"utf8"));console.log(j.state.version||"<none>")}catch{console.log("<none>")}' "$1"
}

XVFB_PID=""; WM_PID=""; SERVER_PID=""; APP_PID=""
cleanup() {
  [ -n "$APP_PID" ] && kill "$APP_PID" 2>/dev/null || true
  [ -n "$SERVER_PID" ] && kill "$SERVER_PID" 2>/dev/null || true
  [ -n "$WM_PID" ] && kill "$WM_PID" 2>/dev/null || true
  [ -n "$XVFB_PID" ] && kill "$XVFB_PID" 2>/dev/null || true
  pkill -f "baton-desktop" 2>/dev/null || true
}
trap cleanup EXIT

# ── 仮想ディスプレイ ──────────────────────────────────
Xvfb "$DISPLAY_NUM" -screen 0 1280x800x24 -nolisten tcp > "$WORK/xvfb.log" 2>&1 &
XVFB_PID=$!
export DISPLAY="$DISPLAY_NUM"
for _ in $(seq 1 50); do
  if xdpyinfo -display "$DISPLAY_NUM" >/dev/null 2>&1; then break; fi
  sleep 0.2
done
xdpyinfo -display "$DISPLAY_NUM" >/dev/null 2>&1 || { tail -20 "$WORK/xvfb.log" | tee -a "$RESULT" >&2; fail "Xvfb が上がらない"; }
if command -v openbox >/dev/null 2>&1; then
  openbox > "$WORK/openbox.log" 2>&1 &
  WM_PID=$!
  sleep 1
fi
show "display: $DISPLAY_NUM"

# ── 古い AppImage と配信 ──────────────────────────────
OLD_RUN="$WORK/baton-egui-update.AppImage"
cp -f "$OLD" "$OLD_RUN"
chmod +x "$OLD_RUN"

NEW_NAME="$(basename "$NEW")"
if [ "$(realpath -m "$NEW")" != "$(realpath -m "$FEED/$NEW_NAME")" ]; then
  cp -f "$NEW" "$FEED/$NEW_NAME"
fi
chmod +x "$FEED/$NEW_NAME"
NEW_SHA="$(sha "$FEED/$NEW_NAME")"
show "old appimage: $(basename "$OLD")"
show "new appimage: $NEW_NAME sha256=$NEW_SHA"

CONFIG_DIR="$WORK/config"
CONFIG="$CONFIG_DIR/config.json"
mkdir -p "$CONFIG_DIR"
cat > "$CONFIG" <<JSON
{
  "version": 1,
  "identity": {
    "device_id": "d-egui-linux-update",
    "public_key": "egui-linux-public-key-placeholder",
    "private_key": "egui-linux-private-key-placeholder"
  },
  "host": {
    "server": "wss://127.0.0.1:1/phase0/v1/link",
    "deviceId": "d-egui-linux-host",
    "identityKey": "egui-linux-host-key",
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

node "$HERE/serve.mjs" "$FEED" "$PORT" > "$WORK/serve.log" 2>&1 &
SERVER_PID=$!
sleep 1
show "feed: http://127.0.0.1:$PORT/latest.json"

# ── 古い版を起動して自動更新させる ────────────────────
BATON_E2E=1 \
BATON_CONFIG_DIR="$CONFIG_DIR" \
BATON_UPDATE_ENDPOINT="http://127.0.0.1:$PORT/latest.json" \
WEBKIT_DISABLE_COMPOSITING_MODE=1 \
"$OLD_RUN" --show >> "$WORK/app.log" 2>> "$WORK/app.err" &
APP_PID=$!
show "started old: $OLD_VERSION (pid=$APP_PID)"

RUNNING="<none>"
for _ in $(seq 1 30); do
  node "$HERE/control.mjs" state --wait 2 > "$WORK/state-before.json" 2>> "$WORK/control.err" || true
  RUNNING="$(version_of_state "$WORK/state-before.json")"
  [ "$RUNNING" = "$OLD_VERSION" ] && break
  sleep 1
done
show "running before: $RUNNING"
[ "$RUNNING" = "$OLD_VERSION" ] || { tail -30 "$WORK/app.log" | tee -a "$RESULT" >&2; fail "古い版が ${OLD_VERSION} として起動しない（${RUNNING}）"; }

deadline=$((SECONDS + 300))
swapped=0
while [ $SECONDS -lt $deadline ]; do
  sleep 2
  if [ "$(sha "$OLD_RUN")" = "$NEW_SHA" ]; then
    swapped=1
    break
  fi
done
[ "$swapped" = "1" ] || { tail -60 "$WORK/app.log" | tee -a "$RESULT" >&2; tail -20 "$WORK/app.err" | tee -a "$RESULT" >&2; fail "AppImage が ${NEW_VERSION} に差し替わらない"; }
show "appimage replaced: 1"

# 更新を当てたアプリは終了せずに動き続ける（egui は「再起動して更新」待ち）。
# AppImage のラッパ名ではなくアプリ本体を止める。制御チャネルの quit を先に使う。
node "$HERE/control.mjs" quit >/dev/null 2>&1 || true
sleep 2
pkill -f "baton-desktop" 2>/dev/null || true
sleep 2
APP_PID=""

CONFIG_AFTER="$(sha "$CONFIG")"
show "config after: $CONFIG_AFTER"

# ── 差し替わった AppImage が新しい版として起動するか ─
RUNNING_NEW="<none>"
for attempt in 1 2 3; do
  BATON_E2E=1 \
  BATON_CONFIG_DIR="$CONFIG_DIR" \
  BATON_UPDATE_ENDPOINT="http://127.0.0.1:$PORT/latest.json" \
  "$OLD_RUN" --show >> "$WORK/new-app.log" 2>> "$WORK/new-app.err" &
  APP_PID=$!
  for poll in $(seq 1 30); do
    node "$HERE/control.mjs" state --wait 2 > "$WORK/state-after.json" 2>> "$WORK/control.err" || true
    RUNNING_NEW="$(version_of_state "$WORK/state-after.json")"
    [ "$RUNNING_NEW" = "$NEW_VERSION" ] && break
    sleep 1
  done
  show "state(after) attempt $attempt: $RUNNING_NEW"
  [ "$RUNNING_NEW" = "$NEW_VERSION" ] && break
  kill "$APP_PID" 2>/dev/null || true
  APP_PID=""
  pkill -f "baton-desktop" 2>/dev/null || true
  sleep 2
done
if [ "$RUNNING_NEW" != "$NEW_VERSION" ]; then
  tail -30 "$WORK/new-app.log" 2>/dev/null | tee -a "$RESULT" >&2 || true
  tail -10 "$WORK/new-app.err" 2>/dev/null | tee -a "$RESULT" >&2 || true
  tail -10 "$WORK/control.err" 2>/dev/null | tee -a "$RESULT" >&2 || true
  fail "差し替えた AppImage が ${NEW_VERSION} として応答しない（${RUNNING_NEW}）"
fi

node "$HERE/control.mjs" quit >/dev/null 2>&1 || true
sleep 1

checks_ok=1
[ "$CONFIG_BEFORE" = "$CONFIG_AFTER" ] || { show "NG: config sha256 changed"; checks_ok=0; }

{
  echo
  echo "old_version=$OLD_VERSION"
  echo "new_version=$NEW_VERSION"
  echo "running_before=$RUNNING"
  echo "running_after=$RUNNING_NEW"
  echo "old_app_sha=$(sha "$OLD")"
  echo "new_app_sha=$NEW_SHA"
  echo "replaced_sha=$(sha "$OLD_RUN")"
  echo "config_before=$CONFIG_BEFORE"
  echo "config_after=$CONFIG_AFTER"
  echo "RESULT=$([ $checks_ok = 1 ] && echo PASS || echo FAIL)"
} >> "$RESULT"

[ $checks_ok = 1 ] && show "RESULT: PASS" || exit 1
