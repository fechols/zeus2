#!/bin/sh
# Exercise a generated game and a small test cartridge using the release binaries.
set -eu
cd "$(dirname "$0")/.."
bin=$(cd "${ZEUS_BIN:-target/release}" && pwd)
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
export SDL_VIDEO_DRIVER=dummy SDL_RENDER_DRIVER=software SDL_AUDIO_DRIVER=dummy
# A fresh sandboxed Metal compiler can take several seconds before the
# first input. Allow for startup without changing the play-time checks.
boot=1200
preview=1800
update=1600
approval=1500
if [ "$(uname -s)" = Darwin ]; then
    boot=5000
    preview=5000
    update=5000
    approval=5000
fi
run_timed() {
    if command -v timeout >/dev/null; then
        timeout "$@"
    else
        python3 -c 'import subprocess, sys
sys.exit(subprocess.run(sys.argv[2:], timeout=int(sys.argv[1])).returncode)' "$@"
    fi
}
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
# A long log is cut on the way to the terminal. Why the game stopped is kept.
if "$bin/zeus2" "$cart" --headless --frames 3 --input 0:lb --data "$out/data" --dev-saves >"$report" 2>"$log"; then
    fail "a trap after a long log was ignored"
fi
expect '"log_cut": true' "$report"
expect '"log": ".*last words' "$report"
expect '"error": ".*last words' "$report"
[ "$(grep -c '^filler line' "$log")" -lt 39000 ] || fail "the whole log was repeated"
expect 'log is cut here'

