#!/bin/sh
# Build the stress cartridge and its ready-made variants into target/:
# stress.zcart (level 1 at 720 lines) and stress-L<level>-<lines>.zcart.
#   sdk/examples/stress/build.sh        (zeus-cart and, to record, zeus2 must be built)
#   sdk/examples/stress/build.sh record (make game/pipelines.bin again first)
set -eu
cd "$(dirname "$0")"
bin=../../../target/release out=../../../target
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cp -R game "$tmp/game"
sh ../../build.sh -o "$tmp/game/main.wasm" main.c
for s in shadow.vert scene.vert scene.frag; do
    "${GLSLC:-glslc}" --target-env=vulkan1.3 --target-spv=spv1.6 -Os -o "$tmp/game/$s.spv" "$s"
    spirv-val --target-env vulkan1.3 "$tmp/game/$s.spv"
done
if [ "${1:-}" = record ]; then
    rm -f "$tmp/game/pipelines.bin"
    sed 's/,"pipelines":"pipelines.bin"//' game/manifest.json > "$tmp/game/manifest.json"
    "$bin/zeus-cart" pack "$tmp/game" -o "$tmp/stress.zcart"
    "$bin/zeus2" "$tmp/stress.zcart" --headless --frames 60 --data "$tmp/data" --record-pipelines "$tmp/game/pipelines.bin" --report "$tmp/report"
    grep -q '"errors": 0,' "$tmp/report"
    test -s "$tmp/game/pipelines.bin"
    cp "$tmp/game/"*.spv "$tmp/game/pipelines.bin" game/
    cp game/manifest.json "$tmp/game/"
fi
"$bin/zeus-cart" pack "$tmp/game" -o "$out/stress.zcart"
for level in 2 4; do
    for lines in 540 720 1080; do
        echo "$level $lines" > "$tmp/game/config.txt"
        "$bin/zeus-cart" pack "$tmp/game" -o "$out/stress-L$level-$lines.zcart"
    done
done
