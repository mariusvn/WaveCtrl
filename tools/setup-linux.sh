#!/bin/sh
# What a bare Debian or Ubuntu needs to build WaveCtrl and to check its window without a screen:
#   sh tools/setup-linux.sh
#   xvfb-run -a -s "-screen 0 1920x1200x24" cargo run -p wavectrl -- samples/senaki.acmi --at 300 --size 1600x960 --screenshot out.png
set -eu
as_root=""
[ "$(id -u)" = 0 ] || as_root=sudo
$as_root apt-get update -q
# libasound2-dev is for the radio; libxkbcommon and Wayland or X11 are opened at run time; Mesa brings a Vulkan that needs no graphics card
$as_root apt-get install -y -q build-essential pkg-config libxkbcommon0 libxkbcommon-x11-0 libwayland-client0 libx11-6 libxcursor1 libxrandr2 libxi6 \
    libasound2-dev libvulkan1 mesa-vulkan-drivers xvfb fonts-inter
command -v cargo >/dev/null || echo "Rust is missing: https://rustup.rs"
# the tests build plugins
command -v rustup >/dev/null && rustup target add wasm32-unknown-unknown
