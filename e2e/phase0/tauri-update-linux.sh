#!/usr/bin/env bash
# Linux: Tauri 0.6.3 の実配布 AppImage → egui 0.7.1 の AppImage を **Tauri 版クライアントの
# 更新経路**（$APPIMAGE の差し替え）で受け取れるか。
#
#   bash e2e/phase0/tauri-update-linux.sh --old-app <0.6.3.AppImage> --new-app <0.7.1.AppImage> \
#       --feed <latest.json を置く dir（新しい AppImage もここへコピーする）> \
#       --work <作業 dir> --port 8791
#
# 見るもの:
#   - 0.6.3 の AppImage が latest.json（linux-x86_64）を読み、署名を検証できるか
#   - $APPIMAGE が 0.7.1 の AppImage で置き換わるか（sha256 一致）
#   - 置き換わった AppImage が egui 0.7.1 として起動して応答するか（制御チャネル）
#   - 設定と鍵（config.json）の sha256 が前後で一致するか
set -euo pipefail

OLD=""; NEW=""; FEED=""; WORK=""; PORT=8791; DISPLAY_NUM=":99"; NEW_VERSION="0.7.1"
while [ $# -gt 0 ]; do
  case "$1" in
    --old-app) OLD="$2"; shift 2 ;;
    --new-app) NEW="$2"; shift 2 ;;
    --feed) FEED="$2"; shift 2 ;;
    --work) WORK="$2"; shift 2 ;;
    --port) PORT="$2"; shift 2 ;;
    --display) DISPLAY_NUM="$2"; shift 2 ;;
    --new-version) NEW_VERSION="$2"; shift 2 ;;
    *) echo "unknown arg: $1" >&2; exit 2 ;;
  esac
done
[ -n "$OLD" ] && [ -n "$NEW" ] && [ -n "$FEED" ] && [ -n "$WORK" ] || {
  echo "usage: tauri-update-linux.sh --old-app ... --new-app ... --feed ... --work ..." >&2
  exit 2
}

HERE="$(cd "$(dirname "$0")" && pwd)"
mkdir -p "$WORK" "$FEED"
RESULT="$WORK/tauri-linux-result.txt"
: > "$RESULT"
show() { echo "    │ $*" | tee -a "$RESULT" >&2; }
fail() { echo "  FAIL: $*" | tee -a "$RESULT" >&2; echo "RESULT=FAIL" >> "$RESULT"; exit 1; }
sha() { [ -e "$1" ] && sha256sum "$1" | awk '{print $1}' || echo "<missing>"; }

