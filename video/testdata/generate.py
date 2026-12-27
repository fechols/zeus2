"""Regenerate the tiny AV1 conformance inputs and the SDK clip with FFmpeg/libaom."""
from pathlib import Path
from subprocess import run

here = Path(__file__).resolve().parent
ffmpeg = ["ffmpeg", "-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i"]
encoder = ["-c:v", "libaom-av1", "-cpu-used", "8", "-threads", "4", "-lag-in-frames", "0"]


def still(name, fmt, *flags, size="65x49", tiles="2x1"):
    run(ffmpeg + [f"color=red:s={size},format={fmt}", "-frames:v", "1"] + encoder +
        ["-tiles", tiles, "-crf", "15", *flags, "-f", "obu", here / (name + ".obu")], check=True)


for fmt in ("gray", "yuv420p", "yuv422p", "yuv444p", "yuv420p10le", "yuv444p12le"):
    still(fmt, fmt)
still("rgb", "gbrp", "-colorspace", "rgb", "-color_range", "pc")
for name, trc in [("pq", 16), ("hlg", 18)]:
    run(["ffmpeg", "-loglevel", "error", "-y", "-i", here / "yuv420p.obu", "-c", "copy",
         "-bsf:v", f"av1_metadata=transfer_characteristics={trc}", "-f", "obu",
         here / (name + ".obu")], check=True)
still("grain", "yuv420p", "-aom-params", "film-grain-test=1")
still("4k", "yuv444p", size="4096x2160", tiles="2x2")
still("vertical", "yuv420p", size="49x129", tiles="1x2")
still("untiled", "yuv420p", tiles="1x1")
still("oversize", "yuv420p", size="4097x16")

# A non-key frame with no sequence header. Its first frame uses the same
# sequence parameters as yuv420p.obu, so only a per-frame check catches it.
pair = run(ffmpeg + ["color=red:s=65x49,format=yuv420p", "-frames:v", "2"] + encoder +
           ["-tiles", "1x1", "-crf", "15", "-f", "ivf", "pipe:1"],
           capture_output=True, check=True).stdout
second = 44 + int.from_bytes(pair[32:36], "little")
(here / "untiled-inter.obu").write_bytes(pair[second + 12:])

game = here.parents[1] / "sdk/examples/video/game"
game.mkdir(parents=True, exist_ok=True)
run(ffmpeg + ["testsrc2=size=256x144:rate=12", "-frames:v", "36"] + encoder +
    ["-tiles", "2x2", "-g", "12", "-crf", "37", "-fflags", "+bitexact", game / "clip.webm"], check=True)
