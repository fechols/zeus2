"""Build and cache the arm64 Vulkan libraries shipped inside the macOS bundles."""
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import tempfile
import urllib.request

from build_support import MACOS, atomic_json, cache_root, check_native, digest

MOLTEN = "v1.4.2"
MOLTEN_REVISION = "db66022459ffb663aa2b50f6b018bc2e124f5edf"
LOADER = "vulkan-sdk-1.4.370.0"
HEADERS = "v1.4.370"
# Extra sources match MoltenVK's ExternalRevisions, including its own headers.
PINS = {
    "MoltenVK": "6864db532f1dbbdb621a8d0ec13f24edae318fd9269dd3dd0cdff791334bb1cb",
    "Vulkan-Loader": "9cee8f35624609197e5d9893867bd49b6be2c527099925bf782c916883abaff3",
    "Vulkan-Headers": "7d26bdd22ada1173c8c537d6bea68e31a2bad9a019419d4572f24a1614d98e87",
    "CPM": "78ba32abdf798bc616bab7c73aac32a17bbd7b06ad9e26a6add69de8f3ae4791",
    "mvk-cereal": "12e10fb541270632f6683286ce8c7e8c321fe4addb53fa91ed498b95c1758f93",
    "mvk-Vulkan-Headers": "f492279345cbc10708b64fcd432b3ff6c8246a5837c4db2b649abba00cf82208",
    "mvk-SPIRV-Headers": "232899f1ad4104fb5bc377b94596c7621575eee62ad9a9e8f929b63a7dd8a7ad",
    "mvk-SPIRV-Tools": "20219c0962dffb0d7644bb3116a5923cfcf0526a569baa0b2a17343dd2fa6e5d",
    "mvk-SPIRV-Cross": "b81b9956289950570953738e666a031ca32ff64e4fc925eba89f227c42109518",
}
FILES = ("libvulkan.dylib", "libMoltenVK.dylib", "MoltenVK_icd.json",
         "vulkan-loader-LICENSE.txt", "molten-vk-LICENSE.txt")


def fetch(path, name, url):
    path.parent.mkdir(parents=True, exist_ok=True)
    with urllib.request.urlopen(url, timeout=180) as response, path.open("wb") as file:
        shutil.copyfileobj(response, file)
    if digest(path) != PINS[name]:
        raise ValueError(f"Unexpected SHA-256 for {name}")


def source(work, name, revision):
    owner = "USCiLab" if name == "mvk-cereal" else "KhronosGroup"
    repo = name.removeprefix("mvk-")
    archive = work / f"{name}.tgz"
    fetch(archive, name, f"https://codeload.github.com/{owner}/{repo}/tar.gz/{revision}")
    # Preserve MoltenVK's relative API header symlinks.
    folder = work / name
    folder.mkdir()
    subprocess.run(["tar", "-xzf", archive, "--strip-components", "1", "-C", folder], check=True)
    return folder


def configure(src, *options):
    build = src.parent / (src.name + "-build")
    flags = [f"-DCMAKE_{lang}_FLAGS_RELEASE=-Os -mcpu=apple-m1 -DNDEBUG"
             for lang in ("C", "CXX", "OBJC", "OBJCXX")]
    subprocess.run(["cmake", "-S", src, "-B", build, "-G", "Unix Makefiles",
                    "-DCMAKE_BUILD_TYPE=Release", "-DCMAKE_OSX_ARCHITECTURES=arm64",
                    "-DCMAKE_OSX_DEPLOYMENT_TARGET=27.0", "-DCMAKE_EXPORT_COMPILE_COMMANDS=ON",
                    "-DBUILD_TESTING=OFF", *flags, *options], check=True)
    return build


def library(build, target):
    records = json.loads((build / "compile_commands.json").read_bytes())
    checked = set()
    for entry in records:
        path = Path(entry["file"])
        if path.suffix in (".c", ".cc", ".cpp", ".cxx", ".m", ".mm"):
            check_native(entry["command"], MACOS, path)
            checked.add(path)
    if not checked:
        raise RuntimeError(f"No compiler records for {target}")
    print(f"Verified {len(checked)} commands for {target} and dependencies (-Os, apple-m1)")
    jobs = os.environ.get("CMAKE_BUILD_PARALLEL_LEVEL") or "4"
    subprocess.run(["cmake", "--build", build, "--target", target, "--parallel", jobs], check=True)


