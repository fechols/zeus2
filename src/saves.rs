//! The guest never supplies a host pathname. Each profile and approved game
//! version gets an independent transactional key/value database.
use anyhow::{Result, bail, ensure};
use redb::{Database, ReadableDatabase, ReadableTable, TableDefinition};
use std::path::PathBuf;
use zeus_runtime::ipc::{QUOTA, Request};

const FILES: TableDefinition<&str, &[u8]> = TableDefinition::new("files");
/// Read all logical entries before allowing a removable copy to replace a save.
fn usage(db: &impl ReadableDatabase) -> Result<usize> {
    let txn = db.begin_read()?;
    ensure!(
        txn.list_tables()?.count() == 1 && txn.list_multimap_tables()?.next().is_none(),
        "unexpected save tables"
    );
    let files = txn.open_table(FILES)?;
    let mut size = 0usize;
    for (index, record) in files.iter()?.enumerate() {
        let (key, bytes) = record?;
        let path = key.value();
        let value = bytes.value();
        let name = path.strip_suffix('/').unwrap_or(path);
        ensure!(
            index < 4096 && zeus_cart::valid_path(name),
            "invalid save entry"
        );
        if name != path {
            ensure!(
                value.is_empty() && files.get(name)?.is_none(),
                "invalid directory"
            );
        }
        if let Some((parent, _)) = name.rsplit_once('/') {
            ensure!(
                files.get(format!("{parent}/").as_str())?.is_some(),
                "missing save directory"
            );
        }
        size += value.len();
        ensure!(size <= QUOTA, "save quota exceeded");
    }
    Ok(size)
}
pub fn validate(path: &std::path::Path) -> Result<()> {
    let mut db = Database::open(path)?;
    ensure!(db.check_integrity()?, "damaged save");
    usage(&db)?;
    Ok(())
}
pub fn used(path: &std::path::Path) -> Result<usize> {
    usage(&redb::ReadOnlyDatabase::open(path)?)
}
pub struct Store(Database);
impl Store {
    pub fn open(file: PathBuf) -> Result<Self> {
        std::fs::create_dir_all(file.parent().unwrap())?;
        let db = Database::create(file)?;
        let txn = db.begin_write()?;
        txn.open_table(FILES)?;
        txn.commit()?;
        Ok(Self(db))
    }
    pub fn handle(&mut self, req: Request) -> Result<Vec<u8>> {
        let name = req.path.as_str();
        ensure!(
            name.is_empty() || zeus_cart::valid_path(name),
            "TypeMismatchError"
        );
        let txn = self.0.begin_write()?;
        {
            let mut files = txn.open_table(FILES)?;
            if req.op == "read" {
                return Ok(files
                    .get(name)?
                    .ok_or_else(|| anyhow::anyhow!("NotFoundError"))?
                    .value()
                    .to_vec());
            }
            let mut entries = Vec::new();
            let mut usage = 0;
            for pair in files.iter()? {
                let (k, v) = pair?;
                let path = k.value();
                usage += v.value().len();
                entries.push(path.to_string());
            }
            let dir = if name.is_empty() {
                String::new()
            } else {
                format!("{name}/")
            };
            let key = name.to_string();
            match req.op.as_str() {
                // The bytes in use; the quota is the same for every game.
                "estimate" => return Ok((usage as u64).to_le_bytes().to_vec()),
                // Each name and a NUL after it; a folder's ends in '/'.
                "list" => {
                    ensure!(name.is_empty() || entries.contains(&dir), "NotFoundError");
                    return Ok(entries
                        .iter()
                        .filter_map(|k| k.strip_prefix(&dir))
                        .filter(|k| !k.is_empty() && !k.trim_end_matches('/').contains('/'))
                        .flat_map(|k| k.bytes().chain([0]))
                        .collect());
                }
                "write" | "mkdir" => {
                    ensure!(!name.is_empty(), "InvalidModificationError");
                    if let Some((parent, _)) = name.rsplit_once('/') {
                        ensure!(entries.contains(&format!("{parent}/")), "NotFoundError");
                    }
                    let is_dir = req.op == "mkdir";
                    ensure!(
                        !entries.contains(if is_dir { &key } else { &dir }),
                        "TypeMismatchError"
                    );
                    let path = if is_dir { &dir } else { &key };
                    let old = files.get(path.as_str())?.map(|v| v.value().len());
                    ensure!(old.is_some() || entries.len() < 4096, "QuotaExceededError");
                    let bytes = if is_dir { &[][..] } else { &req.bytes[..] };
                    ensure!(
                        usage - old.unwrap_or(0) + bytes.len() <= QUOTA,
                        "QuotaExceededError"
                    );
                    files.insert(path.as_str(), bytes)?;
                }
                "remove" | "recursive" => {
                    ensure!(
                        !name.is_empty() && (entries.contains(&key) || entries.contains(&dir)),
                        "NotFoundError"
                    );
                    for p in entries {
                        if p == key || p.starts_with(&dir) {
                            ensure!(
                                p == key || p == dir || req.op == "recursive",
                                "InvalidModificationError"
                            );
                            files.remove(p.as_str())?;
                        }
                    }
                }
                _ => bail!("NotSupportedError"),
            }
        }
        txn.commit()?;
        Ok(vec![])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn request(op: &str, path: &str, bytes: Vec<u8>) -> Request {
        Request {
            op: op.into(),
            path: path.into(),
            bytes,
        }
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
    fn restore_is_atomic() {
        let d = tempfile::tempdir().unwrap();
        let save = d.path().join("save");
        let backup = d.path().join("copy");
        let mut store = Store::open(save.clone()).unwrap();
        store.handle(request("write", "level", vec![4, 2])).unwrap();
        drop(store);
        crate::library::copy_save(&save, &backup).unwrap();
        assert_eq!(used(&backup).unwrap(), 2);
        let mut store=Store::open(save.clone()).unwrap();
        store.handle(request("write","level",vec![3])).unwrap();
        drop(store);
        crate::library::copy_save(&backup,&save).unwrap();
        assert_eq!(used(&save).unwrap(),2);
        let missing=d.path().join("unplugged").join("copy");
        assert!(crate::library::copy_save(&missing,&save).is_err());
        assert_eq!(used(&save).unwrap(),2);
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
        assert_eq!(store.handle(request("list", "", vec![])).unwrap(), b"dir/\0top\0");
        assert_eq!(store.handle(request("list", "dir", vec![])).unwrap(), b"a\0");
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
