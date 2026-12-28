"""Compare two local Zap builds, alternating the order in each pair.

Pass --players OLD NEW with --game FIXED.zcart and/or --physics PHYSICS.zcart.
Pass --benches OLD NEW with --module MAIN.wasm and/or --kernels KERNELS.wasm.
Use an empty --out directory. Windowed tests require psutil and a visible desktop.
"""
import argparse
import json
import os
from pathlib import Path
import re
from statistics import geometric_mean, median
import subprocess
import tempfile
import time


def thread_info(tid, cycles=False):
    if os.name != "nt":
        return None if cycles else Path(f"/proc/{tid}/comm").read_text().strip()
    import ctypes as c
    kernel = c.windll.kernel32
    kernel.OpenThread.restype = c.c_void_p
    handle = kernel.OpenThread(0x0800, False, tid)  # THREAD_QUERY_LIMITED_INFORMATION
    if not handle:
        return None
    try:
        if cycles:
            count = c.c_uint64()
            if kernel.QueryThreadCycleTime(c.c_void_p(handle), c.byref(count)):
                return count.value
            return None
        name = c.c_wchar_p()
        if kernel.GetThreadDescription(c.c_void_p(handle), c.byref(name)) >= 0:
            try:
                return name.value
            finally:
                kernel.LocalFree(name)
    finally:
        kernel.CloseHandle(c.c_void_p(handle))


def sample_rank(job, timeout):
    """Sample the game worker, leaving the sandbox and player unchanged."""
    import psutil
    parent = psutil.Process(job.pid)
    worker = tid = None
    samples = []
    end = time.monotonic() + timeout
    while job.poll() is None:
        if time.monotonic() > end:
            raise subprocess.TimeoutExpired(job.args, timeout)
        try:
            for child in [worker] if worker else parent.children():
                for t in child.threads():
                    if tid is None and thread_info(t.id) == "rank 1":
                        worker, tid = child, t.id
                    if t.id == tid:
                        cycles = thread_info(t.id, cycles=True)
                        if os.name != "nt" or cycles is not None:
                            samples.append((time.monotonic(), t.user_time + t.system_time, cycles))
                        break
        except (psutil.NoSuchProcess, FileNotFoundError, ProcessLookupError):
            pass
        time.sleep(0.05)
    return samples


def play(args, case, player, prefix):
    window = case == "game"
    cart = args.physics if case == "physics" else args.game
    report = prefix.with_suffix(".json")
    log = prefix.with_suffix(".log")
    with tempfile.TemporaryDirectory() as root, log.open("wb") as output:
        cmd = [player, cart, "--data", root, "--report", report]
        if window:
            cmd.extend(["--seconds", str(args.seconds)])
            if args.copy:
                cmd.append("--copy")
        else:
            cmd.extend(["--headless", "--dev-saves"])
            if case == "headless":
                cmd.extend(["--frames", "900", "--fixed-step", str(1000 / 60)])
        with subprocess.Popen(cmd, stdout=output, stderr=output) as job:
            try:
                if window:
                    samples = sample_rank(job, args.seconds + 90)
                if job.wait(timeout=300):
                    raise RuntimeError(f"player failed, see {log}")
            finally:
                if job.poll() is None:
                    job.kill()
    data = json.loads(report.read_bytes())
    text = log.read_text(encoding="utf8", errors="replace")
    if data["exit_status"] or data["error"] or data["errors"] or data["undeclared_pipelines"]:
        raise RuntimeError(f"invalid run, see {report}")
    if case == "physics":
        # Headless output also echoes the JSON report, including its log.
        scenes = re.findall(r"Rapier3D \d+ samples, mean (\d+) us", data["log"])
        if len(scenes) != 3 or "Rapier flight and traffic checks passed" not in data["log"]:
            raise RuntimeError(f"physics failed, see {log}")
        return {f"scene{i}_us": int(t) for i, t in enumerate(scenes)}
    mode = re.search(r"fixed quality (standard|reduced) height 720 Bicubic", text)
    if not mode or "benchmark geometry limit" in text or not data["presented"] or data["startup"]["ranks"] < 2:
        raise RuntimeError(f"expected a fixed, complete scene, see {log}")
    if not window:
        if data["end_reason"] != "frames":
            raise RuntimeError(f"incomplete headless run, see {report}")
        return {k: data[k] for k in ("frame_p50_us", "frame_p95_us", "play_ms",
                                     "display_read_p50_us", "render_p50_us", "presented")}
    if data["end_reason"] != "seconds" or data["seconds"] <= 0 or not samples:
        raise RuntimeError(f"no measured flight or rank 1 samples, see {log}")
    # Work backwards from the last observation before the worker exited.
    # Normalize the sampled CPU rate by fresh frames per second.
    last, cpu, cycles = samples[-1]
    start, initial, first_cycles = min(samples, key=lambda s: abs(s[0] - (last - data["seconds"])))
    if last - start < 0.95 * data["seconds"] or cpu <= initial:
        raise RuntimeError(f"incomplete render-thread samples, see {log}")
    metrics = {k: data[k] for k in ("interval_p50_us", "interval_p95_us", "interval_p99_us",
               "fps", "render_p50_us", "readback_p50_us", "upload_p50_us", "present_p50_us",
               "presented", "audio_underruns", "input_missed")}
    pictures = (last - start) * data["fps"]
    metrics["cpu_us_per_picture"] = 1e6 * (cpu - initial) / pictures
    if cycles is not None:
        metrics["cycles_per_picture"] = (cycles - first_cycles) / pictures
    return metrics


