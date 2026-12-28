#!/bin/sh
# Rebuilds the vector device's shader binaries. Needs glslc and spirv-val
# from the Vulkan SDK. The player loads the checked-in .spv files as they are.
set -eu
cd "$(dirname "$0")"
one() {
    out=$1; src=$2; shift 2
    "${GLSLC:-glslc}" --target-env=vulkan1.3 --target-spv=spv1.6 -Os "$@" -o "$out.spv" "$src"
    spirv-val --target-env vulkan1.3 "$out.spv"
}
one vector.vert vector.vert
one pixel vector.frag
one linear_pixel vector.frag -DLINEAR
one screen.vert screen.vert
one layer phosphor.frag -DLAYER
one decay phosphor.frag -DDECAY
one display phosphor.frag
one linear_display phosphor.frag -DLINEAR
one sprite.vert sprite.vert
# Sprite pixels: bit 0 an sRGB texture, bit 1 an sRGB target, bit 2 a
# premultiplied texture.
for n in 0 1 2 3 4 5 6 7; do
    flags=
    [ $((n & 1)) -ne 0 ] && flags="$flags -DENCODE"
    [ $((n & 2)) -ne 0 ] && flags="$flags -DDECODE"
    [ $((n & 4)) -ne 0 ] && flags="$flags -DPREMULTIPLIED"
    one sprite$n sprite.frag $flags
done
