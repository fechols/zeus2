use crate::{sandbox::Session, storage};
const SETTINGS_LIMIT: usize = 16 << 20;
const SHELF_LIMIT: usize = 64 << 20;
const COVER_BUDGET: usize = 32 << 20;
use anyhow::{Context, Result, ensure};
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier, password_hash::SaltString};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};
use zeus_cart::Manifest;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Layout {
    // Physical standard button to logical button. 16 disables it.
    pub buttons: [u8; 16],
    pub swap: bool,
    pub invert: [bool; 2],
}
impl Default for Layout {
    fn default() -> Self {
        Self {
            buttons: std::array::from_fn(|i| i as u8),
            swap: false,
            invert: [false; 2],
        }
    }
}
#[derive(Clone, Copy, Default, Debug)]
pub enum Assignment {
    #[default]
    Auto,
    Guest,
    Player(u64),
}
#[derive(Clone, Default, Debug)]
pub struct Assignments {
    pub port: [Assignment; 4],
    pub guests: [Layout; 4],
}
impl Settings {
    pub fn owner(&self, port: usize) -> Option<usize> {
        match self.pads.port[port] {
            Assignment::Auto => (port == 0).then_some(self.current),
            Assignment::Guest => None,
            Assignment::Player(id) => self.players.iter().position(|p| p.slot == id),
        }
    }
    pub fn layouts(&self) -> [Layout; 4] {
        std::array::from_fn(|i| self.owner(i).map_or(self.pads.guests[i], |n| self.players[n].layout))
    }
}

// Only libraries written before permanent slots lack both fields.
fn missing_slot() -> u64 { u64::MAX }

