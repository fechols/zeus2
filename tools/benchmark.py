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
    mode.add_argument("--seconds", type=int, help="measure playback on the display")
    mode.add_argument("--headless-seconds", type=int, help="time asynchronous games that skip frames while workers run")
    parser.add_argument("--fixed-step", type=float, help="use fixed frame times (ms) and compare final images")
    parser.add_argument("--fullscreen", action="store_true", help="use fullscreen for timed display comparisons")
    parser.add_argument("--display-refresh", action="store_true", help="synchronize playback with the display using temporary settings")
    parser.add_argument("--stage", type=Path, help="copy the winning executable here")
    args = parser.parse_args()
    if (args.display_refresh or args.fullscreen) and not args.seconds:
        parser.error("--display-refresh and --fullscreen require --seconds")
    if args.fixed_step is not None and (args.seconds or args.headless_seconds or not 0 < args.fixed_step < float("inf")):
        parser.error("--fixed-step requires a positive finite interval and a fixed number of frames")
    candidates = {"s": args.s.resolve()}
    if args.baseline:
        candidates["baseline"] = args.baseline.resolve()
    else:
        candidates["z"] = args.z.resolve()
    def label(opt):
        return opt if opt == "baseline" else "-O" + opt
    if args.o2:
        candidates["2"] = args.o2.resolve()
    if args.frames < 2 or any(n is not None and n <= 2 for n in (args.seconds, args.headless_seconds)):
        parser.error("Use at least two frames or more than two seconds.")
    samples = {opt: [] for opt in candidates}
    results = {"samples": samples, "builds": {}}
    if args.seconds:
        results["seconds"] = args.seconds
        results["display_refresh"] = args.display_refresh
        options = ["--seconds", str(args.seconds)]
        results["fullscreen"] = args.fullscreen
        if args.fullscreen:
            options.append("--fullscreen")
        metrics = ("fps", "interval_p50_us", "interval_p95_us", "render_p50_us",
                   "readback_p50_us", "upload_p50_us", "audio_underruns")
        identity = ("driver", "picture", "output")
    elif args.headless_seconds:
        results["headless_seconds"] = args.headless_seconds
        options = ["--headless", "--seconds", str(args.headless_seconds)]
        metrics = ("startup_ms", "play_ms", "presented", "fps", "frame_p50_us", "frame_p95_us")
        identity = ("driver", "sha256", "picture")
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
        if binary.suffix == ".exe" and binary.stat().st_size > 69_000_000:
            parser.error(f"{binary} exceeds 69,000,000 bytes")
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
                if args.fullscreen:
                    print(args.cart.name, f"round {trial}" if trial else "warmup", label(opt), flush=True)
                start = time.perf_counter()
                # Read to EOF so wait(timeout) polling cannot quantize short launches.
                subprocess.run([candidates[opt], args.cart.resolve(), *options,
                                "--data", Path(tmp) / opt, "--report", report],
                               check=True, timeout=300, stdout=subprocess.PIPE)
                wall = (time.perf_counter() - start) * 1000
                run = json.loads(report.read_text(encoding="utf-8"))
                failed = run["errors"] or run["undeclared_pipelines"] or not run["presented"]
                if args.seconds:
                    failed |= run["end_reason"] != "seconds" or (args.fullscreen and not run["fullscreen"])
                else:
                    failed |= not run["first_image_sha256"] or not run["audio_frames"] or not run["audio_peak"]
                    if args.headless_seconds:
                        # A tick spent waiting for a worker can produce no image.
                        # Count only completed pictures over actual play time.
                        failed |= (run["end_reason"] != "seconds" or not run["play_ms"] or
                                   not run["image_sha256"] or run["image_sha256"] == run["first_image_sha256"])
                        run["fps"] = 1000 * run["presented"] / max(1, run["play_ms"])
                    else:
                        failed |= (run["presented"] != args.frames or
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
        return (-stats["fps"] if args.seconds or args.headless_seconds else stats["elapsed_ms"], stats["bytes"])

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
