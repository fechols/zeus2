"""Build the Three.js SDK checks against the same GLB as upstream r188.

Run npm ci --prefix tests/three --ignore-scripts once, then this script.
Set ZEUS_BIN to the folder holding the player and zeus-cart.
"""
import json
import math
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile
import zlib

root = Path(__file__).resolve().parents[1]
sdk = root / "sdk"
tests = root / "tests/three"
sys.path.insert(0, str(tests))
from checked_zstd import read_cart, write_cart
from fixtures import indexed_triangles, split, swatches, textured

bin_dir = Path(os.getenv("ZEUS_BIN", root / "target/release")).resolve()
cart = bin_dir / "zeus-cart"
shell = os.getenv("BASH_EXE", "sh")
if os.name == "nt" and "BASH_EXE" not in os.environ:
    shell = str(Path(os.environ["ProgramFiles"]) / "Git/bin/bash.exe")


def run(*args):
    return subprocess.run(args, check=True, timeout=120, cwd=root, stdout=subprocess.PIPE).stdout


def read_pixels(path, points):
    # Read the player's non-interlaced RGBA8 screenshot with standard Python.
    png = path.read_bytes()
    width, height, depth, colour = struct.unpack_from(">IIBB", png, 16)
    assert (depth, colour) == (8, 6)
    compressed = bytearray()
    offset = 8
    while offset < len(png):
        n, kind = struct.unpack_from(">I4s", png, offset)
        if kind == b"IDAT":
            compressed.extend(png[offset + 8:offset + 8 + n])
        offset += n + 12
    data = zlib.decompress(compressed)
    stride = width * 4 + 1
    points = [(round(x * width), round(y * height)) for x, y in points]
    last_x = max(x for x, y in points)
    previous = bytearray(stride - 1)
    pixels = {}
    for y in range(max(y for x, y in points) + 1):
        start = y * stride
        mode = data[start]
        row = bytearray(data[start + 1:start + stride])
        for i in range(4 * last_x + 3):
            left = row[i - 4] if i >= 4 else 0
            above = previous[i]
            corner = previous[i - 4] if i >= 4 else 0
            if mode == 4:  # Paeth predictor
                p = left + above - corner
                add = min((left, above, corner), key=lambda value: abs(p - value))
            else:
                add = (0, left, above, (left + above) // 2)[mode]
            row[i] = (row[i] + add) & 255
        previous = row
        for x, sample_y in points:
            if y == sample_y:
                pixels[x, y] = tuple(row[x * 4:x * 4 + 3])
    return [pixels[p] for p in points]


def check_target(path):
    """Compare the main triangle with its smaller copy on the box face."""
    pixels = read_pixels(path, [(.5, 1/3), (.525, 11/24), (.525, 13/24)])
    direct, outside, inside = pixels
    assert max(direct) > 10 and max(outside) < 3, pixels
    assert max(abs(a - b) for a, b in zip(direct, inside)) <= 3, pixels


def check_render(path):
    points = [((x + .5)/8, .175) for x in range(8)]
    points += [(x, .5) for x in (.1, .5, .9)] + [(.5, .825)]
    pixels = read_pixels(path, points)
    left, repeat, clamp, flat, bumped, clear, occluded, mirrored, a, b, c, blend = pixels
    assert left == mirrored == repeat == (255, 0, 0) and clamp == (0, 0, 255), pixels
    assert flat[0] > bumped[0] + 15 and clear[0] > occluded[0] + 15, pixels
    assert min(a) > 90 and max(abs(x-y) for x, y in zip(a+b, b+c)) <= 2, pixels
    assert blend[0] > blend[2] > 0, pixels


def api_checks(spec, suffix):
    """Use the guest compilers to resolve every member on its declared type."""
    if suffix == ".c":
        yield "static void check_abi(void) {"
        for item in spec["c"].values():
            for fn in item if isinstance(item, list) else [item]:
                yield f"(void)&{fn};"
        yield "}"
        return
    cpp = suffix == ".cpp"
    for key, value in spec["constants"].items():
        yield f"static_assert({key} == {value});" if cpp else f"const _: () = assert!({key} == {value});"
    fields = {"skeleton", "matrixWorld", "target", "texture", "name"}
    generic = {"Object3D.add": "add(o)", "Object3D.remove": "remove(o)",
               "Object3D.traverse": "traverse(|_| {})", "WebGPURenderer.setAnimationLoop": "setAnimationLoop(|_| {})"}
    for cls, methods in spec["classes"].items():
        properties = spec["properties"].get(cls, [])
        extensions = [s.split(".")[1] for s in spec["extensions"] if s.startswith(cls + ".")]
        if cpp:
            yield f"static_assert(requires({cls}& o) {{ sizeof(o);"
        else:
            yield f"#[allow(unused_variables, dead_code)] fn check_{cls.lower()}(o: &{cls}) {{"
        for key in methods + extensions + properties:
            if cpp:
                if key == "traverse":
                    yield "o.traverse([](Object3D&){});"
                else:
                    yield f"&{cls}::{key};"
            elif f"{cls}.{key}" in generic:
                yield f"let _ = o.{generic[cls + '.' + key]};"
            elif cls == "Scene":
                yield f"let _ = Scene::set{key[:1].upper() + key[1:]};"
            elif cls == "Object3D" and key in ("parent", "children"):
                yield f"let _ = o.{key}();"
            elif key in properties or key in fields:
                prefix = "o.0" if cls == "MeshStandardMaterial" else "o"
                yield f"let _ = &{prefix}.{key};"
            else:
                yield f"let _ = {cls}::{key};"
        yield "});" if cpp else "}"


def check_archive(work, game, packed):
    # The independent libzstd reader checks the magic and checksum of *each*
    # frame and exact boundaries, including multi-frame assets.
    original = packed.read_bytes()
    files = read_cart(packed)
    for name in ("robot.glb", "models/robot.gltf", "robot data.bin", "swatches.gltf", "normal.png"):
        assert files[name] == (game / name).read_bytes(), name
    run(cart, "validate", packed)
    doc, _ = split(files["robot.glb"])
    doc["buffers"][0]["uri"] = "robot%20data.bin"
    bad = work / "bad.zcart"

    def reject(name, data, message):
        path = game / name
        path.write_bytes(data)
        try:
            write_cart(bad, {**files, name: data})
            for cmd in ([cart, "pack", game, "-o", packed], [cart, "validate", bad]):
                error = subprocess.run(cmd, capture_output=True, timeout=60)
                assert error.returncode and name.encode() in error.stderr and message in error.stderr, error.stderr
            assert packed.read_bytes() == original
        finally:
            path.unlink()

    def invalid(d, message):
        reject("extra.GLTF", json.dumps(d).encode(), message)

    reject("extra.glb", files["robot.glb"][:-1], b"GLB header")
    invalid(dict(doc, extensionsRequired=["UNSUPPORTED_extension"]), b"unsupported required glTF extension")
    missing = dict(doc["buffers"][0], uri="missing.bin")
    invalid(dict(doc, buffers=[missing]), b"missing model resource")
    for uri in ("https://host/test", "file:/tmp/test", "C:/test", "/test", "%2E%2E/test", "bad%"):
        invalid(dict(doc, buffers=[dict(missing, uri=uri)]), b"model resource")
    invalid(dict(doc, scenes=[dict(nodes=[0, 0])]), b"repeated node")
    invalid(dict(doc, buffers=[dict(doc["buffers"][0], byteLength=10000000)]), b"short glTF buffer")
    large, data = indexed_triangles(3_000_003)
    (game / "mesh.bin").write_bytes(data)
    files["mesh.bin"] = data
    invalid(large, b"3000000")
    limit, data = indexed_triangles(3_000_000)
    (game / "mesh.bin").write_bytes(data)
    (game / "limit.gltf").write_text(json.dumps(limit))
    (game / "textured.glb").write_bytes(textured(files["robot.glb"]))
    run(cart, "pack", game, "--level", "7", "-o", bad)
    run(cart, "validate", bad)
    frames = read_cart(bad)
    for name in ("mesh.bin", "limit.gltf", "textured.glb", "robot.glb", "models/robot.gltf"):
        assert frames[name] == (game / name).read_bytes(), name
    for name in ("mesh.bin", "limit.gltf", "textured.glb"):
        (game / name).unlink()
    print("Checked Zstd model frames, sidecars, validation and geometry limits", flush=True)


def check(work):
    reference = json.loads(run("node", tests / "reference.mjs"))
    spec = json.loads((sdk / "three.json").read_text())
    project = work / "cart"
    run(cart, "new", "--lang", "rust", project)
    game = project / "game"
    example = sdk / "examples/automaton"
    glb = (example / "game/robot.glb").read_bytes()
    (game / "robot.glb").write_bytes(glb)
    doc, data = split(glb)
    doc["buffers"][0]["uri"] = "../robot%20data.bin"
    (game / "robot data.bin").write_bytes(data)
    # A shared node and a channel in a different scene must not disturb the default rig.
    doc["scenes"].append(dict(nodes=[0, 4, len(doc["nodes"])]))
    other = dict(doc["animations"][0], channels=[dict(sampler=0, target=dict(node=len(doc["nodes"]), path="rotation"))])
    doc["animations"].append(other)
    doc["nodes"].append(dict(name="Other"))
    (game / "models").mkdir()
    (game / "models/robot.gltf").write_text(json.dumps(doc))
    swatches(game)
    shutil.copyfile(sdk / "examples/sprites/game/tile.ktx2", game / "tile.ktx2")
    meta = json.loads((example / "game/manifest.json").read_text())
    meta["textures"] = {"tile.ktx2": {"kind": "rgba", "srgb": False}}
    (game / "manifest.json").write_text(json.dumps(meta))

    def play(source, frames):
        if source.stem == "layer":
            text = source.read_text() + "\n" + "\n".join(api_checks(spec, source.suffix))
            source = work / source.name
            source.write_text(text + "\n")
        if source.suffix == ".rs":
            shutil.copyfile(source, project / "src/lib.rs")
            run(cart, "build", project)
        else:
            run(shell, sdk / "build.sh", "-o", game / "main.wasm", source)
        packed = work / "test.zcart"
        run(cart, "pack", game, "-o", packed)
        if source.name == "layer.c":
            check_archive(work, game, packed)
        if folder := os.getenv("ZEUS_THREE_OUT"):
            out = Path(folder)
            out.mkdir(exist_ok=True, parents=True)
            shutil.copyfile(packed, out / (source.name + ".zcart"))
        capture = ["--screenshot", work / "layer.png"] if source.name in ("layer.cpp", "render.cpp") else []
        result = json.loads(run(bin_dir / "zeus2", packed, "--headless", "--data", work / "data",
                                "--frames", str(frames), "--fixed-step", "16.666667", *capture))
        if capture:
            (check_render if source.name == "render.cpp" else check_target)(work / "layer.png")
        assert not result["error"] and not result["errors"], result
        return result

    images = []
    for suffix in ("c", "cpp", "rs"):
        report = play(tests / f"layer.{suffix}", 3)
        samples = [list(map(float, line.split()[1:])) for line in report["log"].splitlines()
                   if line.startswith("sample ")]
        assert len(samples)*4 == len(reference)+1, report
        actual = samples[0][:3] + sum(samples[1:], [])
        for n, (a, b) in enumerate(zip(actual, reference, strict=True)):
            assert math.isclose(a, b, abs_tol=2e-5), (suffix, n, a, b)
        print(f"{suffix} matches Three.js r{spec['revision']}", flush=True)
        if suffix != "c":
            assert report["image_sha256"], report
            demo = play(example / f"main.{suffix}", 68)
            assert demo["presented"] == 68 and demo["first_image_sha256"] != demo["image_sha256"], demo
            images.append([report["image_sha256"], demo["first_image_sha256"], demo["image_sha256"]])
    assert images[0] == images[1], images
    play(tests / "render.cpp", 3)
    native = work / "native.png"
    (work / "layer.png").rename(native)
    (game / "main.wasm").unlink()
    shutil.copyfile(tests / "render.js", game / "main.js")
    meta.update(kind="js", entry="main.js")
    (game / "manifest.json").write_text(json.dumps(meta))
    packed = work / "render-js.zcart"
    run(cart, "pack", game, "-o", packed)
    capture = work / "v8.png"
    result = json.loads(run(bin_dir / "zeus2", packed, "--headless", "--data", work / "data",
                            "--frames", "3", "--fixed-step", "16.666667", "--screenshot", capture))
    assert not result["error"] and not result["errors"] and result["presented"], result
    check_render(capture)
    probes = [((i + .5)/8, y) for y in (.175, .5, .825) for i in range(8)]
    for a, b in zip(read_pixels(native, probes), read_pixels(capture, probes)):
        assert max(abs(x-y) for x,y in zip(a,b)) <= 2, (a,b)
    print("C++ and Rust match exactly. JavaScript matches the native render probes.")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(dir=root / "target") as folder:
        check(Path(folder))
