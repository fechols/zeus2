#!/bin/sh
# Build, pack and play a game, and again whenever a file of it is saved.
# Run in a POSIX shell with GNU find or macOS stat (Git Bash on Windows).
#   sdk/dev.sh mygame [extra sources or compiler flags ...]
# ZEUS_BIN overrides the packaged tools or the source tree's target/release.
# The SDK download keeps each platform's zeus-cart in ../bin/PLATFORM; the
# player is then the zeus2 beside it or else the one on PATH.
set -eu
here=$(cd "${0%/*}" && pwd)
project=${1:?usage: sdk/dev.sh PROJECT [compiler arguments ...]}
shift
project=$(cd "$project" && pwd)
bin=${ZEUS_BIN:-${CARGO_TARGET_DIR:-$here/../target}/release}
if [ -z "${ZEUS_BIN:-}" ] && [ -z "${CARGO_TARGET_DIR:-}" ] &&
    [ -x "$here/../zeus-cart" ] && [ -x "$here/../zeus2" ]; then
    bin=$here/..
fi
case $(uname -s)-$(uname -m) in
    Darwin-arm64) platform=macos-arm64 ;;
    Linux-aarch64|Linux-arm64) platform=pi5-arm64 ;;
    Linux-*) platform=linux-x64 ;;
    *) platform=windows-x64 ;;
esac
if [ -z "${ZEUS_BIN:-}" ] && [ -z "${CARGO_TARGET_DIR:-}" ] && [ -x "$here/../bin/$platform/zeus-cart" ]; then
    bin=$here/../bin/$platform
fi
out=$project/.zeus
[ -x "$bin/zeus-cart" ] || { echo "Missing $bin/zeus-cart. Build the player and zeus-cart as described in README.md." >&2; exit 1; }
player=$bin/zeus2
if [ ! -x "$player" ]; then
    player=$(command -v zeus2) || { echo "Missing $bin/zeus2. Put the Zeus 2 player there or on PATH." >&2; exit 1; }
fi
[ -f "$project/game/manifest.json" ] || { echo "Missing $project/game/manifest.json" >&2; exit 1; }
if grep -Eq '"kind"[[:space:]]*:[[:space:]]*"wasm64"' "$project/game/manifest.json"; then export ZEUS_TARGET=wasm64; fi
if [ -f "$project/Cargo.toml" ] || grep -Eq '"kind"[[:space:]]*:[[:space:]]*"js"' "$project/game/manifest.json"; then exec "$bin/zeus-cart" dev "$project" -- "$@"; fi
for main in "$project"/main.c "$project"/main.cpp "$project"/main.cc "$project"/main.cxx; do
    [ ! -f "$main" ] || break
done
[ -f "$main" ] || { echo "Expected main.c, main.cpp, main.cc or main.cxx in $project" >&2; exit 1; }
mkdir -p "$out"
build() {
    sh "$here/build.sh" -o "$project/game/main.wasm" "$main" "$@" &&
        "$bin/zeus-cart" pack "$project/game" -o "$out/game.zcart"
}
snapshot() {
    # Files added, removed and renamed count, as well as files saved.
    if [ "$platform" = macos-arm64 ]; then
        find "$project" "$here/build.sh" "$here/include" "$here/lib" \
            \( -name .git -o -name .zeus -o -name target \) -prune -o \
            -type f ! -path "$project/game/main.wasm" -exec stat -f '%Fm %z %N' {} + | LC_ALL=C sort
        return
    fi
    find "$project" "$here/build.sh" "$here/include" "$here/lib" \
        \( -name .git -o -name .zeus -o -name target \) -prune -o \
        -type f ! -path "$project/game/main.wasm" -printf '%T@ %s %p\n' | LC_ALL=C sort
}
changed() {
    sleep 0.25
    now=$(snapshot)
    [ "$now" != "$last" ] || return 1
    last=$now
}
last=$(snapshot)
until build "$@"; do
    echo "Build failed. Save an edit to retry or press Ctrl+C to exit." >&2
    until changed; do :; done
done
echo "Watching $project. Close the player to finish."
"$player" "$out/game.zcart" --watch --data "$out/data" --dev-saves &
player=$!
trap 'kill "$player" 2>/dev/null || true' EXIT
trap 'exit 130' INT TERM
while kill -0 "$player" 2>/dev/null; do
    if changed; then
        build "$@" || echo "Build failed. The previous cartridge is still running. Save to retry." >&2
    fi
done
trap - EXIT
wait "$player"
