"""Exercise identical, unmodified Three.js code in Chromium and Zeus V8."""
import json
import math
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
SDK = ROOT / "sdk"
TESTS = ROOT / "tests/three"
BIN = Path(os.getenv("ZEUS_BIN", ROOT / "target/checks")).resolve()
sys.path.insert(0, str(TESTS))
from fixtures import animated_variants, split, swatches


def compare(ref, actual, key="three"):
    if isinstance(ref, list):
        assert len(ref) == len(actual), (key, ref, actual)
        for i, (a, b) in enumerate(zip(ref, actual)):
            compare(a, b, f"{key}[{i}]")
    elif isinstance(ref, dict):
        assert ref.keys() == actual.keys(), (key, ref, actual)
        for k, v in ref.items():
            compare(v, actual[k], f"{key}.{k}")
    elif isinstance(ref, (int, float)) and not isinstance(ref, bool):
        assert math.isclose(ref, actual, abs_tol=2e-5), (key, ref, actual)
    else:
        assert ref == actual, (key, ref, actual)


def run(*args):
    return subprocess.check_output(args, cwd=ROOT, timeout=75)


def check(work):
    run("node", TESTS / "bundle.mjs", "--check")
    game = work / "game"
    (game / "models").mkdir(parents=True)
    shutil.copyfile(TESTS / "shared.js", game / "shared.js")
    shutil.copyfile(SDK / "three.json", game / "three.json")
    shutil.copyfile(SDK / "examples/automaton/game/robot.glb", game / "robot.glb")
    doc, data = split((game / "robot.glb").read_bytes())
    doc["buffers"][0]["uri"] = "../robot%20data.bin"
    (game / "robot data.bin").write_bytes(data)
    (game / "models/robot.gltf").write_text(json.dumps(doc))
    swatches(game)
    animated_variants(game, (game / "robot.glb").read_bytes())
    expected = json.loads(run("node", TESTS / "browser.mjs", game))
    print("Chromium rendered the official r188 scene", flush=True)
    shutil.copyfile(SDK / "examples/sprites/game/tile.ktx2", game / "tile.ktx2")
    meta = dict(version=3, id="org.zeus.test.three", kind="js", entry="main.js", title="Three r188", age=0,
                renderHeight=720, modules=["shared.js"], textures={"tile.ktx2": {"kind": "rgba", "srgb": False}})
    (game / "manifest.json").write_text(json.dumps(meta))
    (game / "main.js").write_text("""
import { exercise } from './shared.js';
import { TextureLoader } from 'three';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
await Zeus.startup(async()=>{
    const spec=await (await fetch('three.json')).json();
    const test=await exercise(spec);
    const extra=await new TextureLoader().loadAsync('tile.ktx2');
    if(!extra.isTexture || !extra.image.width)throw Error('KTX2');
    for (const path of ['missing.glb','../robot.glb','tile.ktx2']) {
        let failed=false;
        try {await new GLTFLoader().loadAsync(path);}catch {failed=true;}
        if(!failed)throw Error('Unexpected model '+path);
    }
    await test.frames(result=>{
        for (const pair of Object.entries(result)) console.log('r188 '+JSON.stringify(pair));
        Zeus.exit();
    });
});
""")
    packed = work / "org.zeus.test.three.zcart"
    run(BIN / "zeus-cart", "pack", game, "-o", packed)
    run(BIN / "zeus-cart", "validate", packed)
    if folder := os.getenv("ZEUS_THREE_OUT"):
        Path(folder).mkdir(parents=True, exist_ok=True)
        shutil.copyfile(packed, Path(folder) / packed.name)
    result = subprocess.run([BIN / "zeus2", packed, "--headless", "--software-gpu", "--data", work / "data",
                             "--frames", "15", "--fixed-step", "16.666667", "--screenshot", work / "scene.png"],
                            cwd=ROOT, capture_output=True, timeout=75)
    log = result.stderr.decode(errors="replace")
    assert not result.returncode, log
    report = json.loads(result.stdout)
    assert not report["error"] and not report["errors"] and report["presented"] >= 2, report
    assert report["first_image_sha256"] != report["image_sha256"], report
    # The report keeps only a short log tail. Compare all samples from stderr.
    actual = dict(json.loads(s[5:]) for s in log.splitlines() if s.startswith("r188 "))
    compare(expected, actual)
    print(f"V8 matches Chromium for {expected['types']} Three.js r188 types and the editable glTF scene")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(dir=ROOT / "target") as folder:
        check(Path(folder))
