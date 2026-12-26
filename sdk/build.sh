#!/bin/sh
# Compile C or C++ sources into a cartridge's program.
#   sdk/build.sh -o game/main.wasm main.c [more.c ...] [extra clang flags]
# C is C17. With a .cpp, .cc or .cxx among them it is clang++ that is run,
# and the standards are the compiler's own unless a -std says otherwise.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
case $(uname -s) in
    Linux) host=linux ;;
    *) host=windows ;;
esac
: "${WASI_SDK:=$HOME/opt/wasi-sdk-35.0-x86_64-$host}"
: "${ZEUS_MAX_MEMORY:=2147483648}"
[ "${ZEUS_TARGET:-wasm32}" = wasm32 ] || { echo "Zeus 2 requires wasm32" >&2; exit 1; }
flags="--target=wasm32-wasip1-threads -I$here/include -Os -pthread -msimd128 -mbulk-memory"
case " $* " in
*.cpp\ *|*.cc\ *|*.cxx\ *) cc=clang++ std= ;;
*) cc=clang std=-std=c17 ;;
esac
# The console's library is C whatever the game is.
objects=$(mktemp -d)
trap 'rm -rf "$objects"' EXIT
for part in web webgpu webgpu_stubs webaudio webaudio_stubs; do
    "$WASI_SDK/bin/clang" $flags -std=c17 -c "$here/lib/$part.c" -o "$objects/$part.o"
done
"$WASI_SDK/bin/$cc" $flags $std \
    -mexec-model=reactor \
    -Wl,--export=main,--export-if-defined=wasi_thread_start \
    -Wl,--import-memory,--shared-memory,--max-memory="$ZEUS_MAX_MEMORY" \
    -Wl,-z,stack-size=1048576 \
    "$objects"/*.o -lm "$@"
