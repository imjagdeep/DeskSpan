#!/usr/bin/env bash
# What DeskSpan needs to build on Ubuntu 24.04 (CI and your own machine).
set -euo pipefail
sudo apt-get update
sudo apt-get install -y libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev patchelf \
  libpipewire-0.3-dev libclang-dev libxcb1-dev libxrandr-dev libdbus-1-dev libwayland-dev \
  libegl-dev libgbm-dev cmake
