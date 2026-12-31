"""Build the standalone player (or the separate developer packer)."""
import argparse
import json
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import sys

import notices
import player_upx

from build_support import CPU, MACOS, ROOT, TARGETS, V8_OUT, WINDOWS, check_native, digest

LIMIT = 69_000_000
NIGHTLY = "nightly-2026-11-09"


def native(env, system, opt):
    target = TARGETS[system]
    key = target.replace("-", "_")
    cross = system == "pi" and platform.machine() != "aarch64"
    if system == "windows":
        # Use clang-cl to select v3 precisely. Ninja avoids VS overriding CMake flags.
        compiler = shutil.which("clang-cl")
        if not compiler:
            compiler = next(Path.home().glob("opt/llvm-*/*/bin/clang-cl.exe"), None)
        if not compiler or not shutil.which("ninja"):
            sys.exit("Install clang-cl and Ninja or put them on PATH.")
        env["PATH"] = str(Path(compiler).parent) + os.pathsep + env["PATH"]
        env["CC_" + key] = env["CXX_" + key] = str(compiler)
        env["CMAKE_GENERATOR_" + key] = "Ninja"
        flags = f"/clang:-march=x86-64-v3 /clang:-O{opt} /MT"
    elif system == "macos":
        if sys.platform != "darwin" or platform.machine() != "arm64":
            sys.exit("Build the macOS player on Apple Silicon.")
        env.setdefault("CC_" + key, "clang")
        env.setdefault("CXX_" + key, "clang++")
        flags = f"-O{opt} -mcpu=apple-m1"
    else:
        prefix = "aarch64-linux-gnu-" if cross else ""
        cc = env.setdefault("CC_" + key, prefix + "gcc")
        env.setdefault("CXX_" + key, prefix + "g++")
        if opt == "z" and subprocess.run(
            [cc, "-Oz", "-x", "c", "-c", "/dev/null", "-o", "/dev/null"],
            stderr=subprocess.DEVNULL
        ).returncode:
            print(f"{cc} lacks -Oz, using -Os for native dependencies", flush=True)
            opt = "s"
        cpu = "-mcpu=cortex-a76" if system == "pi" else "-march=x86-64-v3"
        flags = f"-O{opt} {cpu} -ffunction-sections -fdata-sections"
        if cross:
            root = Path(env.get("PI_SYSROOT", Path.home() / "pi-sysroot")).resolve()
            if not (root / "usr/include/vulkan").is_dir():
                sys.exit("Set PI_SYSROOT to the extracted Raspberry Pi 5 sysroot.")
            env["PI_SYSROOT"] = str(root)
            env["AR_" + key] = prefix + "ar"
            env["CARGO_TARGET_" + key.upper() + "_LINKER"] = cc
            flags += f" --sysroot={root}"
            env["PKG_CONFIG_ALLOW_CROSS"] = "1"
            env["PKG_CONFIG_SYSROOT_DIR"] = str(root)
            env["PKG_CONFIG_LIBDIR"] = (
                f"{root}/usr/lib/aarch64-linux-gnu/pkgconfig:{root}/usr/share/pkgconfig"
            )
            env.pop("PKG_CONFIG_PATH", None)
    rust = ["-Ctarget-cpu=" + CPU[target]]
    if target == WINDOWS:
        rust.append("-Ctarget-feature=+crt-static")
    if cross:
        rust.append(f"-Clink-arg=--sysroot={root}")
    env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(rust)
    env["CC_ENABLE_DEBUG_OUTPUT"] = "1"
    env["CMAKE_EXPORT_COMPILE_COMMANDS"] = "ON"
    env["ZEUS_NATIVE_OPT"] = "-O" + opt
    env["CFLAGS_" + key] = env["CXXFLAGS_" + key] = flags


def v8_archive(target, env):
    subprocess.run([sys.executable, ROOT / "tools/build-v8.py", "--ensure", "--target", target], check=True)
    data = json.loads((V8_OUT / f"{target}.json").read_text())
    files = data["files"]
    binding, = (name for name in files if name.endswith(".rs"))
    archive, = (name for name in files if name.endswith((".lib", ".a")))
    # A developer's overrides must not select an unrelated archive or copy a
    # binding into the Cargo registry. The digest also invalidates Cargo's cache.
    for key in ("V8_FROM_SOURCE", "V8_FORCE_DEBUG", "RUSTY_V8_SKIP_DOWNLOAD", "RUSTY_V8_SRC_BINDING_URL"):
        env.pop(key, None)
    env.update(RUSTY_V8_ARCHIVE=str(V8_OUT / archive), RUSTY_V8_ARCHIVE_SHA256=files[archive],
               RUSTY_V8_SRC_BINDING_PATH=str(V8_OUT / binding))
    return files[archive]


