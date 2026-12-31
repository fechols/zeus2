//! Finder console. The developer CLI never requests a security scope.
use crate::library::{self, Settings};
use anyhow::{Context, Result, ensure};
use std::{
    ffi::{CStr, CString, OsStr, c_char},
    fs::{self, File},
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::OnceLock,
};

pub static GUI: OnceLock<bool> = OnceLock::new();
pub fn desktop() -> bool {
    GUI.get().copied().unwrap_or(false)
}

unsafe extern "C" {
    fn zeus_support() -> *mut c_char;
    fn zeus_notice(message: *const c_char);
    fn zeus_install_menu();
    fn zeus_next_file(allow_import: bool, path: *mut *mut c_char) -> i32;
    fn zeus_end_access();
}

unsafe fn path(ptr: *mut c_char) -> Result<PathBuf> {
    ensure!(!ptr.is_null(), "macOS could not resolve this path");
    // SAFETY: the AppKit bridge returns an owned, terminated strdup.
    let path = PathBuf::from(OsStr::from_bytes(unsafe { CStr::from_ptr(ptr) }.to_bytes()));
    unsafe { libc::free(ptr.cast()) };
    Ok(path)
}

pub fn removable() -> Vec<PathBuf> {
    use std::ffi::c_void;
    unsafe extern "C" {
        fn zeus_volumes(context: *mut c_void, add: extern "C" fn(*mut c_void, *const c_char));
    }
    extern "C" fn add(ctx: *mut c_void, path: *const c_char) {
        // SAFETY: the enumerator calls synchronously with a live NSURL path.
        unsafe {
            let list = &mut *ctx.cast::<Vec<PathBuf>>();
            list.push(PathBuf::from(OsStr::from_bytes(
                CStr::from_ptr(path).to_bytes(),
            )));
        }
    }
    let mut list = Vec::new();
    unsafe { zeus_volumes(std::ptr::from_mut(&mut list).cast(), add) };
    list
}

pub fn data_dir() -> Result<PathBuf> {
    let base = unsafe { path(zeus_support()) }?.join("Zeus 2");
    let imported = base.join("Imported");
    Ok(if imported.try_exists()? {
        imported
    } else {
        base
    })
}

pub struct Menu {
    pub backups: Vec<PathBuf>,
    pub open: Option<PathBuf>,
}

impl Menu {
    pub fn new() -> Self {
        if desktop() {
            unsafe { zeus_install_menu() }
        }
        Self {
            backups: vec![],
            open: None,
        }
    }

    pub fn poll(
        &mut self,
        roots: &mut Vec<PathBuf>,
        root: &Path,
        settings: &Settings,
        idle: bool,
        refresh: &mut std::time::Instant,
    ) -> Result<bool> {
        if !desktop() {
            return Ok(false);
        }
        let allow = idle
            && !root.ends_with("Imported")
            && !settings.locked()
            && settings.players.len() == 1
            && settings.player().recent.is_empty()
            && settings.launches.is_empty();
        loop {
            let mut raw = std::ptr::null_mut();
            // SAFETY: only called on SDL's AppKit thread.
            let event = unsafe { zeus_next_file(allow, &mut raw) };
            if event == 0 {
                break;
            }
            if event == 5 {
                roots.clear();
                self.backups.clear();
            } else {
                let selected = unsafe { path(raw) }?;
                match event {
                    1 => self.open = Some(selected),
                    2 if !roots.contains(&selected) => roots.push(selected),
                    3 if !self.backups.contains(&selected) => self.backups.push(selected),
                    4 if allow => match import(&selected, root) {
                        Ok(()) => return Ok(true),
                        Err(e) => {
                            let why =
                                CString::new(format!("Could not import your library.\n{e:#}"))?;
                            unsafe { zeus_notice(why.as_ptr()) };
                        }
                    },
                    _ => {}
                }
            }
            *refresh = std::time::Instant::now();
        }
        Ok(false)
    }
}

impl Drop for Menu {
    fn drop(&mut self) {
        if desktop() {
            unsafe { zeus_end_access() };
        }
    }
}

fn entries(path: &Path) -> Result<Vec<fs::DirEntry>> {
    match path.symlink_metadata() {
        Ok(meta) => ensure!(
            meta.is_dir(),
            "expected a real directory at {}",
            path.display()
        ),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e.into()),
    }
    Ok(fs::read_dir(path)?.collect::<std::io::Result<_>>()?)
}

fn copy_file(src: &Path, dst: &Path, limit: u64) -> Result<()> {
    use std::{io::Read, os::unix::fs::OpenOptionsExt};
    let mut input = File::options()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(src)?;
    ensure!(input.metadata()?.is_file(), "expected a plain file");
    let mut output = File::create_new(dst)?;
    ensure!(
        std::io::copy(&mut (&mut input).take(limit + 1), &mut output)? <= limit,
        "file too large"
    );
    output.sync_all()?;
    Ok(())
}

