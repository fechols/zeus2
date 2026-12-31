"""Generate the descriptors for the JavaScript bridge from the native WebGPU ABI."""
import argparse
import json
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / "runtime/src/engine/js/gpu.json"


def key(name):
    return name.lower().replace("_", "").replace("-", "")


def generate():
    schema = json.loads((ROOT / "gpu-abi/tests/webgpu.json").read_text(encoding="utf-8"))
    enums = {e["name"]: {key(v["name"]): i for i, v in enumerate(e["entries"])
                         if v and v.get("name")} for e in schema["enums"]}
    # JS uses the 32-bit device scratch ABI, including in a 64-bit player.
    header = (ROOT / "sdk/lib/webgpu_layout.h").read_text(encoding="utf-8")
    descriptions = {key(s["name"]): s for s in schema["structs"]}
    structs = {}
    for name, size in re.findall(r"sizeof\(WGPU(\w+)\) == (\d+)", header):
        desc = descriptions.get(key(name))
        if desc is None:
            continue
        members = {key(m["name"]): m for m in desc.get("members") or [] if m}
        fields = []
        pattern = rf"offsetof\(WGPU{name}, (\w+)\) == (\d+)"
        for field, offset in re.findall(pattern, header):
            member = members.get(key(field), {})
            fields.append([field, int(offset), member.get("type", "uint32"),
                           "pointer" in member, member.get("default")])
        structs[key(name)] = [int(size), fields]
    calls = (ROOT / "gpu-abi/src/abi.rs").read_text(encoding="utf-8").split("];")[0]
    meta = dict(calls=re.findall(r'"(wgpu\w+)"', calls), structs=structs, enums=enums)
    return json.dumps(meta, separators=(",", ":")) + "\n"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    if parser.parse_args().check:
        if OUTPUT.read_text(encoding="utf-8") != generate():
            raise SystemExit("Regenerate with python tools/js-gpu.py")
    else:
        OUTPUT.write_text(generate(), encoding="utf-8", newline="\n")
