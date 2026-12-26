#!/bin/sh
# Exercise a generated game and a small test cartridge using the release binaries.
set -eu
cd "$(dirname "$0")/.."
bin=$(cd "${ZEUS_BIN:-target/release}" && pwd)
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
export SDL_VIDEO_DRIVER=dummy SDL_RENDER_DRIVER=software SDL_AUDIO_DRIVER=dummy
project="$out/Test Cart"
cart="$out/game.zcart"
log="$out/log"
report="$out/report"
fail() {
    echo "Failed: $*" >&2
    cat "$log" "$report" >&2
    exit 1
}
run() {
    "$bin/zeus2" "$cart" --data "$out/data" "$@" >"$report" 2>"$log" || fail "$@"
}
expect() {
    grep -q "$1" "${2:-$log}" || fail "$1"
}
build() {
    sh sdk/build.sh -o "$project/game/main.wasm" "$@"
    "$bin/zeus-cart" pack "$project/game" -o "$cart" >/dev/null
}
probe() {
    run --headless --frames 3 --fixed-step 16 --input "0:$1,1:" --dev-saves --report "$out/json"
    [ "$(cat "$out/json")" = "$(cat "$report")" ] || fail "extra output before the JSON"
    [ "$(grep -c 'saved on pagehide' "$log")" = 1 ] || fail "pagehide"
}

"$bin/zeus-cart" new "$project"
build "$project/main.c"
if APPDATA="$out" XDG_DATA_HOME="$out" "$bin/zeus2" "$cart" --headless --frames 1 --dev-saves >"$report" 2>"$log"; then
    fail "developer saves without an explicit directory"
fi
expect 'requires a cartridge and --data DIR'
if "$bin/zeus2" "$cart" --data "$out/data" --headless --seconds 0.2 --fixed-step 16 >"$report" 2>"$log"; then
    fail "conflicting clocks"
fi
expect 'instead of --seconds'
for step in 0 -1 NaN inf; do
    if "$bin/zeus2" "$cart" --data "$out/data" --headless --frames 2 --fixed-step "$step" >"$report" 2>"$log"; then
        fail "accepted invalid frame interval $step"
    fi
    expect 'positive and finite'
done
for i in 1 2; do
    run --headless --frames 20 --fixed-step 16 --dev-saves --report "$out/json"
    [ "$(cat "$out/json")" = "$(cat "$report")" ] || fail "stdout is not the report"
    expect '"presented": 20,' "$report"
    expect '"errors": 0,' "$report"
    hash=$(sed -n 's/.*"image_sha256": "\([0-9a-f]*\)".*/\1/p' "$report")
    [ "${#hash}" = 64 ] || fail "missing picture"
    if grep -q "\"first_image_sha256\": \"$hash\"" "$report"; then fail "starter never changed colour"; fi
    [ "$i" = 1 ] || [ "$last" = "$hash" ] || fail "non-repeatable frame"
    last=$hash
done
run --headless --seconds 0.2 --dev-saves
play=$(sed -n 's/.*"play_ms": \([0-9]*\).*/\1/p' "$report")
[ "$play" -ge 200 ] || fail "startup consumed play time"
echo "Starter, repeatable frames and time after startup passed"

build tools/usability.c -DBUILD=1
probe a
expect 'build 1, previous 0'
expect '"frames": 1,' "$report"
probe x
expect 'build 1, previous 1'
expect 'quota ok'
expect 'effect: pad 0'
expect 'tick 32'
probe y
expect 'futures ok'
if "$bin/zeus2" "$cart" --headless --frames 1 --input 0:b --data "$out/data" --dev-saves >"$report" 2>"$log"; then
    fail "pagehide trap was ignored"
fi
expect 'closing the game'
run --copy --seconds 0.2 --dev-saves --shell-script "wait:5000" --report "$out/timed.json"
expect '"presented": 0,' "$out/timed.json"
run --copy --dev-saves --shell-script "wait:1200 pause wait:200 pause wait:300"
expect 'visible'
expect 'saved on pagehide'
echo "Self-close, pause, save failure, quota, and GPU futures passed"

# First play with ordinary saves. The dev store must not have granted approval.
run --headless --frames 1
expect 'build 1, previous 0'
build tools/usability.c -DBUILD=2
probe a
expect 'build 2, previous 1'
run --headless --frames 1
expect 'build 2, previous 0'
# A headless run of a changed file must not suppress this choice.
run --copy --shell-script "wait:1200 back"
if grep -q 'build 2' "$log"; then fail "cancel started the game"; fi
run --copy --shell-script "wait:1200 down ok wait:1500"
expect 'build 2, previous 1'
run --headless --frames 1
expect 'build 2, previous 2'
echo "Rebuild, separate developer saves, cancel and share passed"

build tools/usability.c -DBUILD=2 -DTEST_KEYBOARD
run --copy --dev-saves --shell-script "wait:1800 back wait:700"
expect 'keyboard dismissed'
[ "$(grep -c 'keyboard open' "$log")" = 2 ] || fail "reopen virtual keyboard"
echo "Virtual keyboard dismissal and reopening passed"

# Use a separate library with no games and operate Settings from the shelf.
"$bin/zeus2" --copy --games "$out/empty" --data "$out/settings" \
    --shell-script "wait:400 lb down down down ok down ok back" >"$report" 2>"$log" || fail "settings"
if [ -f "$bin/zeus2.exe" ]; then python_cmd=python; else python_cmd=python3; fi
"${PYTHON:-$python_cmd}" tools/checked_zstd.py "$out/settings/library.json.zst" > "$out/settings.json"
expect '"mono": true' "$out/settings.json"
expect '"vibration": false' "$out/settings.json"
echo "Console accessibility settings passed"