def bench(args, case, binary, prefix):
    if case == "compile":
        raw = subprocess.check_output([binary, "--compile", args.module, "--interruptible"], text=True)
        prefix.with_suffix(".log").write_text(raw, encoding="utf8")
        return {"ms": float(re.search(r"compiled in ([\d.]+)", raw)[1]),
                "bytes": int(re.search(r"(\d+) bytes of native", raw)[1])}
    report = prefix.with_suffix(".json")
    reference = ["--native", args.native] if args.native else ["--no-native"]
    subprocess.run([binary, "--wasm", args.kernels, "--json", report, *reference],
                   check=True, stdout=subprocess.DEVNULL)
    timings = {k: row["zap_ns"] for k, row in json.loads(report.read_bytes())["kernels"].items()}
    return dict(timings, mean=geometric_mean(timings.values()),
                without_interp=geometric_mean(v for k, v in timings.items() if k != "interp"))


def compare(args, case, binaries, count):
    pairs = []
    identity = None
    for i in range(args.pairs or count):
        row = {}
        for index in (0, 1) if i % 2 == 0 else (1, 0):
            side = ("old", "new")[index]
            prefix = args.out / f"{case}-{i}-{side}"
            run = bench if case in ("compile", "kernels") else play
            row[side] = run(args, case, binaries[index], prefix)
            if case == "game":
                data = json.loads(prefix.with_suffix(".json").read_bytes())
                current = (data["driver"], data["picture"], data["output"], data["refresh_hz"],
                           data["startup"]["ranks"], bool(data["shared_pictures"]))
                if identity is not None and identity != current:
                    raise RuntimeError(f"presentation or rank count changed at {prefix}")
                identity = current
            print(prefix.name, row[side], flush=True)
        pairs.append(row)
    stats = {}
    for key in pairs[0]["old"]:
        values = [(p["old"][key], p["new"][key]) for p in pairs]
        stats[key] = {"old": median(x for x, y in values), "new": median(y for x, y in values),
                      "lower": sum(y < x for x, y in values),
                      "ratio": median(y / x for x, y in values) if all(x for x, y in values) else None}
    return {"pairs": pairs, "summary": stats}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True)
    for name in ("players", "benches"):
        parser.add_argument("--" + name, type=Path, nargs=2, metavar=("OLD", "NEW"))
    for name in ("game", "physics", "module", "kernels", "native"):
        parser.add_argument("--" + name, type=Path)
    parser.add_argument("--seconds", type=int, default=30)
    parser.add_argument("--pairs", type=int, help="override pair count for every selected case")
    parser.add_argument("--headless", action="store_true", help="replace the windowed run with 900 steps")
    parser.add_argument("--copy", action="store_true", help="force copied windowed pictures")
    args = parser.parse_args()
    if args.seconds < 5 or args.pairs is not None and args.pairs < 1 or args.copy and args.headless:
        parser.error("invalid duration, pair count or presentation mode")
    cases = [("headless" if args.headless else "game", args.game, args.players, 7),
             ("physics", args.physics, args.players, 5), ("compile", args.module, args.benches, 11),
             ("kernels", args.kernels, args.benches, 5)]
    selected = [(case, bins, count) for case, path, bins, count in cases if path]
    if not selected or not all(bins for case, bins, count in selected):
        parser.error("specify each workload and its pair of players or benches")
    args.out.mkdir(parents=True, exist_ok=True)
    if any(args.out.iterdir()):
        parser.error("--out must be empty")
    results = {"options": vars(args)}
    for case, bins, count in selected:
        results[case] = compare(args, case, [b.resolve() for b in bins], count)
        print(case, results[case]["summary"], flush=True)
        if "game" in results and "kernels" in results:
            game = results["game"]["summary"]
            cost = geometric_mean(game[k]["ratio"] for k in ("interval_p95_us", "cpu_us_per_picture"))
            results["relative_time"] = geometric_mean([cost, results["kernels"]["summary"]["mean"]["ratio"]])
        (args.out / "summary.json").write_text(json.dumps(results, indent=2, default=str), encoding="utf8")


if __name__ == "__main__":
    main()
