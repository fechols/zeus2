#!/usr/bin/env bash
# Build only the threaded memory64 sysroot and the libc++ exception ABI used
# by sdk/build.sh. All waits and notifications are native Wasm instructions.
set -euo pipefail

HERE=$(cd "$(dirname "$0")/.." && pwd)
PATCH64=$HERE/sdk/libc/wasi-libc-zeus-wasm64.patch

PREFIX=${1:-$HOME/opt/zeus2-wasm}
WASI_SDK=${WASI_SDK:-$HOME/opt/wasi-sdk-35.0-x86_64-linux}
WASI_SDK_URL=https://github.com/WebAssembly/wasi-sdk/releases/download/wasi-sdk-35/wasi-sdk-35.0-x86_64-linux.tar.gz
# wasi-sdk's tag, for its patches to LLVM's runtimes, and the commits of its
# submodules src/wasi-libc and src/llvm-project at that tag (the release's
# VERSION file names both).
WASI_SDK_TAG=wasi-sdk-35
LIBC_URL=https://github.com/WebAssembly/wasi-libc
LIBC_COMMIT=1b72a152edb329d7b8400d03d5db85ede3dd13ac
LLVM_COMMIT=5b10d2d74929eae78912771222c9855af97496f4
LLVM_URL=https://github.com/llvm/llvm-project/archive/$LLVM_COMMIT.tar.gz
# What wasi-sdk's cmake applies to the runtimes (its `patches` list).
LLVM_PATCHES="llvm-pr-168449.patch llvm-pr-186054.patch llvm-undo-part-of-194317.patch
              llvm-sysroot-pr-209282-and-pr-222747.patch llvm-sysroot-webp2.patch"
CMAKE_VERSION=3.31.9
TARGET=wasm64-wasip1-threads
RT_TARGET=wasm64-unknown-wasip1-threads   # as clang spells it in its resource directory
CPU="-mcpu=lime1 -msimd128"
WORK=${WORK:-$HOME/target/zeus2-libc}
STAGES=${STAGES:-rt libc cxx sysroot}
JOBS=${JOBS:-$(nproc)}

mkdir -p "$WORK/dl" "$PREFIX"
stage() { case " $STAGES " in *" $1 "*) return 0 ;; *) return 1 ;; esac; }
fetch() {  # URL, file
    [ -f "$2" ] || { curl -fsSL --retry 3 -o "$2.part" "$1" && mv "$2.part" "$2"; }
}

# wasi-sdk itself, as released.
if [ ! -x "$WASI_SDK/bin/clang" ]; then
    mkdir -p "$(dirname "$WASI_SDK")"
    fetch "$WASI_SDK_URL" "$WORK/${WASI_SDK_URL##*/}"
    tar xf "$WORK/${WASI_SDK_URL##*/}" -C "$(dirname "$WASI_SDK")"
fi
grep -q "^wasi-libc: ${LIBC_COMMIT:0:12}" "$WASI_SDK/VERSION" || {
    echo "$WASI_SDK was not built from wasi-libc $LIBC_COMMIT" >&2
    exit 1
}
grep -q "^llvm: ${LLVM_COMMIT:0:12}" "$WASI_SDK/VERSION" || {
    echo "$WASI_SDK was not built from LLVM $LLVM_COMMIT" >&2
    exit 1
}
CLANG_VERSION=$("$WASI_SDK/bin/clang" -dumpversion)
CLANG_MAJOR=${CLANG_VERSION%%.*}
SDK_VERSION=$(head -1 "$WASI_SDK/VERSION")

# wasi-libc's build needs CMake 3.26.
CMAKE=cmake
if ! cmake --version 2>/dev/null | python3 -c '
import re, sys
v = re.search(r"(\d+)\.(\d+)", sys.stdin.read())
sys.exit(0 if v and (int(v[1]), int(v[2])) >= (3, 26) else 1)'; then
    d=cmake-$CMAKE_VERSION-linux-x86_64
    if [ ! -x "$WORK/$d/bin/cmake" ]; then
        fetch "https://github.com/Kitware/CMake/releases/download/v$CMAKE_VERSION/$d.tar.gz" "$WORK/$d.tar.gz"
        tar xf "$WORK/$d.tar.gz" -C "$WORK"
    fi
    CMAKE=$WORK/$d/bin/cmake
