#!/usr/bin/env bash
# Linux: GUI スモークに必要なものを入れ、Release の .deb を入れて起動を確かめる。
set -euo pipefail
PKG_DIR="${1:-pkg}"

sudo apt-get update -qq
sudo apt-get install -y xvfb webkit2gtk-driver openbox xdotool xclip
command -v WebKitWebDriver

deb="$(realpath "$(ls "$PKG_DIR"/*.deb | head -n1)")"
echo "installing $deb"
sudo apt-get install -y "$deb"
chmod +x "$PKG_DIR"/*linux-x86_64
(command -v baton-desktop || command -v win-dev-desktop || ls -l /usr/bin | grep -iE 'baton|win-dev')
