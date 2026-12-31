fn main() {
    #[cfg(target_os = "macos")]
    {
        println!("cargo:rerun-if-changed=src/darwin.c");
        cc::Build::new().file("src/darwin.c").compile("zap_darwin");
    }
}
