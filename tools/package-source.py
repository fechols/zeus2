"""Bundle matching player source for distribution with a release build.

Run in the same checkout as tools/build.py. Include the working contents of
Git-indexed files, both SPIR-V submodules and locked Cargo sources. Keep
untracked local files, repository metadata and build products out of it.
"""
import argparse
from io import BytesIO
from pathlib import Path
import subprocess
import tarfile
import tempfile

from build import NIGHTLY, ROOT


def indexed():
    files = subprocess.check_output(
        ["git", "ls-files", "-z", "--stage", "--recurse-submodules"], cwd=ROOT)
    entries = {}
    for line in files.decode("utf-8").split("\0"):
        if not line:
            continue
        meta, path = line.split("\t", 1)
        mode, _, stage = meta.split()
        if stage != "0" or mode not in ("100644", "100755", "120000"):
            raise SystemExit(f"Check the index or initialize submodules at {path}")
        entries[path] = int(mode, 8) & 0o777
    for path in ("vendor/spirv-tools/LICENSE", "vendor/spirv-headers/LICENSE",
                 "video/Cargo.toml", "COPYING-AGPL-3.0.txt", "tools/package-source.py",
                 "tools/sdl-ready.cmake", "tools/sdl-scale.h", "vendor/ffx-fsr/license.txt",
                 "vendor/ffx-fsr/ffx_a.h", "vendor/ffx-fsr/ffx_fsr1.h", "tools/build-scaling.py",
                 "src/shell/shaders/bicubic.spv", "src/shell/shaders/easu.spv", "src/shell/shaders/rcas.spv",
                 "sdk/examples/fxaa/game/pipelines.bin", "tools/rust-sdk.py", "runtime/src/jobs.rs",
                 "src/shell/capture.rs", "gpu/src/pipelines.rs", "sdk/lib/promise.c",
                 "sdk/include/webpromise.h", "sdk/include/zeus.hpp", "sdk/rust/Cargo.toml",
                 "sdk/rust/sys/bindings.rs", "sdk/rust/sys/turbo.c", "sdk/rust/sys/bindings64.rs",
                 "tools/build-v8.py", "tools/build_support.py", "tools/macos_runtime.py",
                 "assets/v8-logo.png", "runtime/src/engine.rs",
                 "runtime/src/engine/js/gpu.json", "runtime/src/engine/js/pixi.js",
                 "runtime/src/engine/js/av1.js", "runtime/src/engine/js/services.js",
                 "runtime/src/engine/js/three-bundle.js", "runtime/src/engine/js/three-adapters.js",
                 "runtime/src/engine/js/three-core.js", "runtime/src/engine/js/three-bridge.js",
                 "assets/three-LICENSE.txt", "tests/three/bundle.mjs", "sdk/three.json",
                 "physics/Cargo.toml", "physics-abi/Cargo.toml", "runtime/src/physics.rs",
                 "sdk/physics.md", "sdk/physics/fall.rs", "sdk/physics/fall.c", "sdk/physics/fall.cpp",
                 "runtime/src/engine/js/physics.js", "sdk/lib/physics.c", "sdk/include/rapier/records.h",
                 "runtime/src/engine/js/sprite.js", "sdk/js/zeus.d.ts", "sdk/js/api.json"):
        if path not in entries:
            raise SystemExit(f"Missing source {path}. Check submodules and stage new files.")
    return entries


def anonymous(info):
    info.uid = info.gid = 0
    info.uname = info.gname = ""
    return info


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True, help="path to zeus2-source.tar.gz")
    dest = parser.parse_args().out.resolve()
    files = indexed()
    sysroot = subprocess.check_output(
        ["rustc", "+" + NIGHTLY, "--print", "sysroot"], text=True).strip()
    std_deps = Path(sysroot) / "lib/rustlib/src/rust/library/vendor"
    if not std_deps.is_dir():
        raise SystemExit(f"Install rust-src for {NIGHTLY}")
    dest.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=dest.parent) as tmp:
        temp = Path(tmp)
        deps = temp / "crates"
        config = subprocess.check_output(
            ["cargo", "+" + NIGHTLY, "vendor", "--locked", "--versioned-dirs",
             "--manifest-path", ROOT / "Cargo.toml", "crates"], cwd=temp)
        if b'replace-with =' not in config or b'directory = "crates"' not in config:
            raise SystemExit(f"Unexpected cargo vendor configuration {config!r}")
        archive = temp / dest.name
        with tarfile.open(archive, "w:gz", compresslevel=4) as tar:
            for path, mode in sorted(files.items()):
                source = ROOT / path
                info = tar.gettarinfo(str(source), "zeus2/" + path)
                info.mode = mode
                anonymous(info)
                if info.issym():
                    tar.addfile(info)
                elif path == ".cargo/config.toml":
                    data = source.read_bytes() + b"\n" + config
                    info.size = len(data)
                    tar.addfile(info, BytesIO(data))
                else:
                    with source.open("rb") as f:
                        tar.addfile(info, f)
            tar.add(deps, "zeus2/crates", filter=anonymous)
            # -Zbuild-std also resolves the toolchain's own lock file.
            # Its cfg-if, libc, etc. may differ from this workspace's.
            for package in sorted(std_deps.iterdir()):
                if package.is_dir() and not (deps / package.name).exists():
                    tar.add(package, "zeus2/crates/" + package.name, filter=anonymous)
        archive.replace(dest)
    print(f"{dest} ({dest.stat().st_size:,} bytes)")


if __name__ == "__main__":
    main()
