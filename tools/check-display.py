"""Test presentation order, mode changes and final readback on a real display."""
import argparse
import json
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
import zlib

from checked_zstd import read_cart, write_cart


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


def check(player, game, root, require_shared, buffering):
    def run(mode, *args):
        data = root / mode
        path = data / "report.json"
        data.mkdir(parents=True)
        result = subprocess.run([player, "--data", data, "--report", path, *args],
                                capture_output=True, timeout=90)
        # Vulkan validation can report a presentation error even on a successful run.
        log = result.stdout + result.stderr
        if result.returncode or b"VUID-" in log or b"SYNC-HAZARD-" in log:
            raise RuntimeError(log.decode(errors="replace"))
        report = json.loads(path.read_bytes())
        assert not report["errors"] and not report["error"], report
        if mode != "headless":
            assert report["buffering"] == buffering, report
            requested = report["swapchain_min_images"]
            actual = report["swapchain_images"]
            # The surface can bound the request and Vulkan can supply extra images.
            assert 0 < requested <= actual, report
            print(buffering, "FIFO requested", requested, "images, got", actual, flush=True)
        return data / "shots", report

    _, headless = run("headless", game, "--dev-saves", "--headless", "--fixed-step", "16", "--frames", "120",
                      "--screenshot", root / "last.png")
    assert headless["frames"] == headless["presented"] == 120, headless
    assert headless["image_sha256"] != headless["first_image_sha256"], headless
    assert "swapchain_images" not in headless, headless
    print("Headless drained 120 pictures", png_size(root / "last.png"), flush=True)

    script = ("wait:1600 shot:first shot:second resize:960x540 wait:500 "
              "pause wait:400 pause wait:700 shot:resized wait:12000")
    for mode, flags in (("default", []), ("copy", ["--copy"])):
        shots, report = run(mode, game, "--dev-saves", *flags, "--seconds", "5", "--shell-script", script)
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
    # Pause before changing display modes so the switch time stays out of FPS.
    script = ("wait:1600 hover:640,540 wait:2500 ok wait:4000 pause wait:350 "
              "f11 wait:1200 f11 wait:1200 up ok wait:900")
    _, report = run("takeover", "--games", shelf, "--shell-script", script)
    submitted = report["pictures_submitted"]
    assert report["last_picture_sequence"] > submitted > 0, report
    assert 0 <= report["shared_pictures"] <= submitted, report
    if require_shared:
        assert report["shared_pictures"] == submitted, report
    after_warmup = report["play_ms"] / 1000 - report["warmup_seconds"]
    assert 0 < report["seconds"] and abs(after_warmup - report["seconds"]) < 0.5, report
    print("Takeover", submitted, "submitted,", report["shared_pictures"], "shared,",
          round(report["fps"], 2), "FPS", flush=True)
    return headless["image_sha256"]


def check_resize_shutdown(player, cart, root):
    for mode, flags in (("shared", []), ("copy", ["--copy"])):
        result = subprocess.run([player, cart, "--dev-saves", "--data", root / mode,
                                 "--seconds", "8", *flags], capture_output=True, timeout=30)
        log = result.stdout + result.stderr
        if result.returncode or b"resize aborted" not in log or b"resize save committed" not in log:
            raise RuntimeError(log.decode(errors="replace"))
        print(mode, "resize cancelled and pagehide save committed", flush=True)


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("player", type=Path)
    ap.add_argument("spin", type=Path, help="spin.zcart from check-examples.sh")
    ap.add_argument("--require-shared", action="store_true", help="fail if the default mode fell back to copying")
    args = ap.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        player, game = args.player.resolve(), args.spin.resolve()
        resize = game.with_name("resize.zcart")
        if resize.exists():
            check_resize_shutdown(player, resize, root)
        files = read_cart(game)
        manifest = json.loads(files["manifest.json"])
        assert "buffering" not in manifest, "Use the unmodified Spin example to test the default"
        manifest["buffering"] = "double"
        files["manifest.json"] = json.dumps(manifest).encode()
        double = root / "double.zcart"
        write_cart(double, files)
        first = check(player, game, root / "triple", args.require_shared, "triple")
        second = check(player, double, root / "double", args.require_shared, "double")
        assert first == second, "Display buffering changed the headless result"
