#!/usr/bin/env bash
set -euo pipefail
src=$(cd "$(dirname "$0")/../sdk/rust/std" && pwd)
pin=$(cat "$src/toolchain")
prefix=${ZEUS_RUST64:-$HOME/opt/zeus2-wasm/rust-$pin}
if [[ -f "$prefix/.ready" ]] && cmp -s "$src/zeus64-std.patch" "$prefix/.ready"; then exit 0; fi
rustup toolchain install "$pin" --profile minimal --component rust-src --no-self-update
mkdir -p "$(dirname "$prefix")"
temp=$(mktemp -d "$prefix.XXXXXXXX")
cp -r "$(rustc "+$pin" --print sysroot)/lib/rustlib/src/rust/library/." "$temp/"
patch -s -p1 -d "$temp" < "$src/zeus64-std.patch"
cp "$src/zeus64-std.patch" "$temp/.ready"
mv -T "$temp" "$prefix"
