"""Exercise packed SDK examples on this machine or a cross-build target."""

import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
from checked_zstd import frames, read_cart, write_cart, read_json, write_json


def check(ok, message):
    if not ok:
        raise RuntimeError(message)


def variant(source, destination, changes):
    # Use a second Zstd implementation so the packer and loader cannot mask each other's errors.
    files = read_cart(source)
    files.update(changes)
    write_cart(destination, files)


def check_save_menu(player, cart, data, digest):
    """Drive the actual confirmation dialog and its background worker."""
    shelf = data / "games"
    shelf.mkdir()
    (shelf / "save.zcart").write_bytes(cart.read_bytes())
    local = data / "saves" / "0" / (digest + ".zst")
    undo = local.with_suffix(".undo.zst")

    def payload():
        blob, = local.with_suffix(".files").glob("*.zst")
        return b"".join(frames(blob.read_bytes()))

    def choose(answer):
        env = dict(os.environ, SDL_VIDEO_DRIVER="dummy", SDL_RENDER_DRIVER="software", SDL_AUDIO_DRIVER="dummy")
        # Up wraps to the last action, Delete or Bring back previous saves.
        # The script closes promptly to exercise shutdown with a pending job.
        result = subprocess.run(
            [player, "--copy", "--data", data, "--games", shelf,
             "--shell-script", "wait:1500 more up ok " + answer],
            capture_output=True, timeout=30, env=env,
        )
        check(result.returncode == 0, result.stderr.decode(errors="replace"))

    original = payload()
    choose("back")
    check(local.exists() and not undo.exists() and payload() == original, "Cancel changed the save")
    choose("down ok")
    check(undo.exists() and not local.exists(), "Delete did not keep an undo copy")
    choose("down ok")
    check(local.exists() and not undo.exists() and payload() == original, "Undo changed the save")


