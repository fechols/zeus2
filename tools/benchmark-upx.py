"""Prepare a UPX sweep on a build host and time the actual players on a Pi 5."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import random
import select
import shutil
from statistics import median
import subprocess
import time


def variants():
    yield "default", []
    yield "fast", ["--fast"]
    yield "lzma", ["--lzma"]
    for method in ("nrv2b", "nrv2d", "nrv2e"):
        for level in [f"-{i}" for i in range(1, 10)] + ["--best"]:
            for label, arg in (("none", "--no-filter"), ("52", "--filter=82"), ("53", "--filter=83")):
                yield f"{method}-{level.lstrip('-')}-{label}", ["--" + method, level, arg]


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def prepare(source, folder, jobs):
    import player_upx

    with source.open("rb") as f:
        header = f.read(20)
    if header[:6] != b"\x7fELF\x02\x01" or header[18:] != b"\xb7\0":
        raise SystemExit("Expected the unpacked AArch64 Linux player")
    exe = player_upx.tool()
    folder.mkdir(parents=True, exist_ok=True)
    raw = folder / "raw"
    shutil.copy2(source, raw)
    builds = {"raw": {"bytes": raw.stat().st_size, "sha256": digest(raw)}}

    def generate(item):
        name, flags = item
        path = folder / name
        player_upx.pack(exe, raw, path, flags)
        return name, {"flags": flags, "bytes": path.stat().st_size, "sha256": digest(path)}

    with ThreadPoolExecutor(max_workers=jobs) as pool:
        builds.update(pool.map(generate, variants()))
    manifest = {"upx": player_upx.VERSION, "builds": builds}
    (folder / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    print(f"Prepared {len(builds)} players in {folder}")


def launch(path, version):
    # Measure through the stub and dynamic loader, stopping before process teardown.
    start = time.perf_counter_ns()
    with subprocess.Popen([path, "--version"], stdout=subprocess.PIPE, bufsize=0) as child:
        try:
            if not select.select([child.stdout], [], [], 10)[0]:
                raise SystemExit(f"{path} timed out")
            first = child.stdout.read(1)
            elapsed = time.perf_counter_ns() - start
            rest, _ = child.communicate(timeout=10)
        finally:
            if child.poll() is None:
                child.kill()
    if child.returncode or first + rest != version:
        raise SystemExit(f"{path} failed --version (exit {child.returncode})")
    return elapsed


def summary(rounds, name):
    times = [trial[name] for trial in rounds]
    deltas = sorted(trial[name] - trial["raw"] for trial in rounds)
    return {"median_ms": median(times) / 1e6, "overhead_ms": median(deltas) / 1e6,
            "p95_overhead_ms": deltas[math.ceil(0.95 * len(deltas)) - 1] / 1e6}


def rank(stats, builds):
    def key(name):
        row = stats[name]
        return round(row["overhead_ms"], 1), row["p95_overhead_ms"], builds[name]["bytes"]
    return sorted((name for name in stats if name != "raw"), key=key)


def measure(folder, output, core):
    results = json.loads((folder / "manifest.json").read_text(encoding="utf-8"))
    builds = results["builds"]
    for name, info in builds.items():
        if digest(folder / name) != info["sha256"]:
            raise SystemExit(f"Changed player: {name}")
    os.sched_setaffinity(0, {core})
    cpu = Path(f"/sys/devices/system/cpu/cpu{core}/cpufreq")
    temp = Path("/sys/class/thermal/thermal_zone0/temp")
    results["machine"] = {
        "model": Path("/proc/device-tree/model").read_text().rstrip("\0"),
        "os": platform.freedesktop_os_release()["PRETTY_NAME"], "kernel": platform.release(),
        "arch": platform.machine(), "page_size": os.sysconf("SC_PAGE_SIZE"),
        "core": core, "governor": (cpu / "scaling_governor").read_text().strip(),
        "max_khz": int((cpu / "scaling_max_freq").read_text()),
    }
    version = subprocess.check_output([folder / "raw", "--version"], timeout=10)
    if not version.startswith(b"zeus2 "):
        raise SystemExit("Unexpected player version")
    results["player"] = version.decode().strip()
    rng = random.Random(5)
    results["warmups"] = 3
    output.parent.mkdir(parents=True, exist_ok=True)

    def throttled():
        return subprocess.check_output(["vcgencmd", "get_throttled"], text=True).strip()

    def trial(names, stage, count):
        rounds, conditions = [], []
        before = throttled()
        for i in range(-results["warmups"], count):
            rng.shuffle(names)
            samples = {name: launch(folder / name, version) for name in names}
            if i >= 0:
                rounds.append(samples)
                conditions.append({"khz": int((cpu / "scaling_cur_freq").read_text()),
                                   "celsius": int(temp.read_text()) / 1000})
            if i == 0 or (i > 0 and (i + 1) % 5 == 0):
                print(f"{stage}: {i + 1}/{count}", flush=True)
        stats = {name: summary(rounds, name) for name in names}
        order = rank(stats, builds)
        results[stage] = {"rounds_ns": rounds, "conditions": conditions,
                          "power": [before, throttled()], "stats": stats, "ranking": order}
        for name in order[:3]:
            print(name, stats[name], builds[name]["bytes"], flush=True)
        output.write_text(json.dumps(results, indent=2) + "\n", encoding="utf-8")
        return order

    best = trial(list(builds), "sweep", 20)[:3]
    winner = trial(["raw", *best], "final", 100)[0]
    results["winner"] = winner
    output.write_text(json.dumps(results, indent=2) + "\n", encoding="utf-8")
    print("Fastest", winner, builds[winner]["flags"])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_subparsers(dest="mode", required=True)
    build = modes.add_parser("prepare", help="pack copies of an audited Pi player")
    build.add_argument("player", type=Path)
    build.add_argument("folder", type=Path)
    build.add_argument("--jobs", type=int, default=2)
    run = modes.add_parser("measure", help="run locally on a Raspberry Pi 5")
    run.add_argument("folder", type=Path)
    run.add_argument("output", type=Path)
    run.add_argument("--core", type=int, default=3)
    args = parser.parse_args()
    if args.mode == "prepare":
        prepare(args.player.resolve(), args.folder.resolve(), args.jobs)
    else:
        measure(args.folder.resolve(), args.output, args.core)


if __name__ == "__main__":
    main()
