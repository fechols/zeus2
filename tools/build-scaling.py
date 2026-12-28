"""Regenerate the Vulkan presenter shaders. Normal builds use the checked-in binaries."""
from pathlib import Path
import subprocess

root = Path(__file__).resolve().parents[1]
for shader in sorted((root / "src/shell/shaders").glob("*.frag")):
    binary = shader.with_suffix(".spv")
    subprocess.run(["glslc", "--target-env=vulkan1.3", "--target-spv=spv1.6", "-Os",
                    "-I", root / "vendor/ffx-fsr", shader, "-o", binary], check=True)
    subprocess.run(["spirv-val", "--target-env", "vulkan1.3", binary], check=True)
