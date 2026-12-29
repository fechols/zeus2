"""Run C, C++23 and Rust games against a staged SDK. No installation required."""
import argparse
import json
import os
from pathlib import Path
import shutil
import statistics
import subprocess
import sys
import tempfile
import time

root = Path(__file__).resolve().parents[1]
bin_dir = Path(os.getenv("ZEUS_BIN", root / "target/release")).resolve()
shell = os.getenv("BASH_EXE", "sh")
if os.name == "nt" and "BASH_EXE" not in os.environ:
    shell = str(Path(os.environ["ProgramFiles"]) / "Git/bin/bash.exe")


def run(*args, **kwargs):
    return subprocess.run(args, cwd=root, check=True, timeout=120, **kwargs)


def reload_rust(cart, project, env):
    """Verify an invalid edit preserves the running cartridge, then recover."""
    src = project / "src/lib.rs"
    initial = src.read_text(encoding="utf-8").replace("async fn load() -> Result<()> {",
        'async fn load() -> Result<()> { zeus::log("reload one");')
    src.write_text(initial, encoding="utf-8")
    log = project / "target/reload.log"
    with log.open("wb") as output, subprocess.Popen(
            [cart, "dev", project, "--", "--copy", "--shell-script", "wait:8500"],
            cwd=root, stdout=output, stderr=output,
            env=dict(env, SDL_VIDEO_DRIVER="dummy", SDL_RENDER_DRIVER="software",
                     SDL_AUDIO_DRIVER="dummy", WASI_SDK="missing", PYTHON="missing")) as process:
        def wait_for(message):
            deadline = time.monotonic() + 30
            while message not in log.read_bytes():
                if process.poll() is not None or time.monotonic() > deadline:
                    raise RuntimeError(log.read_text(encoding="utf-8", errors="replace"))
                time.sleep(.1)
        wait_for(b"reload one")
        packed = project / ".zeus/game.zcart"
        previous = packed.read_bytes()
        src.write_text("compile_error!(\"broken\");", encoding="utf-8")
        wait_for(b"Build failed")
        assert previous == packed.read_bytes()
        src.write_text(initial.replace("reload one", "reload two"), encoding="utf-8")
        wait_for(b"reload two")
        assert process.wait(timeout=30) == 0
    print("Rust hot reload passed", flush=True)


