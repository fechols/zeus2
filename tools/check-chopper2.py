"""Run the unmodified Chopper 2 v0.2.2 cartridge and upgrade a normal player save."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import tempfile

# From the game's v0.2.2 SHA256SUMS.txt. A freshly packed game cannot stand in
# for the binary that players already have, even if it uses the same source.
SHA256 = "6ff3ab693c05396249c8eb093ed618cfe10acb0e1692864dc254336c1a6ae1d7"


def check(ok, message):
    if not ok:
        raise SystemExit(message)


def exercise(player, previous, cart, data):
    def run(exe, name, seconds, buttons=""):
        print(f"{name} with {exe}", flush=True)
        cmd = [exe, cart, "--headless", "--data", data, "--seconds", str(seconds)]
        if buttons:
            cmd.extend(["--input", buttons])
        result = subprocess.run(cmd, capture_output=True, timeout=120)
        log = result.stderr.decode("utf-8", errors="replace")
        check(result.returncode == 0, f"{name} exited with {result.returncode}\n{log}")
        r = json.loads(result.stdout)
        check(r["sha256"] == SHA256 and r["title"] == "Chopper 2", "wrong game")
        check(r["end_reason"] == "seconds" and not r["error"] and not r["exit_status"]
              and not r["errors"] and not r["undeclared_pipelines"], f"{name} failed\n{r}")
        check(r["presented"] and r["first_image_sha256"] and r["image_sha256"]
              and r["first_image_sha256"] != r["image_sha256"], f"{name} has no moving image")
        check(r["audio_frames"] and r["audio_peak"] > 0 and "music: playing" in log
              and "music: late link" not in log, f"{name} audio failed\n{log}")
        ranks = r["startup"]["ranks"]
        check(f"Turbo: {ranks} ranks" in log, f"{name} failed to start Turbo")
        print(f"  {ranks} ranks, {r['presented']} frames, {r['driver']}")
        return log

    flight = run(player, "Flight", 19)
    check("radio clips decoded" in flight and "animals in" in flight and "tiles " in flight,
          f"missing radio, simulation or terrain\n{flight}")
    ticks = re.findall(r"flight: (\d+) solves, ([\d.]+) Hz, .*? (\d+) gaps", flight)
    check(ticks and all(n == "600" and abs(float(hz) - 120) < 2 and gaps == "0"
                        for n, hz, gaps in ticks), f"flight clock or input loss\n{flight}")

    # Allow time to load, then select the time trial, take manual control,
    # return to autopilot and start from the deck.
    modes = run(player, "Controls", 24, "480:lb+x,500:,720:up+rb,760:,810:y,830:,1050:lb+y,1070:")
    check(re.findall(r"flight mode (\d+)", modes) == ["1", "3", "2"]
          and re.search(r"\([1-9]\d* manual\)", modes), f"flight modes or controls\n{modes}")

    # Keep the ordinary, digest-keyed profile across the two players. The
    # developer save store would let a repacked game share this progress.
    menu = run(previous, "Save preferences", 18,
               "480:start,490:,505:down,515:,530:a,540:,555:down,565:,580:right,590:,"
               "605:a,615:,631:down,641:,655:right,665:,680:down,690:,705:right,715:")
    check("target 30 FPS" in menu and (data / "saves" / "0" / (SHA256 + ".zst")).is_file(),
          f"previous player did not save preferences\n{menu}")
    saved = run(player, "Load preferences", 16, "480:start,495:")
    rates = re.findall(r"rendering ([\d.]+) fps", saved)
    check("radio clips decoded" not in saved and any(24 < float(rate) < 32 for rate in rates),
          f"radio or frame rate setting lost on upgrade\n{saved}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("player", type=Path, help="packed candidate player")
    parser.add_argument("previous", type=Path, help="released Zeus 2 v0.2.1 player")
    parser.add_argument("cart", type=Path, help="shipped Chopper2-v0.2.2.zcart")
    args = parser.parse_args()
    digest = hashlib.sha256()
    with args.cart.open("rb") as source:
        for chunk in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(chunk)
    check(digest.hexdigest() == SHA256, f"expected the original Chopper 2 v0.2.2 ({SHA256})")
    with tempfile.TemporaryDirectory() as temp:
        exercise(args.player.resolve(), args.previous.resolve(), args.cart.resolve(), Path(temp))
    print("Chopper 2 v0.2.2 compatibility checks passed")


if __name__ == "__main__":
    main()
