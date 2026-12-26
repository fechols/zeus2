use crate::sandbox::Session;
use anyhow::{Context, Result, ensure};
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier, password_hash::SaltString};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};
use zeus_cart::Manifest;

#[derive(Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    pub age: u8,
    pub minutes: u32,
    pub date: String,
    pub seconds: u64,
    pub favorites: BTreeSet<String>,
    pub recent: Vec<String>,
    // Save namespaces are assigned only by the broker. Never use game IDs as paths.
    approved: BTreeMap<String, String>,
    versions: BTreeMap<String, String>,
}
fn day() -> String {
    time::OffsetDateTime::now_local()
        .unwrap_or_else(|_| time::OffsetDateTime::now_utc())
        .date()
        .to_string()
}
impl Profile {
    pub fn new(name: String) -> Self {
        Self {
            name,
            age: 18,
            minutes: 0,
            date: day(),
            seconds: 0,
            favorites: Default::default(),
            recent: vec![],
            approved: Default::default(),
            versions: Default::default(),
        }
    }
    pub fn reset_day(&mut self) {
        let today = day();
        if self.date != today {
            self.date = today;
            self.seconds = 0;
        }
    }
    pub fn expired(&self) -> bool {
        self.minutes > 0 && self.seconds >= self.minutes as u64 * 60
    }
    pub fn can_play(&self, m: &Manifest) -> bool {
        m.age <= self.age && !self.expired()
    }
    pub fn changed(&self, id: &str, digest: &str) -> bool {
        self.versions.contains_key(id) && !self.approved.contains_key(digest)
    }
    pub fn launch(&mut self, id: &str, digest: &str, share: bool) {
        let key = if share {
            self.versions.get(id).map(|s| s.as_str()).unwrap_or(digest)
        } else {
            digest
        };
        let key = self
            .approved
            .entry(digest.into())
            .or_insert_with(|| key.to_string())
            .clone();
        self.versions.insert(id.into(), key);
        self.recent.retain(|s| s != id);
        self.recent.insert(0, id.into());
        self.recent.truncate(50);
    }
    fn key<'a>(&'a self, digest: &'a str) -> &'a str {
        self.approved
            .get(digest)
            .map(String::as_str)
            .unwrap_or(digest)
    }
}

