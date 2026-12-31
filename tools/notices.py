"""Write the notices a distribution of Zeus 2 carries: the licence of every
package that is compiled into the executable, with its text.

    python tools/notices.py --target x86_64-pc-windows-msvc -o THIRD-PARTY.txt

Uses only local sources. Packages without licence text are listed with
their declared licence and named at the end for review."""
import argparse
import json
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
APACHE = ROOT / "vendor/spirv-tools/LICENSE"
# These published crates leave licence files at the workspace root. Use the
# exact revisions in .cargo_vcs_info.json. The last two Apache texts match
# SPIRV-Tools after the same whitespace normalization used by hold().
WORKSPACE_TEXTS = {
    "v8 158.1.0": [ROOT / "assets/rusty_v8.txt"],
    # https://github.com/madsmtm/objc2/blob/d7d2fa23ceaa5e6096c923b081040e5d81b3b9df/LICENSE.md
    # Same declaration at the objc2-encode and framework-crates revisions.
    # Include the full MIT text referenced by the common declaration.
    **{name: [ROOT / "assets/objc2-LICENSE.md"] for name in (
        "objc2 0.6.5", "objc2-encode 4.1.0", "objc2-foundation 0.3.2",
        "objc2-core-foundation 0.3.2", "objc2-io-kit 0.3.2", "objc2-metal 0.3.2",
        "objc2-quartz-core 0.3.2",
    )},
    # These exact releases offer Apache-2.0 but omit its text.
    "atomig-macro 0.4.0": [APACHE],
    "enough 0.4.5": [APACHE],
    "likely_stable 0.1.3": [APACHE],
    "lyon_geom 1.0.20": [APACHE],
    "lyon_path 1.0.19": [APACHE],
    "lyon_tessellation 1.0.23": [APACHE],
    "parry2d 0.31.1": [APACHE],
    "parry3d 0.31.1": [APACHE],
    "rapier2d 0.36.1": [APACHE],
    "rapier3d 0.36.1": [APACHE],
    "rstar 0.13.1": [APACHE],
    "profiling-procmacros 1.0.18": [APACHE],
    # https://github.com/RustAudio/dasp/tree/97c3bb9b2363c0b46ac1633858bf1054fd02a980
    "dasp_sample 0.11.0": [ROOT / "assets/dasp_sample-LICENSE-MIT.txt",
                           ROOT / "assets/dasp_sample-LICENSE-APACHE.txt", APACHE],
    # https://github.com/aclysma/profiling/tree/8271551172eb6fa4cba47369aedd93790c623df9
    "profiling 1.0.18": [ROOT / "assets/profiling-LICENSE-MIT.txt", APACHE],
    # https://github.com/gfx-rs/rspirv/tree/8afc3d0ac8e158128cd1410bb2e4b4c26ab11bb4
    "spirv 0.4.0+sdk-1.4.341.0": [APACHE],
}
# Compiled in from source that is not a Cargo package's own.
NATIVE = [
    ("Three.js r188", "MIT", ROOT / "assets/three-LICENSE.txt"),
    ("V8", "BSD-3-Clause", ROOT / "assets/v8-LICENSE.txt"),
    ("V8 notices", "see text", ROOT / "assets/v8-LICENSE.v8.txt"),
    ("V8 Strongtalk", "see text", ROOT / "assets/v8-LICENSE.strongtalk.txt"),
    ("V8 fdlibm", "see text", ROOT / "assets/v8-LICENSE.fdlibm.txt"),
    ("AMD FidelityFX Super Resolution 1.0.2", "MIT", ROOT / "vendor/ffx-fsr/license.txt"),
    ("SDL 3 (built by sdl3-sys)", "Zlib", None),
    ("SPIRV-Tools", "Apache-2.0", APACHE),
    ("SPIRV-Headers", "MIT", ROOT / "vendor/spirv-headers/LICENSE"),
    ("Noto Sans", "OFL-1.1", ROOT / "assets/NotoSans-OFL.txt"),
    ("web-audio-api 1.8.0 (vendor/web-audio-api)", "MIT", ROOT / "vendor/web-audio-api/LICENSE"),
    ("Opus (built by opusic-sys)", "BSD-3-Clause", ROOT / "assets/opus-COPYING.txt"),
]
# Those only the player has: the packer has no window, font or sound.
PLAYER = ("Three.js", "V8", "SDL", "Noto Sans", "web-audio-api", "Opus", "AMD FidelityFX")
TEXTS = re.compile(r"^(licen[sc]e|copying|notice|unlicense)", re.I)


def texts(folder):
    """A package's licence files: those at its top, and in a folder of them."""
    found = [p for p in sorted(folder.iterdir()) if p.is_file() and TEXTS.match(p.name)]
    for sub in ("LICENSES", "licenses", "license"):
        if (folder / sub).is_dir():
            found += [p for p in sorted((folder / sub).iterdir()) if p.is_file()]
    return found


