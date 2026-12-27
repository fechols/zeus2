"""Compare release builds with the same Stress cartridge on the target machine."""
import argparse
import json
from pathlib import Path
import shutil
from statistics import median
import subprocess
import tempfile
import time


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for flag in ("s", "cart", "output"):
        parser.add_argument("--" + flag, type=Path, required=True)
    compare = parser.add_mutually_exclusive_group(required=True)
    compare.add_argument("--z", type=Path)
    compare.add_argument("--baseline", type=Path, help="compare a previous release against --s")
    parser.add_argument("--o2", type=Path, help="include the optional -O2 comparison")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--frames", type=int, default=120)
    mode.add_argument("--seconds", type=int, help="measure windowed play instead of headless throughput")
    parser.add_argument("--fixed-step", type=float, help="use fixed frame times (ms) and compare final images")
    parser.add_argument("--display-refresh", action="store_true", help="use display-synchronized presentation in temporary windowed settings")
    parser.add_argument("--stage", type=Path, help="copy the winning executable here")
    args = parser.parse_args()
    if args.display_refresh and not args.seconds:
        parser.error("--display-refresh requires --seconds")
    if args.fixed_step is not None and (args.seconds is not None or not 0 < args.fixed_step < float("inf")):
        parser.error("--fixed-step requires a positive finite interval and headless play")
    candidates = {"s": args.s.resolve()}
    if args.baseline:
        candidates["baseline"] = args.baseline.resolve()
    else:
        candidates["z"] = args.z.resolve()
    def label(opt):
        return opt if opt == "baseline" else "-O" + opt
    if args.o2:
        candidates["2"] = args.o2.resolve()
    if args.frames < 2 or (args.seconds is not None and args.seconds <= 2):
        parser.error("Use at least two frames or more than two seconds.")
    samples = {opt: [] for opt in candidates}
    results = {"samples": samples, "builds": {}}
    if args.seconds:
        results["seconds"] = args.seconds
        results["display_refresh"] = args.display_refresh
        options = ["--seconds", str(args.seconds)]
        metrics = ("fps", "interval_p50_us", "interval_p95_us", "render_p50_us",
                   "readback_p50_us", "upload_p50_us", "audio_underruns")
        identity = ("driver", "picture", "output")
    else:
        results["frames"] = args.frames
        options = ["--headless", "--frames", str(args.frames)]
        metrics = ("startup_ms", "elapsed_ms", "frame_p50_us", "frame_p95_us")
        identity = ("driver", "sha256", "first_image_sha256")
        if args.fixed_step is not None:
            results["fixed_step_ms"] = args.fixed_step
            options += ["--fixed-step", str(args.fixed_step), "--dev-saves"]
            identity += ("image_sha256",)
    order = list(candidates)
    results["order"] = []
    for binary in candidates.values():
        if binary.suffix == ".exe" and binary.stat().st_size > 30_000_000:
            parser.error(f"{binary} exceeds 30,000,000 bytes")
    with tempfile.TemporaryDirectory() as tmp:
        report = Path(tmp) / "report.json"
        if args.display_refresh:
            for opt, binary in candidates.items():
                root = Path(tmp) / opt
                subprocess.run([binary, args.cart.resolve(), "--headless", "--frames", "2", "--data", root],
                               check=True, timeout=90, stdout=subprocess.DEVNULL)
                from checked_zstd import read_json, write_json
                path = root / "library.json.zst"
                settings = read_json(path)
                settings["console"]["fps"] = 0
                write_json(path, settings)
        for trial in range(6):
            results["order"].append("".join(order))
            for opt in order:
                report.unlink(missing_ok=True)
                start = time.perf_counter()
                # Read to EOF so wait(timeout) polling cannot quantize short launches.
                subprocess.run([candidates[opt], args.cart.resolve(), *options,
                                "--data", Path(tmp) / opt, "--report", report],
                               check=True, timeout=300, stdout=subprocess.PIPE)
                wall = (time.perf_counter() - start) * 1000
                run = json.loads(report.read_text(encoding="utf-8"))
                failed = run["errors"] or run["undeclared_pipelines"] or not run["presented"]
                if not args.seconds:
                    failed |= (run["presented"] != args.frames or not run["first_image_sha256"] or
                               not run["audio_frames"] or not run["audio_peak"] or
                               (args.fixed_step is not None and not run["image_sha256"]))
                if failed:
                    raise SystemExit(f"Stress run failed for {label(opt)} {run}")
                for key in identity:
                    if results.setdefault(key, run[key]) != run[key]:
                        raise SystemExit(f"Stress runs disagree on {key}")
                if trial:  # exclude one warm-up per binary
                    item = {k: run[k] for k in metrics}
                    item["wall_ms"] = round(wall, 2)
                    samples[opt].append(item)
            order = order[1:] + order[:1]

    for opt, runs in samples.items():
        stats = {key: median(run[key] for run in runs) for key in runs[0]}
        stats["bytes"] = candidates[opt].stat().st_size
        results["builds"][opt] = stats
        print(label(opt), stats)

    def score(opt):
        stats = results["builds"][opt]
        return (-stats["fps"] if args.seconds else stats["elapsed_ms"], stats["bytes"])

    winner = min(candidates, key=score)
    results["winner"] = winner
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(results, indent=2) + "\n", encoding="utf-8")
    if args.stage:
        args.stage.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(candidates[winner], args.stage)
    print(f"Selected {label(winner)} on {results['driver']}")


if __name__ == "__main__":
    main()