XVFB_PID=""; WM_PID=""; SERVER_PID=""; APP_PID=""
cleanup() {
  [ -n "$APP_PID" ] && kill "$APP_PID" 2>/dev/null || true
  [ -n "$SERVER_PID" ] && kill "$SERVER_PID" 2>/dev/null || true
  [ -n "$WM_PID" ] && kill "$WM_PID" 2>/dev/null || true
  [ -n "$XVFB_PID" ] && kill "$XVFB_PID" 2>/dev/null || true
  pkill -f "baton-tauri-update" 2>/dev/null || true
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

# ── 配布物と設定 ──────────────────────────────────────
NEW_NAME="$(basename "$NEW")"
# 配信 dir と新しい AppImage が同じ場所のこともある（CI は feed を渡す）。同じなら触らない。
if [ "$(realpath -m "$NEW")" != "$(realpath -m "$FEED/$NEW_NAME")" ]; then
  cp -f "$NEW" "$FEED/$NEW_NAME"
fi
chmod +x "$FEED/$NEW_NAME"
NEW_SHA="$(sha "$FEED/$NEW_NAME")"
show "new appimage: $NEW_NAME sha256=$NEW_SHA"

OLD_RUN="$WORK/baton-tauri-update.AppImage"
cp -f "$OLD" "$OLD_RUN"
chmod +x "$OLD_RUN"

CONFIG_DIR="$WORK/config"
CONFIG="$CONFIG_DIR/config.json"
mkdir -p "$CONFIG_DIR"
cat > "$CONFIG" <<JSON
{
  "version": 1,
  "identity": {
    "device_id": "d-tauri-linux",
    "public_key": "tauri-linux-public-key-placeholder",
    "private_key": "tauri-linux-private-key-placeholder"
  },
  "host": {
    "server": "wss://127.0.0.1:1/phase0/v1/link",
    "deviceId": "d-tauri-linux-host",
    "identityKey": "tauri-linux-host-key",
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

# ── 配信 ────────────────────────────────────────────────
node "$HERE/serve.mjs" "$FEED" "$PORT" > "$WORK/serve.log" 2>&1 &
SERVER_PID=$!
sleep 1
show "feed: http://127.0.0.1:$PORT/latest.json"

# ── 0.6.3（Tauri）を起動して自動更新させる ─────────────
BATON_E2E=1 \
BATON_CONFIG_DIR="$CONFIG_DIR" \
BATON_UPDATE_ENDPOINT="http://127.0.0.1:$PORT/latest.json" \
WEBKIT_DISABLE_COMPOSITING_MODE=1 \
"$OLD_RUN" --show >> "$WORK/app.log" 2>&1 &
APP_PID=$!
show "started tauri 0.6.3: pid=$APP_PID"

deadline=$((SECONDS + 300))
swapped=0
while [ $SECONDS -lt $deadline ]; do
  sleep 2
  if [ "$(sha "$OLD_RUN")" = "$NEW_SHA" ]; then
    swapped=1
    break
  fi
done
[ "$swapped" = "1" ] || { tail -60 "$WORK/app.log" | tee -a "$RESULT" >&2; fail "Tauri 0.6.3 の AppImage が ${NEW_VERSION} に置き換わらない"; }
show "appimage replaced: 1"

pkill -f "baton-tauri-update" 2>/dev/null || true
sleep 2
APP_PID=""

CONFIG_AFTER="$(sha "$CONFIG")"
show "config after: $CONFIG_AFTER"

# ── 置き換わった AppImage が egui 0.7.1 として起動するか ─
RUNNING="<none>"
for attempt in 1 2 3; do
  BATON_E2E=1 \
  BATON_CONFIG_DIR="$CONFIG_DIR" \
  BATON_UPDATE_ENDPOINT="http://127.0.0.1:$PORT/latest.json" \
  WEBKIT_DISABLE_COMPOSITING_MODE=1 \
  "$OLD_RUN" --show >> "$WORK/new-app.log" 2>> "$WORK/new-app.err" &
  APP_PID=$!
  RUNNING="<none>"
  for poll in $(seq 1 30); do
    node "$HERE/control.mjs" state --wait 2 > "$WORK/state.json" 2>> "$WORK/control.err" || true
    RUNNING="$(node -e 'const fs=require("fs");try{const j=JSON.parse(fs.readFileSync(process.argv[1],"utf8"));console.log(j.state.version||"<none>")}catch{console.log("<none>")}' "$WORK/state.json")"
    [ "$RUNNING" = "$NEW_VERSION" ] && break
    sleep 1
  done
  show "state(after) attempt $attempt: $RUNNING"
  if [ "$RUNNING" = "$NEW_VERSION" ]; then break; fi
  kill "$APP_PID" 2>/dev/null || true
  APP_PID=""
  pkill -f "baton-tauri-update" 2>/dev/null || true
  sleep 2
done
if [ "$RUNNING" != "$NEW_VERSION" ]; then
  tail -40 "$WORK/new-app.log" 2>/dev/null | tee -a "$RESULT" >&2 || true
  tail -10 "$WORK/new-app.err" 2>/dev/null | tee -a "$RESULT" >&2 || true
  tail -10 "$WORK/control.err" 2>/dev/null | tee -a "$RESULT" >&2 || true
  fail "置き換えた AppImage が ${NEW_VERSION} として応答しない（${RUNNING}）"
fi

node "$HERE/control.mjs" quit >/dev/null 2>&1 || true
sleep 1

checks_ok=1
[ "$CONFIG_BEFORE" = "$CONFIG_AFTER" ] || { show "NG: config sha256 changed"; checks_ok=0; }

{
  echo
  echo "old_app_sha=$(sha "$OLD")"
  echo "new_app_sha=$NEW_SHA"
  echo "replaced_sha=$(sha "$OLD_RUN")"
  echo "running_version=$RUNNING"
  echo "config_before=$CONFIG_BEFORE"
  echo "config_after=$CONFIG_AFTER"
  echo "RESULT=$([ $checks_ok = 1 ] && echo PASS || echo FAIL)"
} >> "$RESULT"

[ $checks_ok = 1 ] && show "RESULT: PASS" || exit 1
