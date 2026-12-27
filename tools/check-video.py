"""Pack and exercise the video SDK. Requires FFmpeg, WASI SDK and a Vulkan driver."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
BIN = Path(os.environ.get("ZEUS_BIN", ROOT / "target/release")).resolve()
FF = ["ffmpeg", "-hide_banner", "-loglevel", "error", "-y"]


def run(*args, **kwargs):
    return subprocess.run(args, cwd=ROOT, check=True, **kwargs)


def clips(game):
    src = ROOT / "sdk/examples/video/game/clip.webm"
    shutil.copyfile(src, game / "clip.webm")
    run(*FF, "-f", "obu", "-i", ROOT / "video/testdata/untiled.obu", "-c", "copy",
        game / "untiled.ivf")
    for name in ["clip.ivf", "clip.mp4", "fragment.mp4"]:
        flags = ["-movflags", "+empty_moov+default_base_moof+frag_keyframe"] if name == "fragment.mp4" else []
        run(*FF, "-i", src, "-c", "copy", *flags, game / name)
    for i, name in enumerate(["clip.webm", "clip.ivf", "clip.mp4", "fragment.mp4"]):
        (game / f"broken{i}").write_bytes((game / name).read_bytes()[:91])


def bench(game, tiles):
    for w, h in [(854, 480), (1280, 720), (1920, 1080), (3840, 2160)]:
        run(*FF, "-f", "lavfi", "-i", f"testsrc2=size={w}x{h}:rate=24", "-frames:v", "48",
            "-c:v", "libaom-av1", "-cpu-used", "8", "-lag-in-frames", "0", "-row-mt", "1",
            "-threads", "8", "-g", "24", "-crf", "36", "-tiles", tiles, game / f"{h}.ivf")


def test(game, out, name, turbo=False, threads=0):
    manifest = dict(version=3, id="org.zeus.test.video", title="Video test", age=0, entry="main.wasm")
    if turbo:
        manifest["turbo"] = True
    (game / "manifest.json").write_text(json.dumps(manifest), encoding="utf-8")
    shell = os.environ.get("BASH_EXE", "sh")
    if os.name == "nt" and "BASH_EXE" not in os.environ:
        shell = str(Path(os.environ["ProgramFiles"]) / "Git/bin/bash.exe")
    source = "bench" if name.startswith("bench") else "main"
    run(shell, "sdk/build.sh", "-o", game / "main.wasm", f"tests/video/{source}.c",
        f"-DDECODE_THREADS={threads}",
        env=dict(os.environ, ZEUS_TURBO=str(int(turbo))))
    cart = out / (name + ".zcart")
    run(BIN / "zeus-cart", "pack", game, "-o", cart)
    result = run(BIN / "zeus2", cart, "--headless", "--data", out / "data", "--ranks",
                 "2" if turbo else "1", "--frames", "1000000", "--timeout", "60",
                 stdout=subprocess.PIPE, timeout=120)
    report = json.loads(result.stdout)
    log = report["log"]
    if report["errors"] or report["error"]:
        raise RuntimeError(report)
    if source == "bench":
        if "bench complete" not in log:
            raise RuntimeError(report)
    elif "GPU readback matched" not in log or any(
            f"video passed on rank {i}" not in log for i in range(report["startup"]["ranks"])):
        raise RuntimeError(report)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bench", action="store_true", help="also measure 480p to UHD packet throughput")
    parser.add_argument("--threads", type=int, choices=range(1, 5), nargs="+",
                        help="benchmark these decoder limits on the same clips")
    parser.add_argument("--tiles", choices=["2x1", "1x2", "2x2"], default="2x2",
                        help="AV1 tile layout for the synthetic clips")
    parser.add_argument("--out", type=Path, default=ROOT / "target/video-check")
    args = parser.parse_args()
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=out) as temp:
        game = Path(temp)
        clips(game)
        test(game, out, "check")
        test(game, out, "turbo", turbo=True)
    if args.bench or args.threads:
        with tempfile.TemporaryDirectory(dir=out) as temp:
            game = Path(temp)
            bench(game, args.tiles)
            for count in args.threads or [0]:
                test(game, out, f"bench{count or ''}", threads=count)


if __name__ == "__main__":
    main()