def exercise(player, carts, root):
    def run(name, *flags, data="local", failure=None, window=False):
        report = root / (data + ".json")
        report.unlink(missing_ok=True)
        path = name if isinstance(name, Path) else carts / (name + ".zcart")
        env = os.environ.copy()
        if window:
            env.update(SDL_VIDEO_DRIVER="dummy", SDL_RENDER_DRIVER="software", SDL_AUDIO_DRIVER="dummy")
        result = subprocess.run(
            [player, path, "--copy" if window else "--headless", "--data", root / data,
             "--frames", "20", "--report", report, *flags],
            capture_output=True, timeout=110, env=env,
        )
        log = (result.stdout + result.stderr).decode(errors="replace")
        check(report.exists(), f"{name} produced no report\n{log}")
        r = json.loads(report.read_text(encoding="utf-8"))
        check(json.loads(result.stdout) == r, log)
        check(r["exit_status"] == result.returncode, log)
        if failure:
            check(result.returncode != 0 and r["end_reason"] == "failure"
                  and failure in r["error"], log)
        else:
            check(result.returncode == 0 and not r["error"] and r["errors"] == 0, log)
            check(r["startup"]["compile_us"] > 0, log)
            check(r["ready_ms"] >= 0 and r["play_ms"] >= 0, log)
            if not window:
                check(r["frames"] > 0 and r["elapsed_ms"] >= r["play_ms"], log)
                if "--fixed-step" in flags:
                    check(r["fixed_step_ms"] == float(flags[flags.index("--fixed-step") + 1]), log)
        return r, log

    for game in ("hello", "save", "input", "compress", "tone", "orbit", "spin", "fxaa", "texture", "video", "stress", "vectors", "orrery", "automaton", "pixi", "sprites"):
        assets = read_cart(carts / (game + ".zcart"))
        meta = json.loads(assets["manifest.json"])
        check(meta["version"] == 3, f"{game} needs a v3 manifest")
        for name in meta.get("textures", {}):
            check(assets[name][44:48] == bytes(4), f"{name} has nested compression")
        flags = []
        if game == "input":
            flags = ["--test-input"]
        if game == "video":
            flags = ["--frames", "230", "--input", "30:right,31:,45:a,46:,55:a,56:"]
        if game in ("tone", "orbit", "stress"):
            flags = ["--seconds", "0.4"]
        else:
            flags += ["--fixed-step", "16.666667"]
        r, log = run(game, *flags)
        check(r["undeclared_pipelines"] == 0, log)
        if game in ("spin", "fxaa", "stress", "texture", "video", "vectors", "orrery", "automaton", "pixi", "sprites"):
            image = r["first_image_sha256"]
            check(image and r["presented"] > 1 and r["image_sha256"], log)
            if game != "texture":
                check(image != r["image_sha256"], f"{game} did not animate")
        if game in ("tone", "orbit", "stress"):
            check(r["audio_frames"] > 0 and 0 < r["audio_peak"] <= 1, log)
        if game == "input":
            check("effect: pad 0" in log and "pointerdown touch" in log and "pointerdown pen" in log, log)
            for point in ("100,25", "320,180", "160,115"):
                check(f"at {point} moved 0,0" in log, log)
        if game in ("automaton", "pixi", "sprites"):
            check("for C++ running" in log, log)
        if game == "compress":
            check("compression: all well" in log, log)
        if game == "save":
            check("played 1 times" in log and "saved on pagehide: yes" in log, log)
            check_save_menu(player, carts / "save.zcart", root / "local", r["sha256"])
            # The second run reads what the first one wrote as it closed.
            _, log = run(game, *flags)
            check("played 2 times" in log, log)
        if game == "hello":
            check("frame 1 at 0.0 ms" in log and r["end_reason"] == "game_exit", log)
        print(f"{game} passed", flush=True)

    _, log = run("pixi-test", "--fixed-step", "16.666667")
    check("PixiJS checks passed in C++" in log, log)
    print("PixiJS layer in C++ passed", flush=True)

    for monitor, width in (("1024x768", 1280), ("3440x1440", 1720), ("5120x1440", 2560)):
        r, log = run("spin", "--display-size", monitor)
        check(r["picture"] == [width, 720] and r["scaling"] == "bilinear", log)
    # An existing cartridge gets 16:9 until it opts in. A narrower game cap
    # and a fixed game height take priority over the simulated display.
    files = read_cart(carts / "spin.zcart")
    meta = json.loads(files["manifest.json"])
    del meta["maxAspectRatio"], meta["renderHeight"]
    shaped = root / "shaped.zcart"
    for extra, display, expected in (
        ({}, "5120x1440", [1280, 720]),
        ({"maxAspectRatio": "43:18", "renderHeight": 360}, "5120x1440", [860, 360]),
        ({"aspectRatio": "43:18", "renderHeight": 360}, "1920x1080", [860, 360]),
    ):
        files["manifest.json"] = json.dumps({**meta, **extra}).encode()
        write_cart(shaped, files)
        r, log = run(shaped, "--display-size", display, "--dev-saves")
        check(r["picture"] == expected, log)

    # Compare the same tick with and without FXAA. Cycle point -> bilinear
    # -> bicubic -> FSR1 using the game's own controls.
    images = set()
    for buttons, scaling in (("2:", "point"), ("2:a,5:", "point"), ("2:a+y,5:,8:a+y,11:,14:y,16:", "fsr1")):
        r, log = run("fxaa", "--fixed-step", "16", "--display-size", "3440x1440", "--input", buttons)
        check(r["picture"] == [860, 360] and r["scaling"] == scaling, log)
        images.add(r["image_sha256"])
    check(len(images) == 3, "The FXAA comparison did not change")
    print("Display simulation, game caps and FXAA controls passed", flush=True)

    # Replay the same half-second deflection. The physics consumes 121
    # ticks by t=1s, even when a single rank draws only every fourth tick.
    images = set()
    for fps in (30, 60, 120):
        r, log = run("flight", "--ranks", "1", "--frames", str(fps + 1),
                     "--input", f"0:right,{fps // 2}:", "--fixed-step", str(1000 / fps))
        check(r["input_ticks"] == 121 and r["presented"] == fps + 1, log)
        check(r["image_sha256"] and r["image_sha256"] != r["first_image_sha256"], log)
        images.add(r["image_sha256"])
    check(len(images) == 1, "Flight control integration depends on frame rate")
    r, log = run("flight", "--ranks", "4", "--fixed-step", "16.666667")
    check(r["presented"] == 20 and ("rendering on rank 1" in log or "rank 0 of 1" in log), log)
    ordinary = root / "ordinary.zcart"
    meta = json.loads(read_cart(carts / "flight.zcart")["manifest.json"])
    del meta["turbo"]
    variant(carts / "flight.zcart", ordinary, {"manifest.json": json.dumps(meta).encode()})
    r, log = run(ordinary, "--frames", "31", "--input", "0:right,15:", "--fixed-step", str(1000 / 30))
    check(r["input_ticks"] == 121 and r["image_sha256"] in images, log)
    check(r["startup"]["ranks"] == 1, log)
    budget = r["startup"]["ram_budget_bytes"]
    print("Flight passed at 30, 60 and 120 FPS and as an ordinary cart", flush=True)

    r, log = run("turbo", "--ranks", "4", "--test-input", "--fixed-step", "16.666667", "--timeout", "10")
    ranks = r["startup"]["ranks"]
    check(budget == r["startup"]["ram_budget_bytes"] and budget > 0, log)
    check(1 <= ranks <= 4 and f"rank {ranks-1} paced independently" in log, log)
    for i in range(ranks):
        check(f"pagehide rank {i} keys 3 touch 1 pen 1" in log, log)
        result = "errors 1 results 3" if i == ranks - 1 else "errors 0 results 0"
        check(f"devices rank {i} sensors 1/1 lock 2 {result}" in log, log)
    r, log = run("turbo", "--ranks", "4", "--test-input", "--seconds", "0.6", "--timeout", "10")
    check(f"audio ended on rank {min(1, ranks - 1)}" in log and r["audio_frames"] > 0, log)
    print(f"Turbo passed on {ranks} rank(s)", flush=True)

    cart = carts / "console.zcart"
    recorded = root / "pipelines.bin"
    for count in range(2):
        r, log = run(cart, "--seconds", "0.4", "--record-pipelines", recorded)
        check(f"saved {count}" in log and f"pagehide {count+1}" in log, log)
        check("compute ok" in log and r["undeclared_pipelines"] == 1, log)
        check(r["presented"] == 0 and r["end_reason"] == "seconds", log)
    # New bytes with the same ID must have private saves. Replaying the
    # recorded recipe should avoid the first run's late pipeline.
    files = read_cart(cart)
    manifest = json.loads(files["manifest.json"])
    shader = files["answer.spv"]
    manifest["pipelines"] = "pipelines.bin"
    other = root / "variant.zcart"
    variant(cart, other, {"manifest.json": json.dumps(manifest).encode(),
                          "pipelines.bin": recorded.read_bytes()})
    r, log = run(other, "--seconds", "0.4")
    check("saved 0" in log and r["undeclared_pipelines"] == 0, log)
    # An unattended watch run must not opt this build into the player's saves.
    changed = r["sha256"]
    r, log = run(other, "--watch", "--seconds", "0.4", window=True)
    check("saved 1" in log and "pagehide 2" in log, log)
    profile = read_json(root / "local" / "library.json.zst")["players"][0]
    check(profile["versions"][manifest["id"]] != changed, log)
    check(changed not in profile["approved"], "watch recorded an approval")
    # Even a file the program never fetches must be checked before play.
    variant(cart, other, {"unused": b"data"})
    damaged = bytearray(other.read_bytes())
    damaged[-1] ^= 1
    other.write_bytes(damaged)
    run(other, failure="unused")
    damaged = bytearray(cart.read_bytes())
    damaged[4] &= ~4
    other.write_bytes(damaged)
    run(other, failure="missing Zstd checksum")
    for mode, failure in [(b"z", "Zstd checksum mismatch"), (b"m", "missing Zstd checksum"),
                          (b"g", "gzip checksum"), (b"a", "Adler-32 checksum")]:
        variant(cart, other, {"mode": mode})
        run(other, failure=failure)
    # Only the requested save's payload is checked. Reading it must be fatal.
    run(cart, "--seconds", "0.4", data="corrupt")
    saved, = (root / "corrupt" / "saves").glob("*/*.files/*.zst")
    broken = bytearray(saved.read_bytes())
    broken[-1] ^= 1
    saved.write_bytes(broken)
    run(cart, data="corrupt", failure="damaged save count")
    check(saved.read_bytes() == broken, "damaged save was overwritten")
    print("Cartridge, stream and save corruption checks passed", flush=True)
    variant(cart, other, {"answer.spv": shader[:-4]})
    run(other, failure="answer.spv")
    variant(cart, other, {"mode": b"u"})
    run(other, failure="status 3")
    variant(cart, other, {"mode": b"f"})
    r, log = run(other, "--seconds", "0.4", failure="status 7")
    check(r["guest_exit_status"] == 7, log)
    print("WASM32 compute, save isolation and worker failures passed", flush=True)

    # Each window starts with a fresh profile. The save-sharing prompt on a
    # changed build is exercised separately by check-usability.sh.
    r, log = run(other, "--seconds", "0.4", failure="status 7", window=True, data="window-failure")
    check(r["guest_exit_status"] == 7, log)
    r, log = run(cart, "--seconds", "0.4", window=True, data="window-timed")
    check(r["elapsed_ms"] >= 400 and r["end_reason"] == "seconds", log)
    # A cart with no pictures still has a 120 Hz clock. Count late slots
    # explicitly so a busy test host need not have a real-time scheduler.
    check(r["input_ticks"] > 0 and r["input_ticks"] + r["input_missed"] >= 48, log)
    variant(cart, other, {"mode": b"h"})
    run(other, "--seconds", "0.4", failure="shutdown timed out")
    library = root / "local" / "library.json.zst"
    settings = read_json(library)
    profile = settings["players"][0]
    profile.update(minutes=1, seconds=59)
    write_json(library, settings)
    r, log = run(cart, "--seconds", "4")
    check(r["end_reason"] == "time_limit" and 1000 <= r["play_ms"] < 4000, log)
    check(read_json(library)["players"][0]["seconds"] >= 60, log)
    run(cart, failure="profile restricted")
    profile.update(minutes=0, age=0)
    write_json(library, settings)
    run(cart, failure="profile restricted")
    print("Shutdown timeout and family limits passed", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("player", type=Path)
    parser.add_argument("carts", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as directory:
        exercise(args.player.resolve(), args.carts, Path(directory))