def audit_native(outputs, target, name, opt):
    # Use the active build script outputs from Cargo, never stale directories
    # left behind by a different feature set or build of the other executable.
    cmake, direct = set(), set()
    count = 0
    for out in outputs:
        database = out / "build/compile_commands.json"
        if database.exists():
            records = json.loads(database.read_bytes())
            if not records:
                raise RuntimeError(f"No native commands in {database}")
            for entry in records:
                check_native(entry["command"], target, entry["file"], opt)
                count += 1
            cmake.add(out.parent.parent.name)
        # cc-rs records the exact commands in this pinned nightly's build log.
        log = out.parent / "run/stdout"
        if not log.is_file():
            continue
        for line in log.read_text(encoding="utf-8", errors="replace").splitlines():
            if not line.startswith("running: ") or not re.search(r'"[-/]c" ', line):
                continue
            if "flag_check" in line:
                continue
            check_native(line, target, line[-100:], opt)
            direct.add(out.parent.parent.name)
            count += 1
    expected = {"zeus-spirv"}
    if name == "zeus2":
        expected.update(["sdl3-sys", "opusic-sys"])
    required = {"zeus-spirv"}
    if name == "zeus-cart":
        required.add("zstd-sys")
    elif target == MACOS:
        required.add("zeus2")
    if not expected <= cmake or not required <= direct:
        raise RuntimeError(f"Missing native compiler records for {sorted(expected - cmake | (required - direct))}")
    print(f"Verified {count} native compile commands ({', '.join(sorted(cmake | direct))})")


def compile_release(name, target, opt, env):
    command = ["cargo", "+" + NIGHTLY, "build", "--locked", "--release", "--target", target,
               "-Zbuild-std=std,panic_unwind", "-p", name, *notices.features(name),
               "--message-format=json-render-diagnostics"]
    release = Path(env["CARGO_TARGET_DIR"]) / target / "release"
    artifacts, outputs, libraries = set(), set(), set()
    # Cargo reports the profile of every artifact, even on a cache hit. Force
    # the target flags explicitly so user configuration cannot replace the CPU.
    with subprocess.Popen(command, env=env, stdout=subprocess.PIPE, text=True, encoding="utf-8") as child:
        for line in child.stdout:
            event = json.loads(line)
            if event["reason"] == "compiler-artifact":
                package = event["target"]["name"]
                if event["profile"]["opt_level"] != opt:
                    raise RuntimeError(f"Unexpected Rust optimization in {package}: {event['profile']}")
                # The pinned nightly records flags for each library next to
                # its actual output. Exclude build-machine proc macros and tools.
                path = Path(event["filenames"][0])
                if path.is_relative_to(release):
                    artifacts.add(package)
                    if not event["executable"]:
                        libraries.add(path.parent.parent / "fingerprint" / f"lib-{package}.json")
            elif event["reason"] == "build-script-executed":
                outputs.add(Path(event["out_dir"]))
        if child.wait():
            raise subprocess.CalledProcessError(child.returncode, command)
    if not {"std", "core", name} <= artifacts:
        raise RuntimeError(f"Missing Rust compilation records for {name} or its standard library")
    for fingerprint in libraries:
        flags = json.loads(fingerprint.read_bytes())["rustflags"]
        if flags != env["CARGO_ENCODED_RUSTFLAGS"].split("\x1f"):
            raise RuntimeError(f"Unexpected Rust flags in {fingerprint}: {flags}")
    print(f"Verified {len(libraries)} Rust libraries and {name} (-O{opt}, {CPU[target]})")
    audit_native(outputs, target, name, env["ZEUS_NATIVE_OPT"][-1])


