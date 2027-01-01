#!/usr/bin/env python3
"""Build the sandboxed V8 archive and matching Rust bindings for a full player.

The crates.io tarball omits ICU data, the Chromium Rust crates and metagen
tools. Restore them at the gitlinks of denoland/rusty_v8 v158.1.0 in a
private build directory. Never change the user's Cargo registry or checkout.

With --ensure, reuse a verified local or shared archive or fetch the matching -Os
release from fechols/zeus2. PUBLISHED holds the SHA-256 of each uncompressed
file. --package DIR prepares the compressed files from an installed build.
"""
import argparse
import base64
import hashlib
import inspect
import json
import lzma
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import urllib.request

from build_support import (CPU, LINUX, MACOS, PI, ROOT, V8_OUT, V8_RELEASE, V8_VERSION, WINDOWS,
                           atomic_json, cache_root, check_native, check_rust, digest, install_files,
                           v8_environment)

VERSION = V8_VERSION
V8 = "297f7771e10071f09a77a53b3d1955957e4ceca5"
RUST = "12f0fa4c0128c109163f306262e5ec3c364c4bd8"
ICU = "2a51536dfb3b448bdf3dae70c782ea2879c90904"
REPOSITORY = "fechols/zeus2"
RELEASE = V8_RELEASE
GN_ARGS = "symbol_level=0 optimize_for_size=true treat_warnings_as_errors=false"
# Only accept downloads whose hashes and build recipe are pinned here.
PUBLISHED_RECIPE = "0c30a35295fd27345c88bf774390cbab252ba9d539eb5ea73eda93916275bc57"
PUBLISHED = {
    WINDOWS: {
        "rusty_v8_ptrcomp_sandbox_release_x86_64-pc-windows-msvc.lib": "9fd74ed7ca87bab8108fb49b0c4c94bb0634fbdb5519c3e3f590a6384da6216d",
        "src_binding_ptrcomp_sandbox_release_x86_64-pc-windows-msvc.rs": "b7bcc5da3185108bf150d141b3bab39e6992626a6fc0e4223b2943244bfde343",
    },
    LINUX: {
        "librusty_v8_ptrcomp_sandbox_release_x86_64-unknown-linux-gnu.a": "60b66406f3d016892b1db3e451714ecba919ef374995ddda3c56d59f8279998b",
        "src_binding_ptrcomp_sandbox_release_x86_64-unknown-linux-gnu.rs": "8be463a3276fef829c03ad64522ceb5c3aa11400ca37cca40b4be3fd9de9208a",
    },
    PI: {
        "librusty_v8_ptrcomp_sandbox_release_aarch64-unknown-linux-gnu.a": "606fc48d6bae0037e4601e7812b9c26dcff6075bb5e3433aace71b2449862fa2",
        "src_binding_ptrcomp_sandbox_release_aarch64-unknown-linux-gnu.rs": "8be463a3276fef829c03ad64522ceb5c3aa11400ca37cca40b4be3fd9de9208a",
    },
    MACOS: {
        "librusty_v8_ptrcomp_sandbox_release_aarch64-apple-darwin.a": "dfbde042b3ccc008122c7150ac19b1500460c7626b80e41f86f7e8ed654951c9",
        "src_binding_ptrcomp_sandbox_release_aarch64-apple-darwin.rs": "0ab1c5e8ff52a493a122fe616fc0036a1790c9122652605376c7fed665c0ab22",
    },
}


def fetch(path, url, sha, decode=False):
    if not path.exists():
        with urllib.request.urlopen(url, timeout=180) as response:
            data = response.read()
        if decode:
            data = base64.b64decode(data)
        if hashlib.sha256(data).hexdigest() != sha:
            raise ValueError("Unexpected digest for " + url)
        path.write_bytes(data)
    if hashlib.sha256(path.read_bytes()).hexdigest() != sha:
        raise ValueError("Bad cached source " + str(path))
    return path


