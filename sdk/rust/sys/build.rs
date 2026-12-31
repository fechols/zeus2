fn main() {
    let wide = match std::env::var("TARGET").unwrap().as_str() {
        "wasm32-wasip1-threads" => false,
        "wasm64-wasip1-threads" => true,
        _ => panic!("Zeus games require a threaded WASI target"),
    };
    let lib = if wide { "zeus64" } else { "zeus" };
    println!("cargo:rerun-if-env-changed=ZEUS_SYSROOT");
    let here = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    // Only source checkouts build the support library locally. The released
    // SDK always uses the bundled archive and needs no host C toolchain.
    let script = std::path::Path::new(&here).join("../../../tools/rust-sdk.py");
    let bundled = std::path::Path::new(&here).join(format!("lib{lib}.a"));
    let here = if !bundled.is_file() && script.is_file() {
        println!("cargo:rerun-if-changed=turbo.c");
        println!("cargo:rerun-if-changed=../../lib");
        println!("cargo:rerun-if-changed=../../include");
        println!("cargo:rerun-if-changed={}", script.display());
        println!("cargo:rerun-if-env-changed=WASI_SDK");
        let out = std::env::var("OUT_DIR").unwrap();
        let python = std::env::var("PYTHON").unwrap_or_else(|_| {
            if cfg!(windows) {
                "python".into()
            } else {
                "python3".into()
            }
        });
        let ok = std::process::Command::new(python)
            .env("ZEUS_TARGET", if wide { "wasm64" } else { "wasm32" })
            .arg(script)
            .arg("--out")
            .arg(&out)
            .status()
            .unwrap();
        assert!(ok.success(), "failed to compile Zeus SDK support");
        out
    } else {
        assert!(
            bundled.is_file(),
            "Zeus SDK is missing its Wasm support archive"
        );
        println!("cargo:rerun-if-changed=lib{lib}.a");
        here
    };
    println!("cargo:rustc-link-search=native={here}");
    println!("cargo:rustc-link-lib=static={lib}");
}
