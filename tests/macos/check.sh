#!/bin/sh
# Use a separate test link of the player so AppKit can post real window
# events without Accessibility permission or any change to the release.
set -eu
cd "$(dirname "$0")/../.."
dir=$(mktemp -d "$PWD/target/macos/input.XXXXXXXX")
cp -R sdk/examples/spin/game "$dir/game"
sh sdk/build.sh -Isdk/examples -o "$dir/game/main.wasm" tests/macos/input.c
"$ZEUS_BIN/zeus-cart" pack "$dir/game" -o "$dir/probe.zcart"
clang -fblocks -c tests/macos/input.m -o "$dir/input.o"
cargo rustc --locked --profile checks -p zeus2 --bin zeus2 -- -C link-arg="$dir/input.o"
cp target/checks/zeus2 "$dir/player"
cargo build --locked --profile checks -p zeus2
ZEUS_COCOA_INPUT_TEST=1 "$dir/player" "$dir/probe.zcart" --seconds 8 --dev-saves \
    --data "$dir/data" --report "$dir/input.json" >"$dir/report" 2>"$dir/input.log"
cat "$dir/input.log"
grep -q 'keydown code=4 key="a"' "$dir/input.log"
grep -q 'keyup code=4 key="a"' "$dir/input.log"
grep -q 'pointerdown mouse .*buttons=1' "$dir/input.log"
grep -q 'pointerup mouse .*buttons=0' "$dir/input.log"
echo "Cocoa keyboard and mouse input passed"
