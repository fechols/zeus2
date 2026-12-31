"""Pack JavaScript editions of SDK examples using the original cartridge assets."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

EXAMPLES = Path(__file__).resolve().parents[1] / "examples"


def pack(name, tool, output):
    source = EXAMPLES / name
    with tempfile.TemporaryDirectory() as temp:
        game = Path(temp) / "game"
        shutil.copytree(source / "game", game, ignore=shutil.ignore_patterns("*.wasm"))
        meta = game / "manifest.json"
        manifest = json.loads(meta.read_text(encoding="utf8"))
        manifest.update(kind="js", entry="main.js", id=manifest["id"] + ".js",
                        title=manifest["title"] + " JS")
        shutil.copyfile(source / "main.js", game / "main.js")
        if name in ("video", "texture"):
            shutil.copyfile(EXAMPLES / "quad.js", game / "quad.js")
            manifest["modules"] = ["quad.js"]
        if name == "stress":
            shutil.copyfile(source / "worker.js", game / "worker.js")
            shutil.copyfile(EXAMPLES / "tone/tone.js", game / "tone.js")
            manifest["workers"] = ["worker.js"]
            manifest["audioWorklets"] = ["tone.js"]
        if name == "tone":
            shutil.copyfile(source / "tone.js", game / "tone.js")
            manifest["audioWorklets"] = ["tone.js"]
        meta.write_text(json.dumps(manifest), encoding="utf8")
        subprocess.run([tool, "pack", game, "-o", output / f"js-{name}.zcart"], check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cart", default=str(Path(os.getenv("ZEUS_BIN", "")) / "zeus-cart"))
    parser.add_argument("--out", type=Path, default=Path("target/games"))
    parser.add_argument("examples", nargs="*")
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    available = sorted(p.parent.name for p in EXAMPLES.glob("*/main.js"))
    for name in args.examples or available:
        if name not in available:
            parser.error("Choose from " + ", ".join(available))
        pack(name, args.cart, args.out)
