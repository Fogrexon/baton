#!/bin/bash
# win-dev (Tauri) のデザイン確認用スクリーンショットを撮る。
#
#   使い方（Linux + Xvfb）:
#     DS_BOT_LINK=~/.dsh/profiles/web/node_modules/ds-bot/link.js \
#       bash app/desktop/scripts/screenshots/shoot.sh dark light
#
#   出力: $OUT (既定 ~/work/win-dev/EVIDENCE) に design-0.4.2-<theme>-<state>.png
#
# ペアリングは最初に CLI で 1 回だけ行い、その設定ディレクトリを使い回す。
# QR ペアリングの画面だけは、空の設定ディレクトリで別に 1 枚撮る。
set -u

THEMES=("$@")
[ ${#THEMES[@]} -eq 0 ] && THEMES=(dark light)

APP=${APP:-$(cd "$(dirname "$0")/../.." && pwd)/target/release/win-dev-desktop}
CLI=${CLI:-$(cd "$(dirname "$0")/../.." && pwd)/../target/release/win-dev}
OUT=${OUT:-$HOME/work/win-dev/EVIDENCE}
LINK_JS=${DS_BOT_LINK:-$HOME/.dsh/profiles/web/node_modules/ds-bot/link.js}
WORK=${WORK:-/tmp/win-dev-shots}
DISPLAY=:99
export DISPLAY WIN_DEV_CONFIG_DIR

[ -x "$APP" ] || { echo "no app binary: $APP" >&2; exit 1; }
[ -x "$CLI" ] || { echo "no cli binary: $CLI" >&2; exit 1; }
[ -f "$LINK_JS" ] || { echo "no link.js: set DS_BOT_LINK" >&2; exit 1; }

mkdir -p "$WORK" "$OUT"
cp "$(dirname "$0")/mock-host.mjs" "$(dirname "$0")/relay.mjs" "$WORK/"
cp "$LINK_JS" "$WORK/link.js"
[ -d "$WORK/node_modules/ws" ] || (cd "$WORK" && npm init -y >/dev/null 2>&1 && npm i ws >/dev/null 2>&1)

pids=()
cleanup() {
  for pid in "${pids[@]:-}"; do kill "$pid" 2>/dev/null; done
  pkill -x win-dev-desktop 2>/dev/null
  pkill -f "$WORK/mock-host.mjs" 2>/dev/null
  pkill -f "$WORK/relay.mjs" 2>/dev/null
}
trap cleanup EXIT

start_session() {
  mkdir -p "$HOME/.config/openbox"
  [ -f "$HOME/.config/openbox/rc.xml" ] || cp /etc/xdg/openbox/rc.xml "$HOME/.config/openbox/rc.xml"
  Xvfb "$DISPLAY" -screen 0 1600x1000x24 >/tmp/wd-xvfb.log 2>&1 & pids+=($!)
  sleep 1
  openbox >/tmp/wd-openbox.log 2>&1 & pids+=($!)
  sleep 1
  eval "$(dbus-launch --sh-syntax)"
  dunst >/tmp/wd-dunst.log 2>&1 & pids+=($!)
  RELAY_SECRET=testrelay node "$WORK/relay.mjs" >/tmp/wd-relay.log 2>&1 & pids+=($!)
  sleep 1
}

# テーマごとに新しいペアリングコードを出す（コードは使い切り）。
start_host() {
  pkill -f "$WORK/mock-host.mjs" 2>/dev/null
  sleep 0.5
  rm -f "$WORK/pairing.txt"
  PAIRING_FILE="$WORK/pairing.txt" RELAY_URL=ws://127.0.0.1:8101/testrelay/v1/link \
    node "$WORK/mock-host.mjs" >/tmp/wd-host.log 2>&1 & pids+=($!)
  for _ in $(seq 1 40); do [ -s "$WORK/pairing.txt" ] && break; sleep 0.25; done
  URI=$(cat "$WORK/pairing.txt")
}

shoot() {
  local out="$OUT/design-0.4.2-$TAG-$1.png"
  import -window "$WID" "$out" 2>/dev/null && { echo "shot $TAG-$1"; return; }
  # 窓が隠れていたら出し直してから撮る（Esc が効きすぎた場合の保険）
  xdotool key --clearmodifiers alt+space; sleep 1
  WID=$(xdotool search --onlyvisible --name "^win-dev$" | head -1)
  import -window "$WID" "$out" && echo "shot $TAG-$1 (reshown)"
}
click() { xdotool mousemove --window "$WID" 400 "$1"; xdotool click 1; sleep 1.1; }
key() { xdotool key --clearmodifiers "$@"; }

run_theme() {
  TAG=$1
  local theme_cfg="$WORK/cfg-$TAG"
  rm -rf "$theme_cfg"; mkdir -p "$theme_cfg"
  echo '{"version":1,"identity":null,"host":null,"paired_at":null,"hotkey":"Alt+Space","watch_bot":"総指揮","autostart":false,"accent":"blue","theme":"'"$TAG"'"}' > "$theme_cfg/config.json"

  start_host
  # 1 回だけ CLI でペアリング（以後この設定を使い回す）
  WIN_DEV_CONFIG_DIR="$theme_cfg" "$CLI" pair "$URI" >/tmp/wd-pair.log 2>&1 || { echo "pair failed" >&2; return 1; }
  WIN_DEV_CONFIG_DIR="$theme_cfg" "$CLI" status >/tmp/wd-status.log 2>&1 || true

  # ペアリング画面だけは空の設定で別撮り
  local pair_cfg="$WORK/cfg-$TAG-pair"
  rm -rf "$pair_cfg"; mkdir -p "$pair_cfg"
  echo '{"version":1,"identity":null,"host":null,"paired_at":null,"hotkey":"Alt+Space","watch_bot":"総指揮","autostart":false,"accent":"blue","theme":"'"$TAG"'"}' > "$pair_cfg/config.json"
  qrencode -o "$WORK/pair.png" -s 8 -m 4 -l M "$URI"
  xclip -selection clipboard -t image/png -i "$WORK/pair.png" & pids+=($!)
  sleep 1
  WIN_DEV_CONFIG_DIR="$pair_cfg" WIN_DEV_NO_AUTOHIDE=1 "$APP" --show >/tmp/wd-app-pair.log 2>&1 & pids+=($!)
  sleep 5
  WID=$(xdotool search --onlyvisible --name "^win-dev$" | head -1)
  xdotool windowactivate "$WID" 2>/dev/null
  sleep 1
  xdotool type --delay 40 "pair"; sleep 0.4; xdotool key Down; sleep 0.2; xdotool key Return
  sleep 5
  shoot 11-pair
  pkill -x win-dev-desktop; sleep 1

  # 以降は CLI でペアリング済みの設定で起動
  WIN_DEV_CONFIG_DIR="$theme_cfg" WIN_DEV_NO_AUTOHIDE=1 "$APP" --show >/tmp/wd-app.log 2>&1 & pids+=($!)
  sleep 5
  WID=$(xdotool search --onlyvisible --name "^win-dev$" | head -1)
  xdotool windowactivate "$WID" 2>/dev/null
  sleep 1

  shoot 01-empty
  xdotool type --delay 30 "check the tally for today"; sleep 0.8; shoot 02-typing
  key ctrl+a; xdotool type --delay 40 "@"; sleep 1; shoot 03-mention
  key ctrl+a; xdotool type --delay 40 "status"; sleep 0.4; click 168; sleep 4; shoot 04-status
  xdotool type --delay 30 "show the agenda"; sleep 0.4; click 168
  sleep 2; shoot 05-waiting
  for _ in $(seq 1 20); do grep -q "HOST: replied" /tmp/wd-host.log && break; sleep 1; done
  sleep 2; click 275; sleep 1.2; shoot 06-reply
  key Escape; sleep 1
  key ctrl+a; key BackSpace; sleep 1.2; shoot 07-cards
  click 168; sleep 1.2; shoot 08-card-multi
  key Escape; sleep 1
  click 212; sleep 1.5; shoot 09-card-form
  key Escape; sleep 1
  key ctrl+comma; sleep 1.5; shoot 10-settings
  key Escape; sleep 0.5
  pkill -x win-dev-desktop; sleep 1
}

start_session
for theme in "${THEMES[@]}"; do
  echo "=== $theme ==="
  run_theme "$theme" || echo "theme $theme failed" >&2
done
echo "done: $OUT/design-0.4.2-*.png"
