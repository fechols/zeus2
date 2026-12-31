#!/usr/bin/env bash
set -euo pipefail
sdk="@SDK@"
pin=$(cat "$sdk/std/toolchain")
export ZEUS_TARGET=wasm64
export ZEUS_SYSROOT=${ZEUS_SYSROOT:-$HOME/opt/zeus2-wasm/sysroot64}
export WASI_SDK=${WASI_SDK:-$HOME/opt/wasi-sdk-35.0-x86_64-linux}
export __CARGO_TESTS_ONLY_SRC_ROOT=${ZEUS_RUST64:-$HOME/opt/zeus2-wasm/rust-$pin}
export CARGO_TARGET_WASM64_WASIP1_THREADS_LINKER="$sdk/std/clang"
args=(--target=wasm64-wasip1-threads "--sysroot=$ZEUS_SYSROOT" "-resource-dir=$ZEUS_SYSROOT/clang-resource-dir"
      -pthread -mexec-model=reactor -Wl,--import-memory,--shared-memory,--max-memory=17179869184,--export=main,--export-if-defined=wasi_thread_start)
for f in frame start pump pending active; do args+=("-Wl,--export=__web_$f"); done
flags=()
for arg in "${args[@]}"; do flags+=(-C "link-arg=$arg"); done
cargo "+$pin" -Zbuild-std=std,panic_abort -Zjson-target-spec rustc --lib --release --target-dir target \
    --target "$sdk/std/wasm64-wasip1-threads.json" -- "${flags[@]}"
cp target/wasm64-wasip1-threads/release/game.wasm game/main.wasm
