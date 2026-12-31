"""Track the game-facing SDK surface. The inventory complements runtime tests."""
import argparse
import json
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[1]
JS = ROOT / "runtime/src/engine/js"
SDK = ROOT / "sdk"
OUTPUT = SDK / "js/api.json"

# Map families to JS entry points and executable examples. The list of native
# symbols below is generated separately so adding an SDK call changes the diff.
FAMILIES = {
    "lifecycle": ("Zeus.startup Zeus.exit Zeus.nextAnimationFrame Zeus.loading Zeus.attract Zeus.setScaling "
                  "requestAnimationFrame cancelAnimationFrame performance.now console.log navigator.language",
                  "hello input fxaa"),
    "storage": ("fetch Zeus.fetchBuffer Zeus.fetchRange Zeus.fetchByteLength Zeus.saves navigator.storage.estimate "
                "queryLocalFonts Zeus.Buffer Zeus.BufferBuilder", "services save hello"),
    "compression": ("CompressionStream DecompressionStream Zeus.compress Zeus.decompress", "services compress"),
    "controls": ("Zeus.readInputTick Zeus.waitInputTick Zeus.createInputReader navigator.getGamepads "
                 "navigator.keyboard navigator.virtualKeyboard Accelerometer Gyroscope "
                 "Zeus.canvas.requestPointerLock document.exitPointerLock addEventListener removeEventListener",
                 "input services flight"),
    "promises": ("Promise AbortController GPUDevice.lost Zeus.startup Zeus.Buffer Zeus.BufferBuilder", "services gpu"),
    "physics": ("Zeus.physics zeus:rapier2d zeus:rapier3d", "physics js-physics"),
    "turbo": ("Zeus.mpi", "turbo flight js-turbo"),
    "workers": ("Worker SharedArrayBuffer Atomics AudioWorkletNode", "js-workers stress"),
    "graphics": ("navigator.gpu GPUDevice GPUBuffer GPUTexture GPUCommandEncoder GPUCanvasContext "
                 "GPUQueue.writeBufferAsync GPUQueue.writeTextureAsync GPUCanvasContext.configureAsync Zeus.texture",
                 "graphics gpu spin texture fxaa stress"),
    "audio": ("AudioContext AudioParam AudioNode AudioWorkletNode AudioScheduledSourceNode "
              "AnalyserNode PannerNode IIRFilterNode ConvolverNode WaveShaperNode DynamicsCompressorNode",
              "audio media orbit tone js-workers stress"),
    "codecs": ("EncodedVideoChunk VideoDecoder VideoFrame", "media reader video"),
    "container": ("zeus:av1", "reader video"),
    "vectors": ("Zeus.vector", "gpu vectors"),
    "sprites": ("Zeus.sprite Zeus.vector zeus:pixi", "gpu scene sprites"),
    "scenes": ("zeus:pixi", "scene pixi sprites"),
    "three": ("WebGPURenderer GLTFLoader TextureLoader AnimationMixer", "orrery automaton"),
}
HEADERS = {**dict.fromkeys(("rapier", "rapier_math", "zeus_physics", "rapier2d", "rapier3d"), "physics"),
           "zeus_three": "three", "av1": "container", "webpromise": "promises", "turbo": "turbo", "webaudio": "audio",
           "webcodecs": "codecs", "webgpu_ext": "graphics", "zeus_sprite": "sprites", "zeus_vector": "vectors"}


def header_symbols(path):
    source = re.sub(r"/\*.*?\*/", "", path.read_text(encoding="utf8"), flags=re.S)
    source = re.sub(r"^TURBO_IMPORT\(.*?\) ", "", source, flags=re.M)
    return sorted(set(re.findall(r"^(?!typedef|#|[ \t])[\w *]+[ *](\w+)\s*\(", source, re.M)))


def family(stem, fn):
    if stem != "web":
        return HEADERS[stem]
    if re.search(r"compress|stream", fn, re.I):
        return "compression"
    if re.search(r"fetch|file|writable|entry|directory|storage|estimate|font", fn, re.I):
        return "storage"
    if re.search(r"keyboard|gamepad|sensor|input|eventlistener|pointer", fn, re.I):
        return "controls"
    return "lifecycle"


