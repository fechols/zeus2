"""Build and run the JS starter, Turbo, Workers, declared helpers, graphics and media."""
import argparse
import json
import os
from pathlib import Path
import shutil
import runpy
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
BIN = Path(os.getenv("ZEUS_BIN", ROOT / "target/checks")).resolve()
CART = BIN / "zeus-cart"
PLAYER = Path(os.getenv("ZEUS_PLAYER", BIN / "zeus2")).resolve()


def check(out, options, export=None, large_heap=False):
    def run(*args):
        subprocess.run(args, cwd=ROOT, check=True, timeout=60)

    def play(path, message="", frames=1000, ranks=1):
        packed = out / "test.zcart"
        run(CART, "pack", path, "-o", packed)
        if export:
            shutil.copyfile(packed, export / (json.loads((path / "manifest.json").read_text(encoding="utf-8"))["id"] + ".zcart"))
        result = subprocess.run([PLAYER, packed, "--headless", "--data", out / "data",
                                 "--timeout", "20", "--frames", str(frames),
                                 "--ranks", str(ranks), *options],
                                cwd=ROOT, capture_output=True, timeout=60)
        log = result.stderr.decode(errors="replace")
        report = json.loads(result.stdout)
        if result.returncode or report["errors"] or message not in log:
            raise RuntimeError((path, log, report))
        return report

    run(CART, "new", "--lang", "js", out / "starter")
    run(CART, "build", out / "starter")
    assert play(out / "starter/game", frames=24)["image_sha256"]
    print("JS starter passed", flush=True)
    # Run the two-rank case twice to exercise different startup orderings.
    for n in [1, 2, 2]:
        report = play(ROOT / "sdk/examples/js-turbo/game", f"Turbo exchange OK {n}", ranks=n)
        assert report["end_reason"] == "game_exit"
    print("JS Turbo passed", flush=True)
    if large_heap:
        for ranks in (1, 2):
            game = out / f"heap{ranks}"
            game.mkdir()
            shutil.copyfile(ROOT / "tests/js/heap.js", game / "main.js")
            manifest = dict(version=3, kind="js", id=f"org.zeus.test.heap{ranks}",
                            title="JS heap", age=0, entry="main.js", turbo=ranks > 1)
            (game / "manifest.json").write_text(json.dumps(manifest), encoding="utf-8")
            report = play(game, "JS heap OK", frames=100000, ranks=ranks)
            assert report["end_reason"] == "game_exit" and report["startup"]["ranks"] == ranks
            for rank in range(ranks):
                assert f"JS heap OK {rank}" in report["log"], report
        print("JS large heaps passed", flush=True)

    report = play(ROOT / "sdk/examples/js-workers/game", "Worklet running 48000", frames=6000)
    assert report["audio_peak"] > 0.01, report
    print("Worker and AudioWorklet passed", flush=True)

    report = play(ROOT / "sdk/examples/js-physics/game", frames=240)
    assert report["presented"] and report["first_image_sha256"] != report["image_sha256"]
    print("Twin Gravity passed", flush=True)
    report = play(ROOT / "tests/js/physics-overlap", "Physics 2 bodies 256 tick 240", frames=100000)
    assert "Physics 3 bodies 256 tick 240" in report["log"]
    assert report["end_reason"] == "game_exit"
    print("Concurrent physics passed", flush=True)

    for name in ("graphics", "media", "helpers"):
        game = out / name
        game.mkdir()
        shutil.copyfile(ROOT / f"tests/js/{name}.js", game / "main.js")
        manifest = dict(version=3, kind="js", id="org.zeus.test." + name,
                        title=name, age=0, entry="main.js")
        if name == "graphics":
            manifest["shaders"] = ["tri.vert.spv", "tri.frag.spv"]
            manifest["pipelines"] = "pipelines.bin"
            for path in [*manifest["shaders"], manifest["pipelines"]]:
                shutil.copyfile(ROOT / "sdk/examples/spin/game" / path, game / path)
        elif name == "media":
            shutil.copyfile(ROOT / "video/testdata/yuv420p.obu", game / "video.obu")
            shutil.copyfile(ROOT / "audio/src/testdata/tone.opus", game / "tone.opus")
        else:
            manifest["wasmHelpers"] = ["a.wasm", "b.wasm"]
            # One memory with minimum 1. Bit 2 selects memory64.
            for helper, flags in [("a", 0), ("b", 4)]:
                (game / (helper + ".wasm")).write_bytes(
                    bytes([0,97,115,109,1,0,0,0,5,3,1,flags,1]))
        (game / "manifest.json").write_text(json.dumps(manifest), encoding="utf-8")
        if name == "graphics":
            assert play(game, "JS pipeline ready", frames=5000)["image_sha256"]
        elif name == "media":
            assert play(game, "JS media OK", frames=6000)["audio_peak"] > 0
        else:
            assert play(game, "Wasm helpers + saves OK")["end_reason"] == "game_exit"
        print(f"JS {name} passed", flush=True)

    for name in ("gpu", "audio", "services", "turbo", "reader", "scene", "physics"):
        game = out / name
        game.mkdir()
        manifest = dict(version=3, kind="js", id="org.zeus.test." + name,
                        title=name, age=0, entry="main.js")
        shutil.copyfile(ROOT / f"tests/js/{name}.js", game / "main.js")
        if name in ("gpu", "scene"):
            assets = ROOT / "sdk/examples/sprites/game"
            manifest["textures"] = json.loads((assets / "manifest.json").read_text())["textures"]
            for path in [*manifest["textures"], "sheet.json", "font.fnt"]:
                shutil.copyfile(assets / path, game / path)
        if name == "physics":
            manifest["physicsWorklets"] = ["hook.js", "slow.js"]
            manifest["workers"] = ["worker.js"]
            (game / "slow.js").write_text("export default function() { for(;;) {} }")
            (game / "worker.js").write_text("""
                const w = new Zeus.physics.World(3);
                await w.step(17);
                postMessage(w.read(0).tick);
            """)
            shutil.copyfile(ROOT / "tests/js/physics-hook.js", game / "hook.js")
        if name == "turbo":
            manifest["turbo"] = True
        if name == "reader":
            if shutil.which("ffmpeg"):
                runpy.run_path(str(ROOT / "tools/check-video.py"))["clips"](game)
            else:
                print("FFmpeg missing, only testing WebM")
                shutil.copyfile(ROOT / "sdk/examples/video/game/clip.webm", game / "clip.webm")
        (game / "manifest.json").write_text(json.dumps(manifest), encoding="utf-8")
        report = play(game, f"JS {name} OK", frames=100000, ranks=2 if name == "turbo" else 1)
        assert report["end_reason"] == "game_exit", report
        if name in ("gpu", "scene"):
            assert report["image_sha256"] and report["presented"] >= (3 if name == "scene" else 1)
        if name == "physics":
            for dim in (2, 3):
                assert f"Physics sample {dim} -1.02083" in report["log"]
        if name == "audio":
            assert report["audio_peak"] > 0.01
        if name == "turbo":
            assert "JS turbo OK 0" in report["log"] and "JS turbo OK 1" in report["log"]
        if name == "reader":
            for path in ["clip.webm", "clip.ivf", "clip.mp4", "fragment.mp4"]:
                if (game / path).exists():
                    assert f"AV1 OK {path} 36" in report["log"]
        print(f"JS {name} passed", flush=True)

    # Valid packages can still make invalid requests from their entry module.
    rejected = out / "rejected"
    rejected.mkdir()
    manifest = dict(id="org.zeus.test.rejected", title="Negative test",
                    version=3, kind="js", entry="main.js", age=0)
    (rejected / "manifest.json").write_text(json.dumps(manifest), encoding="utf-8")
    for source, expected in [
        ('import "./extra.js"', "undeclared cartridge module"),
        ('import "zeus-internal:three"', "undeclared cartridge module"),
        ('import "three/addons/unsupported.js"', "undeclared cartridge module"),
        ('import "zeus:unknown"', "undeclared cartridge module"),
        ('await Zeus.startup(async()=>{throw Error("startup hook")})', "startup hook"),
        ('throw Error("startup error")', "startup error"),
        ('new Worker("extra.js")', "undeclared script"),
        ('const d=await(await navigator.gpu.requestAdapter()).requestDevice();'
         'd.createShaderModule({code:"fn forbidden() {}"})', "SPIR-V"),
        ('await fetch("https://example.invalid/")', "cartridge path"),
    ]:
        (rejected / "main.js").write_text(source, encoding="utf-8")
        packed = out / "rejected.zcart"
        run(CART, "pack", rejected, "-o", packed)
        proc = subprocess.run([PLAYER, packed, "--headless", "--data", out / "data",
                               "--frames", "20", "--timeout", "20", *options],
                              cwd=ROOT, capture_output=True, timeout=40)
        if proc.returncode == 0 or expected.encode() not in proc.stderr:
            raise RuntimeError((source, proc.stderr))
    print("JS rejection checks passed", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--software-gpu", action="store_true")
    parser.add_argument("--large-heap", action="store_true",
                        help="hold 640 MiB per rank in ordinary and two-rank JS games")
    parser.add_argument("--export", type=Path, help="also save the test cartridges for other targets")
    args = parser.parse_args()
    if args.export:
        args.export.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=ROOT / "target") as tmp:
        check(Path(tmp), ["--software-gpu"] if args.software_gpu else [], args.export, args.large_heap)
