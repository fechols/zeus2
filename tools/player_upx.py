"""Use a pinned, unmodified UPX release for player packaging and timing trials."""
import hashlib
import io
import os
from pathlib import Path
import platform
import subprocess
import tarfile
import tempfile
import urllib.request
import zipfile

VERSION = "5.3.1"
# Official archive and executable SHA-256s, indexed by the build host.
RELEASES = {
    ("Windows", "amd64"): (
        "win64", ".zip",
        "9ff51d1646153b33e8c595b02a4f042fe76be6e7f0abcb752918373ac1f9af04",
        "ec61b675940c2dae13d1fbff06dfce064f189ec046eb80a2319812f0a13956cb"),
    ("Linux", "x86_64"): (
        "amd64_linux", ".tar.xz",
        "a559745c9de96101f77cab4a71c396556181b748fcade73e51cc5a6268dcecad",
        "8cdbad936829094c42bec43270e94449e2e45c0dea9b263bb539b23fe63af1e1"),
    ("Linux", "aarch64"): (
        "arm64_linux", ".tar.xz",
        "e227cff8f0458b9754c9fa8747d094237b34be0ad5466d6fc89d7cee542963a8",
        "d07ae3136e54eb25c5681e78a3bc206d7858570338dec8e741149f983663b7de"),
}
LICENCES = {
    "LICENSE": "905d4a66d5324e154d976bbf88829d4d9263815a2b97cc40954f06d4a23c28eb",
    "COPYING": "8177f97513213526df2cf6184d8ff986c675afb514d4e68a404010521b880643",
}


def settings(system):
    # On the Pi 5, -8 saves 1.45 MB over -1 for another 5 ms per launch.
    flags = ["--nrv2d", "-8", "--no-filter"]
    if system == "windows":
        flags.append("--exact")  # Recover the original PE layout on unpack.
    return flags


def verify(data, expected, name):
    if hashlib.sha256(data).hexdigest() != expected:
        raise SystemExit(f"UPX {VERSION}: SHA-256 mismatch for {name}")


def tool():
    host = platform.system(), platform.machine().lower()
    if host not in RELEASES:
        raise SystemExit(f"No UPX {VERSION} release configured for {host}")
    label, suffix, archive_hash, exe_hash = RELEASES[host]
    folder = f"upx-{VERSION}-{label}"
    name = "upx.exe" if suffix == ".zip" else "upx"
    cache = Path(os.environ.get("CARGO_TARGET_DIR", "target")) / "tools" / folder
    override = os.environ.get("ZEUS_UPX")
    exe = Path(override).expanduser() if override else cache / name
    exe = exe.resolve()
    try:
        if not override and not exe.exists():
            url = f"https://github.com/upx/upx/releases/download/v{VERSION}/{folder}{suffix}"
            print("Downloading", url, flush=True)
            with urllib.request.urlopen(url, timeout=60) as response:
                data = response.read()
            verify(data, archive_hash, url)
            # Extract only these three files. Publish the executable last.
            cache.mkdir(parents=True, exist_ok=True)
            with tempfile.TemporaryDirectory(dir=cache) as tmp:
                stream = io.BytesIO(data)
                archive = zipfile.ZipFile(stream) if suffix == ".zip" else tarfile.open(fileobj=stream, mode="r:xz")
                with archive:
                    for item in (*LICENCES, name):
                        member = f"{folder}/{item}"
                        content = archive.read(member) if suffix == ".zip" else archive.extractfile(member).read()
                        path = Path(tmp) / item
                        path.write_bytes(content)
                        if item == name:
                            path.chmod(0o755)
                        path.replace(cache / item)
        verify(exe.read_bytes(), exe_hash, exe)
        for item, expected in LICENCES.items():
            path = exe.parent / item
            verify(path.read_bytes(), expected, path)
    except OSError as e:
        raise SystemExit(f"Cannot obtain UPX {VERSION}: {e}. Set ZEUS_UPX to the official extracted {name}.") from e
    return exe


def pack(exe, source, destination, flags):
    """Keep Cargo's executable and the previous staged player intact on failure."""
    if source.resolve() == destination.resolve():
        raise SystemExit("Choose a staging directory separate from Cargo's output")
    with tempfile.TemporaryDirectory(dir=destination.parent) as tmp:
        output = Path(tmp) / destination.name
        restored = Path(tmp) / "unpacked"
        cmd = [exe, "--no-env", "-qqq"]
        try:
            subprocess.run([*cmd, *flags, "-o", output, source], check=True)
            subprocess.run([*cmd, "-t", output], check=True)
            subprocess.run([*cmd, "-d", "-o", restored, output], check=True)
        except (OSError, subprocess.CalledProcessError) as e:
            raise SystemExit(f"UPX packaging failed for {source}: {e}") from e
        if restored.read_bytes() != source.read_bytes():
            raise SystemExit(f"UPX round trip changed {source}")
        if output.stat().st_size >= source.stat().st_size:
            raise SystemExit(f"UPX did not reduce the size of {source}")
        output.replace(destination)
