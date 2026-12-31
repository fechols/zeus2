"""Exercise every JS edition built by sdk/js/examples.py on a clean profile."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
PLAYER = Path(os.getenv("ZEUS_PLAYER", Path(os.getenv("ZEUS_BIN", ROOT / "target/checks")) / "zeus2"))
PICTURE = {"automaton", "orrery", "flight", "fxaa", "pixi", "spin", "sprites", "stress", "texture", "vectors", "video"}


def check(args):
    def run(name, *options):
        cmd = [args.player, args.games / f"js-{name}.zcart", "--headless", "--timeout", "30",
               "--data", folder, "--ranks", "2" if name == "flight" else "1", *options]
        if args.software_gpu:
            cmd.append("--software-gpu")
        result = subprocess.run(cmd, capture_output=True, timeout=60)
        if result.returncode:
            raise RuntimeError(f"{name} failed\n{result.stderr.decode(errors='replace')[-900:]}")
        d = json.loads(result.stdout)
        if (d["errors"] or d["error"] or d["exit_status"] or d["undeclared_pipelines"] or
                d["end_reason"] not in ("frames", "seconds", "game_exit")):
            raise RuntimeError(d)
        if name in PICTURE and not (d["image_sha256"] and d["presented"]):
            raise RuntimeError(f"{name} did not present")
        if name in ("automaton", "orrery") and d["first_image_sha256"] == d["image_sha256"]:
            raise RuntimeError(f"{name} animation did not advance")
        if name in ("tone", "orbit", "stress") and d["audio_peak"] <= 0.001:
            raise RuntimeError(f"{name} silent")
        if name in ("hello", "compress") and d["end_reason"] != "game_exit":
            raise RuntimeError(f"{name} did not finish")
        return d

    with tempfile.TemporaryDirectory() as folder:
        for script in sorted((ROOT / "sdk/examples").glob("*/main.js")):
            name = script.parent.name
            # Decoders, worklets and Workers use wall time independently of RAF.
            if name in ("stress", "video", "tone", "orbit", "flight", "input"):
                info = run(name, "--seconds", "1.5")
            else:
                info = run(name, "--frames", "120", "--fixed-step", "16.666667")
            if name == "save":
                second = run(name, "--seconds", "0.5")
                if "Run 2" not in second["log"]:
                    raise RuntimeError("Save did not persist")
            print(name, "passed", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--player", type=Path, default=PLAYER)
    parser.add_argument("--games", type=Path, default=ROOT / "target/games")
    parser.add_argument("--software-gpu", action="store_true")
    check(parser.parse_args())
