#!/usr/bin/env bash
# Build and install exileui for the current user.
set -euo pipefail
cd "$(dirname "$0")"

if ! pkg-config --exists gtk4-layer-shell-0; then
    if [ -f "$HOME/.local/lib/pkgconfig/gtk4-layer-shell-0.pc" ]; then
        export PKG_CONFIG_PATH="$HOME/.local/lib/pkgconfig${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"
    else
        echo "error: gtk4-layer-shell not found." >&2
        echo "  Arch:  sudo pacman -S gtk4-layer-shell" >&2
        echo "  or build it into ~/.local (see README)" >&2
        exit 1
    fi
fi

cargo build --release
install -Dm755 target/release/exileui "$HOME/.local/bin/exileui"

# data (guide, icons, zone layouts, font)
install -d "$HOME/.local/share/exileui"
cp -r data/. "$HOME/.local/share/exileui/data/"

# font
install -d "$HOME/.local/share/fonts"
cp data/fonts/Fontin-SmallCaps.ttf "$HOME/.local/share/fonts/" 2>/dev/null || true
fc-cache -f >/dev/null 2>&1 || true

echo "installed: ~/.local/bin/exileui"
echo "enable binds: copy contrib/exileui.lua to ~/.config/hypr/ and add require(\"exileui\") to hyprland.lua"