def licenses(out, sources):
    with out.open("wb") as file:
        for folder in sources:
            files = sorted(p for p in [*folder.glob("LICENSE*"), *(folder / "LICENSES").glob("*")] if p.is_file())
            if not files:
                raise RuntimeError(f"Missing licence for {folder}")
            for path in files:
                file.write(f"\n{folder.name} - {path.relative_to(folder)}\n\n".encode())
                file.write(path.read_bytes())


def build(work, out):
    headers = source(work, "Vulkan-Headers", "refs/tags/" + HEADERS)
    prefix = work / "headers"
    hbuild = configure(headers, f"-DCMAKE_INSTALL_PREFIX={prefix}", "-DVULKAN_HEADERS_ENABLE_TESTS=OFF")
    subprocess.run(["cmake", "--install", hbuild], check=True)
    loader = source(work, "Vulkan-Loader", "refs/tags/" + LOADER)
    lbuild = configure(loader, f"-DCMAKE_PREFIX_PATH={prefix}", "-DUPDATE_DEPS=OFF")
    library(lbuild, "vulkan")
    shutil.copyfile(lbuild / "loader/libvulkan.dylib", out / "libvulkan.dylib")
    licenses(out / "vulkan-loader-LICENSE.txt", [loader, headers])

    molten = source(work, "MoltenVK", "refs/tags/" + MOLTEN)
    # A source tarball has no .git. Use the tag's real commit for the
    # MoltenVK pipeline cache UUID, even if built inside a Zeus checkout.
    template = molten / "Templates/cmake/mvkGitRevDerived.h.in"
    template.write_text(template.read_text().replace("@MVK_GIT_REV@", MOLTEN_REVISION))
    fetch(work / "packages/cpm/CPM_0.40.8.cmake", "CPM",
          "https://github.com/cpm-cmake/CPM.cmake/releases/download/v0.40.8/CPM.cmake")
    deps = {}
    for name in ("SPIRV-Cross", "SPIRV-Tools", "SPIRV-Headers", "Vulkan-Headers", "cereal"):
        rev = (molten / f"ExternalRevisions/{name}_repo_revision").read_text().strip()
        deps[name] = source(work, "mvk-" + name, rev)
    mbuild = configure(molten, f"-DCPM_SOURCE_CACHE={work / 'packages'}",
                       *(f"-DCPM_{name}_SOURCE={folder}" for name, folder in deps.items()),
                       "-DFETCHCONTENT_FULLY_DISCONNECTED=ON", "-DMOLTEN_VK_WITH_CCACHE=OFF",
                       "-DBUILD_SHARED_LIBS=OFF",
                       "-DSPIRV_SKIP_TESTS=ON", "-DSPIRV_SKIP_EXECUTABLES=ON", "-DSPIRV_WERROR=OFF",
                       "-DMVK_USE_METAL_PRIVATE_API=OFF", "-DMVK_CONFIG_LOG_LEVEL=off")
    library(mbuild, "MoltenVK")
    shutil.copyfile(mbuild / "MoltenVK/libMoltenVK.dylib", out / "libMoltenVK.dylib")
    shutil.copyfile(mbuild / "MoltenVK_icd.json", out / "MoltenVK_icd.json")
    licenses(out / "molten-vk-LICENSE.txt", [molten, *deps.values()])


def verified(folder):
    try:
        return json.loads((folder / "hashes.json").read_bytes()) == {name: digest(folder / name) for name in FILES}
    except (OSError, ValueError):
        return False


def ensure():
    if platform.system() != "Darwin" or platform.machine() != "arm64":
        raise SystemExit("Build the bundled Vulkan libraries on Apple silicon.")
    key = hashlib.sha256(Path(__file__).read_bytes())
    for command in (["xcodebuild", "-version"], ["xcrun", "--sdk", "macosx", "--show-sdk-version"],
                    ["xcrun", "clang", "--version"], ["cmake", "--version"]):
        key.update(subprocess.check_output(command))
    folder = cache_root() / "macos-vulkan" / key.hexdigest()
    if verified(folder):
        print(f"Using verified arm64 Vulkan libraries in {folder}")
        return folder
    folder.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=folder) as tmp:
        work = Path(tmp)
        out = work / "runtime"
        out.mkdir()
        build(work, out)
        for name in FILES:
            if name.endswith(".dylib"):
                subprocess.run(["lipo", out / name, "-verify_arch", "arm64"], check=True)
            (out / name).replace(folder / name)
        atomic_json(folder / "hashes.json", {name: digest(folder / name) for name in FILES})
    return folder


if __name__ == "__main__":
    ensure()