def optimize(source):
    """Apply the same settings to the default and per-component release configs."""
    config = source / "build/config/compiler/BUILD.gn"
    flags = config.read_text(encoding="utf-8")
    if "# Zeus optimization" in flags:
        raise RuntimeError(f"Old -O2 source tree at {source}. Use a new --work directory.")
    # GN also builds generators for the host during an arm64 cross-build.
    # Choose the CPU for each toolchain, independently of target_cpu.
    body = '''  if (is_win) {
    cflags = [ "/O1", "/clang:-Os", "/clang:-march=x86-64-v3" ]
  } else if (current_cpu == "x64") {
    cflags = [ "-Os", "-march=x86-64-v3" ]
  } else if (is_mac) {
    cflags = [ "-Os", "-mcpu=apple-m1" ]
  } else {
    cflags = [ "-Os", "-mcpu=cortex-a76" ]
  }
  cflags += common_optimize_on_cflags
  ldflags = common_optimize_on_ldflags
  rustflags = [ "-Copt-level=s" ]
  if (current_cpu == "x64") {
    rustflags += [ "-Ctarget-cpu=x86-64-v3" ]
  } else if (is_mac) {
    rustflags += [ "-Ctarget-cpu=apple-m1" ]
  } else {
    rustflags += [ "-Ctarget-cpu=cortex-a76" ]
  }
}'''
    for name in ("optimize", "optimize_max", "optimize_speed"):
        header = f'config("{name}") {{\n'
        flags, count = re.subn(re.escape(header) + r".*?^}", header + body, flags, flags=re.S | re.M)
        if count != 1:
            raise RuntimeError(f"Review Chromium's {name} config in {config}")
    if flags != config.read_text(encoding="utf-8"):
        config.write_text(flags, encoding="utf-8", newline="\n")


def prepare_macos(source):
    # Apple's linker can omit the static archive member with the malloc
    # shim's constructor. Initialize PartitionAlloc's address space on the
    # main thread, before V8 checks its zero segment. Init is idempotent.
    platform = source / "v8/src/libplatform/default-platform.cc"
    text = platform.read_text(encoding="utf-8")
    header = '#include "third_party/partition_alloc/src/partition_alloc/partition_address_space.h"'
    init = """
__attribute__((constructor)) static void InitializeZeusPartitionAddressSpace() {
  partition_alloc::internal::PartitionAddressSpace::Init();
}
"""
    if text.count(header) != 1:
        raise RuntimeError("Review the V8 platform's PartitionAlloc initialization")
    if init not in text:
        platform.write_text(text.replace(header, header + init), encoding="utf-8", newline="\n")


def prepare(work):
    source = work / "v8"
    if not (source / ".zeus-ready").exists():
        package = fetch(work / "v8.crate", f"https://static.crates.io/crates/v8/v8-{VERSION}.crate",
                        "9d75077d9df3edb43e4826380649c15c228af8f3d4b4fa1f9565341e8bff6d0f")
        with tarfile.open(package) as archive:
            archive.extractall(work, filter="data")
        shutil.copytree(work / f"v8-{VERSION}", source, dirs_exist_ok=True)
        data = source / "third_party/icu/common/icudtl.dat"
        data.parent.mkdir(parents=True, exist_ok=True)
        fetch(data, f"https://chromium.googlesource.com/chromium/deps/icu/+/{ICU}/common/icudtl.dat?format=TEXT",
              "e1ed8f674bb8449731b79cae956042da59f9ecbd37c8d3f86586a22b4836e5b2", True)
        tools = fetch(work / "v8.tgz", f"https://codeload.github.com/denoland/v8/tar.gz/{V8}",
                      "816919a2b19628e952f1897fb3f341a788254bb53a2df3c579453f178f936c6e")
        with tarfile.open(tools) as archive:
            subset = [m for m in archive if m.name.startswith(f"v8-{V8}/tools/") and m.isfile()]
            archive.extractall(work, subset, filter="data")
        shutil.copytree(work / f"v8-{V8}/tools", source / "v8/tools", dirs_exist_ok=True)
        rust = work / "chromium-rust"
        subprocess.run(["git", "init", "-q", str(rust)], check=True)
        subprocess.run(["git", "fetch", "--depth=1",
                        "https://chromium.googlesource.com/chromium/src/third_party/rust", RUST],
                       cwd=rust, check=True)
        subprocess.run(["git", "-c", "core.longpaths=true", "checkout", "--detach", RUST], cwd=rust, check=True)
        shutil.copytree(rust, source / "third_party/rust", ignore=shutil.ignore_patterns(".git"), dirs_exist_ok=True)
        (source / ".zeus-ready").touch()
    optimize(source)
    (work / "Cargo.toml").write_text("""[package]
name = "zeus-v8-probe"
version = "0.1.0"
edition = "2024"
[dependencies]
v8 = {path = "v8", features=["v8_enable_sandbox"]}
[profile.release]
opt-level = "s"
[profile.release.build-override]
opt-level = "s"
""", encoding="utf-8")
    (work / "src").mkdir(exist_ok=True)
    (work / "src/main.rs").write_text("""fn main() {
    v8::V8::set_flags_from_string("--sandbox-prohibit-insecure-mode");
    v8::V8::initialize_platform(v8::new_default_platform(0, false).make_shared());
    v8::V8::initialize();
    let _isolate = v8::Isolate::new(Default::default());
    println!("V8 {} initialized", v8::V8::get_version());
}
""", encoding="utf-8")


