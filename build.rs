fn main() {
    #[cfg(target_os = "macos")]
    {
        println!("cargo:rerun-if-changed=src/sandbox/macos.m");
        println!("cargo:rerun-if-changed=src/mac_app.m");
        cc::Build::new()
            .file("src/mac_app.m")
            .file("src/sandbox/macos.m")
            .flags([
                "-fobjc-arc",
                "-fblocks",
                "-Werror=deprecated-declarations",
                "-Werror=unguarded-availability-new",
                "-mmacosx-version-min=27.0",
            ])
            .compile("zeus_macos");
        for framework in [
            "Foundation",
            "IOSurface",
            "CoreFoundation",
            "AppKit",
            "Security",
            "UniformTypeIdentifiers",
        ] {
            println!("cargo:rustc-link-lib=framework={framework}");
        }
    }
}