#[derive(Clone, Serialize, Deserialize)]
pub struct Profile {
    #[serde(default)]
    pub layout: Layout,
    #[serde(default = "missing_slot")]
    pub slot: u64,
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
/// The day of a moment, as the console writes days.
pub fn date(at: std::time::SystemTime) -> String {
    let at = time::OffsetDateTime::from(at);
    at.to_offset(time::UtcOffset::local_offset_at(at).unwrap_or(time::UtcOffset::UTC)).date().to_string()
}
fn day() -> String {
    time::OffsetDateTime::now_local()
        .unwrap_or_else(|_| time::OffsetDateTime::now_utc())
        .date()
        .to_string()
}
impl Profile {
    fn new(slot: u64, name: String) -> Self {
        Self {
            slot,
            layout: Layout::default(),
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
        // Only a later day is a new one: a clock set back gives no second
        // allowance. (The dates are ISO 8601, which sort as they read.)
        let today = day();
        if self.date < today {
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

#[derive(Clone, Serialize, Deserialize)]
pub struct Settings {
    #[serde(skip)]
    pub pads: Assignments,
    #[serde(default)]
    next_slot: u64,
    #[serde(default)]
    pub console: Console,
    pub locale: String,
    pub players: Vec<Profile>,
    pub current: usize,
    pin: Option<String>,
    /// Wrong PINs in a row, and the time (seconds since 1970) before
    /// which no other is tried.
    #[serde(default)]
    pin_failures: u32,
    #[serde(default)]
    pin_retry: u64,
    /// How long the stages of each game's launch took the last time, for
    /// the loading bar. The games launched longest ago are forgotten.
    #[serde(default)]
    pub launches: Vec<Launched>,
    /// No library was found: this one is new.
    #[serde(skip)]
    pub fresh: bool,
}
/// One cartridge's launch: its digest, its packed size and the
/// milliseconds each stage (`zeus_runtime::ipc::stage`) took.
#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
pub struct Launched {
    pub digest: String,
    pub bytes: u64,
    pub ms: [u32; zeus_runtime::ipc::stage::COUNT],
}
/// Wrong PINs allowed before each further one must be waited for, and the
/// longest such wait in seconds.
const PIN_FREE: u32 = 5;
const PIN_WAIT: u64 = 3600;
fn clock() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}
// Console settings store the index: new sizes are added at the end.
pub const RESOLUTIONS: [(u32, u32); 6] = [(640, 360), (960, 540), (1280, 720), (1920, 1080), (2560, 1440), (3840, 2160)];
/// Display aspect presets. The first entry tracks the physical drawable.
/// Preserve the stored indices when adding more shapes.
pub const ASPECTS: [(u32, u32); 7] = [(0, 0), (16, 9), (21, 9), (2560, 1080), (3440, 1440), (3840, 1600), (32, 9)];

/// The largest size of `size`'s shape that is no larger than it and fits in `room`.
pub fn fit(size: (u32, u32), room: (u32, u32)) -> (u32, u32) {
    if size.0 <= room.0 && size.1 <= room.1 || room.0 == 0 || room.1 == 0 {
        return size;
    }
    let scale = (f64::from(room.0) / f64::from(size.0)).min(f64::from(room.1) / f64::from(size.1));
    (((f64::from(size.0) * scale) as u32).max(1), ((f64::from(size.1) * scale) as u32).max(1))
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Console {
    pub mode: usize,
    pub resolution: usize,
    pub aspect: usize,
    pub volume: u8,
    pub mute: bool,
    pub mono: bool,
    pub vibration: bool,
    pub fps: u16,
    pub stats: bool,
    pub deadzone: u8,
    pub scale: u16,
    pub contrast: bool,
    pub reduce_motion: bool,
}
impl Console {
    pub fn simulated(self) -> Option<(u32, u32)> {
        ASPECTS.get(self.aspect).copied().filter(|&size| size != (0, 0))
    }
}
impl Default for Console {
    fn default() -> Self {
        Self {
            mode: 0,
            resolution: 2,
            aspect: 0,
            volume: 80,
            mute: false,
            mono: false,
            vibration: true,
            fps: 60,
            stats: false,
            deadzone: 10,
            scale: 100,
            contrast: false,
            reduce_motion: false,
        }
    }
}
/// The live player's periodic playtime checkpoint can take longer than an
/// input tick to sync. Only one snapshot may be writing at a time. If the
/// disk falls behind, coalesce further requests into the latest state.
#[derive(Default)]
pub struct Playtime {
    charged: u64,
    pending: bool,
    writer: Option<std::thread::JoinHandle<Result<()>>>,
}

impl Playtime {
    pub fn update(&mut self, settings: &mut Settings, root: &Path, seconds: u64) -> Result<()> {
        // Family limits take effect immediately, independent of disk speed.
        self.pending |= settings.charge(seconds, &mut self.charged);
        if self.writer.as_ref().is_some_and(|w| !w.is_finished()) {
            return Ok(());
        }
        self.drain();
        if std::mem::take(&mut self.pending) {
            let snapshot = settings.clone();
            let root = root.to_owned();
            self.writer = Some(std::thread::Builder::new().name("playtime".into()).spawn(move || snapshot.save(&root))?);
        }
        Ok(())
    }

    /// Join the old writer before any explicit save. Even a failed
    /// checkpoint must leave the latest settings free to publish.
    pub fn drain(&mut self) {
        if let Some(w) = self.writer.take() {
            match w.join() {
                Ok(Ok(())) => {}
                Ok(Err(e)) => eprintln!("zeus2: the time played is not kept: {e:#}"),
                Err(_) => eprintln!("zeus2: the playtime writer stopped unexpectedly"),
            }
        }
    }

    pub fn finish(&mut self, settings: &mut Settings, root: &Path, seconds: u64) -> Result<()> {
        self.drain();
        settings.account(root, seconds, &mut self.charged, true)
    }
}

impl Drop for Playtime {
    fn drop(&mut self) {
        self.drain();
    }
}

impl Settings {
    /// Charge whole seconds of active play. A slow frame can cross a
    /// checkpoint boundary without landing exactly on it.
    fn charge(&mut self, seconds: u64, charged: &mut u64) -> bool {
        let old = *charged;
        if seconds > old {
            let p = self.active();
            p.reset_day();
            p.seconds = p.seconds.saturating_add(seconds - old);
            *charged = seconds;
        }
        seconds / 10 > old / 10
    }

    pub fn account(&mut self, root: &Path, seconds: u64, charged: &mut u64, finish: bool) -> Result<()> {
        if self.charge(seconds, charged) || finish {
            self.save(root)?;
        }
        Ok(())
    }

    pub fn launch_options(&self, game: &Manifest, output: (u32, u32)) -> zeus_runtime::ipc::Launch {
        let (width, height) = game.picture_size(RESOLUTIONS[self.console.resolution].1, output);
        let mut system = sysinfo::System::new();
        system.refresh_memory();
        zeus_runtime::ipc::Launch {
            live: false,
            preview: false,
            ranks: 64,
            available_bytes: system.available_memory(),
            locale: self.locale.clone(),
            width,
            height,
            memory_bytes: *crate::sandbox::MEMORY_LIMIT,
            record_pipelines: false,
            share: None,
            software_gpu: false,
            layout: vec![],
        }
    }
    pub fn load(root: &Path) -> Result<Self> {
        let file = root.join("library.json.zst");
        if !file.try_exists()? {
            return Ok(Self {
                console: Console::default(),
                locale: "en".into(),
                pads: Default::default(),
                next_slot: 1,
                players: vec![Profile::new(0, "Player 1".into())],
                current: 0,
                pin: None,
                pin_failures: 0,
                pin_retry: 0,
                launches: vec![],
                fresh: true,
            });
        }
        let mut data: Self = serde_json::from_slice(&storage::read(&file, SETTINGS_LIMIT)?)?;
        ensure!(
            data.players.iter().all(|p| p.layout.buttons.iter().all(|&b| b <= 16)),
            "invalid controller mapping"
        );
        let c = data.console;
        ensure!(
            c.mode < 4
                && c.resolution < RESOLUTIONS.len()
                && c.aspect < ASPECTS.len()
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
        let legacy = data.next_slot == 0 && data.players.iter().all(|p| p.slot == missing_slot());
        if legacy {
            // An existing directory or removable backup stays at its old number.
            for (index, p) in data.players.iter_mut().enumerate() {
                p.slot = index as u64;
            }
            data.next_slot = data.players.len() as u64;
        }
        let mut slots = BTreeSet::new();
        for p in &mut data.players {
            ensure!(p.slot < data.next_slot && slots.insert(p.slot), "invalid or duplicate profile slot");
            ensure!(
                p.approved
                    .values()
                    .chain(p.versions.values())
                    .all(|k| k.len() == 64 && k.bytes().all(|c| c.is_ascii_hexdigit())),
                "invalid save key"
            );
            p.reset_day()
        }
        if legacy { data.save(root)?; }
        Ok(data)
    }
    pub fn add_player(&mut self, name: String) -> Result<()> {
        ensure!(self.players.len() < 16, "16 profiles maximum");
        let slot = self.next_slot;
        self.next_slot = slot.checked_add(1).context("profile numbers exhausted")?;
        self.current = self.players.len();
        self.players.push(Profile::new(slot, name));
        Ok(())
    }
    pub fn remove_player(&mut self, confirmed_slot: u64) {
        if self.players.len() > 1 && self.player().slot == confirmed_slot {
            // The unused slot stays on disk and is never assigned again.
            self.players.remove(self.current);
            self.current = self.current.min(self.players.len() - 1);
        }
    }
    /// Remember how a launch went, in place of what was known of that game.
    pub fn launched(&mut self, launch: Launched) {
        self.launches.retain(|l| l.digest != launch.digest);
        self.launches.push(launch);
        let extra = self.launches.len().saturating_sub(64);
        self.launches.drain(..extra);
    }
    pub fn save(&self, root: &Path) -> Result<()> {
        storage::replace(&root.join("library.json.zst"), &serde_json::to_vec(self)?, SETTINGS_LIMIT)
    }
    pub fn player(&self) -> &Profile {
        &self.players[self.current]
    }
    pub fn active(&mut self) -> &mut Profile {
        &mut self.players[self.current]
    }
    pub fn store(&self, root: &Path, digest: &str) -> PathBuf {
        root.join("saves")
            .join(self.player().slot.to_string())
            .join(format!("{}.zst", self.player().key(digest)))
    }
    /// Development builds can share progress by id only in a separate
    /// store. They never acquire approval to see this player's regular saves.
    pub fn play_store(&self, root: &Path, digest: &str, id: &str, dev_saves: bool) -> PathBuf {
        if !dev_saves {
            return self.store(root, digest);
        }
        use sha2::{Digest, Sha256};
        root.join("dev-saves")
            .join(self.player().slot.to_string())
            .join(format!("{}.zst", hex::encode(Sha256::digest(id.as_bytes()))))
    }
    pub fn locked(&self) -> bool {
        self.pin.is_some()
    }
    /// Make the approval visible only once the previous saves have been
    /// protected. A failed attempt must ask again, including on restart.
    pub fn approve_shared(&mut self, root: &Path, id: &str, digest: &str) -> Result<()> {
        let mut next = self.clone();
        next.active().launch(id, digest, true);
        crate::saves::keep_then(&next.store(root, digest), || next.save(root))?;
        *self = next;
        Ok(())
    }
    fn verify(&self, pin: &str) -> bool {
        self.pin.as_ref().is_none_or(|s| {
            PasswordHash::new(s).is_ok_and(|hash| {
                Argon2::default()
                    .verify_password(pin.as_bytes(), &hash)
                    .is_ok()
            })
        })
    }
    /// The seconds still to wait before another PIN is tried.
    pub fn pin_wait(&self) -> u64 {
        // (A clock set back does not wait longer than the longest wait.)
        self.pin_retry.saturating_sub(clock()).min(PIN_WAIT)
    }
    /// Try a PIN: whether it is the one, or the seconds to wait first.
    /// After a few wrong ones each further try doubles the wait, which is
    /// kept with the settings so that starting again does not end it.
    pub fn try_pin(&mut self, pin: &str) -> Result<bool, u64> {
        match self.pin_wait() {
            0 => {}
            wait => return Err(wait),
        }
        if self.verify(pin) {
            (self.pin_failures, self.pin_retry) = (0, 0);
            return Ok(true);
        }
        self.pin_failures = self.pin_failures.saturating_add(1);
        if self.pin_failures >= PIN_FREE {
            let wait = (30u64 << (self.pin_failures - PIN_FREE).min(7)).min(PIN_WAIT);
            self.pin_retry = clock() + wait;
        }
        Ok(false)
    }
    pub fn set_pin(&mut self, pin: &str) -> Result<()> {
        (self.pin_failures, self.pin_retry) = (0, 0);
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
    #[cfg(target_os = "macos")]
    return crate::macos::removable();
    #[cfg(not(target_os = "macos"))]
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
#[derive(Default)]
pub struct Scan {
    pub items: Vec<Item>,
    pub problems: Vec<String>,
}
type Stamp = Option<(u64, std::time::SystemTime)>;
/// The cartridges refused, as their files were then, and why.
static REFUSED: std::sync::Mutex<BTreeMap<PathBuf, (Stamp, String)>> = std::sync::Mutex::new(BTreeMap::new());
/// The shelf's list as it was last written, so an unchanged one is not written again.
static REMEMBERED: std::sync::Mutex<Vec<u8>> = std::sync::Mutex::new(Vec::new());
/// Look again at every cartridge that was refused: the player asked.
pub fn retry() {
    REFUSED.lock().unwrap().clear()
}
pub fn scan(roots: &[PathBuf], prior: Vec<Item>) -> Scan {
    let mut paths = BTreeSet::new();
    let mut problems = Vec::new();
    for root in roots {
        // The folder itself and the folders in it: no deeper.
        let entries = match fs::read_dir(root) {
            Ok(entries) => entries,
            Err(e) => {
                problems.push(format!("{} — {e}", root.display()));
                continue;
            }
        };
        let list = |dir: &Path| fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path());
        for path in entries.flatten().map(|e| e.path()).flat_map(|p| if p.is_dir() { list(&p).collect() } else { vec![p] }) {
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
    let mut cover_budget = COVER_BUDGET;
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
        // A cartridge that was refused is not opened again, in a new
        // process, every time the shelf is looked at: only when its file
        // changes, or the player asks for the scan again.
        if let Some(problem) = REFUSED.lock().unwrap().get(&path).filter(|r| stamp.is_some() && r.0 == stamp).map(|r| r.1.clone()) {
            problems.push(problem);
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
            Err(e) => {
                eprintln!("{}: {e:#}", path.display());
                let problem = format!("{} — {e}", path.file_name().unwrap_or_default().to_string_lossy());
                REFUSED.lock().unwrap().insert(path, (stamp, problem.clone()));
                problems.push(problem);
            }
        }
    }
    REFUSED.lock().unwrap().retain(|path, _| path.exists());
    items.sort_by_key(|i| i.meta.title.to_lowercase());
    Scan { items, problems }
}
/// The shelf as it was last seen, kept from run to run: a cartridge whose
/// file has not changed is not opened again just to be listed. (Its cover
/// is a PNG beside the list.) Playing one always reads and checks it anew.
type Kept = (PathBuf, u64, std::time::Duration, String, Manifest);
pub fn remembered(root: &Path) -> Vec<Item> {
    let shelf = root.join("shelf");
    let mut remaining = COVER_BUDGET;
    let list: Vec<Kept> = storage::read(&shelf.join("list.json.zst"), SHELF_LIMIT).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    list.into_iter()
        .filter_map(|(path, size, modified, digest, meta)| {
            if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) || meta.check().is_err() {
                return None;
            }
            let cover = if meta.cover.is_some() && remaining > 0 {
                let file = shelf.join(format!("{digest}.png"));
                let image = match fs::File::open(&file).ok().and_then(|f| crate::read_png(std::io::BufReader::new(f))) {
                    Some(image) => image,
                    None => {
                        // Missing or damaged thumbnails are rebuilt at the next scan.
                        let _ = fs::remove_file(file);
                        return None;
                    }
                };
                remaining.checked_sub(image.2.len()).map(|left| {
                    remaining = left;
                    std::sync::Arc::new(image)
                })
            } else { None };
            Some(Item { stamp: Some((size, std::time::UNIX_EPOCH.checked_add(modified)?)), path, meta, digest, cover })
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
        // (A file dated before 1970 is only not remembered.)
        let Ok(modified) = modified.duration_since(std::time::UNIX_EPOCH) else { continue };
        list.push((i.path.clone(), size, modified, i.digest.clone(), i.meta.clone()))
    }
    for old in fs::read_dir(&shelf)?.flatten().map(|e| e.path()) {
        let stem = old.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
        if stem.len() == 64 && stem.bytes().all(|b| b.is_ascii_hexdigit())
            && old.extension().is_some_and(|e| e == "png") && !items.iter().any(|i| i.digest == stem) {
            let _ = fs::remove_file(old);
        }
    }
    let data = serde_json::to_vec(&list)?;
    let file = shelf.join("list.json.zst");
    let mut last = REMEMBERED.lock().unwrap();
    if *last == data && file.exists() {
        return Ok(());
    }
    storage::replace(&file, &data, SHELF_LIMIT)?;
    *last = data;
    Ok(())
}
pub fn copy_save(src: &Path, dst: &Path) -> Result<()> {
    crate::saves::transfer(src, dst, crate::saves::Transfer::Copy).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_window_keeps_its_shape_within_the_desktop() {
        assert_eq!(fit((1280, 720), (1920, 1040)), (1280, 720));
        assert_eq!(fit((3840, 2160), (1920, 1040)), (1848, 1040));
        assert_eq!(fit((2560, 1440), (1280, 1024)), (1280, 720));
        assert_eq!(fit((1920, 1080), (0, 0)), (1920, 1080));
        assert!(RESOLUTIONS[..4] == [(640, 360), (960, 540), (1280, 720), (1920, 1080)] && RESOLUTIONS.iter().all(|r| r.0 <= 4096 && r.1 <= 4096));
    }
    #[test]
    fn migrating_and_retiring_a_player_never_moves_or_reuses_saves() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let file = root.join("library.json.zst");
        let mut s = Settings::load(root)?;
        s.add_player("second".into())?;
        let retired = s.store(root, "file");
        fs::create_dir_all(retired.parent().unwrap())?;
        fs::write(&retired, b"second")?;
        s.add_player("third".into())?;
        let third = s.store(root, "file");
        let mut old = serde_json::to_value(s)?;
        old.as_object_mut().unwrap().remove("next_slot");
        for p in old["players"].as_array_mut().unwrap() {
            p.as_object_mut().unwrap().remove("slot");
        }
        storage::replace(&file, &serde_json::to_vec(&old)?, SETTINGS_LIMIT)?;
        let mut s = Settings::load(root)?;
        assert_eq!(s.store(root, "file"), third);
        s.current = 1;
        s.remove_player(s.player().slot);
        assert_eq!(s.store(root, "file"), third);
        s.save(root)?;
        let mut s = Settings::load(root)?;
        s.add_player("fourth".into())?;
        assert_eq!(s.player().slot, 3);
        assert_eq!(fs::read(retired)?, b"second");
        s.active().slot = 0;
        s.save(root)?;
        assert!(Settings::load(root).is_err());
        Ok(())
    }
    #[test]
    fn wrong_pins_are_waited_for_and_a_clock_set_back_gives_no_new_day() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let root = folder.path();
        let mut s = Settings::load(root)?;
        s.set_pin("1234")?;
        for _ in 0..PIN_FREE - 1 {
            assert_eq!(s.try_pin("0000"), Ok(false));
        }
        assert_eq!(s.pin_wait(), 0);
        assert_eq!(s.try_pin("0000"), Ok(false));
        // Even the right one waits now, and the wait outlasts a restart.
        assert!(matches!(s.try_pin("1234"), Err(1..=30)));
        s.save(root)?;
        let mut s = Settings::load(root)?;
        assert!(s.try_pin("1234").is_err());
        s.pin_retry = 0;
        assert_eq!(s.try_pin("0000"), Ok(false));
        assert!(matches!(s.pin_wait(), 31..=60));
        s.pin_retry = u64::MAX;
        assert_eq!(s.pin_wait(), PIN_WAIT);
        s.pin_retry = 0;
        assert_eq!(s.try_pin("1234"), Ok(true));
        assert_eq!((s.pin_failures, s.pin_wait()), (0, 0));

        let p = s.active();
        (p.date, p.seconds) = ("9999-12-31".into(), 120);
        p.reset_day();
        assert_eq!(p.seconds, 120);
        p.date = "2000-01-01".into();
        p.reset_day();
        assert_eq!((p.seconds, p.date.clone()), (0, day()));
        Ok(())
    }
    #[test]
    fn time_checkpoints_survive_slow_frames_and_final_flush() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let root = folder.path();
        let mut s = Settings::load(root)?;
        s.active().minutes = 1;
        s.active().seconds = 48;
        s.save(root)?;
        let mut charged = 0;
        s.account(root, 9, &mut charged, false)?;
        assert_eq!(Settings::load(root)?.player().seconds, 48);
        s.account(root, 11, &mut charged, false)?;
        assert_eq!(Settings::load(root)?.player().seconds, 59);
        s.account(root, 11, &mut charged, false)?;
        assert!(!s.player().expired());
        s.account(root, 12, &mut charged, true)?;
        assert!(Settings::load(root)?.player().expired());
        Ok(())
    }

    #[test]
    fn live_checkpoints_never_replace_newer_settings() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let root = folder.path();
        let mut s = Settings::load(root)?;
        let mut time = Playtime::default();
        s.active().minutes = 1;
        s.active().seconds = 48;
        time.update(&mut s, root, 11)?;
        time.drain();
        assert_eq!(Settings::load(root)?.player().seconds, 59);
        time.update(&mut s, root, 12)?;
        assert!(s.player().expired());
        time.update(&mut s, root, 20)?;
        s.console.mute = true;
        time.finish(&mut s, root, 24)?;
        let latest = Settings::load(root)?;
        assert!(latest.console.mute);
        assert_eq!(latest.player().seconds, 72);
        Ok(())
    }

    #[test]
    fn slow_playtime_writer_coalesces_queued_checkpoints() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let root = folder.path();
        let mut s = Settings::load(root)?;
        let (tx, rx) = std::sync::mpsc::channel();
        let mut time = Playtime::default();
        time.writer = Some(std::thread::spawn(move || {
            rx.recv_timeout(std::time::Duration::from_secs(3))?;
            Ok(())
        }));
        time.update(&mut s, root, 10)?;
        time.update(&mut s, root, 21)?;
        assert!(time.pending);
        assert_eq!(s.player().seconds, 21);
        tx.send(())?;
        time.drain();
        time.update(&mut s, root, 22)?;
        time.drain();
        assert_eq!(Settings::load(root)?.player().seconds, 22);
        Ok(())
    }

    #[test]
    fn corrupt_settings_are_preserved_and_bad_shelf_entries_are_dropped() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let flip = |path: &Path| -> Result<Vec<u8>> {
            let mut data = fs::read(path)?;
            *data.last_mut().unwrap() ^= 1;
            fs::write(path, &data)?;
            Ok(data)
        };
        Settings::load(root)?.save(root)?;
        let settings = root.join("library.json.zst");
        let damaged = flip(&settings)?;
        assert!(Settings::load(root).is_err());
        assert_eq!(fs::read(settings)?, damaged);

        let digest = "ab".repeat(32);
        let items = [Item {
            path: root.join("test.zcart"), digest: digest.clone(),
            stamp: Some((10, std::time::UNIX_EPOCH)),
            cover: Some(std::sync::Arc::new((1, 1, vec![1, 2, 3, 4]))),
            meta: serde_json::from_str(r#"{"version":3,"id":"test","title":"Test","entry":"main.wasm","age":0,"cover":"test.ktx2"}"#)?,
        }];
        remember(root, &items)?;
        assert_eq!(remembered(root).len(), 1);
        fs::write(root.join("shelf/notes.png"), b"personal copy")?;
        remember(root, &items)?;
        assert_eq!(fs::read(root.join("shelf/notes.png"))?, b"personal copy");
        flip(&root.join(format!("shelf/{digest}.png")))?;
        assert!(remembered(root).is_empty());
        remember(root, &items)?;
        assert_eq!(remembered(root).len(), 1);
        flip(&root.join("shelf/list.json.zst"))?;
        assert!(remembered(root).is_empty());
        Ok(())
    }

    #[test]
    fn a_missing_folder_is_different_from_an_empty_folder() {
        let d = tempfile::tempdir().unwrap();
        let result = scan(&[d.path().into(), d.path().join("missing")], vec![]);
        assert!(result.items.is_empty());
        assert_eq!(result.problems.len(), 1);
        assert!(result.problems[0].contains("missing"));
    }
    #[test]
    fn version_approval() {
        let mut p = Profile::new(0, "Example".into());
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
        s.add_player("Other".into()).unwrap();
        assert_ne!(path, s.store(d.path(), "game"));
    }
    #[test]
    fn legacy_slots_survive_removal_and_restart() {
        let d = tempfile::tempdir().unwrap();
        let mut s = Settings::load(d.path()).unwrap();
        s.add_player("Two".into()).unwrap();
        let mut old = serde_json::to_value(&s).unwrap();
        old.as_object_mut().unwrap().remove("next_slot");
        for p in old["players"].as_array_mut().unwrap() {
            p.as_object_mut().unwrap().remove("slot");
        }
        storage::replace(&d.path().join("library.json.zst"), &serde_json::to_vec(&old).unwrap(), SETTINGS_LIMIT).unwrap();
        let mut s = Settings::load(d.path()).unwrap();
        let path = s.store(d.path(), "save");
        assert_eq!(path, d.path().join("saves/1/save.zst"));
        s.current = 0;
        s.remove_player(1);
        assert_eq!(s.players.len(), 2);
        s.remove_player(0);
        s.save(d.path()).unwrap();
        let mut s = Settings::load(d.path()).unwrap();
        assert_eq!(s.store(d.path(), "save"), path);
        s.add_player("Three".into()).unwrap();
        assert_eq!(s.player().slot, 2);
        s.remove_player(2);
        s.add_player("Four".into()).unwrap();
        assert_eq!(s.player().slot, 3);
    }
    #[test]
    fn accessibility_settings_follow_the_console() {
        let old: Console = serde_json::from_str(r#"{"volume":55}"#).unwrap();
        assert_eq!((old.mono, old.vibration, old.volume), (false, true, 55));
        let d = tempfile::tempdir().unwrap();
        let mut s = Settings::load(d.path()).unwrap();
        s.console.mono = true;
        s.console.vibration = false;
        s.add_player("Two".into()).unwrap();
        s.save(d.path()).unwrap();
        let s = Settings::load(d.path()).unwrap();
        assert!(s.console.mono && !s.console.vibration);
    }
    #[test]
    fn dev_saves_are_isolated_by_player_and_id() {
        let d = tempfile::tempdir().unwrap();
        let mut s = Settings::load(d.path()).unwrap();
        let dev = s.play_store(d.path(), "a", "game", true);
        assert_eq!(dev, s.play_store(d.path(), "b", "game", true));
        assert_ne!(dev, s.play_store(d.path(), "a", "game", false));
        assert_ne!(dev, s.play_store(d.path(), "a", "other", true));
        s.add_player("Two".into()).unwrap();
        assert_ne!(dev, s.play_store(d.path(), "a", "game", true));
    }
}
