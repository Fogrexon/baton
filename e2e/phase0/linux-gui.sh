#!/usr/bin/env bash
# Phase 0 の Linux 実証: egui 版（wgpu）が起動して画面が出ることを Xvfb 上で確かめる。
#
#   bash e2e/phase0/linux-gui.sh --bin .phase0/out/baton-desktop --work .phase0/work/linux-gui \
#       --version 0.7.0-beta
#
# 見るもの:
#   - 起動して制御チャネルが上がる（= フレームが回っている）
#   - wgpu が選んだアダプタ（backend / type / name）と候補の列挙
#   - 画面のスクリーンショット（実際に描かれていること）
#
# Mesa（llvmpipe）を「アプリの隣に置く」類の回避は使わない。Ubuntu のランナーに
# 元から入っている OS 標準のグラフィックススタックだけで動かす。
set -euo pipefail

BIN=""; WORK=""; VERSION="0.7.0-beta"
while [ $# -gt 0 ]; do
  case "$1" in
    --bin) BIN="$2"; shift 2 ;;
    --work) WORK="$2"; shift 2 ;;
    --version) VERSION="$2"; shift 2 ;;
    *) echo "unknown arg: $1" >&2; exit 2 ;;
  esac
done
[ -n "$BIN" ] && [ -n "$WORK" ] || { echo "usage: linux-gui.sh --bin <exe> --work <dir> [--version 0.7.0-beta]" >&2; exit 2; }
[ -x "$BIN" ] || { echo "not executable: $BIN" >&2; exit 2; }

HERE="$(cd "$(dirname "$0")" && pwd)"
mkdir -p "$WORK/config"
RESULT="$WORK/linux-result.txt"
: > "$RESULT"
show() { echo "    │ $*" | tee -a "$RESULT" >&2; }
fail() { echo "  FAIL: $*" | tee -a "$RESULT" >&2; echo "RESULT=FAIL" >> "$RESULT"; exit 1; }

DISPLAY_NUM=":99"
XVFB_PID=""; WM_PID=""; APP_PID=""
cleanup() {
  [ -n "$APP_PID" ] && kill "$APP_PID" 2>/dev/null || true
  [ -n "$WM_PID" ] && kill "$WM_PID" 2>/dev/null || true
  [ -n "$XVFB_PID" ] && kill "$XVFB_PID" 2>/dev/null || true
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
show "xvfb: $DISPLAY_NUM 1280x800x24"

# 装飾なしの窓を素直に置くためだけの WM（描画には関与しない）。
if command -v openbox >/dev/null 2>&1; then
  openbox > "$WORK/openbox.log" 2>&1 &
  WM_PID=$!
  sleep 1
  show "wm: openbox pid=$WM_PID"
fi

# ── 起動 ────────────────────────────────────────────
BATON_E2E=1 BATON_CONFIG_DIR="$WORK/config" "$BIN" --show >> "$WORK/app.log" 2>&1 &
APP_PID=$!
sleep 3
show "started: pid=$APP_PID bin=$BIN"

STATE="$(node "$HERE/control.mjs" state --wait 120 2>/dev/null || true)"
if [ -z "$STATE" ]; then
  tail -40 "$WORK/app.log" | tee -a "$RESULT" >&2 || true
  fail "制御チャネルが上がらない（アプリが起動していない）"
fi

parse() {
  printf '%s' "$STATE" | node -e "let s='';process.stdin.on('data',d=>s+=d).on('end',()=>{try{const j=JSON.parse(s);console.log(String(j.state['$1']??'<none>'))}catch{console.log('<none>')}})"
}
VERSION_RUNNING="$(parse version)"
RENDERER="$(parse renderer)"
show "version: $VERSION_RUNNING"
show "renderer: $RENDERER"
grep -h "wgpu adapter" "$WORK/app.log" 2>/dev/null | while read -r line; do show "log: $line"; done || true

# ── 画面の証跡 ───────────────────────────────────────
SHOT="$WORK/linux-gui.png"
if command -v import >/dev/null 2>&1; then
  # 窓が描かれるのを待ってから撮る（フレームが回っていれば数枚で足りる）。
  sleep 2
  import -display "$DISPLAY_NUM" -window root "$SHOT" 2>>"$WORK/shot.log" || true
  if [ -s "$SHOT" ]; then
    show "screenshot: $SHOT ($(wc -c < "$SHOT") bytes)"
  else
    show "screenshot failed: $(tail -2 "$WORK/shot.log" 2>/dev/null | tr '\n' ' ')"
  fi
else
  show "screenshot skipped: ImageMagick（import）が無い"
fi

node "$HERE/control.mjs" quit >/dev/null 2>&1 || true
sleep 1

checks_ok=1
[ "$VERSION_RUNNING" = "$VERSION" ] || { show "NG: version $VERSION_RUNNING != $VERSION"; checks_ok=0; }
{ [ -n "$RENDERER" ] && [ "$RENDERER" != "<none>" ] && [ "$RENDERER" != "unknown" ]; } || { show "NG: wgpu renderer unknown"; checks_ok=0; }

{
  echo
  echo "running_version=$VERSION_RUNNING"
  echo "renderer=$RENDERER"
  echo "RESULT=$([ $checks_ok = 1 ] && echo PASS || echo FAIL)"
} >> "$RESULT"

[ $checks_ok = 1 ] && show "RESULT: PASS" || exit 1