// Settings::load can upgrade old profiles, so run it on the private copy.
// Only checked catalog entries are copied. Rebuild the shelf from new grants.
fn import(old: &Path, root: &Path) -> Result<()> {
    let dest = root.join("Imported");
    ensure!(
        !dest.try_exists()? && !root.join("saves").try_exists()?,
        "library already in use"
    );
    ensure!(
        old.symlink_metadata()?.is_dir() && old.canonicalize()? != root.canonicalize()?,
        "choose the previous Zeus 2 folder"
    );
    let lock = old.join("console.lock");
    let _held = if lock.try_exists()? {
        ensure!(lock.symlink_metadata()?.is_file(), "invalid library lock");
        let file = File::open(lock)?;
        file.try_lock_shared()
            .context("close the previous console first")?;
        Some(file)
    } else {
        None
    };
    let stage = tempfile::Builder::new()
        .prefix(".import-")
        .tempdir_in(root)?;
    let name = "library.json.zst";
    copy_file(&old.join(name), &stage.path().join(name), 32 << 20)?;
    let settings = Settings::load(stage.path())?;
    let languages: serde_json::Value =
        serde_json::from_str(include_str!("../assets/locales.json"))?;
    ensure!(
        languages.get(&settings.locale).is_some(),
        "unsupported library language"
    );
    for kind in ["saves", "dev-saves"] {
        for slot in entries(&old.join(kind))? {
            let dir = slot.path();
            if slot.file_name() == ".DS_Store" {
                continue;
            }
            ensure!(
                slot.file_name()
                    .to_str()
                    .is_some_and(|s| s.parse::<u64>().is_ok()),
                "invalid player directory"
            );
            for entry in entries(&dir)? {
                let src = entry.path();
                let Some(file) = src.file_name().and_then(OsStr::to_str) else {
                    continue;
                };
                let Some(id) = file.strip_suffix(".zst") else {
                    continue;
                };
                let key = id.strip_suffix(".undo").unwrap_or(id);
                ensure!(
                    key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit()),
                    "invalid save filename"
                );
                library::copy_save(
                    &src,
                    &stage.path().join(kind).join(slot.file_name()).join(file),
                )?;
            }
        }
    }
    for entry in entries(&old.join("screenshots"))? {
        if entry.path().extension() == Some(OsStr::new("png")) {
            let shots = stage.path().join("screenshots");
            fs::create_dir_all(&shots)?;
            copy_file(&entry.path(), &shots.join(entry.file_name()), 256 << 20)?;
        }
    }
    fs::rename(stage.path(), dest)?;
    Ok(())
}

#[test]
fn import_preserves_originals_and_never_publishes_partial_data() -> Result<()> {
    let old = tempfile::tempdir()?;
    let new = tempfile::tempdir()?;
    let root = old.path();
    let settings = Settings::load(root)?;
    settings.save(root)?;
    let bytes = fs::read(root.join("library.json.zst"))?;
    use crate::saves;
    use zeus_runtime::ipc::{Save, SaveOp};
    let slot = settings.store(root, &"a".repeat(64));
    let mut store = saves::Store::open(slot.clone())?;
    store.handle(Save {
        op: SaveOp::Write,
        path: "record".into(),
        bytes: vec![1, 2, 3],
    })?;
    drop(store);
    saves::keep_then(&slot, || Ok(()))?;
    let shots = root.join("screenshots");
    fs::create_dir(&shots)?;
    let file = shots.join("one.png");
    std::os::unix::fs::symlink(root.join("library.json.zst"), &file)?;
    assert!(import(root, new.path()).is_err());
    assert!(!new.path().join("Imported").exists());
    fs::remove_file(&file)?;
    fs::write(&file, b"fixture")?;
    let original_blob = fs::read_dir(slot.with_extension("files"))?
        .next()
        .unwrap()?
        .path();
    let valid = fs::read(&original_blob)?;
    fs::write(&original_blob, b"broken")?;
    assert!(import(root, new.path()).is_err());
    assert!(!new.path().join("Imported").exists());
    fs::write(&original_blob, &valid)?;
    import(root, new.path())?;
    let copied = settings.store(&new.path().join("Imported"), &"a".repeat(64));
    for path in [copied.clone(), saves::previous(&copied)] {
        let actual = saves::Store::open(path)?.handle(Save {
            op: SaveOp::Read,
            path: "record".into(),
            bytes: vec![],
        })?;
        assert_eq!(actual, vec![1, 2, 3]);
    }
    assert_eq!(
        fs::read(new.path().join("Imported/screenshots/one.png"))?,
        b"fixture"
    );
    assert_eq!(bytes, fs::read(root.join("library.json.zst"))?);
    assert!(import(root, new.path()).is_err());
    Ok(())
}