fi

# The sysroot is built in place, as SYSROOT.new, and renamed at the end. The
# resource directory in it is clang's own headers and the builtins made here.
SYSROOT=$PREFIX/sysroot64
NEW=$SYSROOT.new
RES=$NEW/clang-resource-dir
LLVM=$WORK/llvm-src
LIBC=$WORK/wasi-libc64

# What wasi-sdk's cmake gives every project it builds (`default_cmake_args`).
# Platform/WASI.cmake is the release's own, in share/cmake.
cmake_args=(
    -G "Unix Makefiles"
    -DCMAKE_BUILD_TYPE=RelWithDebInfo
    -DCMAKE_C_FLAGS_RELWITHDEBINFO="-O2 -fvectorize -fslp-vectorize -DNDEBUG"
    -DCMAKE_CXX_FLAGS_RELWITHDEBINFO="-O2 -fvectorize -fslp-vectorize -DNDEBUG"
    -DCMAKE_SYSTEM_NAME=WASI
    -DCMAKE_SYSTEM_VERSION=1
    -DCMAKE_SYSTEM_PROCESSOR=wasm64
    -DCMAKE_AR="$WASI_SDK/bin/llvm-ar"
    -DCMAKE_NM="$WASI_SDK/bin/llvm-nm"
    -DCMAKE_RANLIB="$WASI_SDK/bin/llvm-ranlib"
    -DCMAKE_C_COMPILER="$WASI_SDK/bin/clang"
    -DCMAKE_CXX_COMPILER="$WASI_SDK/bin/clang++"
    -DCMAKE_C_COMPILER_WORKS=ON
    -DCMAKE_CXX_COMPILER_WORKS=ON
    -DCMAKE_MODULE_PATH="$WASI_SDK/share/cmake"
    -DCMAKE_C_LINKER_DEPFILE_SUPPORTED=OFF
    -DCMAKE_CXX_LINKER_DEPFILE_SUPPORTED=OFF
)
configure_build_install() {  # source, build directory, more arguments
    local s=$1 b=$2
    shift 2
    rm -rf "$b"
    "$CMAKE" -S "$s" -B "$b" "${cmake_args[@]}" "$@" > "$b.log" 2>&1 &&
        "$CMAKE" --build "$b" -j"$JOBS" >> "$b.log" 2>&1 &&
        "$CMAKE" --install "$b" >> "$b.log" 2>&1 || {
        tail -40 "$b.log" >&2
        echo "the build in $b failed: all of it is in $b.log" >&2
        exit 1
    }
}

# LLVM's runtimes: the commit's archive, only the directories the runtimes'
# build reads, and wasi-sdk's patches.
if stage rt || stage cxx; then
    if [ "$(cat "$LLVM/.zeus-commit" 2>/dev/null)" != "$LLVM_COMMIT" ]; then
        fetch "$LLVM_URL" "$WORK/dl/llvm-${LLVM_COMMIT:0:12}.tar.gz"
        for p in $LLVM_PATCHES; do
            fetch "https://raw.githubusercontent.com/WebAssembly/wasi-sdk/$WASI_SDK_TAG/src/$p" \
                "$WORK/dl/$WASI_SDK_TAG-$p"
        done
        rm -rf "$LLVM"
        mkdir -p "$LLVM"
        top=llvm-project-$LLVM_COMMIT
        tar xzf "$WORK/dl/llvm-${LLVM_COMMIT:0:12}.tar.gz" -C "$LLVM" --strip-components=1 \
            $top/cmake $top/compiler-rt $top/libc $top/libcxx $top/libcxxabi $top/libunwind \
            $top/llvm/cmake $top/llvm/utils/llvm-lit $top/runtimes $top/third-party
        for p in $LLVM_PATCHES; do
            (cd "$LLVM" && git apply "$WORK/dl/$WASI_SDK_TAG-$p")
        done
        echo "$LLVM_COMMIT" > "$LLVM/.zeus-commit"
    fi
fi