#[derive(Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub console: Console,
    pub locale: String,
    pub players: Vec<Profile>,
    pub current: usize,
    pin: Option<String>,
}
pub const RESOLUTIONS: [(u32, u32); 4] = [(640, 360), (960, 540), (1280, 720), (1920, 1080)];
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Console {
    pub mode: usize,
    pub resolution: usize,
    pub volume: u8,
    pub mute: bool,
    pub fps: u16,
    pub stats: bool,
    pub deadzone: u8,
    pub scale: u16,
    pub contrast: bool,
}
impl Default for Console {
    fn default() -> Self {
        Self {
            mode: 0,
            resolution: 2,
            volume: 80,
            mute: false,
            fps: 60,
            stats: false,
            deadzone: 10,
            scale: 100,
            contrast: false,
        }
    }
}
impl Settings {
    pub fn launch_options(&self) -> zeus_runtime::ipc::Launch {
        let (width, height) = RESOLUTIONS[self.console.resolution];
        zeus_runtime::ipc::Launch {
            locale: self.locale.clone(),
            width,
            height,
            memory_bytes: *crate::sandbox::MEMORY_LIMIT,
            record_pipelines: false,
            share: None,
            layout: vec![],
        }
    }
    pub fn load(root: &Path) -> Result<Self> {
        let file = root.join("library.json");
        if !file.try_exists()? {
            return Ok(Self {
                console: Console::default(),
                locale: "en".into(),
                players: vec![Profile::new("Player 1".into())],
                current: 0,
                pin: None,
            });
        }
        let mut data: Self = serde_json::from_slice(&fs::read(file)?)?;
        let c = data.console;
        ensure!(
            c.mode < 3
                && c.resolution < RESOLUTIONS.len()
                && c.volume <= 100
                && c.deadzone <= 50
                && (75..=175).contains(&c.scale)
                && [0, 30, 60, 120].contains(&c.fps),
            "invalid console settings"
        );
        ensure!(
            data.current < data.players.len() && data.players.len() <= 16,
            "invalid profile"
        );
        for p in &mut data.players {
            ensure!(
                p.approved
                    .values()
                    .chain(p.versions.values())
                    .all(|k| k.len() == 64 && k.bytes().all(|c| c.is_ascii_hexdigit())),
                "invalid save key"
            );
            p.reset_day()
        }
        Ok(data)
    }
    pub fn save(&self, root: &Path) -> Result<()> {
        let mut out = tempfile::NamedTempFile::new_in(root)?;
        serde_json::to_writer_pretty(&mut out, self)?;
        out.as_file().sync_all()?;
        out.persist(root.join("library.json"))?;
        Ok(())
    }
    pub fn player(&self) -> &Profile {
        &self.players[self.current]
    }
    pub fn active(&mut self) -> &mut Profile {
        &mut self.players[self.current]
    }
    pub fn store(&self, root: &Path, digest: &str) -> PathBuf {
        root.join("saves")
            .join(self.current.to_string())
            .join(self.player().key(digest))
    }
    pub fn locked(&self) -> bool {
        self.pin.is_some()
    }
    pub fn verify(&self, pin: &str) -> bool {
        self.pin.as_ref().is_none_or(|s| {
            PasswordHash::new(s).is_ok_and(|hash| {
                Argon2::default()
                    .verify_password(pin.as_bytes(), &hash)
                    .is_ok()
            })
        })
    }
    pub fn set_pin(&mut self, pin: &str) -> Result<()> {
        if pin.is_empty() {
            self.pin = None;
            return Ok(());
        }
        ensure!(
            (4..=12).contains(&pin.len()) && pin.bytes().all(|b| b.is_ascii_digit()),
            "PIN 4–12"
        );
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes).map_err(|e| anyhow::anyhow!("{e}"))?;
        let salt = SaltString::encode_b64(&bytes).unwrap();
        self.pin = Some(
            Argon2::default()
                .hash_password(pin.as_bytes(), &salt)
                .map_err(|e| anyhow::anyhow!("{e}"))?
                .to_string(),
        );
        Ok(())
    }
}
pub fn removable() -> Vec<PathBuf> {
    sysinfo::Disks::new_with_refreshed_list()
        .list()
        .iter()
        .filter(|d| d.is_removable())
        .map(|d| d.mount_point().to_owned())
        .collect()
}
#[derive(Clone)]
pub struct Item {
    stamp: Option<(u64, std::time::SystemTime)>,
    pub path: PathBuf,
    pub meta: Manifest,
    pub digest: String,
    pub cover: Option<crate::sandbox::Cover>,
}
pub fn scan(roots: &[PathBuf], prior: Vec<Item>) -> Vec<Item> {
    let mut paths = BTreeSet::new();
    for root in roots {
        // The folder itself and the folders in it: no deeper.
        let list = |dir: &Path| fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path());
        for path in list(root).flat_map(|p| if p.is_dir() { list(&p).collect() } else { vec![p] }) {
            if path.is_file() && path.extension().is_some_and(|s| s.eq_ignore_ascii_case("zcart")) {
                paths.insert(path);
            }
        }
    }
    let mut cache = prior
        .into_iter()
        .map(|g| (g.path.clone(), g))
        .collect::<BTreeMap<_, _>>();
    let mut items = vec![];
    let mut cover_budget = 32 << 20;
    for path in paths {
        // Cache display metadata only. Launch always snapshots and verifies the digest again.
        let stamp = fs::metadata(&path)
            .ok()
            .and_then(|m| Some((m.len(), m.modified().ok()?)));
        if let Some(mut item) = cache
            .remove(&path)
            .filter(|g| stamp.is_some() && g.stamp == stamp)
        {
            if let Some(image)=&item.cover{
                if image.2.len()<=cover_budget{cover_budget-=image.2.len()}else{item.cover=None}
            }
            items.push(item);
            continue;
        }
        match Session::inspect(&path) {
            Ok((meta, digest, cover)) => items.push(Item {
                path,
                meta,
                digest,
                stamp,
                cover: cover.filter(|image| {
                    if image.2.len() > cover_budget {
                        return false;
                    }
                    cover_budget -= image.2.len();
                    true
                }),
            }),
            Err(e) => eprintln!("{}: {e:#}", path.display()),
        }
    }
    items.sort_by_key(|i| i.meta.title.to_lowercase());
    items
}
/// The shelf as it was last seen, kept from run to run: a cartridge whose
/// file has not changed is not opened again just to be listed. (Its cover
/// is a PNG beside the list.) Playing one always reads and checks it anew.
type Kept = (PathBuf, u64, std::time::Duration, String, Manifest);
pub fn remembered(root: &Path) -> Vec<Item> {
    let shelf = root.join("shelf");
    let list: Vec<Kept> = fs::read(shelf.join("list.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    list.into_iter()
        .map(|(path, size, modified, digest, meta)| {
            let cover = fs::File::open(shelf.join(format!("{digest}.png"))).ok().and_then(|f| crate::read_png(std::io::BufReader::new(f)));
            let cover = cover.filter(|c| c.0 <= 1024 && c.1 <= 1024).map(std::sync::Arc::new);
            Item { stamp: Some((size, std::time::UNIX_EPOCH + modified)), path, meta, digest, cover }
        })
        .collect()
}
pub fn remember(root: &Path, items: &[Item]) -> Result<()> {
    let shelf = root.join("shelf");
    fs::create_dir_all(&shelf)?;
    let mut list = Vec::<Kept>::new();
    for i in items {
        let Some((size, modified)) = i.stamp else { continue };
        let cover = shelf.join(format!("{}.png", i.digest));
        if let Some(c) = i.cover.as_ref().filter(|_| !cover.exists()) {
            crate::save_png(&cover, c.0, c.1, &c.2)?
        }
        list.push((i.path.clone(), size, modified.duration_since(std::time::UNIX_EPOCH)?, i.digest.clone(), i.meta.clone()))
    }
    for old in fs::read_dir(&shelf)?.flatten().map(|e| e.path()) {
        let stem = old.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
        if old.extension().is_some_and(|e| e == "png") && !items.iter().any(|i| i.digest == stem) {
            let _ = fs::remove_file(old);
        }
    }
    let data = serde_json::to_vec(&list)?;
    if fs::read(shelf.join("list.json")).ok().as_ref() != Some(&data) {
        fs::write(shelf.join("list.json"), data)?
    }
    Ok(())
}
/// Replace a save only after the launcher has confirmed the direction.
pub fn copy_save(src: &Path, dst: &Path) -> Result<()> {
    ensure!(
        src.is_file() && src.metadata()?.len() <= 256 << 20,
        "invalid save"
    );
    let folder = dst.parent().context("missing folder")?;
    // Refuse links inside either save tree. On removable drives the Zeus
    // directory and all children may have been written on another system.
    for path in [src,dst]{
        for entry in path.ancestors().take(4){
            match entry.symlink_metadata(){
                Ok(meta)=>{
                    ensure!(!meta.is_symlink(),"linked save paths are unsupported");
                    #[cfg(windows)]{
                        use std::os::windows::fs::MetadataExt;
                        ensure!(meta.file_attributes() & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT==0,"linked save paths are unsupported");
                    }
                }
                Err(e) if e.kind()==std::io::ErrorKind::NotFound=>{},
                Err(e)=>return Err(e.into())
            }
        }
    }
    fs::create_dir_all(folder)?;
    let mut out = tempfile::NamedTempFile::new_in(folder)?;
    let mut input = fs::File::open(src)?;
    let len = src.metadata()?.len();
    ensure!(
        len <= 256 << 20
            && std::io::copy(&mut std::io::Read::take(&mut input, len + 1), &mut out)? == len,
        "incomplete save"
    );
    out.as_file().sync_all()?;
    let stage = out.into_temp_path();
    crate::saves::validate(&stage)?;
    stage.persist(dst)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn version_approval() {
        let mut p = Profile::new("Example".into());
        p.launch("a", "first", false);
        assert!(p.changed("a", "other"));
        assert_eq!(p.key("other"), "other");
        p.launch("a", "other", true);
        assert_eq!(p.key("other"), "first");
        p.launch("a", "unrelated", false);
        assert_ne!(p.key("unrelated"), "first");
        p.minutes = 1;
        p.seconds = 60;
        assert!(p.expired());
    }
    #[test]
    fn pin_and_profiles() {
        let d = tempfile::tempdir().unwrap();
        let mut s = Settings::load(d.path()).unwrap();
        s.set_pin("3725").unwrap();
        s.save(d.path()).unwrap();
        let mut s = Settings::load(d.path()).unwrap();
        assert!(!s.verify("1111") && s.verify("3725"));
        let path = s.store(d.path(), "game");
        s.players.push(Profile::new("Other".into()));
        s.current = 1;
        assert_ne!(path, s.store(d.path(), "game"));
    }
}