def exercise(work, packaged, build_only):
    env = os.environ.copy()
    if packaged:
        # Exercise the same SDK discovery a new user gets after unpacking.
        sdk = bin_dir / "sdk"
        env.pop("ZEUS_SDK", None)
        assert (sdk / "rust/sys/libzeus.a").is_file(), sdk
    else:
        sdk = work / "bundle/sdk"
        shutil.copytree(root / "sdk", sdk, ignore=shutil.ignore_patterns("target", "libzeus.a"))
        run(sys.executable, "tools/rust-sdk.py", "--out", sdk / "rust/sys")
        env["ZEUS_SDK"] = str(sdk)
    cart = bin_dir / "zeus-cart"
    player = bin_dir / "zeus2"
    results = []
    for language, entry in [("c", "main.c"), ("cpp", "main.cpp"), ("rust", "src/lib.rs")]:
        project = work / ("Test " + language)
        game = project / "game"
        packed = work / f"{language}.zcart"
        run(cart, "new", "--lang", language, project, env=env)

        def build():
            if language == "rust":
                # A packaged Cargo game must not call clang, Python or a shell.
                run(cart, "build", project, env=dict(env, PYTHON="missing", WASI_SDK="missing"))
            else:
                run(shell, sdk / "build.sh", "-o", game / "main.wasm", project / entry, env=env)
            run(cart, "pack", game, "-o", packed)

        def play():
            build()
            r = run(player, packed, "--headless", "--ranks", "2", "--fixed-step", "16", "--frames", "20",
                    "--data", work / language, stdout=subprocess.PIPE)
            report = json.loads(r.stdout)
            assert report["errors"] == 0 and not report["error"], report
            return report

        if build_only:
            build()
            print(language, "built and packed", flush=True)
            continue

        report = play()
        assert report["presented"] == report["frames"] == 20, report
        assert report["image_sha256"] != report["first_image_sha256"], report
        if language == "rust":
            reload_rust(cart, project, env)
        if language != "c":
            results.append((report["first_image_sha256"], report["image_sha256"]))
            suffix = entry.split(".")[-1]
            shutil.copyfile(sdk / "examples" / ("checkpoint." + suffix), project / entry)

            def checkpoints():
                delays = []
                for count in (1, 2, 3):
                    result = play()
                    saved = result["log"]
                    assert f"Run {count}" in saved and "Checkpoint committed" in saved, saved
                    delays.append(result["elapsed_ms"] - result["ready_ms"] - result["play_ms"])
                return statistics.median(delays)

            baseline = checkpoints()
            if language == "rust":
                # Compare like-for-like shutdown with and without a parked listener.
                source = project / entry
                start = "async fn load() -> Result<()> {"
                watch = """
    let display = zeus::gpu::Screen::new().await?;
    zeus::spawn_local(async move {
        let _ = display.device.lost().await;
        drop(display);
    });"""
                original = source.read_text(encoding="utf-8")
                assert start in original
                source.write_text(original.replace(start, start + watch), encoding="utf-8")
                observed = checkpoints()
                print(f"Rust shutdown median {baseline} ms, with listener {observed} ms", flush=True)
                assert observed - baseline < 250, (baseline, observed)

                # A rejected pagehide write must fail the session even if the
                # game logs the error and returns success from its callback.
                broken = original.replace('zeus::save("runs"', 'zeus::save("absent/runs"')
                assert broken != original
                source.write_text(broken, encoding="utf-8")
                build()
                failed = subprocess.run(
                    [player, packed, "--headless", "--data", work / language, "--frames", "20"],
                    cwd=root, capture_output=True, timeout=30)
                error = json.loads(failed.stdout)
                assert failed.returncode and "saving the game on exit failed" in error["error"], error
                assert "Checkpoint failed" in error["log"], error
            shutil.copyfile(root / "tests/languages" / ("shared." + suffix), project / entry)
            shutil.copyfile(root / "audio/src/testdata/tone.opus", game / "tone.opus")
            if language == "rust":
                shutil.copyfile(root / "tests/console/answer.spv", game / "answer.spv")
                manifest = game / "manifest.json"
                meta = json.loads(manifest.read_bytes())
                meta["shaders"] = ["answer.spv"]
                manifest.write_text(json.dumps(meta), encoding="utf-8")
            log = play()["log"]
            assert "owned results passed" in log, log
            if language == "rust":
                assert "shutdown chain passed" in log and "WASI clock and stdout passed" in log, log
                assert "resize cancelled on pagehide" in log, log
                shutil.copyfile(root / "tests/languages/turbo.rs", project / entry)
                shutil.copyfile(root / "sdk/examples/video/game/clip.webm", game / "clip.webm")
                meta["turbo"] = True
                manifest.write_text(json.dumps(meta), encoding="utf-8")
                report = play()
                for rank in range(report["startup"]["ranks"]):
                    assert f"Rust movie passed on rank {rank}" in report["log"], report
        if language == "rust":
            # The examples written in Rust: each replaces the starter's source and game folder.
            for source in sorted((sdk / "examples").glob("*/main.rs")):
                shutil.copyfile(source, project / entry)
                shutil.rmtree(game)
                shutil.copytree(source.parent / "game", game)
                report = play()
                assert report["presented"] > 1 and "for Rust running" in report["log"], report
                assert report["image_sha256"] != report["first_image_sha256"], report
                print(source.parent.name, "in Rust passed", flush=True)
            # What the PixiJS layer answers, with the Sprites example's files still in place.
            shutil.copyfile(root / "tests/pixi/layer.rs", project / entry)
            assert "PixiJS checks passed in Rust" in play()["log"]
            print("PixiJS layer in Rust passed", flush=True)
        print(language, "passed", flush=True)
    if not build_only:
        assert results[0] == results[1], results


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--packaged", action="store_true",
                        help="use the installed SDK beside zeus-cart instead of staging from source")
    parser.add_argument("--build-only", action="store_true",
                        help="build and pack each starter on hosts without a Vulkan driver")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(dir=root / "target") as tmp:
        exercise(Path(tmp), args.packaged, args.build_only)