def assets(target):
    prefix, ext = ("", "lib") if target == WINDOWS else ("lib", "a")
    suffix = f"_ptrcomp_sandbox_release_{target}"
    return [(f"obj/{prefix}rusty_v8.{ext}", f"{prefix}rusty_v8{suffix}.{ext}"),
            ("src_binding.rs", f"src_binding{suffix}.rs")]


def recipe():
    # The pinned v8.crate fixes Chromium's compiler, Rust and GN toolchains.
    # Include the source preparation, its pins and the release configuration.
    inputs = [VERSION, V8, RUST, ICU, GN_ARGS, V8_RELEASE, CPU,
              inspect.getsource(prepare), inspect.getsource(optimize), inspect.getsource(prepare_macos)]
    return hashlib.sha256(json.dumps(inputs, sort_keys=True).encode()).hexdigest()


def manifest(target, files):
    return {"version": VERSION, "recipe": recipe(), "target": target,
            "cpu": CPU[target], "optimization": "s", "files": files}


def cached(target, out):
    try:
        data = json.loads((out / f"{target}.json").read_bytes())
        files = {name: digest(out / name) for _, name in assets(target)}
        return data == manifest(target, files)
    except (OSError, ValueError):
        return False


def shared(target):
    return cache_root() / RELEASE / target / recipe()


def copy_verified(target, source, dest):
    data = json.loads((source / f"{target}.json").read_bytes())
    files = data["files"]
    if data != manifest(target, files) or sorted(files) != sorted(n for _, n in assets(target)):
        raise ValueError(f"Wrong V8 archive or bindings in {source}")
    install_files(source, dest, files)
    atomic_json(dest / f"{target}.json", data)


def ensure(target, out):
    cache = shared(target)
    if cached(target, out):
        if not cached(target, cache):
            copy_verified(target, out, cache)
        print(f"Using sandboxed V8 {VERSION} for {target} (-Os, {CPU[target]})")
    elif cached(target, cache):
        copy_verified(target, cache, out)
        print(f"Restored sandboxed V8 from {cache}")
    elif download(target, out) and cached(target, out):
        copy_verified(target, out, cache)
        print(f"Installed sandboxed V8 {VERSION} for {target} (-Os)")
    else:
        return False
    return True