run --copy --seconds 0.2 --dev-saves --shell-script "wait:5000" --report "$out/timed.json"
expect '"presented": 0,' "$out/timed.json"
run --copy --dev-saves --shell-script "wait:$boot pause wait:200 pause wait:300"
expect 'visible'
expect 'saved on pagehide'
echo "Self-close, pause, save failure, quota, GPU futures and a long log passed"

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
run --copy --shell-script "wait:1200 down ok wait:$approval"
expect 'build 2, previous 1'
run --headless --frames 1
expect 'build 2, previous 2'
# What the newly trusted build could replace can be brought back.
ls "$out"/data/saves/*/*.undo.zst >/dev/null 2>&1 || fail "the earlier saves were not kept"
echo "Rebuild, separate developer saves, cancel and share passed"

build tools/usability.c -DBUILD=2 -DTEST_KEYBOARD
run --copy --dev-saves --shell-script "wait:$preview back wait:700"
expect 'keyboard dismissed'
[ "$(grep -c 'keyboard open' "$log")" = 2 ] || fail "reopen virtual keyboard"
echo "Virtual keyboard dismissal and reopening passed"

# A paused game asleep inside its frame has no reply to give. Quit, the last
# row of the pause menu, must still close it and let it save: at once, and
# not when the script that outlasts this check runs out.
build tools/usability.c -DBUILD=2 -DTEST_ASLEEP
run_timed 12 "$bin/zeus2" "$cart" --data "$out/data" --copy --dev-saves \
    --shell-script "wait:$boot pause wait:300 up ok wait:30000" >"$report" 2>"$log" || fail "quit while asleep"
expect 'saved on pagehide'
echo "Quitting a game asleep in its frame passed"

# Each data directory starts with a single, unplayed cartridge. A scan,
# including a refresh, must never start it. One input wakes the hidden UI.
mkdir -p "$out/shelf"
browse() {
    "$bin/zeus2" --copy --games "$out/shelf" --data "$out/$1" --shell-script "wait:1000 $2" \
        >"$report" 2>"$log" || fail "$2"
}
check_slot() {
    "$bin/zeus2" "$cart" --headless --data "$out/$1" --frames 2 >"$report" 2>"$log" || fail "reading slot"
    expect "build 5, previous $2"
    if grep -q 'attract active' "$log"; then fail "headless attract"; fi
}
build tools/usability.c -DBUILD=5 -DTEST_SHELF -DTEST_ATTRACT
cp "$cart" "$out/shelf/test.zcart"
browse demo "rescan wait:600"
if grep -q 'Preview requested' "$log"; then fail "automatic launch on scan"; fi
browse demo "hover:640,540 wait:$preview spectate wait:550 ok wait:600"
expect "Preview ready"
expect 'attract active'
if grep -Eq 'control transferred|Preview takeover' "$log"; then fail "wake also played"; fi
test ! -e "$out/demo/saves" || fail "preview touched real saves"
if [ -f "$bin/zeus2.exe" ]; then python_cmd=python; else python_cmd=python3; fi
"${PYTHON:-$python_cmd}" tools/checked_zstd.py "$out/demo/library.json.zst" > "$out/demo.json"
expect '"recent": \[\]' "$out/demo.json"
expect '"seconds": 0' "$out/demo.json"
expect '"approved": {}' "$out/demo.json"
browse demo "right wait:$preview up wait:600 ok wait:550 ok wait:1200"
expect 'Preview takeover'
expect 'control transferred'
[ "$(grep -c 'build 5, previous' "$log")" = 1 ] || fail "game restarted on takeover"
check_slot demo 0
build tools/usability.c -DBUILD=5 -DTEST_SHELF
cp "$cart" "$out/shelf/test.zcart"
browse ordinary "hover:640,540 wait:$preview ok wait:1200"
expect 'Preview takeover'
check_slot ordinary 5

# An update sees a blank set until sharing is explicitly authorized.
build tools/usability.c -DBUILD=6 -DTEST_SHELF -DTEST_ATTRACT
cp "$cart" "$out/shelf/test.zcart"
browse ordinary "right wait:$update ok wait:350 back"
expect 'build 6, previous 0'
if grep -Eq 'Preview takeover|previous 5' "$log"; then fail "preview bypassed trust prompt"; fi
browse ordinary "right wait:$update ok wait:350 down ok wait:$preview"
expect 'build 6, previous 0'
expect 'build 6, previous 5'
echo "Explicit hover, Spectate, wake, takeover and isolated demo saves passed"

# Use a separate library with no games and operate Settings from the shelf.
"$bin/zeus2" --copy --games "$out/empty" --data "$out/settings" \
    --shell-script "wait:400 lb down down down ok down ok back" >"$report" 2>"$log" || fail "settings"
"${PYTHON:-$python_cmd}" tools/checked_zstd.py "$out/settings/library.json.zst" > "$out/settings.json"
expect '"mono": true' "$out/settings.json"
expect '"vibration": false' "$out/settings.json"
echo "Console accessibility settings passed"

# Getting back to the shelf by canceling a close must work for every
# in-app exit, and accepting the dialog must actually stop the script.
mkdir -p "$out/empty"
check_close() {
    "$bin/zeus2" --copy --games "$out/empty" --data "$out/close" \
        --shell-script "wait:300 $1 ok shot:$2 $1 back shot:${2}_back $1 down ok shot:unexpected" \
        >"$report" 2>"$log" || fail "$2"
    for name in "$2" "${2}_back"; do
        test -s "$out/close/shots/$name.png" || fail "cancel $name"
    done
    test ! -e "$out/close/shots/unexpected.png" || fail "confirm $2"
}
check_close back shelf
check_close click:1220,36 close_button
# Up from the first row wraps to Close. Cancel leaves that row selected.
"$bin/zeus2" --copy --games "$out/empty" --data "$out/close" \
    --shell-script "wait:300 lb up ok back shot:settings ok down ok shot:unexpected" \
    >"$report" 2>"$log" || fail "settings close"
test -s "$out/close/shots/settings.png" || fail "cancel settings close"
test ! -e "$out/close/shots/unexpected.png" || fail "confirm settings close"
echo "In-app exit confirmations passed"

# Build, play, break and mend a project with the development script. The
# player it starts is this one, with no window and an end.
wrap="$out/Developer Kit"
mkdir -p "$wrap/sdk"
printf '#!/bin/sh\nexec "%s/zeus-cart" "$@"\n' "$bin" >"$wrap/zeus-cart"
printf '#!/bin/sh\nexec "%s/zeus2" "$@" --copy --shell-script wait:9000\n' "$bin" >"$wrap/zeus2"
chmod +x "$wrap"/*
# Match the packaged layout, with the tools beside the SDK.
cp -R sdk/build.sh sdk/dev.sh sdk/include sdk/lib "$wrap/sdk/"
edit() {
    sed "s/BUILD/$1/g" tools/usability.c >"$project/main.c"
}
await_log() {
    n=0
    until grep -q "$1" "$log"; do
        n=$((n + 1))
        [ "$n" -lt 100 ] || exit 1
        sleep 0.2
    done
}
edit 3
rm -rf "$project/.zeus"
: >"$log"
(
    await_log 'build 3, previous 0'
    echo '#error deliberate failure' >>"$project/main.c"
    await_log 'Build failed'
    edit 4
) &
editor=$!
trap 'kill "$editor" 2>/dev/null || true; rm -rf "$out"' EXIT
ZEUS_BIN= CARGO_TARGET_DIR= run_timed 60 sh "$wrap/sdk/dev.sh" "$project" -Itools >"$report" 2>"$log" || fail "packaged sdk/dev.sh"
wait "$editor" || fail "the development script did not see the edit"
trap 'rm -rf "$out"' EXIT
expect 'Build failed'
expect 'build 4, previous 3'
echo "Live rebuild after a compile failure passed"