# compiler-rt's builtins, into the resource directory (wasi-sdk's
# `define_compiler_rt`). They need no C library.
if stage rt; then
    rm -rf "$NEW"
    mkdir -p "$RES"
    cp -a "$WASI_SDK/lib/clang/$CLANG_MAJOR/include" "$RES/include"
    configure_build_install "$LLVM/compiler-rt" "$WORK/b64-rt" \
        -DLLVM_ENABLE_PER_TARGET_RUNTIME_DIR=ON \
        -DCOMPILER_RT_BAREMETAL_BUILD=ON \
        -DCOMPILER_RT_BUILD_XRAY=OFF \
        -DCOMPILER_RT_INCLUDE_TESTS=OFF \
        -DCOMPILER_RT_HAS_FPIC_FLAG=OFF \
        -DCOMPILER_RT_DEFAULT_TARGET_ONLY=ON \
        -DCOMPILER_RT_BUILD_SANITIZERS=OFF \
        -DCOMPILER_RT_BUILD_LIBFUZZER=OFF \
        -DCOMPILER_RT_BUILD_PROFILE=OFF \
        -DCOMPILER_RT_BUILD_CTX_PROFILE=OFF \
        -DCOMPILER_RT_BUILD_MEMPROF=OFF \
        -DCOMPILER_RT_BUILD_ORC=OFF \
        -DCOMPILER_RT_BUILD_GWP_ASAN=OFF \
        -DCMAKE_C_COMPILER_TARGET=$TARGET \
        -DCMAKE_C_FLAGS="$CPU -fdebug-prefix-map=$LLVM=zeus://llvm" \
        -DCMAKE_CXX_FLAGS="$CPU -fdebug-prefix-map=$LLVM=zeus://llvm" \
        -DCMAKE_ASM_FLAGS="$CPU -fdebug-prefix-map=$LLVM=zeus://llvm" \
        -DCMAKE_INSTALL_PREFIX="$RES" \
        -DCMAKE_SYSROOT="$NEW"
fi
BUILTINS=$RES/lib/$RT_TARGET/libclang_rt.builtins.a

# The C library (wasi-sdk's `define_wasi_libc_sub`): the pinned commit and the
# memory64 patch in a private checkout.
if stage libc; then
    [ -f "$BUILTINS" ] || { echo "no $BUILTINS: run the stage rt" >&2; exit 1; }
    if [ ! -d "$LIBC/.git" ]; then
        if [ -d "$WORK/wasi-libc/.git" ]; then git -c advice.detachedHead=false clone -q --local "$WORK/wasi-libc" "$LIBC"
        else git clone -q "$LIBC_URL" "$LIBC"; fi
    fi
    git -C "$LIBC" cat-file -e "$LIBC_COMMIT^{commit}" 2>/dev/null || git -C "$LIBC" fetch -q "$LIBC_URL"
    git -C "$LIBC" reset -q --hard
    git -C "$LIBC" clean -q -fd
    git -C "$LIBC" checkout -q --detach "$LIBC_COMMIT"
    git -C "$LIBC" apply "$PATCH64"
    libc() {  # build directory, more arguments
        local b=$1
        shift
        configure_build_install "$LIBC" "$b" \
            -DTARGET_TRIPLE=$TARGET \
            -DCMAKE_C_FLAGS="$CPU -fdebug-prefix-map=$LIBC=zeus://wasi-libc" \
            -DCMAKE_ASM_FLAGS="$CPU -fdebug-prefix-map=$LIBC=zeus://wasi-libc" \
            -DBUILTINS_LIB="$BUILTINS" \
            -DUSE_WASM_COMPONENT_LD=OFF \
            -DWASI_SDK_VERSION="$SDK_VERSION" \
            -DCMAKE_INSTALL_PREFIX="$NEW" \
            "$@"
    }
    rm -rf "$NEW/include" "$NEW/lib" "$NEW/share"
    libc "$WORK/b64-libc"
fi

