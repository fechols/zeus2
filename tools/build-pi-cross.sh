#!/bin/sh
# Build Zeus 2 for a Raspberry Pi 5 on x86-64 Linux (WSL), against a copy
# of the Pi's own libraries, which is several times faster than on the Pi.
#
# Once:
#   sudo apt install gcc-aarch64-linux-gnu g++-aarch64-linux-gnu pkg-config zstd
#   rustup toolchain install nightly-2026-11-09 --profile minimal --component rust-src
# and the sysroot, from a Pi with SDL build dependencies and libvulkan-dev installed:
#   on the Pi:  cd / && tar --zstd -cf /tmp/pi-sysroot.tar.zst usr/include \
#                 usr/lib/aarch64-linux-gnu usr/share/pkgconfig usr/lib/ld-linux-aarch64.so.1
#   here:       mkdir -p ~/pi-sysroot && cd ~/pi-sysroot && \
#                 tar --zstd -xf pi-sysroot.tar.zst && ln -sfn usr/lib lib
#
#   sh tools/build-pi-cross.sh --opt s
set -eu
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
exec python3 tools/build.py --platform pi "$@"
