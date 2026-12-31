fn main() {
    #[cfg(target_os = "macos")]
    {
        println!("cargo:rerun-if-changed=src/darwin.c");
        cc::Build::new()
            .file("src/darwin.c")
            .flags([
                "-Werror=deprecated-declarations",
                "-Werror=unguarded-availability-new",
                "-mmacosx-version-min=27.0",
            ])
            .compile("zap_darwin");
    }
}
