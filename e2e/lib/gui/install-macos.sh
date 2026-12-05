#!/usr/bin/env bash
# macOS: .dmg を展開して ~/Applications に入れ、実行ファイルのパスを mac-bin.txt に書く。
set -euo pipefail
PKG_DIR="${1:-pkg}"
dmg="$(ls "$PKG_DIR"/*.dmg | head -n1)"
mount=/tmp/baton-dmg
hdiutil attach "$dmg" -nobrowse -quiet -mountpoint "$mount"
app="$(ls -d "$mount"/*.app | head -n1)"
mkdir -p "$HOME/Applications"
ditto "$app" "$HOME/Applications/Baton.app"
hdiutil detach "$mount" -quiet || true
xattr -dr com.apple.quarantine "$HOME/Applications/Baton.app" || true
chmod +x "$PKG_DIR"/*macos-aarch64 "$PKG_DIR"/*macos-x86_64 2>/dev/null || true
bin="$(find "$HOME/Applications/Baton.app/Contents/MacOS" -type f -perm +111 | head -n1)"
echo "app binary: $bin"
echo "$bin" > mac-bin.txt
