#!/bin/sh
# Build, pack and play a game, and again whenever a file of it is saved.
# Run in a POSIX shell with GNU find (Git Bash on Windows).
#   sdk/dev.sh mygame [extra sources or compiler flags ...]
# ZEUS_BIN overrides the packaged tools or the source tree's target/release.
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
out=$project/.zeus
for tool in zeus-cart zeus2; do
    [ -x "$bin/$tool" ] || { echo "Missing $bin/$tool. Build the player and zeus-cart as described in README.md." >&2; exit 1; }
done
[ -f "$project/game/manifest.json" ] || { echo "Missing $project/game/manifest.json" >&2; exit 1; }
if [ -f "$project/Cargo.toml" ]; then exec "$bin/zeus-cart" dev "$project" -- "$@"; fi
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
"$bin/zeus2" "$out/game.zcart" --watch --data "$out/data" --dev-saves &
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
