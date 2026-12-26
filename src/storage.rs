//! Checked local storage. The limit comes from the consumer, never the frame.
use anyhow::{Context, Result, ensure};
use std::{fs::File, io::Read, path::Path};
use zeus_cart::zstd;

pub fn read(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let max = limit * 2 + 65536;
    ensure!(path.metadata()?.is_file(), "expected a file");
    let file = File::open(path)?;
    ensure!(file.metadata()?.is_file(), "expected a file");
    let mut packed = Vec::new();
    file.take((max + 1) as u64).read_to_end(&mut packed)?;
    if packed.len() > max {
        return Err(zstd::Error::TooLarge).context("oversized compressed file");
    }
    zstd::decode(&packed, limit).with_context(|| format!("damaged {}", path.display()))
}

pub fn replace(path: &Path, plain: &[u8], limit: usize) -> Result<()> {
    publish(path, plain, limit)?;
    sync_directory(path.parent().context("missing storage folder")?)
}

/// After publication the new contents are visible even if the subsequent
/// directory sync fails. Save transactions update their in-memory view here.
pub fn publish(path: &Path, plain: &[u8], limit: usize) -> Result<()> {
    prepare(path, plain, limit)?.persist(path)?;
    Ok(())
}

/// Complete all writes before changing either catalog in a save transaction.
pub fn prepare(path: &Path, plain: &[u8], limit: usize) -> Result<tempfile::NamedTempFile> {
    ensure!(plain.len() <= limit, "storage limit exceeded");
    let parent = path.parent().context("missing storage folder")?;
    let mut out = tempfile::NamedTempFile::new_in(parent)?;
    zstd::write(&mut out, plain)?;
    out.as_file().sync_all()?;
    Ok(out)
}

pub fn sync_directory(_path: &Path) -> Result<()> {
    #[cfg(unix)]
    File::open(_path)?.sync_all()?;
    Ok(())
}
