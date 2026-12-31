"""Assemble local Apple Silicon builds and Developer ID distribution artifacts."""
import argparse
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import subprocess as sp
import tempfile

ROOT = Path(__file__).resolve().parents[1]
ID = "io.github.fechols.zeus2"
VERSION = re.search(r'^version = "([^"]+)"', (ROOT / "Cargo.toml").read_text(), re.M)[1]
APP = "Zeus 2.app"
CLI = "Zeus 2 CLI.app"
BREW = Path("/opt/homebrew/opt")
RUNTIME = {"vulkan-loader": "libvulkan.dylib", "molten-vk": "libMoltenVK.dylib"}


def run(*args):
    sp.run(args, check=True)


def output(*args):
    return sp.check_output(args, text=True).strip()


def identity(distribute):
    kind = "Developer ID Application" if distribute else "Apple Development"
    matches = re.findall(r'\b([A-F0-9]{40}) "' + kind + ':', output("security", "find-identity", "-v", "-p", "codesigning"))
    requested = os.environ.get("ZEUS_SIGN_IDENTITY")
    if requested:
        matches = [value for value in matches if value == requested]
    if len(matches) != 1:
        raise SystemExit(f"Need one valid {kind} signing identity. Select its SHA-1 fingerprint with ZEUS_SIGN_IDENTITY.")
    return matches[0]


