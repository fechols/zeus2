"""Compare the seven preparation calls with synchronous calls during rendering.

Run in the checkout with ZEUS_BIN pointing at the tools. To run prebuilt
cartridges on another machine, copy this file, 0.zcart and 1.zcart and use
--player ./zeus2 --prebuilt . Windows RSS sampling uses psutil.
"""
import argparse
import json
import os
from pathlib import Path
import subprocess
import time

ROOT = Path(__file__).resolve().parents[1]
BIN = Path(os.environ.get("ZEUS_BIN", ROOT / "target/release")).resolve()
EXE = ".exe" if os.name == "nt" else ""


def build(out):
    shell = os.getenv("BASH_EXE", "sh")
    if os.name == "nt" and "BASH_EXE" not in os.environ:
        shell = str(Path(os.environ["ProgramFiles"]) / "Git/bin/bash.exe")
    game = out / "game"
    game.mkdir(exist_ok=True)
    src = ROOT / "tests/async"
    (game / "manifest.json").write_bytes((src / "manifest.json").read_bytes())
    for mode in (0, 1):
        subprocess.run([shell, ROOT / "sdk/build.sh", "-o", game / "main.wasm",
                        src / "main.c", f"-DASYNC={mode}"], check=True)
        subprocess.run([BIN / "zeus-cart", "pack", game, "-o", out / f"{mode}.zcart"], check=True)


def rss(pid):
    """Sample the console and its sandbox child, including shared pages in both."""
    if os.name == "nt":
        import psutil
        try:
            parent = psutil.Process(pid)
            return sum(p.memory_info().rss for p in [parent, *parent.children()])
        except psutil.Error:
            return 0
    total = 0
    try:
        parent = Path("/proc") / str(pid)
        children = (parent / "task" / str(pid) / "children").read_text().split()
        for p in [parent, *(Path("/proc") / i for i in children)]:
            total += int((p / "statm").read_text().split()[1]) * os.sysconf("SC_PAGE_SIZE")
    except (OSError, IndexError):
        pass
    return total


def run(player, cart, out, display, mode):
    name = f"{display}-{mode}"
    report = out / f"{name}.json"
    log = out / f"{name}.log"
    flags = ["--headless", "--frames", "5000"] if display == "headless" else ["--seconds", "60"]
    if display == "copy":
        flags.append("--copy")
    with log.open("wb") as f, subprocess.Popen(
        [player, cart, "--data", out / "data", "--dev-saves", "--report", report, *flags],
        stdout=f, stderr=subprocess.STDOUT
    ) as process:
        peak = 0
        deadline = time.monotonic() + 120
        while process.poll() is None:
            peak = max(peak, rss(process.pid))
            if time.monotonic() > deadline:
                process.kill()
                raise RuntimeError(f"{name} timed out")
            time.sleep(.01)
    output = log.read_text(errors="replace")
    if process.returncode:
        raise RuntimeError(output[-2000:])
    data = json.loads(report.read_bytes())
    timings = {}
    for line in output.splitlines():
        if line.startswith("prep "):
            _, op, *values = line.split()
            timings[op] = [float(v) for v in values]
    assert len(timings) == 7 and not data["errors"] and not data["error"], output[-2000:]
    assert data["end_reason"] == "game_exit", data
    if display != "headless":
        assert data["pictures_submitted"] == data["last_picture_sequence"] > 0, data
        assert data["interval_p95_us"] and data["presented"], data
        assert display != "copy" or not data["shared_pictures"], data
    keys = ["driver", "startup_ms", "frame_p95_us", "interval_p95_us", "input_missed",
            "audio_underruns", "shared_pictures", "pictures_submitted", "presented"]
    result = {k: data[k] for k in keys if k in data}
    result.update(peak_mib=round(peak / 1048576, 1), us=timings)
    print(name, json.dumps(result), flush=True)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--prebuilt", type=Path)
    parser.add_argument("--out", type=Path, default=Path("target/async-bench"))
    parser.add_argument("--player", type=Path, default=BIN / ("zeus2" + EXE))
    parser.add_argument("--display", choices=["headless", "window", "copy"], nargs="+",
                        default=["headless", "window", "copy"])
    args = parser.parse_args()
    out = args.out.resolve()
    out.mkdir(exist_ok=True, parents=True)
    if not args.prebuilt:
        build(out)
    results = {"bytes": args.player.stat().st_size}
    for display in args.display:
        for mode in (0, 1):
            cart = (args.prebuilt or out) / f"{mode}.zcart"
            results[f"{display}-{mode}"] = run(args.player.resolve(), cart, out, display, mode)
            (out / "summary.json").write_text(json.dumps(results, indent=2) + "\n")


if __name__ == "__main__":
    main()