# libc++, libc++abi and libunwind.
if stage cxx; then
    [ -f "$NEW/lib/$TARGET/libc.a" ] || { echo "no C library in $NEW: run the stage libc" >&2; exit 1; }
    rm -rf "$NEW/include/$TARGET/eh" "$NEW/include/$TARGET/noeh" "$NEW/include/c++" \
        "$NEW/lib/$TARGET/eh" "$NEW/lib/$TARGET/noeh" "$NEW/share"
    cxx() {  # build directory, eh or noeh, ON or OFF for exceptions, runtimes, flags, suffix of the library directory
        local b=$1 exn=$2 on=$3 runtimes=$4 more=$5 libsuffix=$6
        local flags="$CPU -pthread --target=$TARGET -fdebug-prefix-map=$LLVM=zeus://llvm --sysroot $NEW -resource-dir $RES $more"
        configure_build_install "$LLVM/runtimes" "$b" \
            -DCMAKE_SYSROOT="$NEW" \
            -DCMAKE_INSTALL_INCLUDEDIR="$NEW/include/$TARGET/$exn" \
            -DCMAKE_STAGING_PREFIX="$NEW" \
            -DCMAKE_POSITION_INDEPENDENT_CODE=OFF \
            -DLIBCXX_ENABLE_THREADS:BOOL=ON \
            -DLIBCXX_HAS_PTHREAD_API:BOOL=ON \
            -DLIBCXX_HAS_EXTERNAL_THREAD_API:BOOL=OFF \
            -DLIBCXX_HAS_WIN32_THREAD_API:BOOL=OFF \
            -DLLVM_COMPILER_CHECKED=ON \
            -DLIBCXX_ENABLE_SHARED:BOOL=OFF \
            -DLIBCXX_ENABLE_EXCEPTIONS:BOOL=$on \
            -DLIBCXX_ENABLE_FILESYSTEM:BOOL=ON \
            -DLIBCXX_ENABLE_ABI_LINKER_SCRIPT:BOOL=OFF \
            -DLIBCXX_CXX_ABI=libcxxabi \
            -DLIBCXX_HAS_MUSL_LIBC:BOOL=OFF \
            -DLIBCXX_ABI_VERSION=2 \
            -DLIBCXXABI_ENABLE_EXCEPTIONS:BOOL=$on \
            -DLIBCXXABI_ENABLE_SHARED:BOOL=OFF \
            -DLIBCXXABI_SILENT_TERMINATE:BOOL=ON \
            -DLIBCXXABI_ENABLE_THREADS:BOOL=ON \
            -DLIBCXXABI_HAS_PTHREAD_API:BOOL=ON \
            -DLIBCXXABI_HAS_EXTERNAL_THREAD_API:BOOL=OFF \
            -DLIBCXXABI_HAS_WIN32_THREAD_API:BOOL=OFF \
            -DLIBCXXABI_USE_LLVM_UNWINDER:BOOL=$on \
            -DLIBUNWIND_ENABLE_SHARED:BOOL=OFF \
            -DLIBUNWIND_ENABLE_THREADS:BOOL=ON \
            -DLIBUNWIND_USE_COMPILER_RT:BOOL=ON \
            -DLIBUNWIND_INCLUDE_TESTS:BOOL=OFF \
            -DUNIX:BOOL=ON \
            -DCMAKE_C_FLAGS="$flags" \
            -DCMAKE_ASM_FLAGS="$flags" \
            -DCMAKE_CXX_FLAGS="$flags" \
            -DLIBCXX_LIBDIR_SUFFIX="/$TARGET/$exn$libsuffix" \
            -DLIBCXXABI_LIBDIR_SUFFIX="/$TARGET/$exn$libsuffix" \
            -DLIBUNWIND_LIBDIR_SUFFIX="/$TARGET/$exn$libsuffix" \
            -DLIBCXX_INCLUDE_TESTS=OFF \
            -DLIBCXX_INCLUDE_BENCHMARKS=OFF \
            -DLLVM_ENABLE_RUNTIMES:STRING="$runtimes"
    }
    EH="-fwasm-exceptions -mllvm -wasm-use-legacy-eh=false"
    cxx "$WORK/b64-cxx-eh" eh ON "libunwind;libcxx;libcxxabi" "$EH" ""
fi
if stage sysroot; then
    # Clang looks for this directory before adding the target-specific headers.
    mkdir -p "$NEW/include/c++/v1"
    for f in libc.a eh/libc++.a eh/libc++abi.a eh/libunwind.a; do
        test -s "$NEW/lib/$TARGET/$f"
    done
    echo "$TARGET $SDK_VERSION $LIBC_COMMIT $LLVM_COMMIT" > "$NEW/ZEUS"
    if [ -e "$SYSROOT" ]; then
        mv "$SYSROOT" "$PREFIX/sysroot64.$(date +%s).bak"
    fi
    mv "$NEW" "$SYSROOT"
    echo "Installed $SYSROOT"
fi
