"""Shared distribution targets, compiler checks and private build cache."""
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import tempfile

ROOT = Path(__file__).resolve().parents[1]
WINDOWS = "x86_64-pc-windows-msvc"
LINUX = "x86_64-unknown-linux-gnu"
PI = "aarch64-unknown-linux-gnu"
MACOS = "aarch64-apple-darwin"
TARGETS = {"windows": WINDOWS, "linux": LINUX, "pi": PI, "macos": MACOS}
CPU = {WINDOWS: "x86-64-v3", LINUX: "x86-64-v3", PI: "cortex-a76", MACOS: "apple-m1"}
V8_VERSION = "158.1.0"
V8_RELEASE = f"v8-{V8_VERSION}-os-v1"
V8_OUT = ROOT / "target/zeus-v8" / V8_RELEASE.removeprefix("v8-")


def v8_environment(target, out=V8_OUT):
    """Point Cargo at the verified pair, including after restoring a Cargo cache."""
    out = out.resolve()
    files = json.loads((out / f"{target}.json").read_bytes())["files"]
    binding, = (name for name in files if name.endswith(".rs"))
    archive, = (name for name in files if name.endswith((".lib", ".a")))
    return {"RUSTY_V8_ARCHIVE": str(out / archive),
            "RUSTY_V8_ARCHIVE_SHA256": files[archive],
            "RUSTY_V8_SRC_BINDING_PATH": str(out / binding)}


def cache_root():
    return Path(os.environ.get("ZEUS_BUILD_CACHE", Path.home() / ".cache/zeus2")).expanduser().resolve()


def digest(path):
    h = hashlib.sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            h.update(block)
    return h.hexdigest()


def atomic_json(path, data):
    with tempfile.TemporaryDirectory(dir=path.parent) as tmp:
        part = Path(tmp) / path.name
        part.write_text(json.dumps(data, indent=2, sort_keys=True) + "\n", encoding="utf-8")
        part.replace(path)


def install_files(source, dest, files):
    """Verify the whole set before replacing any local copy."""
    dest.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=dest) as tmp:
        for name, sha in files.items():
            part = Path(tmp) / name
            shutil.copyfile(source / name, part)
            if digest(part) != sha:
                raise ValueError(f"Corrupt build artifact {source / name}")
        for name in files:
            (Path(tmp) / name).replace(dest / name)


def check_native(flags, target, origin, opt="s"):
    # clang-cl appends /clang: arguments after translating MSVC options.
    words = flags.replace("$:", ":").replace('"', "").replace("'", "").split()
    args = [w for w in words if not w.startswith("/clang:")]
    args += [w[7:] for w in words if w.startswith("/clang:")]
    levels = [w for w in args if re.fullmatch(r"[-/]O(?:[0-9sgzxd]|fast)?", w)]
    cpus = [w for w in args if w.startswith(("-march=", "-mcpu="))]
    cpu = ("-march=" if target in (WINDOWS, LINUX) else "-mcpu=") + CPU[target]
    if not levels or levels[-1] != "-O" + opt or not cpus or cpus[-1] != cpu:
        raise RuntimeError(f"{origin}: expected -O{opt} {cpu}, found {levels} {cpus}")
    if target == WINDOWS:
        runtime = [w for w in words if re.fullmatch(r"[-/]M[TD]d?", w)]
        if not runtime or runtime[-1][1:] != "MT":
            raise RuntimeError(f"{origin}: missing static CRT")


def check_rust(flags, target, origin, opt="s"):
    words = re.sub(r"-C\s+", "-C", flags.replace('"', "").replace("'", "")).split()
    for key, value in (("-Copt-level=", opt), ("-Ctarget-cpu=", CPU[target])):
        options = [word for word in words if word.startswith(key)]
        if not options or options[-1] != key + value:
            raise RuntimeError(f"{origin}: expected {key}{value}, found {options}")
