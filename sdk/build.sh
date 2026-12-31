#!/bin/sh
# Compile C or C++ sources into a cartridge's program.
#   sdk/build.sh -o game/main.wasm main.c [more.c ...] [extra clang flags]
# C is C17. With a .cpp, .cc or .cxx among them it is clang++ that is run,
# with C++23 and exceptions disabled. A later -std can override this.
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
if [ "${ZEUS_TURBO:-0}" = 1 ]; then
    ZEUS_MAX_MEMORY=4294967296
    set -- -DZEUS_TURBO=1 "$@"
fi
: "${ZEUS_MAX_MEMORY:=4294967296}"
[ "${ZEUS_TARGET:-wasm32}" = wasm32 ] || { echo "Zeus 2 requires wasm32" >&2; exit 1; }
# (The include folder is given on its own, quoted: a path may have spaces.)
flags="--target=wasm32-wasip1-threads -Os -pthread -msimd128 -mbulk-memory"
case " $* " in
*.cpp\ *|*.cc\ *|*.cxx\ *) cc=clang++ std="-std=c++23 -fno-exceptions" ;;
*) cc=clang std=-std=c17 ;;
esac
compiler=$WASI_SDK/bin/clang
[ -x "$compiler" ] || [ -x "$compiler.exe" ] || { echo "Set WASI_SDK to a wasi-sdk 35 installation. Cannot find $compiler." >&2; exit 1; }
# Installed SDKs include the same wasm archive for all three languages.
# In a checkout compile the shared sources and cache by content.
archive=$here/rust/sys/libzeus.a
if [ -f "$archive" ] && [ ! -f "$here/../tools/rust-sdk.py" ]; then
    set -- "$@" -Wl,--whole-archive "$archive" -Wl,--no-whole-archive
else
cache=${ZEUS_CACHE_DIR:-${CARGO_TARGET_DIR:-$here/../target}/sdk-cache}
version=$("$compiler" --version)
sources=$(cd "$here" && exec sha256sum build.sh lib/*.c lib/*.h include/*.h include/*/*.h)
key=$(sha256sum <<EOF
$compiler
$version
$sources
EOF
)
objects=$cache/${key%% *}
mkdir -p "$objects"
for part in promise web webgpu webgpu_stubs webaudio webaudio_stubs webcodecs av1 vector sprite three; do
    obj=$objects/$part.o
    if [ ! -s "$obj" ]; then
        # Builds at the same time see the whole object or none.
        tmp=$obj.tmp.$$
        trap 'rm -f "$tmp"' EXIT
        "$compiler" $flags -I"$here/include" -std=c17 -c "$here/lib/$part.c" -o "$tmp"
        mv -f "$tmp" "$obj"
        trap - EXIT
    fi
done
set -- "$objects"/*.o "$@"
fi
"$WASI_SDK/bin/$cc" $flags -I"$here/include" $std \
    -mexec-model=reactor \
    -Wl,--export=main,--export-if-defined=wasi_thread_start \
    -Wl,--import-memory,--shared-memory,--max-memory="$ZEUS_MAX_MEMORY" \
    -Wl,-z,stack-size=1048576 \
    -lm "$@"