class Build:
    def __init__(self, temp, distribute):
        self.temp = temp
        self.identity = identity(distribute)
        self.timestamp = "--timestamp" if distribute else "--timestamp=none"

    def sign(self, target, entitlements=()):
        flags = []
        if entitlements:
            path = self.temp / "entitlements.plist"
            path.write_bytes(plistlib.dumps({"com.apple.security." + e: True for e in entitlements}))
            flags = ["--entitlements", path]
        run("codesign", "--force", "--sign", self.identity, self.timestamp, "--options", "runtime", *flags, target)

    def executable(self, src, dst):
        dst.parent.mkdir(exist_ok=True, parents=True)
        run("xcrun", "vtool", "-set-build-version", "macos", "27.0", "27.0", "-replace", "-output", dst, src)
        dst.chmod(0o755)

    def vulkan(self, contents):
        libs = contents / "Frameworks"
        libs.mkdir()
        for pkg, name in RUNTIME.items():
            lib = libs / name
            shutil.copyfile(BREW / pkg / "lib" / name, lib)
            lib.chmod(0o755)
            run("install_name_tool", "-id", "@rpath/" + name, lib)
            self.sign(lib)
        manifest = contents / "Resources/vulkan/icd.d/MoltenVK_icd.json"
        manifest.parent.mkdir(parents=True, exist_ok=True)
        data = json.loads((BREW / "molten-vk/etc/vulkan/icd.d/MoltenVK_icd.json").read_text())
        data["ICD"]["library_path"] = "../../../Frameworks/libMoltenVK.dylib"
        manifest.write_text(json.dumps(data, indent=2))

    def bundle(self, src, dst, identifier, service=None):
        contents = dst / "Contents"
        self.executable(src, contents / "MacOS/zeus2")
        info = dict(CFBundleIdentifier=identifier, CFBundleExecutable="zeus2",
                    CFBundleName=dst.stem, CFBundleVersion=VERSION, CFBundleShortVersionString=VERSION,
                    CFBundlePackageType="XPC!" if service else "APPL", LSMinimumSystemVersion="27.0")
        ent = ["app-sandbox"]
        if service:
            info["XPCService"] = dict(ServiceType="Application", RunLoopType="dispatch_main")
            if service in ("play", "next"):
                # V8 uses pthread_jit_write_protect_np on Apple silicon.
                # Apple disallows this API with the callback allowlist entitlement.
                ent.append("cs.allow-jit")
        else:
            for role in ("inspect", "play", "next"):
                path = contents / "XPCServices" / (role.title() + ".xpc")
                self.bundle(src, path, identifier + "." + role, role)
            resources = contents / "Resources"
            resources.mkdir()
            for text in ("LICENSE", "COPYING-AGPL-3.0.txt", "PLAYER-LICENSE.txt"):
                shutil.copyfile(ROOT / text, resources / text)
            if ".tests" not in identifier:
                notice = self.temp / "THIRD-PARTY.txt"
                if not notice.exists():
                    notices("zeus2", notice)
                shutil.copyfile(notice, resources / notice.name)
            for pkg, name in (("vulkan-loader", "LICENSE.txt"), ("molten-vk", "LICENSE")):
                shutil.copyfile(BREW / pkg / name, resources / (pkg + "-LICENSE.txt"))
            if identifier in (ID, ID + ".tests.gui"):
                ent.extend(["files.user-selected.read-write", "files.bookmarks.app-scope"])
                self.icon(resources)
                info.update(CFBundleIconFile="Zeus.icns", NSHighResolutionCapable=True,
                            LSApplicationCategoryType="public.app-category.games",
                            UTExportedTypeDeclarations=[dict(UTTypeIdentifier=identifier + ".cartridge",
                                UTTypeDescription="Zeus 2 Cartridge", UTTypeConformsTo=["public.data"],
                                UTTypeTagSpecification={"public.filename-extension": ["zcart"]})],
                            CFBundleDocumentTypes=[dict(CFBundleTypeName="Zeus 2 Cartridge", CFBundleTypeRole="Viewer",
                                LSHandlerRank="Owner", LSItemContentTypes=[identifier + ".cartridge"])])
            else:
                ent = []  # Trusted terminal tools keep normal command-line path access.
        (contents / "Info.plist").write_bytes(plistlib.dumps(info))
        if service != "inspect":
            self.vulkan(contents)
        self.sign(dst, ent)

    def icon(self, resources):
        icon = self.temp / "Zeus.iconset"
        icon.mkdir()
        for size in (16, 32, 128, 256, 512):
            for scale in (1, 2):
                suffix = "@2x" if scale == 2 else ""
                name = f"icon_{size}x{size}{suffix}.png"
                output("sips", "-Z", str(size * scale), ROOT / "assets/zeus-logo.png", "--out", icon / name)
        run("iconutil", "-c", "icns", icon, "-o", resources / "Zeus.icns")

    def assemble(self, src, out, name, identifier):
        bundle = self.temp / name
        self.bundle(src, bundle, identifier)
        run("codesign", "--verify", "--deep", "--strict", bundle)
        if (out / name).exists():
            shutil.rmtree(out / name)
        shutil.move(bundle, out / name)


def notices(package, dst):
    run("python3", ROOT / "tools/notices.py", "--require-text", "--target", "aarch64-apple-darwin",
        "--package", package, "-o", dst)


def archive(src, dst):
    run("ditto", "-c", "-k", "--sequesterRsrc", "--keepParent", src, dst)


def notarize(path, profile, staple):
    run("xcrun", "notarytool", "submit", path, "--keychain-profile", profile, "--wait")
    for item in staple:
        run("xcrun", "stapler", "staple", item)
        run("xcrun", "stapler", "validate", item)


