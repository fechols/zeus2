//! Even developer and headless sessions update the shared play-time counters.
use std::{fs, process::Command};

#[test]
fn every_writer_respects_the_library_lock() -> anyhow::Result<()> {
    let data = tempfile::tempdir()?;
    let lock = fs::File::create(data.path().join("console.lock"))?;
    lock.try_lock()?;
    let library = data.path().join("library.json.zst");
    fs::write(&library, b"must not be loaded or replaced")?;
    for flags in [
        &["--shell-script", "back"][..],
        &["--headless"],
        &["--headless", "--dev-saves"],
        &["--watch", "--dev-saves", "--shell-script", "back"],
    ] {
        let output = Command::new(std::env::var_os("CARGO_BIN_EXE_zeus2").unwrap_or_else(|| env!("CARGO_BIN_EXE_zeus2").into()))
            .arg("unused.zcart").arg("--data").arg(data.path()).args(flags)
            .output()?;
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success());
        assert!(error.contains("already running"), "{flags:?}: {error}");
        assert_eq!(fs::read(&library)?, b"must not be loaded or replaced");
    }
    Ok(())
}
