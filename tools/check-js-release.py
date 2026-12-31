"""Collect hardware parity evidence on one machine or verify a directory of all three."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import runpy
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
CHECK = HERE / "check-js-target.py"
TARGET = runpy.run_path(str(CHECK))
CHOPPER = HERE / "check-chopper2.py"
SHIPPED = runpy.run_path(str(CHOPPER))["SHA256"]
MACHINES = {("Windows", "amd64"): "windows", ("Linux", "x86_64"): "linux", ("Linux", "aarch64"): "pi"}
DISPLAY = ("automaton", "orrery", "spin", "sprites", "video", "stress")


def require(ok, reason):
    if not ok:
        raise SystemExit(reason)


def digest(path):
    result = hashlib.sha256()
    with path.open("rb") as file:
        for chunk in iter(lambda: file.read(1 << 20), b""):
            result.update(chunk)
    return result.hexdigest()


def compare(player, games):
    """The stationary dial and a scripted turn must match the C implementation."""
    pictures = []
    for controls in ([], ["--input", "0:right,15:"]):
        pair = []
        for name in ("flight", "js-flight"):
            with tempfile.TemporaryDirectory() as folder:
                c = [player, games / (name + ".zcart"), "--headless", "--data", folder, "--ranks", "1",
                     "--frames", "31", "--fixed-step", "33.333333", *controls]
                d = json.loads(subprocess.check_output(c, timeout=50))
                require(d["image_sha256"] and not d["errors"] and not d["error"], f"{name} failed")
                pair.append(d["image_sha256"])
        require(pair[0] == pair[1], "Flight C/JS image mismatch")
        pictures.append(pair[0])
    require(pictures[0] != pictures[1], "Flight did not respond to controls")
    return pictures


def collect(args):
    key = MACHINES.get((platform.system(), platform.machine().lower()))
    require(key, "Unsupported release target")
    if key == "linux":
        require("microsoft" not in platform.release().lower(), "Run on native Linux x64 for release evidence")
    for env in ("SDL_AUDIO_DRIVER", "SDL_VIDEO_DRIVER", "SDL_AUDIODRIVER", "SDL_VIDEODRIVER"):
        require(os.environ.get(env, "").lower() not in ("dummy", "offscreen", "disk"),
                f"Remove {env} override and run with real hardware")
    player = args.player.resolve()
    player_sha256 = digest(player)
    require(digest(args.chopper) == SHIPPED, "Use the shipped Chopper2-v0.2.2.zcart")
    out = args.directory
    out.mkdir(exist_ok=True, parents=True)
    evidence = dict(target=key, player=player_sha256, cartridge=SHIPPED)
    with tempfile.TemporaryDirectory() as temp:
        report = Path(temp) / "run.json"
        cmd = [sys.executable, CHECK, player, "--games", args.games, "--out", report]
        subprocess.run([*cmd, "--tests", args.tests], check=True)
        evidence["functional"] = json.loads(report.read_bytes())
        evidence["flight"] = compare(player, args.games)
        subprocess.run([*cmd, "--window", "--pairs", *DISPLAY], check=True)
        evidence["display"] = json.loads(report.read_bytes())
    subprocess.run([sys.executable, CHOPPER, player, args.previous, args.chopper], check=True)
    evidence["compatibility"] = True
    require(digest(player) == player_sha256, "Player changed during collection")
    verify_target(key, evidence)
    (out / f"{key}.json").write_text(json.dumps(evidence, indent=2) + "\n", encoding="utf8")


def verify_target(key, data):
    require(data["target"] == key and data["player"] and data["cartridge"] == SHIPPED
            and data["compatibility"] and len(set(data["flight"])) == 2, f"{key} compatibility evidence incomplete")
    for mode in ("functional", "display"):
        report = data[mode]
        runs = report["results"]
        require(not report["failures"] and not report["software_gpu"] and not report["copy"]
                and report["seconds"] >= 6 and report["window"] == (mode == "display"),
                f"{key} needs passing hardware {mode} reports")
        pairs = DISPLAY if mode == "display" else TARGET["PAIRS"]
        expected = {prefix + name for name in pairs for prefix in ("", "js-")}
        if mode == "functional":
            expected.update("org.zeus.test." + name for name in TARGET["CASES"])
            expected.add("org.zeus.jsworkers")
        require(expected <= runs.keys(), f"{key} missing {mode} checks {sorted(expected - runs.keys())}")
        for name in expected:
            game = runs[name]
            require(not game["errors"] and not game["error"] and not game["exit_status"]
                    and not game["undeclared_pipelines"], f"{key} {name} failed")
        if mode == "functional":
            texture = runs["texture"]["image_sha256"]
            require(texture and texture == runs["js-texture"]["image_sha256"], f"{key} KTX2 mismatch")
        for name in pairs:
            native, js = runs[name], runs["js-" + name]
            require(native.get("picture") == js.get("picture"), f"{key} {name} picture size mismatch")
            for game in (native, js):
                require(game.get("end_reason") == "seconds", f"{key} {name} ended early")
                if mode == "display":
                    require(game.get("fps", 0) > 0 and game.get("presented", 0) > 0
                            and game.get("refresh_hz", 0) > 0, f"{key} {name} display failed")
                    print(key, name, "JS" if game is js else "native", round(game["fps"], 2),
                          "FPS, p95 (us)", game["interval_p95_us"], "audio underruns", game["audio_underruns"])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--collect", action="store_true")
    for option in ("player", "previous", "chopper", "games", "tests"):
        parser.add_argument("--" + option, type=Path)
    args = parser.parse_args()
    if args.collect:
        if not all([args.player, args.previous, args.chopper, args.games, args.tests]):
            parser.error("--collect needs --player, --previous, --chopper, --games and --tests")
        collect(args)
        return
    hashes = None
    for key in MACHINES.values():
        path = args.directory / (key + ".json")
        require(path.is_file(), f"Release blocked by missing {key} hardware evidence")
        data = json.loads(path.read_bytes())
        verify_target(key, data)
        packed = {k: v["sha256"] for k, v in data["functional"]["results"].items()}
        require(hashes is None or packed == hashes, "Use the same prepacked test cartridges on every machine")
        hashes = packed
    inventory = HERE.parent / "sdk/js/api.json"
    require(inventory.is_file(), "Verify the combined reports from the matching source checkout")
    pending = json.loads(inventory.read_bytes())["nativeOnly"]
    require(not pending, "Release blocked by native-only SDK APIs in " + ", ".join(sorted(pending)))
    print("Hardware checks passed. Review behavior and publish the paired measurements before release.")


if __name__ == "__main__":
    main()
