"""Offline regression checks for distribution compiler settings and cache reuse."""
import contextlib
import importlib.util
import io
import lzma
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import build
from build_support import LINUX, MACOS, PI, WINDOWS, atomic_json, check_native, check_rust, digest
import macos_runtime

spec = importlib.util.spec_from_file_location("build_v8", Path(__file__).with_name("build-v8.py"))
v8 = importlib.util.module_from_spec(spec)
spec.loader.exec_module(v8)


class Flags(unittest.TestCase):
    def test_native(self):
        check_native("-O2 -Os -march=x86-64-v3", LINUX, "gcc")
        check_native("/O1 /MT /clang$:-Os /clang$:-march=x86-64-v3 /O2", WINDOWS, "clang-cl")
        check_native("-Os -mcpu=apple-m1", MACOS, "objc")
        check_native("-Os -mcpu=cortex-a76", PI, "gcc")
        for target, args in [
            (LINUX, "-Os -march=x86-64-v3 -O3"),
            (LINUX, "-Os -march=x86-64-v3 -march=native"),
            (WINDOWS, "/MT /O1 /Os /arch:AVX2"),
            (WINDOWS, "/MT /MD /clang:-Os /clang:-march=x86-64-v3"),
            (WINDOWS, "/MT /clang:-Os /clang:-march=x86-64-v3 /clang:-O2"),
            (MACOS, "-Os -mcpu=cortex-a76"),
            (PI, "-mcpu=cortex-a76"),
        ]:
            with self.subTest(args=args), self.assertRaises(RuntimeError):
                check_native(args, target, "test")

    def test_rust(self):
        flags = "-C opt-level=s -Ctarget-cpu=x86-64-v3"
        check_rust(flags, WINDOWS, "rustc")
        for extra in (" -Copt-level=2", " -C target-cpu=generic"):
            with self.assertRaises(RuntimeError):
                check_rust(flags + extra, LINUX, "rustc")

    def test_missing_native_log(self):
        with self.assertRaisesRegex(RuntimeError, "zstd-sys"):
            build.audit_native([], LINUX, "zeus-cart", "s")


