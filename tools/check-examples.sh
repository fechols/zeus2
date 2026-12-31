#!/bin/sh
# Build, pack and play all examples. Use "record" when shader sources change.
set -eu
cd "$(dirname "$0")/.."
bin=${ZEUS_BIN:-target/release}
out=${ZEUS_GAMES:-target/games}
mkdir -p "$out"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
for dir in sdk/examples/*/; do
    name=$(basename "$dir")
    game="$tmp/$name"
    cp -R "$dir/game" "$game"
    turbo=0
    if grep -q '"turbo"[[:space:]]*:[[:space:]]*true' "$game/manifest.json"; then turbo=1; fi
    if grep -Eq '"kind"[[:space:]]*:[[:space:]]*"js"' "$game/manifest.json"; then
        "$bin/zeus-cart" pack "$game" -o "$out/$name.zcart"
        continue
    fi
    source="$dir/main.c"
    [ -f "$source" ] || source="$dir/main.cpp"
    ZEUS_TURBO=$turbo sh sdk/build.sh -o "$game/main.wasm" "$source"
    cart="$out/$name.zcart"
    if [ "${1:-}" = record ]; then
        for shader in "$dir"*.vert "$dir"*.frag; do
            [ -f "$shader" ] || continue
            file=$(basename "$shader").spv
            "${GLSLC:-glslc}" --target-env=vulkan1.3 --target-spv=spv1.6 -Os -o "$game/$file" "$shader"
            spirv-val --target-env vulkan1.3 "$game/$file"
            cp "$game/$file" "$dir/game/$file"
        done
        for art in "$dir"art/*.svg; do
            [ -f "$art" ] || continue
            file=$(basename "$art" .svg).zvg
            "$bin/zeus-cart" vector "$art" -o "$game/$file"
            cp "$game/$file" "$dir/game/$file"
        done
        if grep -q '"pipelines"' "$game/manifest.json"; then
            rm -f "$game/pipelines.bin"
            sed 's/,"pipelines":"pipelines.bin"//' "$dir/game/manifest.json" > "$game/manifest.json"
            "$bin/zeus-cart" pack "$game" -o "$tmp/record.zcart"
            "$bin/zeus2" "$tmp/record.zcart" --headless --frames 60 --data "$tmp/data" \
                --record-pipelines "$game/pipelines.bin" --report "$tmp/report" >/dev/null
            grep -q '"errors": 0,' "$tmp/report"
            test -s "$game/pipelines.bin"
            cp "$game/pipelines.bin" "$dir/game/"
            cp "$dir/game/manifest.json" "$game/"
        fi
    fi
    "$bin/zeus-cart" pack "$game" -o "$cart"
done
mkdir "$tmp/console"
cp tests/console/manifest.json tests/console/answer.spv "$tmp/console/"
sh sdk/build.sh -o "$tmp/console/main.wasm" tests/console/main.c
"$bin/zeus-cart" pack "$tmp/console" -o "$out/console.zcart"
mkdir "$tmp/resize"
cp tests/async/manifest.json "$tmp/resize/"
sh sdk/build.sh -o "$tmp/resize/main.wasm" tests/async/main.c -DASYNC=1 -DTEST_SHUTDOWN
"$bin/zeus-cart" pack "$tmp/resize" -o "$out/resize.zcart"
cp -R sdk/examples/sprites/game "$tmp/pixi-test"
sh sdk/build.sh -o "$tmp/pixi-test/main.wasm" tests/pixi/layer.cpp
"$bin/zeus-cart" pack "$tmp/pixi-test" -o "$out/pixi-test.zcart"
mkdir "$tmp/turbo"
cp tests/turbo/manifest.json "$tmp/turbo/"
ZEUS_TURBO=1 sh sdk/build.sh -o "$tmp/turbo/main.wasm" tests/turbo/main.c
"$bin/zeus-cart" pack "$tmp/turbo" -o "$out/turbo.zcart"
if [ -f "$bin/zeus2.exe" ]; then
    "${PYTHON:-python}" tools/check-player.py "$bin/zeus2.exe" "$out"
else
    "${PYTHON:-python3}" tools/check-player.py "$bin/zeus2" "$out"
fi
