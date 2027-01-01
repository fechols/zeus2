"""Run prepacked parity checks and compare paired SDK cartridges on a player target."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile

CASES = {"physics": "JS physics OK", "gpu": "JS gpu OK", "scene": "JS scene OK", "services": "JS services OK",
         "audio": "JS audio OK", "reader": "JS reader OK", "turbo": "JS turbo OK 1",
         "graphics": "JS pipeline ready", "media": "JS media OK", "helpers": "Wasm helpers + saves OK"}
PAIRS = ("automaton", "orrery", "spin", "texture", "pixi", "sprites", "video", "tone", "orbit", "flight", "stress")
FIELDS = ("driver", "title", "sha256", "picture", "end_reason", "exit_status", "errors", "error",
          "undeclared_pipelines", "startup_ms", "ready_ms", "play_ms", "elapsed_ms", "frames",
          "presented", "audio_peak", "audio_frames", "audio_underruns", "input_ticks", "input_missed",
          "frame_p50_us", "frame_p95_us", "render_p50_us", "render_p95_us", "fps",
          "refresh_hz", "output", "shared_pictures", "interval_p50_us", "interval_p95_us", "first_image_sha256", "image_sha256")


def play(args, cart, name, smoke, marker=""):
    window = args.window and not smoke
    with tempfile.TemporaryDirectory() as folder:
        report = Path(folder) / "report.json"
        cmd = [args.player.resolve(), cart.resolve(), "--data", folder, "--report", report]
        if not window:
            cmd.extend(["--headless", "--timeout", "50", "--ranks", "2" if name in ("flight", "turbo") else "1"])
        if args.software_gpu:
            cmd.append("--software-gpu")
        if window and args.copy:
            cmd.append("--copy")
        if smoke:
            cmd.extend(["--frames", "6000" if name == "workers" else "100000"])
        else:
            cmd.extend(["--seconds", str(args.seconds)])
        result = subprocess.run(cmd, capture_output=True, timeout=100)
        log = result.stderr.decode("utf8", errors="replace")
        if result.returncode or not report.is_file():
            raise RuntimeError(f"{cart.name} exit {result.returncode}\n{log[-800:]}")
        data = json.loads(report.read_bytes())
        if (data.get("errors") or data.get("error") or data.get("exit_status")
                or data.get("undeclared_pipelines") or marker not in log + data.get("log", "")):
            raise RuntimeError(f"{cart.name} errors={data.get('errors')} undeclared={data.get('undeclared_pipelines')} {data.get('error')}\n{log[-800:]}")
        if smoke:
            if name != "workers" and data["end_reason"] != "game_exit":
                raise RuntimeError(f"{name} failed to exit")
            if name == "reader" and not all("AV1 OK " + f + " 36" in log
                                           for f in ("clip.webm", "clip.ivf", "clip.mp4", "fragment.mp4")):
                raise RuntimeError("Repack with FFmpeg installed to test all four AV1 containers")
            if name == "turbo" and "JS turbo OK 0" not in log:
                raise RuntimeError("Missing Turbo rank zero")
        elif data["end_reason"] != "seconds":
            raise RuntimeError(f"{cart.name} ended early")
        if name in ("tone", "orbit", "audio", "workers", "media"):
            if not window and not data.get("audio_peak", 0) > 0.001:
                raise RuntimeError(f"{cart.name} silent")
        elif name == "physics":
            # This test exercises both simulation dimensions without drawing.
            for dim in (2, 3):
                if f"Physics sample {dim} -1.02083" not in data["log"]:
                    raise RuntimeError(f"{name} missing {dim}D sample")
        elif name not in ("helpers", "services", "turbo", "reader"):
            if not data.get("presented") or (not window and not data.get("image_sha256")):
                raise RuntimeError(f"{cart.name} no frames")
            if not window and name in ("automaton", "orrery", "video", "spin", "sprites", "pixi", "stress"):
                if data.get("first_image_sha256") == data.get("image_sha256"):
                    raise RuntimeError(f"{cart.name} frozen picture")
        if name == "stress" and not window and not data.get("audio_peak", 0) > 0.001:
            raise RuntimeError("Stress audio silent")
        return {k: data[k] for k in FIELDS if k in data}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("player", type=Path)
    parser.add_argument("--tests", type=Path, help="directory from check-js.py --export")
    parser.add_argument("--games", type=Path, help="directory containing native and JS sample pairs")
    parser.add_argument("--pairs", nargs="+", choices=PAIRS, default=PAIRS)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--seconds", type=int, default=6)
    parser.add_argument("--software-gpu", action="store_true")
    parser.add_argument("--copy", action="store_true", help="use display readback in windowed tests")
    parser.add_argument("--window", action="store_true", help="run comparison pairs with the display and audio device")
    args = parser.parse_args()
    if not (args.tests or args.games) or args.seconds < 3:
        parser.error("Provide --tests or --games and allow at least three seconds.")
    runs = []
    if args.tests:
        for name, marker in CASES.items():
            runs.append((name, args.tests / f"org.zeus.test.{name}.zcart", marker))
        runs.append(("workers", args.tests / "org.zeus.jsworkers.zcart", "Worklet running 48000"))
    if args.games:
        for name in args.pairs:
            for prefix in ("", "js-"):
                runs.append((name, args.games / f"{prefix}{name}.zcart", ""))
    output = {"window": args.window, "copy": args.copy, "software_gpu": args.software_gpu, "seconds": args.seconds,
              "results": {}, "failures": {}}
    args.out.parent.mkdir(exist_ok=True, parents=True)
    for name, cart, marker in runs:
        try:
            data = play(args, cart, name, bool(marker), marker)
            output["results"][cart.stem] = data
            print(cart.stem, "passed", data.get("presented"), data.get("frame_p95_us"), flush=True)
        except (RuntimeError, OSError, ValueError, subprocess.TimeoutExpired) as e:
            output["failures"][cart.stem] = str(e)
            print(cart.stem, "FAILED", str(e)[:350], flush=True)
        args.out.write_text(json.dumps(output, indent=2) + "\n", encoding="utf8")
    if output["failures"]:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
