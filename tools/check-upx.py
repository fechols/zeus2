"""Check UPX and the real launcher on the desktop CI hosts without a GPU."""
import io
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import player_upx as upx


class Packaging(unittest.TestCase):
    def test_bad_archive(self):
        with tempfile.TemporaryDirectory() as tmp, \
                patch.dict(os.environ, CARGO_TARGET_DIR=tmp, ZEUS_UPX=""), \
                patch("urllib.request.urlopen", return_value=io.BytesIO(b"broken")):
            with self.assertRaisesRegex(SystemExit, "SHA-256 mismatch"):
                upx.tool()
            self.assertFalse(list(Path(tmp).iterdir()))

    def test_failed_pack_preserves_player(self):
        with tempfile.TemporaryDirectory() as tmp:
            source, staged = Path(tmp) / "player", Path(tmp) / "staged"
            source.write_bytes(b"original")
            staged.write_bytes(b"previous")
            with self.assertRaisesRegex(SystemExit, "separate"):
                upx.pack("unused", source, source, [])
            with patch("subprocess.run", side_effect=subprocess.CalledProcessError(1, "upx")):
                with self.assertRaisesRegex(SystemExit, "packaging failed"):
                    upx.pack("upx", source, staged, [])
            self.assertEqual(staged.read_bytes(), b"previous")
            self.assertEqual(source.read_bytes(), b"original")

    def test_launcher_and_worker(self):
        # Reuse the CI artifacts. Cargo reports the full, hashed isolation test path.
        messages = subprocess.check_output([
            "cargo", "test", "--locked", "--profile", "checks", "--workspace",
            "--features", "zeus-cart/tool", "--no-run", "--message-format=json"
        ], text=True, encoding="utf-8")
        programs = {}
        for line in messages.splitlines():
            info = json.loads(line)
            if info.get("executable"):
                name = info["target"]["name"]
                if name == "isolation" or (name == "zeus2" and not info["profile"]["test"]):
                    programs[name] = Path(info["executable"])
        exe = upx.tool()
        with patch("urllib.request.urlopen", side_effect=AssertionError("unexpected download")):
            self.assertEqual(upx.tool(), exe)
            with patch.dict(os.environ, ZEUS_UPX=str(exe)):
                self.assertEqual(upx.tool(), exe)
        flags = upx.settings("windows" if os.name == "nt" else "linux")
        with tempfile.TemporaryDirectory(dir=programs["zeus2"].parent) as tmp:
            for name in ("zeus2", "isolation"):
                raw = programs[name]
                staged = Path(tmp) / raw.name
                upx.pack(exe, raw, staged, flags)
                if name == "zeus2":
                    expected = subprocess.check_output([raw, "--version"], timeout=10)
                    self.assertEqual(subprocess.check_output([staged, "--version"], timeout=10), expected)
                else:
                    subprocess.run([staged], check=True, timeout=60)


if __name__ == "__main__":
    unittest.main()
