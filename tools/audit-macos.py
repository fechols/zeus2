"""Check actual signed bundles, entitlements, SDK warnings and runtime dependencies."""
import functools
import json
from pathlib import Path
import plistlib
import re
import subprocess as sp
import sys

from macos import APP, CLI, ID, ROOT, RUNTIME, output, run

# Only known upstream imports. Do not suppress compiler diagnostics for Zeus.
SDL = set("""
CGDisplayIOServicePort CGDisplayModeCopyPixelEncoding CVDisplayLinkCreateWithCGDisplay
CVDisplayLinkGetNominalOutputVideoRefreshPeriod CVDisplayLinkRelease NSFilenamesPboardType
UTTypeCopyPreferredTagWithClass UTTypeCreatePreferredIdentifierForTag
kUTTagClassMIMEType kUTTypeFileURL kUTTypeUTF8PlainText
""".split())
MOLTEN = {"kIOSurfaceIsGlobal", "mktemp", "sprintf"}
HEADERS = """
Cocoa/Cocoa.h Metal/Metal.h CoreVideo/CoreVideo.h CoreAudio/CoreAudio.h
AudioToolbox/AudioToolbox.h QuartzCore/QuartzCore.h IOKit/IOKitLib.h IOKit/hid/IOHIDLib.h
IOKit/ps/IOPowerSources.h IOKit/graphics/IOGraphicsLib.h GameController/GameController.h
CoreHaptics/CoreHaptics.h Security/Security.h Carbon/Carbon.h CoreMedia/CoreMedia.h
ApplicationServices/ApplicationServices.h IOSurface/IOSurface.h sandbox.h servers/bootstrap.h
libproc.h spawn.h mach/mach.h mach/mach_vm.h xpc/xpc.h dlfcn.h sys/sysctl.h sys/mman.h
pthread.h unistd.h os/log.h
""".split()
FLAGS = ["-mmacosx-version-min=27.0", "-fsyntax-only", "-fblocks",
         "-Wdeprecated-declarations", "-Wunguarded-availability"]


def require(ok, why):
    if not ok:
        raise SystemExit(why)


@functools.cache
def declarations(symbols):
    # Only C imports with declarations in these headers can be diagnosed.
    # Taking the address of unavailable macros, aliases and Rust symbols
    # produces unrelated errors. Keep a known deprecated symbol as a control.
    src = "".join("#import <" + h + ">\n" for h in HEADERS)
    src += 'void audit(void) {\n(void)&CGDisplayIOServicePort;\n'
    src += "".join("(void)&" + name + ";\n" for name in symbols) + "}\n"
    result = sp.run(["xcrun", "clang", *FLAGS, "-ferror-limit=0", "-x", "objective-c", "-"],
                    input=src, text=True, stderr=sp.PIPE)
    warnings = set(re.findall(r"^<stdin>:\d+:\d+: warning: '(\w+)' is (?:deprecated|only available)",
                              result.stderr, flags=re.M))
    require("CGDisplayIOServicePort" in warnings and "fatal error:" not in result.stderr,
            "SDK declaration probe failed, review headers and control symbol")
    found = warnings.intersection(symbols)
    print(f"Checked {len(symbols)} imported names. SDK warnings: {', '.join(sorted(found)) or 'none'}")
    return found


def binary(path):
    require(output("lipo", "-archs", path) == "arm64", f"unexpected architecture: {path}")
    for line in output("otool", "-L", path).splitlines()[1:]:
        dep = line.strip().split(" (compatibility")[0]
        require(dep.startswith(("/System/Library/", "/usr/lib/")) or dep == "@rpath/" + path.name,
                f"external runtime dependency in {path}: {dep}")
    imports = tuple(sorted(set(re.findall(r"^_([a-zA-Z]\w+)$", output("nm", "-u", path), re.M))))
    require(not set(imports).intersection({"sandbox_init", "sandbox_free_error", "bootstrap_register",
                                         "posix_spawn_file_actions_addchdir_np"}),
            f"retired isolation API in {path}")
    allow = {"zeus2": SDL, "libMoltenVK.dylib": MOLTEN}.get(path.name, set())
    new = declarations(imports) - allow
    require(not new, f"new SDK deprecation in {path}: {sorted(new)}")


def signature(path, expected, team=None):
    detail = sp.check_output(["codesign", "-dvvv", path], stderr=sp.STDOUT, text=True)
    match = re.search(r"^TeamIdentifier=(\w+)$", detail, re.M)
    require(match and "(runtime)" in detail and (team is None or team == match[1]),
            f"wrong signing team or missing hardened runtime: {path}")
    ent = sp.check_output(["codesign", "-d", "--entitlements", "-", path], stderr=sp.DEVNULL, text=True)
    keys = re.findall(r"\[Key\] ([^\n]+)", ent)
    require(set(keys) == {"com.apple.security." + k for k in expected}
            and ent.count("[Bool] true") == len(keys), f"unexpected entitlements: {path}")
    return match[1]


def audit(out):
    for path in ["zap/src/darwin.c", "src/sandbox/macos.m", "src/mac_app.m", "tests/macos/input.m"]:
        extra = ["-fobjc-arc"] if path.endswith(".m") else []
        run("xcrun", "clang", *FLAGS, "-Werror", *extra, ROOT / path)
    binary(out / "zeus-cart")
    team = None
    for name, base in [(APP, ID), (CLI, ID + ".cli")]:
        host = out / name
        run("codesign", "--verify", "--strict", "--deep", host)
        for role in ("", "inspect", "play", "next"):
            bundle = host if not role else host / "Contents/XPCServices" / (role.title() + ".xpc")
            where = bundle / "Contents"
            info = plistlib.loads((where / "Info.plist").read_bytes())
            expected = base + ("." + role if role else "")
            require(info["CFBundleIdentifier"] == expected and info["LSMinimumSystemVersion"] == "27.0",
                    f"unexpected identifier or deployment target: {bundle}")
            ent = {"app-sandbox"} if role or name == APP else set()
            if role in ("play", "next"):
                ent.update(["cs.allow-jit", "cs.jit-write-allowlist"])
            elif not role and name == APP:
                ent.update(["files.user-selected.read-write", "files.bookmarks.app-scope"])
            team = signature(bundle, ent, team)
            binary(where / "MacOS/zeus2")
            if role == "inspect":
                require(not (where / "Frameworks").exists(), "inspector contains a GPU runtime")
                continue
            manifest = where / "Resources/vulkan/icd.d/MoltenVK_icd.json"
            lib = json.loads(manifest.read_text())["ICD"]["library_path"]
            require((manifest.parent / lib).resolve() == (where / "Frameworks/libMoltenVK.dylib").resolve(),
                    f"external ICD manifest: {bundle}")
            for lib in RUNTIME.values():
                file = where / "Frameworks" / lib
                signature(file, set(), team)
                binary(file)
    print("Both hosts, all six XPC bundles, libraries and packer passed")


if __name__ == "__main__":
    audit(Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / "target/release")
