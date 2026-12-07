#!/usr/bin/env bash
# macOS: Tauri 0.6.3 の実配布物 → egui 0.7.1 の app.tar.gz を **Tauri 版クライアントの
# 更新経路** で受け取れるか。
#
#   bash e2e/phase0/tauri-update-macos.sh --old-tar <Baton.app.tar.gz (0.6.3)> \
#       --feed <latest.json と 0.7.1 の Baton.app.tar.gz を置いた dir> \
#       --work <作業 dir> --port 8790
#
# 見るもの:
#   - 0.6.3 の .app が latest.json（darwin-aarch64）を読み、署名を検証して差し替えられるか
#   - 差し替え後の Info.plist が 0.7.1 になるか
#   - 差し替え後の .app が起動して egui 0.7.1 として応答するか（制御チャネル）
#   - 設定と鍵（config.json）の sha256 が前後で一致するか
set -euo pipefail

OLD=""; FEED=""; WORK=""; PORT=8790; NEW_VERSION="0.7.1"
while [ $# -gt 0 ]; do
  case "$1" in
    --old-tar) OLD="$2"; shift 2 ;;
    --feed) FEED="$2"; shift 2 ;;
    --work) WORK="$2"; shift 2 ;;
    --port) PORT="$2"; shift 2 ;;
    --new-version) NEW_VERSION="$2"; shift 2 ;;
    *) echo "unknown arg: $1" >&2; exit 2 ;;
  esac
done
[ -n "$OLD" ] && [ -n "$FEED" ] && [ -n "$WORK" ] || { echo "usage: tauri-update-macos.sh --old-tar ... --feed ... --work ..." >&2; exit 2; }

HERE="$(cd "$(dirname "$0")" && pwd)"
mkdir -p "$WORK"
RESULT="$WORK/tauri-macos-result.txt"
: > "$RESULT"
show() { echo "    │ $*" | tee -a "$RESULT" >&2; }
fail() { echo "  FAIL: $*" | tee -a "$RESULT" >&2; echo "RESULT=FAIL" >> "$RESULT"; exit 1; }
sha() { [ -e "$1" ] && shasum -a 256 "$1" | awk '{print $1}' || echo "<missing>"; }
plist_version() { /usr/libexec/PlistBuddy -c "Print :CFBundleShortVersionString" "$1/Contents/Info.plist" 2>/dev/null || echo "<none>"; }

SERVER_PID=""; APP_PID=""
cleanup() {
  [ -n "$APP_PID" ] && kill "$APP_PID" 2>/dev/null || true
  [ -n "$SERVER_PID" ] && kill "$SERVER_PID" 2>/dev/null || true
  pkill -f "Baton.app/Contents/MacOS/baton-desktop" 2>/dev/null || true
}
trap cleanup EXIT

APP_DIR="$HOME/Applications"
APP="$APP_DIR/Baton.app"
CONFIG_DIR="$WORK/config"
CONFIG="$CONFIG_DIR/config.json"

# ── 0.6.3（Tauri）の実配布物を入れる ────────────────────
rm -rf "$APP"
mkdir -p "$APP_DIR"
tar -xzf "$OLD" -C "$APP_DIR"
[ -d "$APP" ] || fail "Baton.app が展開されない"
chmod +x "$APP/Contents/MacOS/baton-desktop"
xattr -dr com.apple.quarantine "$APP" 2>/dev/null || true
BEFORE_VERSION="$(plist_version "$APP")"
show "installed old: $APP version=$BEFORE_VERSION"
[ "$BEFORE_VERSION" = "0.6.3" ] || fail "古い版が 0.6.3 ではない（${BEFORE_VERSION}）"