def audit(path, system, env):
    """Check the linked player before UPX changes its embedded bytes and imports."""
    data = path.read_bytes()
    if system == "windows" and len(data) > LIMIT:
        sys.exit(f"Windows player exceeds {LIMIT:,} bytes")
    font = (ROOT / "assets/NotoSans-Regular.ttf.zlib").read_bytes()
    if data.count(font) != 1 or (ROOT / "assets/NotoSans-Regular.ttf").read_bytes() in data:
        sys.exit("Expected exactly one compressed Noto Sans outline")

    def output(*cmd):
        return subprocess.check_output(cmd, env=env, text=True, errors="replace")

    if system == "windows":
        if shutil.which("dumpbin", path=env["PATH"]):
            imports = output("dumpbin", "/dependents", path)
        else:
            imports = output("llvm-readobj", "--coff-imports", path)
        libs = set(re.findall(r"[\w.-]+\.dll", imports.lower()))
        forbidden = {"ws2_32.dll", "wsock32.dll", "wininet.dll", "winhttp.dll", "ucrtbase.dll"}
        os_lib = Path(os.environ["SystemRoot"]) / "System32"
        unexpected = {lib for lib in libs if lib in forbidden or
                      lib.startswith(("sdl", "vcruntime", "msvcp", "api-ms-win-crt")) or
                      not (lib.startswith("api-ms-win-") or (os_lib / lib).exists())}
    elif system == "macos":
        libs = {line.split()[0] for line in output("otool", "-L", path).splitlines()[1:]}
        unexpected = {lib for lib in libs if not lib.startswith(("/System/Library/", "/usr/lib/"))}
    else:
        libs = set(re.findall(r"NEEDED.*?\[([^]]+)\]", output("readelf", "-d", path)))
        unexpected = {lib for lib in libs if lib.lower().startswith("libsdl")}
    if not libs or unexpected:
        sys.exit(f"Check executable imports in {path}: {sorted(unexpected)}")
    print("Direct imports", ", ".join(sorted(libs)))
    tree = output("cargo", "+" + NIGHTLY, "tree", "--locked", "-p", "zeus2",
                  "--target", TARGETS[system], "--prefix", "none", "-e", "normal,no-proc-macro")
    packages = {line.split()[0] for line in tree.splitlines() if line.strip()}
    decoder = output("cargo", "+" + NIGHTLY, "tree", "--locked", "-p", "zeus2",
                     "--target", TARGETS[system], "--prefix", "none",
                     "-e", "normal", "--format", "{lib} {f}")
    features = {line.removesuffix(" (*)").strip() for line in decoder.splitlines()
                if line.startswith("rav1d_safe ")}
    if features != {"rav1d_safe bitdepth_8"}:
        sys.exit(f"Expected only rav1d-safe bitdepth_8: {features}")
    print("AV1 decoder features: bitdepth_8")
    network = packages & {"iroh", "reqwest", "tokio", "socket2", "mio", "quinn", "rustls",
                          "hyper", "tungstenite", "ureq", "openssl", "libp2p", "webrtc"}
    if network:
        sys.exit(f"Network dependencies in player: {sorted(network)}")
    print(f"Checked {len(packages)} active package names and the {len(font):,}-byte font payload")


