"""Run decodeAudioData in both the regular SDK and Turbo frame loops."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

root = Path(__file__).resolve().parents[1]
bin_dir = Path(os.getenv("ZEUS_BIN", root / "target/release")).resolve()
shell = os.getenv("BASH_EXE", "sh")
if os.name == "nt" and "BASH_EXE" not in os.environ:
    shell = str(Path(os.environ["ProgramFiles"]) / "Git/bin/bash.exe")


def run(*args, **kwargs):
    return subprocess.run(args, cwd=root, check=True, **kwargs)


with tempfile.TemporaryDirectory(dir=root / "target") as tmp:
    out = Path(tmp)
    game = out / "game"
    game.mkdir()
    shutil.copyfile(root / "audio/src/testdata/tone.opus", game / "tone.opus")
    for turbo in (False, True):
        manifest = dict(version=3, id="org.zeus.test.audio", title="Audio test", age=0,
                        entry="main.wasm", turbo=turbo)
        (game / "manifest.json").write_text(json.dumps(manifest), encoding="utf-8")
        run(shell, "sdk/build.sh", "-o", game / "main.wasm", "tests/audio/main.c",
            env=dict(os.environ, ZEUS_TURBO=str(int(turbo))))
        cart = out / ("turbo.zcart" if turbo else "regular.zcart")
        run(bin_dir / "zeus-cart", "pack", game, "-o", cart)
        result = run(bin_dir / "zeus2", cart, "--headless", "--data", out / "data",
                     "--ranks", "2" if turbo else "1", "--seconds", "5",
                     stdout=subprocess.PIPE, timeout=40)
        report = json.loads(result.stdout)
        if report["errors"] or report["error"] or report["end_reason"] != "game_exit" or any(
                f"audio passed on rank {i}" not in report["log"] for i in range(report["startup"]["ranks"])):
            raise RuntimeError(report)
