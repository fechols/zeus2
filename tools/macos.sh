#!/bin/sh
# Native local build and acceptance checks. Run in a logged-in Aqua session.
set -eu
cd "$(dirname "$0")/.."
[ "$(uname -sm)" = "Darwin arm64" ] || { echo "Run natively on Apple Silicon." >&2; exit 1; }
export RUSTUP_TOOLCHAIN=nightly-2026-11-09
unset CARGO_TARGET_DIR
export ZEUS2="$PWD" ZEUS_BIN="$PWD/target/release"
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-4} RUST_TEST_THREADS=${RUST_TEST_THREADS:-3}
out="$PWD/target/macos"
mkdir -p "$out"
sdk="$PWD/target/macos-tools/wasi-sdk-35.0-arm64-macos"
if [ -z "${WASI_SDK:-}" ] && [ -x "$sdk/bin/clang" ]; then export WASI_SDK="$sdk"; fi
[ "$(sw_vers -productVersion | cut -d. -f1)" -ge 27 ] && [ "$(xcrun --sdk macosx --show-sdk-version | cut -d. -f1)" -ge 27 ] || {
    echo "Use macOS 27 or newer and Xcode 27 or newer." >&2; exit 1;
}
for path in opt/vulkan-loader/lib/libvulkan.dylib opt/molten-vk/lib/libMoltenVK.dylib opt/molten-vk/etc/vulkan/icd.d/MoltenVK_icd.json; do
    [ -r /opt/homebrew/"$path" ] || { echo "Install vulkan-loader and molten-vk with Homebrew." >&2; exit 1; }
done

build() {
    python3 tools/build-v8.py --ensure
    cargo build --locked --release -p zeus2
    cargo build --locked --release -p zeus-cart --features tool
    python3 tools/macos.py "$@"
    "$ZEUS_BIN/zeus2" --version
    "$ZEUS_BIN/zeus-cart" --version
}

check_player() {
    CARGO_BIN_EXE_zeus2="$ZEUS_BIN/zeus2" cargo test --locked --profile checks --workspace --features zeus-cart/tool
    sh tools/check-examples.sh
    sh tests/macos/check.sh
    sh tools/check-usability.sh
    python3 tools/check-languages.py
    python3 tools/check-audio.py
    python3 tools/check-video.py
    python3 tools/check-display.py "$ZEUS_BIN/zeus2" "${ZEUS_GAMES:-target/games}/spin.zcart" --require-shared
}

# Build in a private copy. The game writes generated world data, carts,
# test saves, captures and logs relative to its checkout.
check_chopper() (
    source=${CHOPPER2:-../chopper2}
    [ -f "$source/zeus2/build.sh" ] || { echo "Set CHOPPER2 to the game checkout." >&2; exit 1; }
    work=$(mktemp -d "$out/game.XXXXXXXX")
    rsync -a --exclude=.git --exclude=build-zeus2 --exclude=target "$source/" "$work/"
    cd "$work"
    unset CARGO_TARGET_DIR CHOPPER_FIXED_QUALITY CHOPPER_SCENARIO
    sh zeus2/build.sh
    for variant in physics audio integration delay; do
        CHOPPER_SCENARIO=$variant sh zeus2/build.sh
    done
    for test in physics audio integration smoke ranks; do
        python3 zeus2/check.py "$test"
    done
    # Keep artifacts and the exact source used for re-measurement.
    printf '%s\n' "$work" >"$out/last-game"
    echo "Chopper 2 checks passed in $work"
    if [ "$1" = flight ]; then benchmark "$work"; fi
)

benchmark() (
    game=$1
    cart="$game/build-zeus2/chopper2.zcart"
    [ -f "$cart" ] || { echo "Build the game first with sh tools/macos.sh chopper." >&2; exit 1; }
    dest=$(mktemp -d "$out/flight.XXXXXXXX")
    echo "Writing the fullscreen report and log to $dest"
    "$ZEUS_BIN/zeus2" "$cart" --fullscreen-1080p --seconds 82 --data "$dest/data" \
        --report "$dest/flight.json" >"$dest/flight.out" 2>"$dest/flight.log"
    python3 "$game/zeus2/check.py" measure "$dest/flight.json" --fps 60
    python3 - "$dest" <<'PY'
import json, pathlib, sys
root = pathlib.Path(sys.argv[1])
report = json.loads((root / "flight.json").read_bytes())
if "scene 1280x720" not in (root / "flight.log").read_text():
    sys.exit("Expected a 720p scene")
if report["display_size"] is not None or report["picture"] != [1920, 1080] or report["viewport"] != [0, 0, 1920, 1080]:
    sys.exit("Expected the complete 1080p picture at 1:1 in the fullscreen drawable")
if report["end_reason"] != "seconds":
    sys.exit("The flight ended early")
if not 0 < report["shared_pictures"] == report["pictures_submitted"]:
    sys.exit("Expected all pictures via IOSurface")
if report["audio_driver"] != "coreaudio" or report["audio_frames"] <= 0:
    sys.exit("Expected CoreAudio playback")
print("Desktop", report["desktop_mode"], "fullscreen drawable", report["output"])
print(report["driver"], report["shared_pictures"], "shared pictures,",
      report["audio_frames"], "stereo frames queued to CoreAudio")
PY
)

# The long checks can outlast the display's idle timer before the first
# fullscreen flight. Release the assertion as soon as this script exits.
case ${1:-build} in
    test|chopper|benchmark|all) /usr/bin/caffeinate -d -w "$$" & ;;
esac

case ${1:-build} in
    build) build ;;
    package) build --package ;;
    release) build --release ;;
    test) build; check_player ;;
    chopper) build; check_chopper flight ;;
    scenarios) check_chopper scenarios ;;
    audit) build; python3 tools/audit-macos.py ;;
    startup) python3 tools/macos-startup.py ;;
    benchmark)
        game=${2:-}
        if [ -z "$game" ] && [ -f "$out/last-game" ]; then game=$(cat "$out/last-game"); fi
        benchmark "${game:-$out/chopper2}" ;;
    all) build; python3 tools/audit-macos.py; check_player; check_chopper flight ;;
    *) echo "usage: sh tools/macos.sh [build|test|chopper|scenarios|startup|benchmark [built-game-dir]|all|audit|package|release]" >&2; exit 2 ;;
esac