def main():
    host = ("macos" if sys.platform == "darwin" else "windows" if os.name == "nt"
            else "pi" if platform.machine() == "aarch64" else "linux")
    args = argparse.ArgumentParser(description=__doc__)
    args.add_argument("--platform", choices=TARGETS, default=host)
    args.add_argument("--opt", choices=("s", "z", "2"), default="s",
                      help="optimize for size (s, z) or build an -O2 comparison (2)")
    args.add_argument("--cart", action="store_true", help="build zeus-cart separately")
    args.add_argument("--out", type=Path, help="stage the executable and notices, packing the player with UPX")
    args.add_argument("--no-upx", action="store_true", help="stage an unpacked player for comparison")
    args.add_argument("--no-bundle", action="store_true", help="macOS only, leave signing to tools/macos.py")
    options = args.parse_args()
    if options.no_bundle and (options.platform != "macos" or options.out or options.cart):
        args.error("--no-bundle needs a macOS player build without --out")
    system, opt = options.platform, options.opt
    if system == "macos":
        options.no_upx = True
    target = TARGETS[system]
    os.chdir(ROOT)
    env = os.environ.copy()
    for key in ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "CARGO_BUILD_RUSTFLAGS"):
        env.pop(key, None)
    env.pop("CARGO_TARGET_" + target.replace("-", "_").upper() + "_RUSTFLAGS", None)
    env["CARGO_PROFILE_RELEASE_OPT_LEVEL"] = opt
    env["CARGO_PROFILE_RELEASE_BUILD_OVERRIDE_OPT_LEVEL"] = opt
    native(env, system, opt)
    folder = Path(env.get("CARGO_TARGET_DIR", "target")) / ("dist-" + opt)
    env["CARGO_TARGET_DIR"] = str(folder.resolve())
    name = "zeus-cart" if options.cart else "zeus2"
    if not options.cart:
        archive_sha = v8_archive(target, env)
    compile_release(name, target, opt, env)
    path = folder / target / "release" / (name + (".exe" if system == "windows" else ""))
    size = path.stat().st_size
    print(f"{path}: {size:,} bytes  Rust -O{opt}  native {env['ZEUS_NATIVE_OPT']}")
    if not options.cart:
        archive = "rusty_v8.lib" if system == "windows" else "librusty_v8.a"
        if digest(path.parent / "build/gn_out/obj" / archive) != archive_sha:
            sys.exit("Cargo did not use the verified -Os V8 archive")
        audit(path, system, env)
        if system == "macos" and not options.no_bundle:
            # Keep the size-optimized build usable with the same signed
            # hosts and services as the normal local development build.
            subprocess.run([sys.executable, ROOT / "tools/macos.py", "--out", path.parent],
                           env=dict(env, RUSTUP_TOOLCHAIN=NIGHTLY), check=True)
    if options.out:
        options.out.mkdir(exist_ok=True, parents=True)
        upx = None
        if not options.cart and not options.no_upx:
            upx = player_upx.tool()
            staged = options.out / path.name
            settings = player_upx.settings(system)
            player_upx.pack(upx, path, staged, settings)
            packed = staged.stat().st_size
            print(f"{staged}: {packed:,} bytes ({packed / size:.1%})  "
                  f"UPX {player_upx.VERSION} {' '.join(settings)}")
        else:
            shutil.copy2(path, options.out)
            if system == "macos" and not options.cart:
                for app in ("Zeus 2.app", "Zeus 2 CLI.app"):
                    dest = options.out / app
                    if dest.exists():
                        shutil.rmtree(dest)
                    subprocess.run(["ditto", path.parent / app, dest], check=True)
                    subprocess.run(["codesign", "--verify", "--deep", "--strict", dest], check=True)
        shutil.copy2(ROOT / "LICENSE", options.out)
        for project in ("spirv-tools", "spirv-headers"):
            shutil.copy2(ROOT / "vendor" / project / "LICENSE", options.out / (project + "-LICENSE.txt"))
        if not options.cart:
            shutil.copy2(ROOT / "COPYING-AGPL-3.0.txt", options.out)
            shutil.copy2(ROOT / "PLAYER-LICENSE.txt", options.out)
            shutil.copy2(ROOT / "assets/NotoSans-OFL.txt", options.out)
            shutil.copy2(ROOT / "vendor/web-audio-api/LICENSE", options.out / "web-audio-api-LICENSE.txt")
            shutil.copy2(ROOT / "assets/opus-COPYING.txt", options.out)
        else:
            # The packer is of no use without what a game is compiled against.
            shutil.copytree(ROOT / "sdk", options.out / "sdk", dirs_exist_ok=True,
                            ignore=shutil.ignore_patterns("target", ".zeus", "libzeus.a", "libzeus64.a"))
            tools = options.out / "tools"
            tools.mkdir(exist_ok=True)
            for script in ("rust-sdk.py", "wasm64-toolchain.sh", "setup-rust64.sh"):
                shutil.copy2(ROOT / "tools" / script, tools)
            sysroot = Path(os.getenv("ZEUS_SYSROOT", Path.home() / "opt/zeus2-wasm/sysroot64"))
            for kind in ["wasm32"] + (["wasm64"] if sysroot.is_dir() else []):
                subprocess.run([sys.executable, ROOT / "tools/rust-sdk.py", "--out",
                                options.out / "sdk/rust/sys"], check=True,
                               env=dict(os.environ, ZEUS_TARGET=kind))
        # What is compiled in, with the licences it is given out under.
        listed = options.out / ("THIRD-PARTY-zeus-cart.txt" if options.cart else "THIRD-PARTY.txt")
        count, bare = notices.write(name, target, listed, ("cargo", "+" + NIGHTLY), upx=upx)
        print(f"{listed}: the licences of {count} packages")
        for package in bare:
            print("  no licence text in its source:", package)


if __name__ == "__main__":
    main()
