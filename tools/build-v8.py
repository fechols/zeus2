#!/usr/bin/env python3
"""Build the sandboxed V8 archive and matching Rust bindings for a full player.

The crates.io tarball omits ICU data, the Chromium Rust crates and metagen
tools. Restore them at the gitlinks of denoland/rusty_v8 v158.1.0 in a
private build directory. Never change the user's Cargo registry or checkout.

With --ensure, reuse the local archive or fetch the matching v8-VERSION
release from fechols/zeus. PUBLISHED holds the SHA-256 of each uncompressed
file. --package DIR prepares the compressed files from an installed build.
"""
import argparse
import base64
import hashlib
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

ROOT = Path(__file__).resolve().parents[1]
VERSION = "158.1.0"
V8 = "297f7771e10071f09a77a53b3d1955957e4ceca5"
RUST = "12f0fa4c0128c109163f306262e5ec3c364c4bd8"
ICU = "2a51536dfb3b448bdf3dae70c782ea2879c90904"
WINDOWS = "x86_64-pc-windows-msvc"
PI = "aarch64-unknown-linux-gnu"
LINUX = "x86_64-unknown-linux-gnu"
MACOS = "aarch64-apple-darwin"
REPOSITORY = "fechols/zeus"
RELEASE = f"v8-{VERSION}"
# What the release holds, by the digest of each file as it is installed. A
# file that is not one of these is never installed from a download. Raise
# VERSION and these go: build, then --package and publish again.
PUBLISHED = {
    WINDOWS: {
        "rusty_v8_ptrcomp_sandbox_release_x86_64-pc-windows-msvc.lib": "e92e0cd8965970cbe25a0f8ca6c21356f2fb3b236e135ebca886c929b757a336",
        "src_binding_ptrcomp_sandbox_release_x86_64-pc-windows-msvc.rs": "b7bcc5da3185108bf150d141b3bab39e6992626a6fc0e4223b2943244bfde343",
    },
    LINUX: {
        "librusty_v8_ptrcomp_sandbox_release_x86_64-unknown-linux-gnu.a": "e2971cd0a9557665a83685e92c0b60c09e2c329e85e440ab00c2365a016902c4",
        "src_binding_ptrcomp_sandbox_release_x86_64-unknown-linux-gnu.rs": "637e38a7a4eb708770542123cc1168bc4ea627e99fcaa55a7dafcd15581e0fdc",
    },
    PI: {
        "librusty_v8_ptrcomp_sandbox_release_aarch64-unknown-linux-gnu.a": "554fa20d86018903606b31f65c6be6e9457c3f25df834984bd3a19a8bc5a1a92",
        "src_binding_ptrcomp_sandbox_release_aarch64-unknown-linux-gnu.rs": "637e38a7a4eb708770542123cc1168bc4ea627e99fcaa55a7dafcd15581e0fdc",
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
    config = source / "build/config/compiler/BUILD.gn"
    flags = config.read_text(encoding="utf-8")
    if "# Zeus optimization" in flags:
        return
    # optimize_speed is normally -O3 (also /clang:-O3 on clang-cl).
    flags = flags.replace('"-O3"', '"-O2"').replace('"/clang:-O3"', '"/clang:-O2"')
    flags = flags.replace("-Copt-level=3", "-Copt-level=2")
    flags = flags.replace('rustflags = [ "-Copt-level=2" ]', 'rustflags = [ "-Copt-level=2" ]\n  if (current_cpu == "x64") {\n    rustflags += [ "-Ctarget-cpu=x86-64-v3" ]\n  }')
    marker = 'config("optimize") {'

    assert flags.count(marker) == 1
    flags = flags.replace(marker, '''# Zeus optimization
if (is_win) {
  common_optimize_on_cflags += [ "/clang:-O2", "/clang:-fvectorize", "/clang:-fslp-vectorize", "/clang:-march=x86-64-v3", "/clang:-mtune=haswell" ]
} else {
  common_optimize_on_cflags += [ "-O2", "-fvectorize", "-fslp-vectorize" ]
  if (current_cpu == "x64") {
    common_optimize_on_cflags += [ "-march=x86-64-v3", "-mtune=haswell" ]
  }
}

''' + marker)
    config.write_text(flags, encoding="utf-8", newline="\n")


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
opt-level = 2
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


def digest(path):
    h = hashlib.sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            h.update(block)
    return h.hexdigest()


def cached(target, out):
    try:
        data = json.loads((out / f"{target}.json").read_text())
        return data["version"] == VERSION and all(
            data["files"][name] == digest(out / name) for _, name in assets(target))
    except (OSError, ValueError, TypeError, KeyError):
        return False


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
    (out / f"{target}.json").write_text(json.dumps({"version": VERSION, "files": files}, indent=2) + "\n")
    return True


def package(out, to):
    """The release's files, from what is installed in OUT: every target's
    that is there whole and is what PUBLISHED says."""
    to.mkdir(parents=True, exist_ok=True)
    for target, files in PUBLISHED.items():
        if not cached(target, out) or any(digest(out / name) != sha for name, sha in files.items()):
            print(f"{target}: not installed in {out} as PUBLISHED has it; left out")
            continue
        for name in files:
            with (out / name).open("rb") as source, lzma.open(to / (name + ".xz"), "wb", preset=6) as file:
                shutil.copyfileobj(source, file, 1024 * 1024)
            print(f"{to / (name + '.xz')}  {(to / (name + '.xz')).stat().st_size >> 20} MB")
    print(f"Publish with: gh release create {RELEASE} -R {REPOSITORY} {to}/*.xz (or gh release upload to one that exists)")


def verify_config(gn, target):
    args = (gn / "args.gn").read_text()
    if "v8_enable_sandbox = true" not in args or "v8_enable_pointer_compression = true" not in args:
        raise RuntimeError("V8 must have the sandbox and pointer compression enabled")
    if target in (PI, MACOS) and 'target_cpu = "arm64"' not in args:
        raise RuntimeError(f"Wrong V8 target for {target}")

    # Check the engine, compiler and C++ bindings. Checking only GN args
    # misses per-target optimization overrides such as optimize_speed.
    required = ["-O2", "-fvectorize", "-fslp-vectorize"]
    if target in (LINUX, WINDOWS):
        required += ["-march=x86-64-v3", "-mtune=haswell"]
    if target == WINDOWS:
        required.append("/MT")
    files = list((gn / "obj/v8").rglob("*.ninja")) + [gn / "obj/rusty_v8.ninja"]
    checked = set()
    for path in files:
        script = path.read_text()
        if not re.search(r": (?:cc|cxx|objcxx) ", script):
            continue
        flags = " ".join(line for line in script.splitlines()
                         if line.startswith(("cflags = ", "cflags_cc = ")))
        if any(flag not in flags for flag in required) or "-O3" in flags:
            raise RuntimeError(f"Unexpected V8 compiler flags in {path}")
        if target in (PI, MACOS) and "-march=x86" in flags:
            raise RuntimeError(f"x64 flag in ARM build in {path}")
        checked.add(path.name)
    if not {"v8_base_without_compiler.ninja", "rusty_v8.ninja"} <= checked:
        raise RuntimeError("Missing V8 engine or bindings compile rules")
    rust = (gn / "obj/third_party/rust/calendrical_calculations/v0_2/lib.ninja").read_text()
    if "-Copt-level=2" not in rust or "-Copt-level=3" in rust:
        raise RuntimeError("Unexpected V8 Rust optimization flags")
    if ("-Ctarget-cpu=x86-64-v3" in rust) != (target in (LINUX, WINDOWS)):
        raise RuntimeError(f"Wrong V8 Rust target for {target}")


def install(gn, target, out):
    verify_config(gn, target)
    out.mkdir(parents=True, exist_ok=True)
    files = {}
    for rel, name in assets(target):
        src, dst = gn / rel, out / name
        if rel.startswith("obj/"):
            with src.open("rb") as archive:
                if archive.read(8) != b"!<arch>\n":
                    raise RuntimeError("Expected a standalone static archive, not a thin archive")
        tmp = dst.with_suffix(dst.suffix + ".tmp")
        shutil.copyfile(src, tmp)
        tmp.replace(dst)
        files[name] = digest(dst)
        print(f"{dst}  {files[name]}")
    (out / f"{target}.json").write_text(json.dumps({"version": VERSION, "files": files}, indent=2) + "\n")


def main():
    host = subprocess.check_output(["rustc", "-vV"], text=True).split("host: ")[1].splitlines()[0]
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", default=host, choices=[WINDOWS, LINUX, PI, MACOS])
    parser.add_argument("--ensure", action="store_true", help="reuse verified cached files when available, else the published ones")
    parser.add_argument("--package", type=Path, metavar="DIR", help="make the release's files in DIR from what is installed, and build nothing")
    parser.add_argument("--jobs", type=int, default=min(os.cpu_count() or 1, 10))
    parser.add_argument("--work", type=Path, default=Path.home() / f"zeus-v8-{VERSION}")
    parser.add_argument("--out", type=Path, default=ROOT / "target/zeus-v8" / VERSION)
    args = parser.parse_args()
    if args.package:
        package(args.out, args.package)
        return
    if args.ensure and cached(args.target, args.out):
        print(f"Using sandboxed V8 {VERSION} for {args.target}")
        return
    if args.ensure and download(args.target, args.out) and cached(args.target, args.out):
        print(f"Installed the published sandboxed V8 {VERSION} for {args.target}")
        return
    if args.ensure:
        print(f"No published V8 {VERSION} for {args.target} could be had; building it here (over an hour the first time)")
    work = args.work.resolve()
    work.mkdir(parents=True, exist_ok=True)
    prepare(work)
    env = os.environ.copy()
    for name in ("RUSTY_V8_ARCHIVE", "RUSTY_V8_SRC_BINDING_PATH", "CARGO_TARGET_DIR"):
        env.pop(name, None)
    libclang = work / "v8/third_party/llvm-libclang" / ("bin" if host == WINDOWS else "lib")
    env.update(V8_FROM_SOURCE="1", GN_ARGS="symbol_level=0 treat_warnings_as_errors=false",
               LIBCLANG_PATH=str(libclang), PYTHON=sys.executable, CARGO_BUILD_JOBS=str(args.jobs))
    if host == MACOS:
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
        env["RUSTFLAGS"] = "-Ctarget-cpu=x86-64-v3" if args.target == LINUX else ""
    if args.target == host:
        cmd = ["cargo", "run", "--release"]
    elif args.target == PI and host == LINUX:
        env["CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER"] = "aarch64-linux-gnu-gcc"
        cmd = ["cargo", "build", "--release", "--target", PI]
        target_dir /= PI
    else:
        parser.error("Build on the target OS or cross-compile from x64 Linux to the Pi")
    subprocess.run(cmd, cwd=work, env=env, check=True)
    install(target_dir / "release/build/gn_out", args.target, args.out)


if __name__ == "__main__":
    main()
