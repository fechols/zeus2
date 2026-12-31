"""Compare 2D and 3D native physics results across guest SDKs and Turbo ranks."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
BIN = Path(os.getenv("ZEUS_BIN", ROOT / "target/checks")).resolve()
SDK = Path(os.getenv("ZEUS_SDK", BIN / "sdk" if (BIN / "sdk").is_dir() else ROOT / "sdk")).resolve()
PLAYER = Path(os.getenv("ZEUS_PLAYER", BIN / "zeus2")).resolve()
BASH = os.getenv("BASH_EXE", str(Path(os.environ["ProgramFiles"]) / "Git/bin/bash.exe")
                 if os.name == "nt" else "bash")


def check(out, lang, width, options):
    name = lang + str(width)
    project = out / name
    game = project / "game"
    env = dict(os.environ, ZEUS_SDK=str(SDK), ZEUS_TARGET=f"wasm{width}")
    cart = BIN / "zeus-cart"

    def run(*args):
        subprocess.run(args, env=env, cwd=ROOT, check=True, timeout=360)

    run(cart, "new", "--lang", lang, project)
    source = SDK / "physics" / ("fall.rs" if lang == "rust" else "fall." + lang)
    if lang == "rust":
        (project / "src/lib.rs").write_bytes(source.read_bytes())
        run(cart, "build", project)
    else:
        run(BASH, SDK / "build.sh", "-o", game / "main.wasm", source)
    path = game / "manifest.json"
    manifest = json.loads(path.read_text(encoding="utf-8"))
    for ranks in (1, 2):
        manifest["turbo"] = ranks > 1
        path.write_text(json.dumps(manifest), encoding="utf-8")
        packed = out / (name + ".zcart")
        run(cart, "pack", game, "-o", packed)
        result = subprocess.run([PLAYER, packed, "--headless", "--data", out / "data",
                                 "--timeout", "20", "--frames", "5000", "--ranks", str(ranks),
                                 *options], capture_output=True, timeout=45)
        report = json.loads(result.stdout)
        samples = [b"Physics sample 2 -1.02083", b"Physics sample 3 -1.02083",
                   f"Physics {lang.upper()} OK".encode()]
        if (result.returncode or report["errors"] or report["exit_status"]
                or any(result.stderr.count(msg) != ranks for msg in samples)):
            raise RuntimeError((name, ranks, result.stderr.decode(errors="replace"), report))
        print(f"{name} passed with {ranks} rank(s)", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    langs = ["c", "cpp", "rust"]
    parser.add_argument("--languages", nargs="+", default=langs, choices=langs)
    parser.add_argument("--widths", nargs="+", type=int, default=[32, 64], choices=[32, 64])
    parser.add_argument("--software-gpu", action="store_true")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(dir=ROOT / "target") as tmp:
        for width in args.widths:
            for lang in args.languages:
                check(Path(tmp), lang, width, ["--software-gpu"] if args.software_gpu else [])