def package(build, out, profile):
    # Work in staging. A local packaging run never contacts the notary service.
    dest = ROOT / "target/macos" / ("distribution" if profile else "local")
    dest.mkdir(parents=True, exist_ok=True)
    image = build.temp / "image"
    image.mkdir()
    run("ditto", out / APP, image / APP)
    (image / "Applications").symlink_to("/Applications", target_is_directory=True)
    tools = build.temp / "Zeus 2 Developer"
    tools.mkdir()
    run("ditto", out / CLI, tools / CLI)
    (tools / "zeus2").symlink_to(CLI + "/Contents/MacOS/zeus2")
    build.executable(out / "zeus-cart", tools / "zeus-cart")
    build.sign(tools / "zeus-cart")
    notices("zeus-cart", tools / "THIRD-PARTY-zeus-cart.txt")
    for name in ("LICENSE", "README.md", "SECURITY.md", "MEASUREMENTS.md"):
        shutil.copyfile(ROOT / name, tools / name)
    (tools / "docs").mkdir()
    shutil.copyfile(ROOT / "docs/macos.md", tools / "docs/macos.md")
    # Ship tracked SDK sources, never local projects or build products.
    paths = sp.check_output(["git", "-C", ROOT, "ls-files", "-z", "sdk"]).split(b"\0")
    for raw in filter(None, paths):
        relative = Path(os.fsdecode(raw))
        (tools / relative).parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(ROOT / relative, tools / relative)
    run("python3", ROOT / "tools/rust-sdk.py", "--out", tools / "sdk/rust/sys")
    if profile:
        archive(image / APP, build.temp / "app.zip")
        notarize(build.temp / "app.zip", profile, [image / APP])
        archive(tools, build.temp / "tools.zip")
        notarize(build.temp / "tools.zip", profile, [tools / CLI])
    for app in (image / APP, tools / CLI):
        run("codesign", "--verify", "--deep", "--strict", app)
    run(tools / "zeus2", "--version")
    run(tools / "zeus-cart", "--version")
    stem = "Zeus-2-" + VERSION + "-macOS-arm64"
    dmg = build.temp / (stem + ".dmg")
    kit = build.temp / (stem + "-developer.zip")
    archive(tools, kit)
    run("unzip", "-tq", kit)
    run("diskutil", "image", "create", "from", "--volumeName", "Zeus 2", "--format", "UDZO", image, dmg)
    build.sign(dmg)
    if profile:
        notarize(dmg, profile, [dmg])
        run("spctl", "--assess", "--type", "execute", "--verbose", image / APP)
    volume = build.temp / "volume"
    volume.mkdir()
    run("diskutil", "image", "attach", "--readOnly", "--mountOptions", "nobrowse", "--mountPoint", volume, dmg)
    try:
        run("codesign", "--verify", "--strict", "--deep", volume / APP)
        if os.readlink(volume / "Applications") != "/Applications":
            raise SystemExit("invalid Applications link")
    finally:
        run("diskutil", "eject", volume)
    run("codesign", "--verify", "--strict", dmg)
    for artifact in (dmg, kit):
        os.replace(artifact, dest / artifact.name)
        print(dest / artifact.name)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=ROOT / "target/release")
    parser.add_argument("--test", type=Path, help="Package a native isolation or input test executable")
    parser.add_argument("--gui-test", action="store_true")
    parser.add_argument("--cli-only", action="store_true")
    parser.add_argument("--package", action="store_true")
    parser.add_argument("--release", action="store_true", help="Sign with Developer ID and submit to Apple")
    args = parser.parse_args()
    if (args.package or args.release) and (args.test or args.cli_only):
        parser.error("packaging requires both production bundles")
    profile = os.environ.get("ZEUS_NOTARY_PROFILE") if args.release else None
    if args.release and not profile:
        parser.error("set ZEUS_NOTARY_PROFILE to a notarytool keychain profile")
    args.out.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.out) as temp:
        build = Build(Path(temp), args.release)
        if args.test:
            if args.gui_test:
                build.assemble(args.test, args.out, APP, ID + ".tests.gui")
            else:
                build.assemble(args.test, args.out, CLI, ID + ".tests")
        else:
            build.assemble(args.out / "zeus2", args.out, CLI, ID + ".cli")
            if not args.cli_only:
                build.assemble(args.out / "zeus2", args.out, APP, ID)
            if args.package or args.release:
                run("python3", ROOT / "tools/audit-macos.py", args.out)
                package(build, args.out, profile)


if __name__ == "__main__":
    main()