# ── 設定と鍵（更新で変わってはいけない） ────────────────
mkdir -p "$CONFIG_DIR"
cat > "$CONFIG" <<JSON
{
  "version": 1,
  "identity": {
    "device_id": "d-tauri-mac",
    "public_key": "tauri-mac-public-key-placeholder",
    "private_key": "tauri-mac-private-key-placeholder"
  },
  "host": {
    "server": "wss://127.0.0.1:1/phase0/v1/link",
    "deviceId": "d-tauri-mac-host",
    "identityKey": "tauri-mac-host-key",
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

# ── 0.6.3 を起動して自動更新させる（Tauri 版クライアント）──
BATON_E2E=1 \
BATON_CONFIG_DIR="$CONFIG_DIR" \
BATON_UPDATE_ENDPOINT="http://127.0.0.1:$PORT/latest.json" \
"$APP/Contents/MacOS/baton-desktop" --show >> "$WORK/app.log" 2>&1 &
APP_PID=$!
show "started tauri 0.6.3: pid=$APP_PID"

deadline=$((SECONDS + 300))
swapped=0
while [ $SECONDS -lt $deadline ]; do
  sleep 2
  if [ "$(plist_version "$APP")" = "$NEW_VERSION" ]; then
    swapped=1
    break
  fi
done
[ "$swapped" = "1" ] || { tail -50 "$WORK/app.log" | tee -a "$RESULT" >&2; fail "Tauri 0.6.3 が ${NEW_VERSION} に差し替わらない"; }
show "swapped to $NEW_VERSION: 1"

# 差し替え直後は Tauri が新しい .app を再起動していることがある。残っていると
# 単一インスタンスのロックを取り合って、こちらの起動が黙って終了する。確実に止める。
pkill -9 -f "baton-desktop" 2>/dev/null || true
sleep 2
ps axww -o pid,command | grep -i "baton-desktop" | grep -v grep > "$WORK/ps-after-swap.txt" 2>&1 || true
APP_PID=""

BUNDLE_VERSION="$(plist_version "$APP")"
PERM="$(stat -f '%Lp' "$APP/Contents/MacOS/baton-desktop")"
QUAR="$(xattr -p com.apple.quarantine "$APP" 2>/dev/null || echo "<none>")"
LSUI="$(/usr/libexec/PlistBuddy -c 'Print :LSUIElement' "$APP/Contents/Info.plist" 2>/dev/null || echo "<none>")"
show "bundle version: $BUNDLE_VERSION / perm: $PERM / quarantine: $QUAR / LSUIElement: $LSUI"
[ "$BUNDLE_VERSION" = "$NEW_VERSION" ] || fail "差し替え後の Info.plist が ${NEW_VERSION} ではない"

CONFIG_AFTER="$(sha "$CONFIG")"
show "config after: $CONFIG_AFTER"

# ── 差し替え後の .app が egui 0.7.1 として起動するか ─────
RUNNING="<none>"
for attempt in 1 2 3; do
  ps axww -o pid,command | grep -i "baton-desktop" | grep -v grep >> "$WORK/ps-attempts.txt" 2>&1 || true
  BATON_E2E=1 \
  BATON_CONFIG_DIR="$CONFIG_DIR" \
  BATON_UPDATE_ENDPOINT="http://127.0.0.1:$PORT/latest.json" \
  "$APP/Contents/MacOS/baton-desktop" --show >> "$WORK/new-app.log" 2>> "$WORK/new-app.err" &
  APP_PID=$!
  # 制御チャネルは最初のフレームの前に開くが、state が入るのはそのあと。
  # 1 回の応答で諦めず、版が入るまで見る。
  for poll in $(seq 1 30); do
    node "$HERE/control.mjs" state --wait 2 > "$WORK/state.json" 2>> "$WORK/control.err" || true
    RUNNING="$(node -e 'const fs=require("fs");try{const j=JSON.parse(fs.readFileSync(process.argv[1],"utf8"));console.log(j.state.version||"<none>")}catch{console.log("<none>")}' "$WORK/state.json")"
    [ "$RUNNING" = "$NEW_VERSION" ] && break
    sleep 1
  done
  show "state(after) attempt $attempt: $RUNNING"
  [ "$RUNNING" = "$NEW_VERSION" ] && break
  kill "$APP_PID" 2>/dev/null || true
  APP_PID=""
  pkill -9 -f "baton-desktop" 2>/dev/null || true
  sleep 2
done
if [ "$RUNNING" != "$NEW_VERSION" ]; then
  tail -30 "$WORK/new-app.log" 2>/dev/null | tee -a "$RESULT" >&2 || true
  tail -10 "$WORK/new-app.err" 2>/dev/null | tee -a "$RESULT" >&2 || true
  tail -10 "$WORK/control.err" 2>/dev/null | tee -a "$RESULT" >&2 || true
  fail "差し替え後のアプリが ${NEW_VERSION} として応答しない（${RUNNING}）"
fi

node "$HERE/control.mjs" quit >/dev/null 2>&1 || true
sleep 1

checks_ok=1
[ "$CONFIG_BEFORE" = "$CONFIG_AFTER" ] || { show "NG: config sha256 changed"; checks_ok=0; }
[ "$PERM" = "755" ] || { show "NG: permissions $PERM"; checks_ok=0; }
[ "$QUAR" = "<none>" ] || { show "NG: quarantine $QUAR"; checks_ok=0; }
[ "$LSUI" = "true" ] || { show "NG: LSUIElement $LSUI"; checks_ok=0; }

{
  echo
  echo "before_version=$BEFORE_VERSION"
  echo "bundle_version=$BUNDLE_VERSION"
  echo "running_version=$RUNNING"
  echo "config_before=$CONFIG_BEFORE"
  echo "config_after=$CONFIG_AFTER"
  echo "permissions=$PERM"
  echo "quarantine=$QUAR"
  echo "lsui_element=$LSUI"
  echo "RESULT=$([ $checks_ok = 1 ] && echo PASS || echo FAIL)"
} >> "$RESULT"

[ $checks_ok = 1 ] && show "RESULT: PASS" || exit 1
