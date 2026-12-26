//! Builds SPIRV-Tools (vendor/spirv-tools, a git submodule, with its
//! grammar from vendor/spirv-headers, another) with CMake as a static
//! library, its core alone (the validator and the binary parser: no
//! optimizer, linker, reducer, tools or tests), and the small C++ shim the
//! crate calls (src/shim.cpp). CMake runs Python to make SPIRV-Tools'
//! tables from the grammar.

use std::path::{Path, PathBuf};

fn main() {
    let vendor = Path::new(env!("CARGO_MANIFEST_DIR")).join("../vendor");
    let (tools, headers) = (vendor.join("spirv-tools"), vendor.join("spirv-headers"));
    for (dir, needed) in [(&tools, "CMakeLists.txt"), (&headers, "include/spirv/unified1/spirv.core.grammar.json")] {
        if !dir.join(needed).exists() {
            panic!(
                "{} is not there. SPIRV-Tools and SPIRV-Headers are git submodules:\n  \
                 git submodule update --init vendor/spirv-tools vendor/spirv-headers",
                dir.join(needed).display()
            );
        }
    }

    // (SPIRV-Tools' CMake writes the paths into strings, where a backslash
    // is an escape: forward slashes, without Windows' verbatim prefix.)
    let cmake_path = |p: &Path| p.canonicalize().unwrap().display().to_string().trim_start_matches(r"\\?\").replace('\\', "/");
    let (tools, headers) = (PathBuf::from(cmake_path(&tools)), PathBuf::from(cmake_path(&headers)));

    let mut config = cmake::Config::new(&tools);
    // Always optimised: every module a program makes is validated.
    config
        .profile("Release")
        .define("BUILD_SHARED_LIBS", "OFF")
        .define("SPIRV-Headers_SOURCE_DIR", cmake_path(&headers))
        .define("SPIRV_SKIP_EXECUTABLES", "ON")
        .define("SPIRV_SKIP_TESTS", "ON")
        .define("SPIRV_WERROR", "OFF")
        .define("SPIRV_TOOLS_BUILD_STATIC", "ON")
        .define("SKIP_SPIRV_TOOLS_INSTALL", "ON");
    let out = config.build_target("SPIRV-Tools-static").build();

    let lib = find_library(&out.join("build")).unwrap_or_else(|| panic!("no SPIRV-Tools library under {}", out.display()));
    let name = lib.file_stem().unwrap().to_str().unwrap();
    let name = if lib.extension().is_some_and(|e| e == "a") { name.strip_prefix("lib").unwrap_or(name) } else { name };

    // The shim, against SPIRV-Tools' C interface.
    let mut shim = cc::Build::new();
    shim.cpp(true).file("src/shim.cpp").include(tools.join("include")).std("c++17");
    shim.compile("zeus_spirv_shim");

    // (After the shim, which uses it.)
    println!("cargo:rustc-link-search=native={}", lib.parent().unwrap().display());
    println!("cargo:rustc-link-lib=static={name}");
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if !std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|e| e == "msvc") {
        println!("cargo:rustc-link-lib={}", if target_os == "macos" { "c++" } else { "stdc++" });
    }
    println!("cargo:rerun-if-changed={}", headers.join("include").display());
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/shim.cpp");
    println!("cargo:rerun-if-changed={}", tools.join("CMakeLists.txt").display());
    println!("cargo:rerun-if-changed={}", tools.join("source").display());
}

fn find_library(dir: &Path) -> Option<PathBuf> {
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).ok()?.flatten() {
            let path = entry.path();
            if path.is_dir() {
                dirs.push(path);
                continue;
            }
            let name = path.file_name().unwrap().to_string_lossy().to_string();
            let library = name.ends_with(".a") || name.ends_with(".lib");
            if library && (name == "libSPIRV-Tools.a" || name == "SPIRV-Tools.lib") {
                return Some(path);
            }
        }
    }
    None
}
