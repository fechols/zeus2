"""Test presentation order, mode changes and final readback on a real display."""
import argparse
import json
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
import zlib


def png_size(path):
    with path.open("rb") as f:
        assert f.read(8) == b"\x89PNG\r\n\x1a\n", path
        size = None
        while True:
            n, tag = struct.unpack(">I4s", f.read(8))
            data = f.read(n)
            crc, = struct.unpack(">I", f.read(4))
            assert len(data) == n and zlib.crc32(tag + data) == crc, path
            if tag == b"IHDR":
                size = struct.unpack(">II", data[:8])
            if tag == b"IEND":
                assert size and all(size)
                return size


def check(player, game, root, require_shared):
    def run(mode, *args):
        data = root / mode
        path = data / "report.json"
        data.mkdir(parents=True)
        subprocess.run([player, game, "--data", data, "--dev-saves", "--report", path, *args],
                       check=True, timeout=90, stdout=subprocess.DEVNULL)
        report = json.loads(path.read_bytes())
        assert not report["errors"] and not report["error"], report
        return data / "shots", report

    _, report = run("headless", "--headless", "--fixed-step", "16", "--frames", "120",
                    "--screenshot", root / "last.png")
    assert report["frames"] == report["presented"] == 120, report
    assert report["image_sha256"] != report["first_image_sha256"], report
    print("Headless drained 120 pictures", png_size(root / "last.png"), flush=True)

    script = ("wait:1600 shot:first shot:second resize:960x540 wait:500 "
              "pause wait:400 pause wait:700 shot:resized wait:12000")
    for mode, flags in (("default", []), ("copy", ["--copy"])):
        shots, report = run(mode, *flags, "--seconds", "5", "--shell-script", script)
        submitted = report["pictures_submitted"]
        assert report["end_reason"] == "seconds" and submitted > 0, report
        assert submitted == report["last_picture_sequence"], report
        assert report["received"] == report["presented"] > 0, report
        shared = report["shared_pictures"]
        assert 0 <= shared <= submitted, report
        if mode == "copy":
            assert shared == 0, report
        elif require_shared:
            assert shared == submitted, report
        sizes = [png_size(shots / (name + ".png")) for name in ("first", "second", "resized")]
        assert sizes[0] == sizes[1] and sizes[0] != sizes[2], sizes
        print(mode, "submitted", submitted, "in sequence,", shared, "shared, screenshot sizes", sizes, flush=True)

    # The worker's sequence includes shelf pictures. Both report counters
    # and the warmup interval start when the player takes control.
    shelf = root / "shelf"
    shelf.mkdir()
    shutil.copyfile(game, shelf / "spin.zcart")
    path = root / "takeover.json"
    subprocess.run([player, "--games", shelf, "--data", root / "takeover", "--report", path,
                    "--shell-script", "wait:1600 hover:640,540 wait:2500 ok wait:4000"],
                   check=True, timeout=60, stdout=subprocess.DEVNULL)
    report = json.loads(path.read_bytes())
    assert not report["errors"] and not report["error"], report
    submitted = report["pictures_submitted"]
    assert report["last_picture_sequence"] > submitted > 0, report
    assert 0 <= report["shared_pictures"] <= submitted, report
    if require_shared:
        assert report["shared_pictures"] == submitted, report
    after_warmup = report["play_ms"] / 1000 - report["warmup_seconds"]
    assert 0 < report["seconds"] and abs(after_warmup - report["seconds"]) < 0.5, report
    print("Takeover", submitted, "submitted,", report["shared_pictures"], "shared,",
          round(report["fps"], 2), "FPS", flush=True)


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("player", type=Path)
    ap.add_argument("spin", type=Path, help="spin.zcart from check-examples.sh")
    ap.add_argument("--require-shared", action="store_true", help="fail if the default mode fell back to copying")
    args = ap.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        check(args.player.resolve(), args.spin.resolve(), Path(tmp), args.require_shared)