def features(package):
    # Both metadata and the target tree must describe the shipped binary.
    # Without tool, Cargo describes only the cartridge reader library.
    return ["--features", "zeus-cart/tool"] if package == "zeus-cart" else []


def collect(package, target, cargo=("cargo",)):
    def run(*args):
        return subprocess.check_output([*cargo, *args], cwd=ROOT, text=True, encoding="utf-8")

    flags = features(package)
    meta = json.loads(run("metadata", "--locked", "--format-version", "1", "--filter-platform", target, *flags))
    known = {(p["name"], p["version"]): p for p in meta["packages"]}
    tree = run("tree", "--locked", "-p", package, "--target", target,
               "--prefix", "none", "-e", "normal,build", "--format", "{p}", *flags)
    used = set()
    for line in tree.splitlines():
        parts = line.split()
        if not parts:
            continue
        if len(parts) < 2 or (parts[0], parts[1].removeprefix("v")) not in known:
            raise ValueError(f"Cargo metadata missing for {line}")
        used.add((parts[0], parts[1].removeprefix("v")))
    # Local crate sources retain their MIT licence. The linked player also
    # carries the AGPL terms of the video decoder.
    return [known[k] for k in sorted(used) if known[k]["source"]]


def write(package, target, out, cargo=("cargo",), *, upx=None):
    packages = collect(package, target, cargo)
    # Most packages carry the same few texts: each is written once, under
    # the names of all that carry it.
    order, holders, bare = [], {}, []

    def hold(name, text):
        key = " ".join(text.split())
        if key not in holders:
            holders[key] = (text.strip(), [])
            order.append(key)
        if name not in holders[key][1]:
            holders[key][1].append(name)

    lines = [
        f"{package} contains the software below. Each part is used under the licence",
        "named beside it. The licence texts and copyright notices found in each",
        "part's source follow the list; a part under the Mozilla Public License is",
        "used unchanged, and its source is at the address given.",
        "",
    ]
    if upx is not None:
        from player_upx import VERSION, LICENCES
        name = f"UPX {VERSION} decompression stub"
        lines.append(f"  {name}  (GPL-2.0-or-later with the UPX special exception)  https://upx.github.io/")
        for item in LICENCES:
            hold(name, (upx.parent / item).read_text(encoding="utf-8"))
    for name, licence, path in NATIVE:
        # Only what this executable has: the packer has no SDL and no font.
        if name.startswith(PLAYER) and package != "zeus2":
            continue
        if not path and name.startswith("SDL"):
            sdl = next((p for p in packages if p["name"] == "sdl3-src"), None)
            path = sdl and next(iter(Path(sdl["manifest_path"]).parent.rglob("LICENSE.txt")), None)
        lines.append(f"  {name}  ({licence})")
        if path:
            hold(name, path.read_text(encoding="utf-8", errors="replace"))
        else:
            bare.append(name)
    for p in packages:
        name, licence = f"{p['name']} {p['version']}", p.get("license") or "see its licence file"
        if p["name"] == "rav1d-safe":
            if package != "zeus2" or p["version"] != "0.8.1":
                raise ValueError(f"Review decoder licence and pinned notices for {package}: {name}")
            licence = "AGPL-3.0-only, includes BSD-2-Clause portions"
        lines.append(f"  {name}  ({licence})  {p.get('repository') or ''}".rstrip())
        files = texts(Path(p["manifest_path"]).parent) or WORKSPACE_TEXTS.get(name, [])
        if p["name"] == "threers":
            # Its NOTICE names this licence, packaged under the shader source.
            files.append(APACHE)
        if p["name"] == "rav1d-safe":
            # 8212d28d833e47f4d94897ec0a50047ae287bb18 includes COPYING in Git only.
            files = [f for f in files if f.name != "LICENSE-COMMERCIAL"]
            files.append(ROOT / "assets/rav1d-COPYING.txt")
        if not files:
            bare.append(f"{name} ({licence})")
        for f in files:
            hold(name, f.read_text(encoding="utf-8", errors="replace"))
    for key in order:
        text, names = holders[key]
        lines += ["", "=" * 78, "In: " + ", ".join(names), "=" * 78, "", text]
    Path(out).write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
    return len(packages), bare


def main():
    args = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    args.add_argument("--package", default="zeus2")
    args.add_argument("--target", required=True)
    args.add_argument("--require-text", action="store_true", help="fail if a licence needs review")
    args.add_argument("-o", "--out", default="THIRD-PARTY.txt")
    o = args.parse_args()
    count, bare = write(o.package, o.target, o.out)
    print(f"{o.out}: {count} packages")
    for name in bare:
        print("  no licence text in its source:", name, file=sys.stderr)
    if o.require_text and bare:
        sys.exit(1)


if __name__ == "__main__":
    main()
