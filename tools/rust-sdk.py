"""Generate checked-in Rust FFI and package the shared Wasm support library."""
import argparse
import os
from pathlib import Path
import platform
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
SDK = ROOT / "sdk"
SYS = SDK / "rust/sys"
HOST = {"Windows": "windows", "Darwin": "macos", "Linux": "linux"}[platform.system()]
ARCH = "arm64" if platform.machine().lower() in ("arm64", "aarch64") else "x86_64"
WASI = Path(os.getenv("WASI_SDK", Path.home() / f"opt/wasi-sdk-35.0-{ARCH}-{HOST}"))
CLANG = WASI / "bin/clang"
WIDE = os.environ.get("ZEUS_TARGET") == "wasm64"
SYSROOT = Path(os.getenv("ZEUS_SYSROOT", Path.home() / "opt/zeus2-wasm/sysroot64")) if WIDE else WASI / "share/wasi-sysroot"
FLAGS = ["--target=" + ("wasm64" if WIDE else "wasm32") + "-wasip1-threads", "-pthread", "-msimd128", "-mbulk-memory",
         "-I" + str(SDK / "include")]


if WIDE:
    FLAGS += ["--sysroot=" + str(SYSROOT), "-resource-dir=" + str(SYSROOT / "clang-resource-dir")]


def generate(check):
    resources = subprocess.check_output([CLANG, "-print-resource-dir"], text=True).strip()
    env = os.environ.copy()
    env.setdefault("LIBCLANG_PATH", str(WASI / ("bin" if HOST == "windows" else "lib")))
    with tempfile.TemporaryDirectory() as work:
        out = Path(work) / "bindings.rs"
        # The Turbo functions need the import attributes from turbo.c.
        subprocess.run([
            "bindgen", SYS / "wrapper.h", "--use-core", "--with-derive-default",
            "--no-doc-comments", "--no-prepend-enum-name",
            "--blocklist-function", "turboRank|turboCount|turboSetFrameRank|zeus_turbo",
            "--allowlist-file", r".*sdk[/\\]include[/\\].*",
            "--rust-target", "1.85", "--rust-edition", "2024", "-o", out,
            "--", *FLAGS, "-fvisibility=default", "-resource-dir=" + (str(SYSROOT / "clang-resource-dir") if WIDE else resources),
            "--sysroot=" + str(SYSROOT),
        ], check=True, env=env)
        path = SYS / ("bindings64.rs" if WIDE else "bindings.rs")
        if check:
            if out.read_text(encoding="utf-8") != path.read_text(encoding="utf-8"):
                raise SystemExit("Regenerate with python tools/rust-sdk.py --generate")
        else:
            path.write_bytes(out.read_bytes())


def archive(out):
    out.mkdir(parents=True, exist_ok=True)
    # Start from an empty archive so removed objects cannot survive an SDK update.
    with tempfile.TemporaryDirectory(dir=out) as work:
        objects = []
        for source in [*sorted((SDK / "lib").glob("*.c")), SYS / "turbo.c"]:
            obj = Path(work) / (source.stem + ".o")
            subprocess.run([CLANG, *FLAGS, "-std=c17", "-Os", "-c", source, "-o", obj],
                           check=True)
            objects.append(obj)
        library = Path(work) / ("libzeus64.a" if WIDE else "libzeus.a")
        subprocess.run([WASI / "bin/llvm-ar", "rcsD", library, *objects], check=True)
        library.replace(out / library.name)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, help="directory for libzeus.a")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--generate", action="store_true", help="update bindings.rs")
    mode.add_argument("--check", action="store_true", help="check bindings.rs for drift")
    args = parser.parse_args()
    if args.generate or args.check:
        generate(args.check)
    if args.out or not (args.generate or args.check):
        archive(args.out or SYS)