class Sources(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        cache = patch.dict(os.environ, ZEUS_BUILD_CACHE=str(self.root / "cache"),
                           ZEUS_V8_URL=self.root.as_uri())
        cache.start()
        self.addCleanup(cache.stop)

    def test_patch_all_release_configs(self):
        file = self.root / "build/config/compiler/BUILD.gn"
        file.parent.mkdir(parents=True)
        file.write_text("".join('config("' + name + '") {\n  cflags = [ "-O3" ]\n}\n'
                                for name in ("optimize", "optimize_max", "optimize_speed")))
        v8.optimize(self.root)
        flags = file.read_text()
        for option in ("/clang:-Os", "-Copt-level=s", "-mcpu=cortex-a76", "-mcpu=apple-m1", "-march=x86-64-v3"):
            self.assertEqual(flags.count(f'"{option}"'), 3)
        self.assertNotIn("-O3", flags)
        v8.optimize(self.root)
        self.assertEqual(flags, file.read_text())
        file.write_text("# Zeus optimization\n" + flags)
        with self.assertRaisesRegex(RuntimeError, "Old -O2"):
            v8.optimize(self.root)

    def test_macos_platform_init(self):
        platform = self.root / "v8/src/libplatform/default-platform.cc"
        platform.parent.mkdir(parents=True)
        header = '#include "third_party/partition_alloc/src/partition_alloc/partition_address_space.h"'
        platform.write_text(f"#if defined(V8_ENABLE_PARTITION_ALLOC)\n{header}\n#endif\n")
        v8.prepare_macos(self.root)
        v8.prepare_macos(self.root)
        text = platform.read_text()
        init = "partition_alloc::internal::PartitionAddressSpace::Init();"
        self.assertEqual(text.count(init), 1)
        self.assertLess(text.index(header), text.index(init))
        self.assertLess(text.index(init), text.index("#endif"))
        platform.write_text("")
        with self.assertRaisesRegex(RuntimeError, "PartitionAlloc"):
            v8.prepare_macos(self.root)

    def test_published_pairs(self):
        if v8.PUBLISHED:
            self.assertEqual(v8.PUBLISHED_RECIPE, v8.recipe())
        for target, files in v8.PUBLISHED.items():
            self.assertEqual(set(files), {name for _, name in v8.assets(target)})
            for sha in files.values():
                self.assertRegex(sha, r"^[0-9a-f]{64}$")

    def test_arm_snapshot_uses_host_cpu(self):
        (self.root / "args.gn").write_text('target_cpu = "arm64"\nv8_enable_sandbox = true\n'
                                          'v8_enable_pointer_compression = true\noptimize_for_size = true\n')
        (self.root / "toolchain.ninja").write_text("  rustflags = -Copt-level=s -Ctarget-cpu=cortex-a76\n")
        (self.root / "obj/v8").mkdir(parents=True)
        for name in ("rusty_v8", "v8/v8_base_without_compiler"):
            (self.root / f"obj/{name}.ninja").write_text("cflags = -Os -mcpu=cortex-a76\nbuild x: cxx x.cc\n")
        host = self.root / "clang_x64_v8_arm64"
        (host / "obj").mkdir(parents=True)
        (host / "toolchain.ninja").touch()
        snapshot = host / "obj/mksnapshot.ninja"
        flags = "cflags = -Os -march=x86-64-v3\nbuild x: clang_x64_v8_arm64_cxx x.cc\n"
        snapshot.write_text(flags)
        v8.verify_config(self.root, PI)
        snapshot.write_text(flags.replace("-Os", "-O2"))
        with self.assertRaisesRegex(RuntimeError, "mksnapshot"):
            v8.verify_config(self.root, PI)

    def test_cache(self):
        folder = v8.shared(PI)
        folder.mkdir(parents=True)
        files = {}
        for _, name in v8.assets(PI):
            (folder / name).write_bytes(name.encode())
            files[name] = digest(folder / name)
        manifest = folder / f"{PI}.json"
        self.assertFalse(v8.cached(PI, folder))
        atomic_json(manifest, {"version": v8.VERSION, "files": files})
        self.assertFalse(v8.cached(PI, folder))  # Legacy -O2 metadata.
        for field, value in (("recipe", "old"), ("cpu", "generic"), ("optimization", "2"), ("target", MACOS)):
            atomic_json(manifest, {**v8.manifest(PI, files), field: value})
            self.assertFalse(v8.cached(PI, folder))
        atomic_json(manifest, v8.manifest(PI, files))
        other = self.root / "second"
        with patch.object(v8, "download", side_effect=AssertionError("Unexpected download")):
            self.assertTrue(v8.ensure(PI, other))
            self.assertTrue(v8.cached(PI, other))
            for name in files:
                (other / name).write_bytes(b"damaged")
                self.assertFalse(v8.cached(PI, other))
                self.assertTrue(v8.ensure(PI, other))
                self.assertTrue(v8.cached(PI, other))
        with patch.object(v8, "GN_ARGS", "different"):
            self.assertFalse(v8.cached(PI, other))
            self.assertNotEqual(folder, v8.shared(PI))

    def test_cargo_env_after_cache_restore(self):
        folder = v8.shared(PI)
        folder.mkdir(parents=True)
        archive, binding = (name for _, name in v8.assets(PI))
        files = {}
        for name in (archive, binding):
            (folder / name).write_bytes(name.encode())
            files[name] = digest(folder / name)
        atomic_json(folder / f"{PI}.json", v8.manifest(PI, files))
        out = self.root / "new checkout"
        env = self.root / "env"
        env.write_text("OTHER=value\n")
        argv = ["build-v8.py", "--ensure", "--target", PI, "--out", str(out), "--cargo-env", str(env)]
        with patch.object(v8.sys, "argv", argv), patch.object(v8.subprocess, "check_output", return_value=f"host: {LINUX}"):
            v8.main()
        self.assertEqual(dict(line.split("=", 1) for line in env.read_text().splitlines()), {
            "OTHER": "value",
            "RUSTY_V8_ARCHIVE": str(out.resolve() / archive),
            "RUSTY_V8_ARCHIVE_SHA256": files[archive],
            "RUSTY_V8_SRC_BINDING_PATH": str(out.resolve() / binding),
        })

    def test_pinned_download(self):
        files = {}
        for _, name in v8.assets(LINUX):
            (self.root / name).write_bytes(name.encode())
            files[name] = digest(self.root / name)
            (self.root / (name + ".xz")).write_bytes(lzma.compress(name.encode()))
        out = self.root / "mirror"
        with patch.object(v8, "PUBLISHED", {LINUX: files}), patch.object(v8, "PUBLISHED_RECIPE", v8.recipe()):
            self.assertTrue(v8.download(LINUX, out))
            self.assertTrue(v8.cached(LINUX, out))
            (self.root / (name + ".xz")).write_bytes(lzma.compress(b"wrong binding"))
            with contextlib.redirect_stderr(io.StringIO()):
                self.assertFalse(v8.download(LINUX, out))
            self.assertTrue(v8.cached(LINUX, out))

    def test_vulkan_cache_includes_licenses_and_manifest(self):
        for name in macos_runtime.FILES:
            (self.root / name).write_bytes(name.encode())
        atomic_json(self.root / "hashes.json", {n: digest(self.root / n) for n in macos_runtime.FILES})
        self.assertTrue(macos_runtime.verified(self.root))
        (self.root / "MoltenVK_icd.json").write_bytes(b"{}")
        self.assertFalse(macos_runtime.verified(self.root))


if __name__ == "__main__":
    unittest.main()
