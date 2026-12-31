"""Measure direct glTF loads, process startup and the worker's peak resident memory.

Set ZEUS_BIN to the packer directory and use --build DIR to make three carts.
Use --js for JavaScript or omit it for C++. JS uploads geometry on first render.
The load interval measures the loader await. Startup includes the renderer.
Copy the carts and this script to another device and use --prebuilt DIR to
measure there. Supply --player to run the measurements. Windows needs psutil.
"""
import argparse
import json
import os
from pathlib import Path
import re
import statistics
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
CASES = ("robot", "split", "textured")


def build(folder, js=False):
    sys.path.insert(0, str(ROOT / "tests/three"))
    from fixtures import split, textured

    folder.mkdir(parents=True, exist_ok=True)
    shell = os.environ.get("BASH_EXE", "sh")
    if os.name == "nt" and "BASH_EXE" not in os.environ:
        shell = Path(os.environ["ProgramFiles"]) / "Git/bin/bash.exe"
    packer = Path(os.environ.get("ZEUS_BIN", ROOT / "target/release")) / "zeus-cart"
    demo = ROOT / "sdk/examples/automaton"
    glb = (demo / "game/robot.glb").read_bytes()
    doc, data = split(glb)
    doc["buffers"][0]["uri"] = "robot.bin"
    models = {
        "robot": {"robot.glb": glb},
        "split": {"robot.gltf": json.dumps(doc).encode(), "robot.bin": data},
        "textured": {"robot.glb": textured(glb)},
    }
    # Time the same await as the example. Leave renderer initialization,
    # frame setup and the rest of the example outside the measured interval.
    source = (demo / "main.cpp").read_text()
    load = '    auto gltf = co_await GLTFLoader().loadAsync("robot.glb");'
    assert source.count(load) == 1
    source = "#include <cstdio>\n" + source.replace(
        load, '    auto start = performanceNow();\n' + load +
        '\n    char msg[80]; snprintf(msg, sizeof msg, "load_ms %.4f", performanceNow()-start); consoleLog(msg);')
    if js:
        source = (demo / "main.js").read_text()
        load = "const gltf = await new GLTFLoader().loadAsync('robot.glb');"
        assert source.count(load) == 1
        source = source.replace("const renderer =", "await Zeus.startup(async()=>{\nconst renderer =", 1)
        source = source.replace(load, "const start=performance.now();\n" + load +
                                "\nconsole.log('load_ms',performance.now()-start);") + "\n});\n"
    with tempfile.TemporaryDirectory() as tmp:
        for name, files in models.items():
            game = Path(tmp) / name
            game.mkdir()
            (game / "manifest.json").write_bytes((demo / "game/manifest.json").read_bytes())
            for filename, contents in files.items():
                (game / filename).write_bytes(contents)
            code = source.replace("robot.glb", next(iter(files)))
            if js:
                meta = game / "manifest.json"
                manifest = json.loads(meta.read_bytes())
                manifest.update(kind="js", entry="main.js")
                meta.write_text(json.dumps(manifest))
                (game / "main.js").write_text(code)
            else:
                src = Path(tmp) / "main.cpp"
                src.write_text(code)
                subprocess.run([shell, ROOT / "sdk/build.sh", "-o", game / "main.wasm", src], check=True)
            subprocess.run([packer, "pack", game, "-o", folder / (name + ".zcart")], check=True)


def peak_kib(pid):
    if os.name == "nt":
        import psutil
        try:
            return max((c.memory_info().peak_wset // 1024 for c in psutil.Process(pid).children()), default=0)
        except psutil.Error:
            return 0
    peak = 0
    try:
        for children in Path("/proc", str(pid), "task").glob("*/children"):
            for child in children.read_text().split():
                status = Path("/proc", child, "status").read_text()
                if match := re.search(r"VmHWM:\s+(\d+)", status):
                    peak = max(peak, int(match[1]))
    except OSError:  # worker or thread exited
        pass
    return peak


def run(player, cart, data, software):
    cmd = [player, cart, "--headless", "--data", data, "--frames", "100", "--fixed-step", "16.666667"]
    if software:
        cmd.append("--software-gpu")
    with tempfile.TemporaryFile() as out, tempfile.TemporaryFile() as log, \
            subprocess.Popen(cmd, stdout=out, stderr=log) as p:
        peak = 0
        deadline = time.monotonic() + 120
        while p.poll() is None:
            peak = max(peak, peak_kib(p.pid))
            if time.monotonic() > deadline:
                p.kill()
                raise TimeoutError(cart)
            time.sleep(.012)
        if p.returncode:
            log.seek(0)
            raise RuntimeError(log.read().decode(errors="replace")[-2000:])
        out.seek(0)
        report = json.load(out)
    assert not report["errors"] and not report["error"] and report["presented"] == 100, report
    assert peak, "No worker memory sample"
    load = float(re.search(r"load_ms ([0-9.]+)", report["log"])[1])
    return [load, report["startup_ms"], peak, report["frame_p50_us"], report["frame_p95_us"]], report["image_sha256"]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    folders = parser.add_mutually_exclusive_group(required=True)
    folders.add_argument("--build", type=Path)
    folders.add_argument("--prebuilt", type=Path)
    parser.add_argument("--player", type=Path)
    parser.add_argument("--software-gpu", action="store_true")
    parser.add_argument("--js", action="store_true", help="build the JavaScript editions")
    parser.add_argument("--runs", type=int, default=5, help="warm runs after the first sample")
    args = parser.parse_args()
    if args.runs < 1:
        parser.error("Need at least one warm run")
    if args.build:
        build(args.build, args.js)
        if not args.player:
            return
    if not args.player:
        parser.error("--prebuilt requires --player")
    folder = args.build or args.prebuilt
    print("case, cart bytes, first then median of warm runs [load ms, startup ms, peak KiB, frame p50 us, p95 us], image")
    with tempfile.TemporaryDirectory() as tmp:
        images = {}
        for name in CASES:
            cart = folder / (name + ".zcart")
            rows = []
            for _ in range(1 + args.runs):
                row, digest = run(args.player.resolve(), cart, Path(tmp), args.software_gpu)
                assert images.setdefault(name, digest) == digest
                rows.append(row)
            median = [statistics.median(col) for col in zip(*rows[1:])]
            print(name, cart.stat().st_size, rows[0], median, images[name][:12], flush=True)
        assert images["split"] == images["robot"]


if __name__ == "__main__":
    main()
