"""Run C, C++23 and Rust games against a staged SDK. No installation required."""
import argparse
import json
import os
from pathlib import Path
import shutil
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


def exercise(work, packaged):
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

        def play():
            if language == "rust":
                # A packaged Cargo game must not call clang, Python or a shell.
                run(cart, "build", project, env=dict(env, PYTHON="missing", WASI_SDK="missing"))
            else:
                run(shell, sdk / "build.sh", "-o", game / "main.wasm", project / entry, env=env)
            run(cart, "pack", game, "-o", packed)
            r = run(player, packed, "--headless", "--ranks", "2", "--fixed-step", "16", "--frames", "20",
                    "--data", work / language, stdout=subprocess.PIPE)
            report = json.loads(r.stdout)
            assert report["errors"] == 0 and not report["error"], report
            return report

        report = play()
        assert report["presented"] == report["frames"] == 20, report
        assert report["image_sha256"] != report["first_image_sha256"], report
        if language == "rust":
            reload_rust(cart, project, env)
        if language != "c":
            results.append((report["first_image_sha256"], report["image_sha256"]))
            suffix = entry.split(".")[-1]
            shutil.copyfile(sdk / "examples" / ("checkpoint." + suffix), project / entry)
            for count in (1, 2):
                saved = play()["log"]
                assert f"Run {count}" in saved and "Checkpoint committed" in saved, saved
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
                shutil.copyfile(root / "tests/languages/turbo.rs", project / entry)
                shutil.copyfile(root / "sdk/examples/video/game/clip.webm", game / "clip.webm")
                meta["turbo"] = True
                manifest.write_text(json.dumps(meta), encoding="utf-8")
                report = play()
                for rank in range(report["startup"]["ranks"]):
                    assert f"Rust movie passed on rank {rank}" in report["log"], report
        print(language, "passed", flush=True)
    assert results[0] == results[1], results


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--packaged", action="store_true",
                        help="use the installed SDK beside zeus-cart instead of staging from source")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(dir=root / "target") as tmp:
        exercise(Path(tmp), args.packaged)
