"""Assemble the files of a download release from staged builds.

Each platform is built on its own host, as README.md says, into two folders:
  python tools/build.py --out STAGE/windows          (the packed player)
  python tools/build.py --cart --out STAGE/windows-cart
and likewise STAGE/linux, STAGE/linux-cart, STAGE/pi and STAGE/pi-cart.
With STAGE/zeus2-source.tar.gz from tools/package-source.py beside them:
  python tools/package-release.py --version v0.2.1 --stage STAGE --out STAGE/dist
"""
import argparse
import hashlib
from pathlib import Path
import shutil
import tarfile
import zipfile

# The staged folder, the name in the download, the packer's folder in the SDK.
PLATFORMS = (
    ("windows", "Windows-x64", "windows-x64", ".exe"),
    ("linux", "Linux-x64", "linux-x64", ""),
    ("pi", "Pi5-arm64", "pi5-arm64", ""),
)
PLAYER_NOTICES = ("PLAYER-LICENSE.txt", "COPYING-AGPL-3.0.txt", "THIRD-PARTY.txt", "LICENSE")
STAMP = (2026, 12, 28, 0, 0, 0)


def files(folder):
    return sorted(p for p in folder.rglob("*") if p.is_file())


def add(archive, path, name, executable):
    """Store a file with Unix permissions, whichever host packs it."""
    info = zipfile.ZipInfo(name, STAMP)
    info.compress_type = zipfile.ZIP_DEFLATED
    info.create_system = 3
    info.external_attr = (0o100755 if executable else 0o100644) << 16
    archive.writestr(info, path.read_bytes(), compresslevel=9)


def player(stage, out, version, folder, label, suffix):
    source = stage / folder
    exe = "zeus2" + suffix
    for name in (exe, *PLAYER_NOTICES):
        if not (source / name).is_file():
            raise SystemExit(f"Missing {source / name}")
    if (source / "sdk").exists() or (source / ("zeus-cart" + suffix)).exists():
        raise SystemExit(f"{source} holds the packer as well: stage the player by itself")
    top = f"Zeus2-{version}-{label}"
    if suffix:
        path = out / (top + ".zip")
        with zipfile.ZipFile(path, "w") as archive:
            for p in files(source):
                add(archive, p, f"{top}/{p.relative_to(source).as_posix()}", p.name == exe)
    else:
        path = out / (top + ".tar.gz")

        def entry(info):
            info.uid = info.gid = 0
            info.uname = info.gname = ""
            info.mode = 0o755 if info.isdir() or info.name == f"{top}/{exe}" else 0o644
            return info

        with tarfile.open(path, "w:gz", format=tarfile.PAX_FORMAT) as archive:
            archive.add(source, top, filter=entry)
    return path


def sdk(stage, out, version):
    top = f"Zeus2-{version}-SDK"
    path = out / (top + ".zip")
    first = stage / "linux-cart"
    with zipfile.ZipFile(path, "w") as archive:
        # The SDK is the same on every host but for the line endings a
        # Windows checkout may give it, so the Linux copy serves all three.
        for p in files(first / "sdk"):
            name = p.relative_to(first).as_posix()
            add(archive, p, f"{top}/{name}", p.suffix == ".sh" or p.name == "clang")
        for p in files(first / "tools"):
            add(archive, p, f"{top}/tools/{p.name}", p.suffix == ".sh")
        for name in ("LICENSE", "spirv-tools-LICENSE.txt", "spirv-headers-LICENSE.txt"):
            add(archive, first / name, f"{top}/{name}", False)
        for folder, _, platform, suffix in PLATFORMS:
            source = stage / (folder + "-cart")
            for name in ("zeus-cart" + suffix, "THIRD-PARTY-zeus-cart.txt"):
                if not (source / name).is_file():
                    raise SystemExit(f"Missing {source / name}")
                add(archive, source / name, f"{top}/bin/{platform}/{name}", name.startswith("zeus-cart"))
            if (source / ("zeus2" + suffix)).exists():
                raise SystemExit(f"{source} holds the player as well: the SDK is given out without it")
    return path


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--version", required=True, help="as in the file names, such as v0.2.1")
    parser.add_argument("--stage", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    made = [player(args.stage, args.out, args.version, folder, label, suffix)
            for folder, label, _, suffix in PLATFORMS]
    made.append(sdk(args.stage, args.out, args.version))
    source = args.stage / "zeus2-source.tar.gz"
    if not source.is_file():
        raise SystemExit(f"Missing {source}: the player is not given out without its source")
    made.append(Path(shutil.copy2(source, args.out)))
    sums = "".join(f"{hashlib.sha256(p.read_bytes()).hexdigest()}  {p.name}\n" for p in made)
    (args.out / "SHA256SUMS.txt").write_text(sums, encoding="utf-8", newline="\n")
    for p in made:
        print(f"{p.stat().st_size:>12,}  {p.name}")


if __name__ == "__main__":
    main()
