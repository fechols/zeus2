fn main() {
    #[cfg(target_os = "macos")]
    {
        println!("cargo:rerun-if-changed=src/sandbox/macos.m");
        cc::Build::new()
            .file("src/sandbox/macos.m")
            .compile("zeus_macos");
        for framework in ["Foundation", "IOSurface", "CoreFoundation"] {
            println!("cargo:rustc-link-lib=framework={framework}");
        }
    }
}
