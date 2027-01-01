//! The catalog names immutable blobs by broker-generated IDs. Only replacing
//! the catalog commits a write, a recursive removal, or a whole restore.
use crate::storage;
use anyhow::{Context, Result, ensure};
#[cfg(test)]
use anyhow::bail;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};
use zeus_cart::{valid_path, zstd};
use zeus_runtime::ipc::{QUOTA, Save, SaveOp};

const CATALOG_LIMIT: usize = 8 << 20;
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
struct Blob {
    id: u64,
    len: usize,
}
type Catalog = BTreeMap<String, Option<Blob>>; // None represents an explicit directory.

#[derive(Debug)]
pub struct Damaged(pub String);
impl std::fmt::Display for Damaged {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "damaged save {}", self.0)
    }
}
impl std::error::Error for Damaged {}

fn safe(path: &Path) -> Result<()> {
    // Includes the "Zeus 2" folder on removable media. No guest name is a host path.
    for entry in path.ancestors().take(5) {
        match entry.symlink_metadata() {
            Ok(meta) => {
                ensure!(!meta.is_symlink(), "linked save paths are unsupported");
                #[cfg(windows)]
                {
                    use std::os::windows::fs::MetadataExt;
                    ensure!(
                        meta.file_attributes()
                            & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT
                            == 0,
                        "linked save paths are unsupported"
                    );
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

fn validate(files: &Catalog) -> Result<usize> {
    ensure!(files.len() <= 4096, "too many save entries");
    let mut ids = BTreeSet::new();
    let mut size = 0usize;
    for (key, entry) in files {
        let name = key.strip_suffix('/').unwrap_or(key);
        ensure!(
            valid_path(name) && key.ends_with('/') == entry.is_none(),
            "invalid save entry"
        );
        if let Some(blob) = entry {
            ensure!(
                ids.insert(blob.id) && blob.len <= QUOTA - size,
                "invalid save size or duplicate blob"
            );
            size += blob.len;
        } else {
            ensure!(!files.contains_key(name), "conflicting save entries");
        }
        if let Some((parent, _)) = name.rsplit_once('/') {
            ensure!(
                files.contains_key(&format!("{parent}/")),
                "missing save directory"
            );
        }
    }
    Ok(size)
}
fn catalog(path: &Path) -> Result<Catalog> {
    safe(path)?;
    let files = serde_json::from_slice(&storage::read(path, CATALOG_LIMIT)?)?;
    validate(&files).context(Damaged("catalog".into()))?;
    Ok(files)
}
pub fn used(path: &Path) -> Result<usize> {
    Ok(usage(&catalog(path)?))
}
fn usage(files: &Catalog) -> usize {
    files.values().flatten().map(|b| b.len).sum()
}
fn blob_path(path: &Path, id: u64) -> PathBuf {
    path.with_extension("files").join(format!("{id:016x}.zst"))
}
fn read_blob(path: &Path, blob: Blob) -> Result<Vec<u8>> {
    safe(path)?;
    let data = storage::read(path, blob.len)?;
    if data.len() != blob.len {
        return Err(Damaged("incorrect save length".into()).into());
    }
    Ok(data)
}

pub struct Store {
    path: PathBuf,
    entries: Catalog,
    _lock: Option<File>,
    held: Option<Held>,
}

/// Browsing must not create, prune or lock a real save set. Unchanged
/// blobs stay on disk. Only newly written data consumes extra memory.
struct Held {
    // Only a library preview has a catalog to which it can publish.
    base: Option<Catalog>,
    writes: BTreeMap<String, Vec<u8>>,
}

impl Store {
    fn acquire(path: PathBuf) -> Result<Self> {
        let lock = path.with_extension("lock");
        let dir = path.with_extension("files");
        for p in [&path, &lock, &dir] {
            safe(p)?;
        }
        fs::create_dir_all(&dir)?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(lock)?;
        lock.try_lock().context("save set already in use")?;
        Ok(Self { path, entries: Catalog::new(), _lock: Some(lock), held: None })
    }
    pub fn open(path: PathBuf) -> Result<Self> {
        let mut store = Self::acquire(path)?;
        if store.path.try_exists()? {
            store.entries = catalog(&store.path).context("damaged save catalog")?;
            store.prune()?;
        } else {
            store.commit(Catalog::new())?;
        }
        Ok(store)
    }

    pub fn snapshot(&self) -> Result<Vec<(String, Option<Vec<u8>>)>> {
        self.entries
            .iter()
            .map(|(name, blob)| {
                let bytes = blob.map(|b| read_blob(&blob_path(&self.path, b.id), b)).transpose()?;
                Ok((name.trim_end_matches('/').into(), bytes))
            })
            .collect()
    }

    pub fn preview(path: PathBuf, fresh: bool) -> Result<Self> {
        let base = if !fresh && path.try_exists()? { catalog(&path)? } else { Catalog::new() };
        Ok(Self {
            path, entries: base.clone(), _lock: None,
            held: Some(Held { base: Some(base), writes: BTreeMap::new() }),
        })
    }

    /// A replay has no backing catalog, even when seeded from a snapshot.
    pub fn replay() -> Self {
        Self {
            path: PathBuf::new(), entries: Catalog::new(), _lock: None,
            held: Some(Held { base: None, writes: BTreeMap::new() }),
        }
    }

    /// One catalog rename publishes the entire provisional session. A cart
    /// with its own demo keeps its progress separate, including deletions.
    pub fn choose(&mut self, demo: bool) -> Result<()> {
        let held = self.held.as_ref().context("already chosen")?;
        let base = held.base.as_ref().context("a replay cannot publish saves")?;
        let mut real = Self::open(self.path.clone())?;
        if !demo {
            ensure!(base == &real.entries, "saves changed during preview");
            let mut next = self.entries.clone();
            for (name, bytes) in &held.writes {
                let blob = real.stage(bytes.len(), |out, _| Ok(zstd::write(out, bytes)?))?;
                next.insert(name.clone(), Some(blob));
            }
            if next != real.entries {
                real.commit(next)?;
            }
        }
        *self = real;
        Ok(())
    }

    // Only collect our own blob filenames. Other files and links are never followed.
    fn prune(&self) -> Result<()> {
        let live: BTreeSet<_> = self.entries.values().flatten().map(|b| b.id).collect();
        let dir = self.path.with_extension("files");
        safe(&dir)?;
        for item in fs::read_dir(&dir)? {
            let item = item?;
            let name = item.file_name();
            if let Some(n) = name.to_str().and_then(|s| s.strip_suffix(".zst"))
                && n.len() == 16
                && n.bytes().all(|b| b.is_ascii_hexdigit())
                && !live.contains(&u64::from_str_radix(n, 16)?)
                && item.file_type()?.is_file()
            {
                fs::remove_file(item.path())?;
            }
        }
        Ok(())
    }

    fn stage(
        &self,
        len: usize,
        write: impl FnOnce(&mut File, &Path) -> Result<()>,
    ) -> Result<Blob> {
        let id = getrandom::u64().map_err(|e| anyhow::anyhow!("{e}"))?;
        let path = blob_path(&self.path, id);
        safe(&path)?;
        let mut out = File::create_new(&path)?;
        if let Err(e) = write(&mut out, &path).and_then(|_| Ok(out.sync_all()?)) {
            drop(out);
            let _ = fs::remove_file(path);
            return Err(e);
        }
        Ok(Blob { id, len })
    }

    fn commit(&mut self, next: Catalog) -> Result<()> {
        if let Some(held) = self.held.as_mut() {
            held.writes.retain(|name, _| next.contains_key(name));
            self.entries = next;
            return Ok(());
        }
        self.commit_with_undo(next, false)
    }

    fn commit_with_undo(&mut self, next: Catalog, preserve: bool) -> Result<()> {
        validate(&next)?;
        storage::sync_directory(&self.path.with_extension("files"))?;
        let catalog = storage::prepare(&self.path, &serde_json::to_vec(&next)?, CATALOG_LIMIT)?;
        let publish = || {
            catalog.persist(&self.path)?;
            Ok(())
        };
        if preserve {
            keep_then(&self.path, publish)?;
        } else {
            publish()?;
        }
        let old = std::mem::replace(&mut self.entries, next);
        // Keep both generations until the rename has reached durable storage.
        storage::sync_directory(self.path.parent().context("missing save folder")?)?;
        for (key, blob) in old {
            if let Some(blob) = blob
                && self.entries.get(&key) != Some(&Some(blob))
            {
                let _ = fs::remove_file(blob_path(&self.path, blob.id));
            }
        }
        Ok(())
    }

    pub fn handle(&mut self, req: Save) -> Result<Vec<u8>> {
        let name = req.path.as_str();
        ensure!(name.is_empty() || valid_path(name), "TypeMismatchError");
        let dir = if name.is_empty() {
            String::new()
        } else {
            format!("{name}/")
        };
        let files = &self.entries;
        match req.op {
            SaveOp::Read => {
                let blob = files
                    .get(name)
                    .copied()
                    .flatten()
                    .context("NotFoundError")?;
                if let Some(bytes) = self.held.as_ref().and_then(|h| h.writes.get(name)) {
                    return Ok(bytes.clone());
                }
                return read_blob(&blob_path(&self.path, blob.id), blob)
                    .with_context(|| Damaged(name.to_owned()));
            }
            SaveOp::Estimate => return Ok((usage(files) as u64).to_le_bytes().to_vec()),
            SaveOp::List => {
                ensure!(name.is_empty() || files.contains_key(&dir), "NotFoundError");
                return Ok(files
                    .keys()
                    .filter_map(|k| k.strip_prefix(&dir))
                    .filter(|k| !k.is_empty() && !k.trim_end_matches('/').contains('/'))
                    .flat_map(|k| k.bytes().chain([0]))
                    .collect());
            }
            SaveOp::Write | SaveOp::Mkdir => {
                ensure!(!name.is_empty(), "InvalidModificationError");
                if let Some((parent, _)) = name.rsplit_once('/') {
                    ensure!(files.contains_key(&format!("{parent}/")), "NotFoundError");
                }
                let is_dir = req.op == SaveOp::Mkdir;
                ensure!(
                    !files.contains_key(if is_dir { name } else { &dir }),
                    "TypeMismatchError"
                );
                let key = if is_dir { dir.as_str() } else { name };
                ensure!(
                    files.contains_key(key) || files.len() < 4096,
                    "QuotaExceededError"
                );
                let mut next = files.clone();
                let blob = if is_dir {
                    None
                } else {
                    let old = files.get(name).copied().flatten().map_or(0, |b| b.len);
                    ensure!(
                        usage(files) - old + req.bytes.len() <= QUOTA,
                        "QuotaExceededError"
                    );
                    if let Some(held) = &mut self.held {
                        // Provisional IDs never reach disk or identify a read.
                        let len = req.bytes.len();
                        held.writes.insert(name.to_owned(), req.bytes);
                        Some(Blob { id: 0, len })
                    } else {
                        Some(self.stage(req.bytes.len(), |out, _| Ok(zstd::write(out, &req.bytes)?))?)
                    }
                };
                next.insert(key.to_owned(), blob);
                self.commit(next)?;
            }
            SaveOp::Remove | SaveOp::Recursive => {
                ensure!(
                    !name.is_empty() && (files.contains_key(name) || files.contains_key(&dir)),
                    "NotFoundError"
                );
                ensure!(
                    req.op == SaveOp::Recursive
                        || !files.keys().any(|k| k != &dir && k.starts_with(&dir)),
                    "InvalidModificationError"
                );
                let mut next = files.clone();
                next.retain(|key, _| key != name && !key.starts_with(&dir));
                self.commit(next)?;
            }
        }
        Ok(vec![])
    }
}

pub fn delete(path: &Path) -> Result<()> {
    remove(path, true)
}
fn remove(path: &Path, preserve: bool) -> Result<()> {
    let store = Store::acquire(path.to_owned())?;
    if preserve {
        keep_then(path, || Ok(fs::remove_file(path)?))?;
    } else {
        fs::remove_file(path)?;
    }
    storage::sync_directory(path.parent().context("missing save folder")?)?;
    store.prune()
}

/// Where the set that a restore, a deletion or a newly trusted build could
/// change is kept: one generation, beside the saves.
pub fn previous(path: &Path) -> PathBuf {
    path.with_extension("undo.zst")
}
/// Only confirmed damage to the *local* set can justify a separate offer
/// to replace it without an undo copy. In particular, I/O errors cannot.
#[derive(Debug)]
pub struct LocalDamage;
impl std::fmt::Display for LocalDamage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("damaged local saves")
    }
}
impl std::error::Error for LocalDamage {}

fn damaged(path: &Path) -> Result<bool> {
    let files = match catalog(path) {
        Ok(c) => c,
        Err(e) if e.is::<zstd::Error>() || e.is::<serde_json::Error>() || e.is::<Damaged>() => return Ok(true),
        Err(e) => return Err(e),
    };
    for blob in files.values().flatten() {
        let file = blob_path(path, blob.id);
        safe(&file)?;
        if !file.try_exists()? {
            return Ok(true);
        }
        match read_blob(&file, *blob) {
            Err(e) if e.is::<zstd::Error>() || e.is::<Damaged>() => return Ok(true),
            Err(e) => return Err(e),
            Ok(_) => {}
        }
    }
    Ok(false)
}

/// Stage and verify the current set before a destructive change. Retain
/// the old undo blobs until the change has actually been published.
pub fn keep_then(path: &Path, change: impl FnOnce() -> Result<()>) -> Result<()> {
    safe(path)?;
    if !path.try_exists()? {
        return change();
    }
    let mut undo = Store::acquire(previous(path))?;
    let rollback = if undo.path.try_exists()? {
        // A small copy of the index suffices: the blobs are immutable.
        let mut file = tempfile::NamedTempFile::new_in(undo.path.parent().unwrap())?;
        let max = (CATALOG_LIMIT * 2 + 65536) as u64;
        ensure!(undo.path.is_file(), "invalid undo catalog");
        let n = std::io::copy(&mut File::open(&undo.path)?.take(max + 1), &mut file)?;
        ensure!(n <= max, "oversized undo catalog");
        file.as_file().sync_all()?;
        Some(file)
    } else {
        None
    };
    if let Err(e) = copy_into(path, &mut undo, Transfer::Copy) {
        if damaged(path)? {
            return Err(e.context(LocalDamage));
        }
        return Err(e.context("could not keep the previous saves"));
    }
    if let Err(e) = change() {
        match rollback {
            Some(file) => { file.persist(&undo.path)?; }
            None => fs::remove_file(&undo.path)?,
        }
        storage::sync_directory(undo.path.parent().unwrap())?;
        for blob in undo.entries.values().flatten() {
            let _ = fs::remove_file(blob_path(&undo.path, blob.id));
        }
        return Err(e);
    }
    let _ = undo.prune();
    Ok(())
}
/// Restore the last preserved set, consuming it only after a successful copy.
pub fn undo(path: &Path) -> Result<()> {
    let kept = previous(path);
    transfer(&kept, path, Transfer::Copy)?;
    remove(&kept, false)
}

#[derive(Clone, Copy, PartialEq)]
pub enum Transfer {
    Copy,
    Restore,
    Recover,
    ReplaceDamaged,
}

/// Normal transfers replace the complete set. Separately confirmed recovery
/// merges verified source files and leaves skipped and unrelated paths alone.
pub fn transfer(src: &Path, dst: &Path, mode: Transfer) -> Result<(usize, usize)> {
    ensure!(src != dst, "same save location");
    let mut store = Store::acquire(dst.to_owned())?;
    if mode == Transfer::ReplaceDamaged {
        ensure!(damaged(dst)?, "the local saves have changed");
    }
    let counts = copy_into(src, &mut store, mode)?;
    let _ = store.prune();
    Ok(counts)
}

fn copy_into(src: &Path, store: &mut Store, mode: Transfer) -> Result<(usize, usize)> {
    let source = catalog(src)?;
    let recover = mode == Transfer::Recover;
    if recover && store.path.try_exists()? {
        store.entries = catalog(&store.path)?;
    }
    let mut next = store.entries.clone();
    let mut skipped = 0;
    let mut staged_ids = Vec::new();
    let result = (|| -> Result<()> {
        for (key, entry) in source {
            let Some(blob) = entry else {
                if !recover {
                    next.insert(key, None);
                }
                continue;
            };
            // Recovery never removes a destination directory to install a
            // file, or replaces a file with a directory. Skip only that path.
            if recover
                && (next.contains_key(&format!("{key}/"))
                    || key
                        .match_indices('/')
                        .any(|(i, _)| next.contains_key(&key[..i])))
            {
                skipped += 1;
                continue;
            }
            let path = blob_path(src, blob.id);
            safe(&path)?;
            let staged = store.stage(blob.len, |out, staged| {
                // Verify the staged bytes once, including any corruption during transfer.
                if !path.try_exists()? || !path.metadata()?.is_file() {
                    return Err(Damaged(key.clone()).into());
                }
                let mut input = File::open(&path)?;
                let max = (blob.len * 2 + 65536) as u64;
                if !input.metadata()?.is_file()
                    || std::io::copy(&mut input.by_ref().take(max + 1), out)? > max
                {
                    return Err(Damaged(key.clone()).into());
                }
                if let Err(e) = read_blob(staged, blob) {
                    // Recovery may skip a corrupt slot, never a drive I/O error.
                    if e.is::<zstd::Error>() || e.is::<Damaged>() {
                        return Err(e.context(Damaged(key.clone())));
                    }
                    return Err(e);
                }
                Ok(())
            });
            match staged {
                Ok(b) => {
                    staged_ids.push(b.id);
                    if recover {
                        for (i, _) in key.match_indices('/') {
                            next.insert(key[..=i].to_owned(), None);
                        }
                    }
                    next.insert(key, Some(b));
                }
                Err(e) if recover && e.is::<Damaged>() => {
                    skipped += 1;
                }
                Err(e) => return Err(e),
            }
        }
        ensure!(
            !recover || !staged_ids.is_empty(),
            "no healthy save files to recover"
        );
        store.commit_with_undo(next, matches!(mode, Transfer::Restore | Transfer::Recover))
    })();
    if let Err(e) = result {
        // A failed restore must leave the existing destination untouched.
        let live: BTreeSet<_> = store.entries.values().flatten().map(|b| b.id).collect();
        for id in staged_ids {
            if !live.contains(&id) {
                let _ = fs::remove_file(blob_path(&store.path, id));
            }
        }
        return Err(e);
    }
    Ok((staged_ids.len(), skipped))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn request(op: &str, path: &str, bytes: Vec<u8>) -> Save {
        Save {
            op: match op {
                "read" => SaveOp::Read,
                "write" => SaveOp::Write,
                "list" => SaveOp::List,
                "estimate" => SaveOp::Estimate,
                "mkdir" => SaveOp::Mkdir,
                "remove" => SaveOp::Remove,
                "recursive" => SaveOp::Recursive,
                _ => panic!("unexpected save operation"),
            },
            path: path.into(),
            bytes,
        }
    }
    #[test]
    fn previews_have_private_saves_until_chosen() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("slot.zst");
        let mut s = Store::preview(path.clone(), false)?;
        s.handle(request("write", "slot", vec![1]))?;
        assert_eq!(fs::read_dir(dir.path())?.count(), 0);
        s.choose(false)?;
        drop(s);
        let original = fs::read(&path)?;
        for mode in [None, Some(true), Some(false)] {
            let mut s = Store::preview(path.clone(), false)?;
            assert_eq!(s.handle(request("read", "slot", vec![]))?, [1]);
            s.handle(request("remove", "slot", vec![]))?;
            s.handle(request("mkdir", "levels", vec![]))?;
            s.handle(request("write", "levels/a", vec![2]))?;
            s.handle(request("recursive", "levels", vec![]))?;
            s.handle(request("write", "new", vec![3]))?;
            assert_eq!(s.handle(request("read", "new", vec![]))?, [3]);
            assert_eq!(s.handle(request("estimate", "", vec![]))?, 1u64.to_le_bytes());
            assert_eq!(fs::read(&path)?, original);
            if let Some(demo) = mode {
                s.choose(demo)?;
                assert!(s.choose(false).is_err());
            }
            drop(s);
            if mode != Some(false) {
                assert_eq!(fs::read(&path)?, original);
            }
        }
        let mut s = Store::open(path.clone())?;
        assert_eq!(s.handle(request("read", "new", vec![]))?, [3]);
        assert_eq!(s.entries.len(), 1);
        assert!(Store::preview(path, true)?.entries.is_empty());
        Ok(())
    }

    #[test]
    fn promotion_will_not_overwrite_a_changed_save_set() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("slot.zst");
        let mut browsing = Store::preview(path.clone(), false)?;
        browsing.handle(request("write", "slot", vec![1]))?;
        Store::open(path.clone())?.handle(request("write", "slot", vec![2]))?;
        assert!(browsing.choose(false).is_err());
        assert_eq!(Store::open(path)?.handle(request("read", "slot", vec![]))?, [2]);
        Ok(())
    }

    #[test]
    fn interruption_before_catalog_publish_keeps_the_last_checkpoint() -> Result<()> {
        use std::io::Write;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("slot.zst");
        let mut store = Store::open(path.clone())?;
        store.handle(request("write", "checkpoint", vec![1, 2, 3]))?;
        let catalog = fs::read(&path)?;
        let failed = store.stage(4, |file, _| {
            file.write_all(&[4, 5])?;
            bail!("interrupted write")
        });
        assert!(failed.is_err());
        assert_eq!(fs::read_dir(path.with_extension("files"))?.count(), 1);

        // The next write reached disk but shutdown interrupted publication.
        let staged = store.stage(2, |f, _| Ok(zstd::write(f, &[6, 7])?))?;
        let orphan = blob_path(&path, staged.id);
        assert!(orphan.exists());
        drop(store);
        let mut reopened = Store::open(path.clone())?;
        assert_eq!(fs::read(&path)?, catalog);
        assert_eq!(reopened.handle(request("read", "checkpoint", vec![]))?, [1, 2, 3]);
        assert!(!orphan.exists());
        reopened.handle(request("write", "checkpoint", vec![8]))?;
        drop(reopened);
        assert_eq!(Store::open(path)?.handle(request("read", "checkpoint", vec![]))?, [8]);
        Ok(())
    }

    #[test]
    fn backup_survives_player_removal_and_restart() -> anyhow::Result<()> {
        use crate::library::{Settings, copy_save};
        let local = tempfile::tempdir()?;
        let drive = tempfile::tempdir()?;
        let root = local.path();
        let usb = drive.path().join("Zeus 2");
        let mut settings = Settings::load(root)?;
        settings.add_player("Two".into())?;
        let digest = "ab".repeat(32);
        let file = settings.store(root, &digest);
        let backup = settings.store(&usb, &digest);
        let mut store = Store::open(file.clone())?;
        store.handle(request("write", "level", vec![4, 2]))?;
        drop(store);
        copy_save(&file, &backup)?;
        settings.current = 0;
        settings.remove_player(0);
        settings.save(root)?;
        let settings = Settings::load(root)?;
        assert_eq!(settings.player().name, "Two");
        assert_eq!(settings.store(root, &digest), file);
        assert_eq!(settings.store(&usb, &digest), backup);
        std::fs::remove_file(&file)?;
        copy_save(&backup, &file)?;
        assert_eq!(used(&file)?, 2);
        Ok(())
    }
    #[test]
    fn a_replaced_or_deleted_set_comes_back_once() -> Result<()> {
        let root = tempfile::tempdir()?;
        let local = root.path().join("local.zst");
        keep_then(&local, || Ok(()))?;
        assert!(!previous(&local).exists());
        let mut store = Store::open(local.clone())?;
        store.handle(request("write", "level", vec![1, 2, 3]))?;
        drop(store);
        keep_then(&local, || Ok(()))?;
        let mut store = Store::open(local.clone())?;
        store.handle(request("write", "level", vec![9]))?;
        drop(store);
        undo(&local)?;
        assert_eq!(used(&local)?, 3);
        assert!(!previous(&local).exists() && undo(&local).is_err());
        delete(&local)?;
        undo(&local)?;
        assert_eq!(Store::open(local)?.handle(request("read", "level", vec![]))?, [1, 2, 3]);
        Ok(())
    }
    #[test]
    fn damage_is_local_and_recovery_merges_verified_files() -> Result<()> {
        let root = tempfile::tempdir()?;
        let local = root.path().join("local.zst");
        let backup = root.path().join("backup.zst");
        let mut store = Store::open(local.clone())?;
        store.handle(request("mkdir", "slots", vec![]))?;
        let large = vec![42; zstd::CHUNK + 1];
        store.handle(request("write", "slots/1", large.clone()))?;
        let one = store.entries["slots/1"].unwrap();
        store.handle(request("write", "slots/2", vec![2]))?;
        assert_eq!(store.entries["slots/1"], Some(one));
        drop(store);
        assert_eq!(transfer(&local, &backup, Transfer::Copy)?, (2, 0));
        let entries = catalog(&backup)?;
        let path = blob_path(&backup, entries["slots/2"].unwrap().id);
        let mut data = fs::read(&path)?;
        *data.last_mut().unwrap() ^= 1;
        fs::write(&path, &data)?;
        let mut store = Store::open(backup.clone())?;
        assert_eq!(store.handle(request("read", "slots/1", vec![]))?, large);
        assert!(
            store
                .handle(request("read", "slots/2", vec![]))
                .unwrap_err()
                .is::<Damaged>()
        );
        assert!(
            !store
                .handle(request("read", "slots/3", vec![]))
                .unwrap_err()
                .is::<Damaged>()
        );
        drop(store);

        let mut store = Store::open(local.clone())?;
        store.handle(request("write", "slots/1", vec![9]))?;
        store.handle(request("write", "slots/2", vec![8]))?;
        store.handle(request("write", "extra", vec![]))?;
        drop(store);
        let before = fs::read(&local)?;
        let before_count = fs::read_dir(local.with_extension("files"))?.count();
        assert!(
            transfer(&backup, &local, Transfer::Restore)
                .unwrap_err()
                .is::<Damaged>()
        );
        assert_eq!(fs::read(&local)?, before);
        assert_eq!(
            fs::read_dir(local.with_extension("files"))?.count(),
            before_count
        );
        assert_eq!(transfer(&backup, &local, Transfer::Recover)?, (1, 1));
        let mut store = Store::open(local.clone())?;
        assert_eq!(store.handle(request("read", "slots/1", vec![]))?, large);
        assert_eq!(store.handle(request("read", "slots/2", vec![]))?, [8]);
        assert!(store.handle(request("read", "extra", vec![]))?.is_empty());
        assert_eq!(fs::read(path)?, data);
        drop(store);
        let mut broken = fs::read(&local)?;
        broken[4] &= !4;
        fs::write(&local, &broken)?;
        assert!(Store::open(local.clone()).is_err());
        assert_eq!(fs::read(local)?, broken);
        Ok(())
    }

    #[test]
    fn preservation_failure_blocks_all_destructive_actions_and_approval() -> Result<()> {
        use crate::library::Settings;
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let mut settings = Settings::load(root)?;
        let (old, new) = ("ab".repeat(32), "cd".repeat(32));
        settings.active().launch("game", &old, false);
        settings.save(root)?;
        let local = settings.store(root, &old);
        let backup = root.join("backup.zst");
        Store::open(local.clone())?.handle(request("write", "level", vec![3]))?;
        Store::open(backup.clone())?.handle(request("write", "level", vec![4]))?;
        let before = fs::read(&local)?;
        // Keep the undo store locked while the primary store remains writable.
        let busy = Store::acquire(previous(&local))?;
        assert!(delete(&local).is_err());
        for mode in [Transfer::Restore, Transfer::Recover, Transfer::ReplaceDamaged] {
            let err = transfer(&backup, &local, mode).unwrap_err();
            assert!(!err.is::<LocalDamage>());
        }
        assert!(settings.approve_shared(root, "game", &new).is_err());
        assert!(settings.player().changed("game", &new));
        assert!(Settings::load(root)?.player().changed("game", &new));
        assert_eq!(fs::read(&local)?, before);
        assert_eq!(fs::read_dir(local.with_extension("files"))?.count(), 1);
        drop(busy);
        settings.approve_shared(root, "game", &new)?;
        assert_eq!(Settings::load(root)?.store(root, &new), local);
        assert_eq!(used(&previous(&local))?, 1);
        Ok(())
    }
    #[test]
    fn failed_restore_preserves_both_generations() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = |name: &str| dir.path().join(name);
        let local = file("local.zst");
        let backup = file("backup.zst");
        Store::open(local.clone())?.handle(request("write", "slot", vec![1]))?;
        Store::open(backup.clone())?.handle(request("write", "slot", vec![2]))?;
        transfer(&backup, &local, Transfer::Restore)?;
        let before = (fs::read(&local)?, fs::read(previous(&local))?);
        fs::write(&backup, b"bad backup")?;
        assert!(transfer(&backup, &local, Transfer::Restore).is_err());
        assert!(keep_then(&local, || bail!("simulated publication failure")).is_err());
        assert_eq!((fs::read(&local)?, fs::read(previous(&local))?), before);
        undo(&local)?;
        assert_eq!(Store::open(local)?.handle(request("read", "slot", vec![]))?, [1]);
        Ok(())
    }
    #[test]
    fn replacing_damaged_local_saves_requires_a_separate_verified_restore() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let local = dir.path().join("local.zst");
        let backup = dir.path().join("backup.zst");
        Store::open(backup.clone())?.handle(request("write", "slot", vec![7]))?;
        for broken_catalog in [false, true] {
            let mut store = Store::open(local.clone())?;
            store.handle(request("write", "slot", vec![1]))?;
            let blob = blob_path(&local, store.entries["slot"].unwrap().id);
            drop(store);
            let broken = if broken_catalog { &local } else { &blob };
            fs::write(broken, b"broken")?;
            assert!(transfer(&backup, &local, Transfer::Restore).unwrap_err().is::<LocalDamage>());
            assert_eq!(fs::read(broken)?, b"broken");
            assert!(transfer(&dir.path().join("missing"), &local, Transfer::ReplaceDamaged).is_err());
            assert_eq!(fs::read(broken)?, b"broken");
            transfer(&backup, &local, Transfer::ReplaceDamaged)?;
            assert_eq!(Store::open(local.clone())?.handle(request("read", "slot", vec![]))?, [7]);
            assert!(transfer(&backup, &local, Transfer::ReplaceDamaged).is_err());
        }
        Ok(())
    }
    #[test]
    fn restore_is_atomic() {
        let d = tempfile::tempdir().unwrap();
        let save = d.path().join("save");
        let backup = d.path().join("copy");
        let mut store = Store::open(save.clone()).unwrap();
        store.handle(request("write", "level", vec![4, 2])).unwrap();
        drop(store);
        crate::library::copy_save(&save, &backup).unwrap();
        assert_eq!(used(&backup).unwrap(), 2);
        let mut store = Store::open(save.clone()).unwrap();
        store.handle(request("write", "level", vec![3])).unwrap();
        drop(store);
        crate::library::copy_save(&backup, &save).unwrap();
        assert_eq!(used(&save).unwrap(), 2);
        let missing = d.path().join("unplugged").join("copy");
        assert!(crate::library::copy_save(&missing, &save).is_err());
        assert_eq!(used(&save).unwrap(), 2);
        std::fs::write(&backup, b"truncated").unwrap();
        let old = std::fs::read(&save).unwrap();
        assert!(crate::library::copy_save(&backup, &save).is_err());
        assert_eq!(std::fs::read(save).unwrap(), old);
    }
    #[test]
    fn transactions_and_quota() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("profile");
        let mut store = Store::open(file.clone()).unwrap();
        assert!(
            store
                .handle(request("write", "../escape", vec![1]))
                .is_err()
        );
        store.handle(request("mkdir", "dir", vec![])).unwrap();
        store.handle(request("write", "dir/a", vec![42])).unwrap();
        store.handle(request("write", "top", vec![])).unwrap();
        assert_eq!(
            store.handle(request("list", "", vec![])).unwrap(),
            b"dir/\0top\0"
        );
        assert_eq!(
            store.handle(request("list", "dir", vec![])).unwrap(),
            b"a\0"
        );
        assert!(store.handle(request("list", "none", vec![])).is_err());
        assert!(
            store
                .handle(request("write", "b", vec![0; QUOTA]))
                .unwrap_err()
                .to_string()
                .contains("QuotaExceededError")
        );
        assert!(store.handle(request("remove", "dir", vec![])).is_err());
        drop(store);
        let mut store = Store::open(file).unwrap();
        assert_eq!(
            store.handle(request("read", "dir/a", vec![])).unwrap(),
            vec![42]
        );
        store.handle(request("recursive", "dir", vec![])).unwrap();
        assert!(store.handle(request("read", "dir/a", vec![])).is_err());
    }
}
