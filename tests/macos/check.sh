#!/bin/sh
# Use a separate test link of the player so AppKit can post real window
# events without Accessibility permission or any change to the release.
set -eu
cd "$(dirname "$0")/../.."
dir=$(mktemp -d "$PWD/target/macos/input.XXXXXXXX")
cp -R sdk/examples/spin/game "$dir/game"
sed 's/org.zeus.spin/org.zeus.inputmac/' sdk/examples/spin/game/manifest.json >"$dir/game/manifest.json"
sh sdk/build.sh -Isdk/examples -o "$dir/game/main.wasm" tests/macos/input.c
"$ZEUS_BIN/zeus-cart" pack "$dir/game" -o "$dir/probe.zcart"
clang -fblocks -c tests/macos/input.m -o "$dir/input.o"
cargo rustc --locked --profile checks -p zeus2 --bin zeus2 -- -C link-arg="$dir/input.o"
python3 tools/macos.py --test target/checks/zeus2 --out "$dir"
python3 tools/macos.py --gui-test --test target/checks/zeus2 --out "$dir"
cargo build --locked --profile checks -p zeus2
# Exercise a real Launch Services open with a temporary test host. Its
# container and bundle identifier are distinct from both shipping apps.
python3 - "$dir" <<'PY'
import subprocess, sys
from pathlib import Path
root = Path(sys.argv[1])
subprocess.run(["open", "-n", "-W", "-a", root / "Zeus 2.app", root / "probe.zcart",
                "--env", "ZEUS_COCOA_INPUT_TEST=1", "--env", "ZEUS_FINDER_TEST=1",
                "--stderr", root / "finder.log"], check=True, timeout=35)
PY
cat "$dir/finder.log"
grep -q 'Zeus file menu present' "$dir/finder.log"
grep -q 'Zeus input probe started' "$dir/finder.log"
grep -q 'keydown code=4 key="a"' "$dir/finder.log"
grep -q 'pointerdown mouse .*buttons=1' "$dir/finder.log"
echo "Finder cartridge, App Sandbox and native menu passed"

ZEUS_COCOA_INPUT_TEST=1 "$dir/Zeus 2 CLI.app/Contents/MacOS/zeus2" "$dir/probe.zcart" --seconds 8 --dev-saves \
    --data "$dir/data" --report "$dir/input.json" >"$dir/report" 2>"$dir/input.log"
cat "$dir/input.log"
grep -q 'keydown code=4 key="a"' "$dir/input.log"
grep -q 'keyup code=4 key="a"' "$dir/input.log"
grep -q 'pointerdown mouse .*buttons=1' "$dir/input.log"
grep -q 'pointerup mouse .*buttons=0' "$dir/input.log"
echo "Cocoa keyboard and mouse input passed"