def inventory():
    groups = {}
    source = "\n".join(p.read_text(encoding="utf8") for p in sorted(JS.glob("*.js")) if p.name != "three-bundle.js")
    for name, (entries, tests) in FAMILIES.items():
        for entry in entries.split():
            symbol = entry.split(".")[-1]
            if entry not in ("Atomics", "SharedArrayBuffer", "Promise") and not entry.startswith("zeus:") and not re.search(r"\b" + symbol + r"\b", source):
                raise SystemExit(f"No JS entry for {entry}")
        for test in tests.split():
            if not ((ROOT / f"tests/js/{test}.js").is_file() or
                    (SDK / f"examples/{test}/main.js").is_file() or
                    (SDK / f"examples/{test}/game/main.js").is_file()):
                raise SystemExit(f"Missing exercise for {test}")
        groups[name] = dict(js=entries.split(), exercises=tests.split(), native=[])
    for path in sorted([*(SDK / "include").glob("*.h"), *(SDK / "include/rapier").glob("*.h")]):
        for fn in header_symbols(path):
            if fn != "zeus_turbo":  # private raw transport behind the inline calls
                groups[family(path.stem, fn)]["native"].append(fn)
    gpu = json.loads((JS / "gpu.json").read_text(encoding="utf8"))
    groups["graphics"]["native"].extend(fn for fn in gpu["calls"] if fn)
    for group in groups.values():
        group["native"].sort()
    modules = {}
    types = (SDK / "js/zeus.d.ts").read_text(encoding="utf8")
    for k, body in re.findall(r"(\w+): Object.freeze\(\{([^}]+)", (JS / "physics-abi.js").read_text()):
        for field in re.findall(r"(\w+: \d+),", body):
            if field + ";" not in types:
                raise SystemExit(f"Missing physics type for {k}.{field}")
    for module in ("pixi", "av1", "rapier", "rapier2d", "rapier3d"):
        exported = re.findall(r"^export (?:class|const|function) (\w+)", (JS / f"{module}.js").read_text(encoding="utf8"), re.M)
        for name in exported:
            if not re.search(r"\bexport (?:class|const|function) " + name + r"\b", types):
                raise SystemExit(f"No type declaration for {module}.{name}")
        modules["zeus:" + module] = sorted(exported)
    spec = json.loads((SDK / "three.json").read_text(encoding="utf8"))
    # Keep new, unmapped 3D calls in the release review until included in
    # the cross-language contract and its executable exercises.
    pending = {}
    mapped = {name for value in spec["c"].values() for name in (value if isinstance(value, list) else [value])}
    if missing := sorted(set(groups["three"]["native"]) - mapped):
        pending["zeus_three.h"] = missing
    for name in spec["js"]["constants"]:
        if not re.search(r"\b" + name + r"\s*:", types):
            raise SystemExit(f"No Three.js declaration for {name}")
    core = (set(spec["classes"]) - {"GLTFLoader", "WebGPURenderer"}) | set(spec["constants"]) | set(spec["js"]["constants"])
    modules[spec["coreModule"]] = sorted(core)
    modules[spec["module"]] = sorted(core | {"WebGPURenderer"})
    modules[spec["addon"]["GLTFLoader"]] = ["GLTFLoader"]
    for name in spec["classes"]:
        if not re.search(r"\bexport class " + name + r"\b", types):
            raise SystemExit(f"No Three.js declaration for {name}")
    wrappers = {}
    for path in sorted((SDK / "rust/src").glob("*.rs")):
        wrappers[path.name] = sorted(set(re.findall(
            r"\bpub (?:async |unsafe |const )*(?:struct|enum|fn|trait|type) (\w+)", path.read_text(encoding="utf8"))))
    for path in sorted((SDK / "include").glob("*.hpp")):
        text = re.sub(r"//.*", "", path.read_text(encoding="utf8"))
        wrappers[path.name] = sorted(set(re.findall(
            r"\b(?:struct|class|enum) (?:\[\[nodiscard\]\] )?(\w+)", text) +
            re.findall(r"^ *(?:template[^\n]+> )?(?:(?:static|inline|virtual|constexpr|explicit) )*"
                       r"[\w:<> ,]+[*& ]+(\w+)\([^;\n]*\)\s*(?:const )?(?:override )?[{;]", text, re.M))
            - {"if", "return", "for", "while", "switch", "T", "U", "F"})
    calls = (SDK / "lib/webaudio_calls.h").read_text(encoding="utf8")
    audio = {name: int(num) for name, num in re.findall(r"^#define WA_CALL_(\w+) (\d+)", calls, re.M)}
    return dict(modules=modules, families=groups, nativeOnly=pending, wrapperNames=wrappers, audioOpcodes=audio)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    result = inventory()
    data = json.dumps(result, indent=2) + "\n"
    if parser.parse_args().check:
        if data != OUTPUT.read_text(encoding="utf8"):
            raise SystemExit("Review changed SDK APIs, update the JS bindings and exercises, then run python tools/js-api.py")
    else:
        OUTPUT.write_text(data, encoding="utf8", newline="\n")
    for header, names in result["nativeOnly"].items():
        print(header, len(names), "native-only symbols awaiting JS bindings")
    print(sum(len(g["native"]) for g in result["families"].values()), "native symbols inventoried")