def packed(path, name):
    """The release's file NAME.xz, to PATH: by its address, and failing that
    (a private repository) by gh, which has the user's own access."""
    base = os.environ.get("ZEUS_V8_URL", f"https://github.com/{REPOSITORY}/releases/download/{RELEASE}")
    try:
        with urllib.request.urlopen(f"{base.rstrip('/')}/{name}.xz", timeout=180) as response, path.open("wb") as file:
            shutil.copyfileobj(response, file)
        return True
    except (OSError, ValueError):
        pass
    if "ZEUS_V8_URL" in os.environ or not shutil.which("gh"):
        return False
    path.unlink(missing_ok=True)
    return subprocess.run(["gh", "release", "download", RELEASE, "-R", REPOSITORY, "-p", name + ".xz", "-O", str(path)],
                          stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode == 0


def download(target, out):
    """Install TARGET's published files in OUT. Nothing is installed unless
    every file is the one whose digest PUBLISHED holds."""
    if recipe() != PUBLISHED_RECIPE:
        return False
    files = PUBLISHED.get(target)
    if not files or sorted(files) != sorted(name for _, name in assets(target)):
        return False
    out.mkdir(parents=True, exist_ok=True)
    made = []
    try:
        with tempfile.TemporaryDirectory(dir=out) as tmp:
            for name, sha in files.items():
                part = Path(tmp) / (name + ".xz")
                if not packed(part, name):
                    return False
                whole, h = Path(tmp) / name, hashlib.sha256()
                with lzma.open(part) as source, whole.open("wb") as file:
                    for block in iter(lambda: source.read(1024 * 1024), b""):
                        h.update(block)
                        file.write(block)
                if h.hexdigest() != sha:
                    print(f"{name}: the published file is not the one this checkout expects; not used", file=sys.stderr)
                    return False
                made.append(whole)
            for whole in made:
                whole.replace(out / whole.name)
    except (OSError, lzma.LZMAError, EOFError):
        return False
    atomic_json(out / f"{target}.json", manifest(target, files))
    return True


def package(out, to):
    """Prepare only fully verified archive and bindings pairs for release."""
    if PUBLISHED_RECIPE != recipe():
        raise RuntimeError(f"Update V8 pins for recipe {recipe()} before packaging")
    to.mkdir(parents=True, exist_ok=True)
    checksums = []
    for target, files in PUBLISHED.items():
        if not cached(target, out) or any(digest(out / name) != sha for name, sha in files.items()):
            print(f"{target}: not installed in {out} as PUBLISHED has it; left out")
            continue
        for name in files:
            packed = to / (name + ".xz")
            with (out / name).open("rb") as source, lzma.open(packed, "wb", preset=6) as file:
                shutil.copyfileobj(source, file, 1024 * 1024)
            checksums.append(f"{digest(packed)}  {packed.name}\n")
            print(f"{packed}  {packed.stat().st_size:,} bytes")
    if not checksums:
        raise RuntimeError("No matching V8 archives to package")
    assets_dir = ROOT / "assets"
    with (to / "V8-NOTICES.txt").open("wb") as notices:
        for path in [assets_dir / "rusty_v8.txt", *sorted(assets_dir.glob("v8-LICENSE*.txt"))]:
            notices.write(f"{path.name}\n\n".encode() + path.read_bytes() + b"\n\n")
    (to / "SHA256SUMS").write_text("".join(checksums), encoding="ascii", newline="\n")
    print(f"Prepared {RELEASE} for {REPOSITORY} in {to}")


def verify_config(gn, target):
    args = (gn / "args.gn").read_text()
    if "v8_enable_sandbox = true" not in args or "v8_enable_pointer_compression = true" not in args:
        raise RuntimeError("V8 must have the sandbox and pointer compression enabled")
    if target in (PI, MACOS) and 'target_cpu = "arm64"' not in args:
        raise RuntimeError(f"Wrong V8 target for {target}")

    if target in (WINDOWS, LINUX) and 'target_cpu = "x64"' not in args:
        raise RuntimeError(f"Wrong V8 target for {target}")
    if "optimize_for_size = true" not in args:
        raise RuntimeError("Expected the V8 size configuration")
    # Include the Pi cross-build's host tools and inlined Rust rules.
    checked, rust = set(), 0
    for root in [gn / "obj", *gn.glob("*/obj")]:
        toolchain = LINUX if target == PI and root.parent != gn else target
        for path in [root.parent / "toolchain.ninja", *root.rglob("*.ninja")]:
            rules = path.read_text(encoding="utf-8")
            for line in re.findall(r"^ *rustflags = .*$", rules, re.M):
                check_rust(line, toolchain, path)
                rust += 1
            if not re.search(r": (?:\w+_)?(?:cc|cxx|objc|objcxx) ", rules):
                continue
            flags = " ".join(line for line in rules.splitlines() if line.startswith("cflags"))
            check_native(flags, toolchain, path)
            checked.add(path)
    if not {gn / "obj/v8/v8_base_without_compiler.ninja", gn / "obj/rusty_v8.ninja"} <= checked:
        raise RuntimeError("Missing V8 engine or bindings compile rules")
    if not rust:
        raise RuntimeError("Missing V8 Rust compile rules")
    print(f"Verified {len(checked)} native and {rust} Rust V8 rules for {target} (-Os, {CPU[target]})")


def install(gn, target, out):
    verify_config(gn, target)
    out.mkdir(parents=True, exist_ok=True)
    files = {}
    with tempfile.TemporaryDirectory(dir=out) as tmp:
        for rel, name in assets(target):
            src, dst = gn / rel, Path(tmp) / name
            if rel.startswith("obj/"):
                with src.open("rb") as archive:
                    if archive.read(8) != b"!<arch>\n":
                        raise RuntimeError("Expected a standalone static archive, not a thin archive")
            shutil.copyfile(src, dst)
            files[name] = digest(dst)
            print(f"{out / name}  {files[name]}")
        for name in files:
            (Path(tmp) / name).replace(out / name)
    atomic_json(out / f"{target}.json", manifest(target, files))
    copy_verified(target, out, shared(target))


def main():
    host = subprocess.check_output(["rustc", "-vV"], text=True).split("host: ")[1].splitlines()[0]
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", default=host, choices=[WINDOWS, LINUX, PI, MACOS])
    parser.add_argument("--ensure", action="store_true", help="reuse verified cached files when available, else the published ones")
    parser.add_argument("--package", type=Path, metavar="DIR", help="make the release's files in DIR from what is installed, and build nothing")
    parser.add_argument("--cargo-env", type=Path, metavar="FILE", help="append V8 paths and hash for later Cargo steps")
    parser.add_argument("--cache-key", action="store_true", help="print the source and configuration hash")
    parser.add_argument("--jobs", type=int, default=min(os.cpu_count() or 1, 10))
    parser.add_argument("--work", type=Path, help="private directory for building from source")
    parser.add_argument("--out", type=Path, default=V8_OUT)
    args = parser.parse_args()
    if args.cache_key:
        print(recipe())
        return
    if args.package:
        package(args.out, args.package)
        return
    if not args.ensure or not ensure(args.target, args.out):
        if args.ensure:
            print(f"No matching V8 for {args.target}. Building from source (can take over an hour).", flush=True)
        if args.target != host and not (host == LINUX and args.target == PI):
            parser.error("Build on the target OS or cross-compile from x64 Linux to the Pi")
        build_source(args, host)
    if args.cargo_env:
        with args.cargo_env.open("a", encoding="utf-8", newline="\n") as file:
            for key, value in v8_environment(args.target, args.out).items():
                print(f"{key}={value}", file=file)


def build_source(args, host):
    work = (args.work or Path.home() / f"zeus-v8-{recipe()[:12]}-{args.target.split('-')[0]}").resolve()
    work.mkdir(parents=True, exist_ok=True)
    prepare(work)
    env = os.environ.copy()
    for name in ("RUSTY_V8_ARCHIVE", "RUSTY_V8_ARCHIVE_SHA256", "RUSTY_V8_SRC_BINDING_PATH", "CARGO_TARGET_DIR",
                 "CARGO_ENCODED_RUSTFLAGS", "EXTRA_GN_ARGS", "CLANG_BASE_PATH", "V8_FORCE_DEBUG",
                 "DISABLE_CLANG", "CARGO_PROFILE_RELEASE_OPT_LEVEL", "CARGO_PROFILE_RELEASE_BUILD_OVERRIDE_OPT_LEVEL"):
        env.pop(name, None)
    libclang = work / "v8/third_party/llvm-libclang" / ("bin" if host == WINDOWS else "lib")
    env.update(V8_FROM_SOURCE="1", GN_ARGS=GN_ARGS,
               LIBCLANG_PATH=str(libclang), PYTHON=sys.executable, CARGO_BUILD_JOBS=str(args.jobs))
    if host == MACOS:
        prepare_macos(work / "v8")
        # The standalone probe also links PartitionAlloc's checks for
        # Apple JIT entitlements. Zeus links the same system frameworks.
        # Match Chromium's minimum for its internal host tools. The Zeus
        # application sets its own deployment target when it links the archive.
        env["MACOSX_DEPLOYMENT_TARGET"] = "13.0"
        env["RUSTFLAGS"] = "-Ctarget-cpu=apple-m1 -lframework=CoreFoundation -lframework=Security"
        env["LIBCLANG_PATH"] = str(Path(subprocess.check_output(
            ["xcrun", "--find", "clang"], text=True).strip()).parent.parent / "lib")
    if host == WINDOWS:
        # rusty_v8 downloads the matching libclang into clang/bin here.
        env.pop("LIBCLANG_PATH")
        env["DEPOT_TOOLS_WIN_TOOLCHAIN"] = "0"
        env["RUSTFLAGS"] = "-Ctarget-cpu=x86-64-v3 -Ctarget-feature=+crt-static"
    elif not shutil.which("python"):
        path = work / "pybin"
        path.mkdir(exist_ok=True)
        if not (path / "python").exists():
            (path / "python").symlink_to(sys.executable)
        env["PATH"] = str(path) + os.pathsep + env["PATH"]
    target_dir = work / "target"
    if host == LINUX:
        clang = target_dir / "release/build/clang/bin/clang"
        if args.target == PI:
            env["RUSTY_V8_GLIBC_PREFIX"] = "/usr/aarch64-linux-gnu"
            if clang.is_file():
                env["CLANG_BASE_PATH"] = str(clang.parent.parent)
            else:
                clang = target_dir / PI / "release/build/clang/bin/clang"
        # The pinned libclang and compiler packages are installed separately.
        env["RUSTY_V8_BINDGEN_RESOURCE_DIR"] = str(clang.parent.parent / "lib/clang/24")
        env["RUSTFLAGS"] = "-Ctarget-cpu=x86-64-v3" if args.target == LINUX else "-Ctarget-cpu=cortex-a76"
    if args.target == host:
        cmd = ["cargo", "run", "--release"]
    else:
        env["CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER"] = "aarch64-linux-gnu-gcc"
        cmd = ["cargo", "build", "--release", "--target", PI]
        target_dir /= PI
    subprocess.run(cmd, cwd=work, env=env, check=True)
    install(target_dir / "release/build/gn_out", args.target, args.out)


if __name__ == "__main__":
    main()
