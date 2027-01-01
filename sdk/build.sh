#!/bin/sh
# Compile C or C++ sources into a cartridge's program.
#   sdk/build.sh -o game/main.wasm main.c [more.c ...] [extra clang flags]
# C is C17. With a .cpp, .cc or .cxx among them it is clang++ that is run,
# with C++23 and exceptions enabled only on wasm64. A later -std can override this.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
case $(uname -s) in
    Linux) host=linux ;;
    Darwin) host=macos ;;
    *) host=windows ;;
esac
case $(uname -m) in
    aarch64|arm64) arch=arm64 ;;
    *) arch=x86_64 ;;
esac
: "${WASI_SDK:=$HOME/opt/wasi-sdk-35.0-$arch-$host}"
target=${ZEUS_TARGET:-wasm32}
case "$target" in
wasm32) max=4294967296; sysroot=; name=libzeus.a ;;
wasm64)
    max=17179869184
    name=libzeus64.a
    sysroot=${ZEUS_SYSROOT:-$HOME/opt/zeus2-wasm/sysroot64}
    [ -d "$sysroot/clang-resource-dir" ] || { echo "Set ZEUS_SYSROOT or run tools/wasm64-toolchain.sh" >&2; exit 1; }
    ;;
*) echo "ZEUS_TARGET must be wasm32 or wasm64" >&2; exit 1 ;;
esac
compile() {
    compiler_name=$1
    shift
    if [ -n "$sysroot" ]; then
        set -- "--sysroot=$sysroot" "-resource-dir=$sysroot/clang-resource-dir" "$@"
    fi
    "$WASI_SDK/bin/$compiler_name" $flags -I"$here/include" "$@"
}
debug_output=
if [ "${1-}" = --debug ]; then
    shift
    [ "${1-}" = -o ] && [ -n "${2-}" ] || { echo "use --debug -o game/main.wasm ..." >&2; exit 1; }
    debug_output=$2
fi
if [ "${ZEUS_TURBO:-0}" = 1 ]; then
    ZEUS_MAX_MEMORY=$max
    set -- -DZEUS_TURBO=1 "$@"
fi
: "${ZEUS_MAX_MEMORY:=$max}"
# (The include folder is given on its own, quoted: a path may have spaces.)
flags="--target=$target-wasip1-threads -Os -pthread -msimd128 -mbulk-memory"
case " $* " in
*.cpp\ *|*.cc\ *|*.cxx\ *) cc=clang++ std="-std=c++23 -fno-exceptions" ;;
*) cc=clang std=-std=c17 ;;
esac
if [ "$target" = wasm64 ] && [ "$cc" = clang++ ]; then
    std="-std=c++23 -fwasm-exceptions -mllvm -wasm-use-legacy-eh=false"
    set -- "$@" -lunwind
fi
compiler=$WASI_SDK/bin/clang
[ -x "$compiler" ] || [ -x "$compiler.exe" ] || { echo "Set WASI_SDK to a wasi-sdk 35 installation. Cannot find $compiler." >&2; exit 1; }
# Installed SDKs include the same wasm archive for all three languages.
# In a checkout compile the shared sources and cache by content.
archive=$here/rust/sys/$name
if [ -f "$archive" ] && [ ! -f "$here/../cart/Cargo.toml" ]; then
    set -- "$@" -Wl,--whole-archive "$archive" -Wl,--no-whole-archive
else
cache=${ZEUS_CACHE_DIR:-${CARGO_TARGET_DIR:-$here/../target}/sdk-cache}
version=$("$compiler" --version)
sources=$(cd "$here" && exec sha256sum build.sh lib/*.c lib/*.h include/*.h include/*/*.h)
key=$(sha256sum <<EOF
$compiler
$version
$target
$sysroot
$sources
EOF
)
objects=$cache/${key%% *}
mkdir -p "$objects"
for part in promise web webgpu webgpu_stubs webaudio webaudio_stubs webcodecs av1 film vector sprite three physics; do
    obj=$objects/$part.o
    if [ ! -s "$obj" ]; then
        # Builds at the same time see the whole object or none.
        tmp=$obj.tmp.$$
        trap 'rm -f "$tmp"' EXIT
        compile clang -std=c17 -c "$here/lib/$part.c" -o "$tmp"
        mv -f "$tmp" "$obj"
        trap - EXIT
    fi
done
set -- "$objects"/*.o "$@"
fi
if [ -n "$debug_output" ]; then set -- "$@" -g -O0; fi
compile "$cc" $std \
    -mexec-model=reactor \
    -Wl,--export=main,--export-if-defined=wasi_thread_start \
    -Wl,--import-memory,--shared-memory,--max-memory="$ZEUS_MAX_MEMORY" \
    -Wl,-z,stack-size=1048576 \
    -lm "$@"
if [ -n "$debug_output" ]; then
    out_dir=$(dirname "$debug_output")
    if [ "$(basename "$out_dir")" = game ]; then out_dir=$(dirname "$out_dir"); fi
    symbols=${ZEUS_DEBUG_MODULE:-"$out_dir/game.debug.wasm"}
    [ "$symbols" != "$debug_output" ] || exit 1
    cp "$debug_output" "$symbols"
    "$WASI_SDK/bin/llvm-strip" --strip-debug "$debug_output"
    echo "Debug module: $symbols"
fi
