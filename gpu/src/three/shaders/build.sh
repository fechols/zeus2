#!/bin/sh
set -eu
cd "$(dirname "$0")"
for stage in vert frag; do
    for pass in mesh shadow; do
        flags=
        if [ "$pass" = shadow ]; then flags=-DSHADOW; fi
        "${GLSLC:-glslc}" --target-env=vulkan1.3 --target-spv=spv1.6 -Os $flags -o "$pass.$stage.spv" "mesh.$stage"
        spirv-val --target-env vulkan1.3 "$pass.$stage.spv"
    done
done
