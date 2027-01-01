//! The shelf of cartridges, the settings, and a keyboard for a controller.
mod shelf;
use super::{draw::*, *};
use crate::library::{Item, RESOLUTIONS};

#[derive(Clone, Copy, PartialEq)]
enum Edit {
    Query,
    Name,
    Pin,
}
/// A key's width and height, and the gap between two.
const KEY: (f32, f32, f32) = (64., 54., 8.);
fn key_size(width: f32, height: f32, cols: usize, rows: usize) -> (f32, f32, f32) {
    let (w, h, gap) = KEY;
    (w.min((width + gap) / cols as f32 - gap), h.min((height + gap) / rows as f32 - gap), gap)
}
const TABS: [&str; 4] = ["allGames", "favourites", "lastPlayed", "settings"];
/// Position, vertical offset and type size. The close button stays on the first line.
fn tab_layout(width: f32, brand_end: f32, close: f32, labels: f32) -> (f32, f32, f32) {
    if brand_end + labels + 112. <= close {
        (brand_end, 0., 18.)
    } else {
        (28., 48., 18f32.min(18. * (width - 160.) / labels))
    }
}
/// Rows of keys that a controller moves over and a pointer presses: the one
/// chosen now, if any.
fn grid(ui: &mut Ui, k: Keys, index: &mut usize, keys: &[String], cols: usize, y: f32, size: (f32, f32, f32)) -> Option<usize> {
    let (kw, kh, gap) = size;
    let x = (ui.w - cols as f32 * (kw + gap) + gap) / 2.;
    // Up and down stay in their column, round the rows; a short last row
    // gives its last key to the columns it does not reach.
    if k.dy() != 0 {
        let row = cycle(*index / cols, k.dy(), keys.len().div_ceil(cols));
        *index = (row * cols + *index % cols).min(keys.len().saturating_sub(1));
    }
    *index = cycle(*index, k.dx(), keys.len());
    let mut chosen = k.on(ACCEPT).then_some(*index);
    for (i, label) in keys.iter().enumerate() {
        let (kx, ky) = (x + (i % cols) as f32 * (kw + gap), y + (i / cols) as f32 * (kh + gap));
        let active = i == *index;
        ui.plate(kx, ky, kw, kh, active);
        ui.centered(if label == " " { "[  ]" } else { label }, kx, ky + (kh - 30.) / 2., kw, 22., if active { INK } else { WHITE });
        if ui.hit(kx, ky, kw, kh) {
            (*index, chosen) = (i, Some(i))
        }
    }
    chosen
}
/// What a press on the game's keyboard types.
pub enum Typed {
    Text(String),
    Erase,
    Enter,
}
/// The keyboard a game asks for (`navigator.virtualKeyboard`), along the
/// bottom of its picture.
#[derive(Default)]
pub struct Osk {
    index: usize,
    shift: bool,
}
impl Osk {
    const COLS: usize = 10;
    /// Draw it and take the controller's presses: what was typed, and the
    /// place it covers.
    pub fn draw(&mut self, ui: &mut Ui, k: Keys) -> (Option<Typed>, (f32, f32, f32, f32)) {
        let letters = "1234567890qwertyuiopasdfghjkl'zxcvbnm,.?";
        let mut keys: Vec<String> = letters.chars().map(|c| if self.shift { c.to_uppercase().to_string() } else { c.to_string() }).collect();
        keys.extend(["Aa", "-", "_", "@", " ", "!", ":", "/", "‹×", "OK"].map(String::from));
        let size = key_size(ui.w - 32., ui.h - 32., Self::COLS, keys.len().div_ceil(Self::COLS));
        let (kw, kh, gap) = size;
        let w = Self::COLS as f32 * (kw + gap) - gap;
        let h = keys.len().div_ceil(Self::COLS) as f32 * (kh + gap) - gap;
        let place = ((ui.w - w) / 2. - 16., ui.h - h - 32., w + 32., h + 32.);
        ui.round(place.0, place.1, place.2, place.3, 21., INK, 244);
        let chosen = grid(ui, k, &mut self.index, &keys, Self::COLS, place.1 + 16., size);
        // The left face button erases, as it does on a console.
        let typed = match chosen.map(|i| keys[i].as_str()) {
            _ if k.on(START) => Some(Typed::Enter),
            _ if k.on(SEARCH) => Some(Typed::Erase),
            Some("‹×") => Some(Typed::Erase),
            Some("OK") => Some(Typed::Enter),
            Some("Aa") => {
                self.shift = !self.shift;
                None
            }
            Some(c) => Some(Typed::Text(c.into())),
            None => None,
        };
        (typed, place)
    }
}
struct Keyboard {
    field: Edit,
    /// What is asked for, above the field.
    title: String,
    text: String,
    index: usize,
}
/// What is done only once the player has said so again, in a dialog of
/// its own where Cancel is the row first chosen.
enum Pending {
    Exit,
    RemovePlayer(u64),
    /// A player's slot, from, to and which of the saves' actions.
    Saves(u64, PathBuf, PathBuf, &'static str, Option<DriveCopy>),
}
/// The drive and catalog the player saw before choosing to overwrite or
/// restore a backup. A mount point alone can outlive an unplugged drive.
struct DriveCopy {
    drive: PathBuf,
    file: PathBuf,
    stamp: Option<(u64, std::time::SystemTime)>,
}
impl DriveCopy {
    fn stamp(file: &Path) -> std::io::Result<Option<(u64, std::time::SystemTime)>> {
        match file.metadata() {
            Ok(m) => Ok(Some((m.len(), m.modified()?))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
    fn unchanged(&self, drives: &[PathBuf]) -> bool {
        drives.contains(&self.drive) && Self::stamp(&self.file).is_ok_and(|stamp| stamp == self.stamp)
    }
}
enum SaveResult {
    Message(String),
    Failed(String),
    ConfirmDamaged(Pending, String),
}
struct Ask {
    what: Pending,
    /// What it is done to, and the action as its row says it.
    title: String,
    action: String,
    nav: Nav,
}
impl Keyboard {
    fn draw(&mut self, ui: &mut Ui, k: Keys, locale: &str) -> bool {
        let pin = self.field == Edit::Pin;
        // The letters a name or a title in this language has besides A to Z.
        // (Chinese and Japanese are typed with a real keyboard.)
        let more = match locale {
            _ if pin => "",
            "ru" => "АБВГДЕЁЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯ",
            "de" => "ÄÖÜß",
            "fr" => "ÀÂÇÉÈÊËÎÏÔÙÛ",
            "es-ES" => "ÁÉÍÑÓÚÜ",
            "pt-BR" => "ÁÂÃÇÉÊÍÓÔÕÚ",
            "pl" => "ĄĆĘŁŃÓŚŹŻ",
            _ => "",
        };
        let (cols, max) = if pin { (3, 12usize) } else { (10, 32) };
        let mut keys: Vec<String> = (if pin { "1234567890" } else { "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_. " }).chars().map(String::from).collect();
        keys.extend(more.chars().map(String::from));
        keys.extend(["‹×".into(), "OK".into()]);
        // A real keyboard types straight into the field.
        let room = max.saturating_sub(self.text.chars().count());
        self.text.extend(ui.typed.chars().filter(|c| if pin { c.is_ascii_digit() } else { !c.is_control() }).take(room));
        // The left face button erases and Start accepts, as on the game's keyboard.
        if k.on(ERASE | SEARCH) {
            self.text.pop();
        }
        let y = (ui.h - 320.).clamp(116., 178.);
        let field = (ui.w - 520.) / 2.;
        ui.heading(&self.title, field, y - 112., 520., 26., WHITE);
        ui.round(field - 2., y - 68., 524., 56., 13., CYAN, 255);
        ui.round(field, y - 66., 520., 52., 11., INK, 255);
        let shown = if pin { "•".repeat(self.text.len()) } else { self.text.clone() };
        let mut visible = shown.as_str();
        while ui.width(visible, 22.) > 484. {
            visible = &visible[visible.chars().next().unwrap().len_utf8()..];
        }
        let end = field + 16. + ui.text(visible, field + 16., y - 55., 22., WHITE);
        ui.fill(end + 2., y - 54., 2., 28., CYAN);
        let size = key_size(ui.w - 32., ui.h - y - 12., cols, keys.len().div_ceil(cols));
        let chosen = grid(ui, k, &mut self.index, &keys, cols, y, size);
        if k.on(ENTER | START) {
            return true;
        }
        match chosen.map(|i| keys[i].as_str()) {
            Some("OK") => return true,
            Some("‹×") => drop(self.text.pop()),
            Some(c) if self.text.chars().count() < max => self.text.push_str(c),
            _ => {}
        }
        false
    }
}

#[derive(Default)]
pub struct Menu {
    tab: usize,
    index: usize,
    scroll: f32,
    engaged: bool,
    target: Option<usize>,
    shift: f32,
    last_move: Option<Instant>,
    query: String,
    unlocked: bool,
    approval: bool,
    details: bool,
    pub message: String,
    nav: Nav,
    keyboard: Option<Keyboard>,
    drive: usize,
    usage: Option<(PathBuf, String)>,
    ask: Option<Ask>,
    /// A new PIN typed once, until it is typed again the same.
    new_pin: Option<String>,
    /// Saves being copied, on a thread of their own: a slow drive does not
    /// stop the picture. What it has to say when it is done.
    work: Option<std::thread::JoinHandle<SaveResult>>,
}
pub enum Action {
    /// Which, and whether it shares the saves of the version before it.
    Launch(usize, bool),
    Rescan,
    Watch,
    Exit,
}
pub struct Library<'a> {
    pub root: &'a Path,
    pub roots: &'a [PathBuf],
    pub problems: &'a [String],
    pub gamepad_hints: bool,
    /// What the controller in use calls the tabs, details, search, play and back.
    pub prompts: [&'static str; 5],
    pub drives: &'a [PathBuf],
    pub items: &'a [Item],
    /// `Gamepad` records, for the controller test.
    pub pads: &'a [u8],
    pub scanning: bool,
}
impl Menu {
    /// A system close can arrive while a drive is still being written.
    pub fn finish_saves(&mut self) {
        if let Some(work) = self.work.take() {
            let _ = work.join();
        }
    }
    /// Forget all but the place on the shelf.
    pub fn reset(&mut self) {
        *self = Self { tab: self.tab, index: self.index, scroll: self.scroll, query: std::mem::take(&mut self.query), drive: self.drive, work: self.work.take(), ..Default::default() }
    }
    /// A field of the console's is being typed into.
    pub fn typing(&self) -> bool {
        self.keyboard.is_some()
    }
    pub fn browsing(&self) -> bool {
        self.tab != 3 && !self.details && self.keyboard.is_none() && self.ask.is_none() && self.work.is_none()
    }
    pub fn preview(&self) -> Option<usize> {
        self.target.filter(|_| self.engaged && self.keyboard.is_none() && self.ask.is_none() && self.work.is_none())
    }
    pub fn disarm(&mut self) {
        self.engaged = false;
        self.target = None;
    }
    /// The shelf has changed under the menu: what was open on it is put
    /// away, but not text being typed, a question being asked or the
    /// settings, none of which is about a game on it.
    pub fn settle(&mut self) {
        self.disarm();
        if self.keyboard.is_none() && self.ask.is_none() && self.tab != 3 {
            self.reset()
        }
    }
    fn close_details(&mut self) {
        let engaged = self.engaged;
        let target = self.target;
        self.reset();
        self.engaged = engaged;
        self.target = target;
    }
    fn edit(&mut self, field: Edit, title: &str, text: String) {
        self.disarm();
        self.keyboard = Some(Keyboard { field, title: title.into(), text, index: 0 });
    }
    fn ask(&mut self, what: Pending, title: String, action: &str) {
        self.disarm();
        self.ask = Some(Ask { what, title, action: action.into(), nav: Nav::default() });
    }
    /// The seconds a PIN must be waited for, as the message above the shelf.
    fn waiting(&mut self, t: &T, wait: u64) {
        self.message = format!("{} {}:{:02}", t["pinWait"], wait / 60, wait % 60)
    }
    fn settings(&mut self, ui: &mut Ui, s: &mut Settings, t: &T) {
        let mut lang = ui.locales.iter().position(|(id, _)| *id == s.locale).unwrap_or(0);
        let labels: Vec<_> = ui.locales.iter().map(|&(_, label)| label).collect();
        self.nav.choice(ui, &t["language"], &labels, &mut lang);
        if ui.locales[lang].0 != s.locale {
            s.locale = ui.locales[lang].0.into()
        }
        let c = &mut s.console;
        self.nav.av(ui, t, c);
        self.nav.choice(ui, &t["resolution"], &RESOLUTIONS.map(|(_, h)| format!("{h}p")), &mut c.resolution);
        self.nav.section(ui, &t["accessSection"]);
        c.scale = self.nav.number(ui, &t["uiScale"], c.scale.into(), 175, 25).max(75) as u16;
        self.nav.toggle(ui, &t["contrast"], &mut c.contrast);
        self.nav.toggle(ui, &t["motion"], &mut c.reduce_motion);
        c.deadzone = self.nav.number(ui, &t["deadzone"], c.deadzone.into(), 50, 1) as u8;
        self.nav.layouts(ui, s, t);
        self.nav.section(ui, &t["family"]);
        if s.locked() && !self.unlocked {
            // Who is playing can be said without the PIN, by anyone the
            // change gives no more than they had: no older games and no
            // longer day. The others are stepped over.
            let (was, n) = (s.current, s.players.len());
            self.nav.choice(ui, &t["player"], &s.players.iter().map(|p| &p.name).collect::<Vec<_>>(), &mut s.current);
            if s.current != was {
                let step = if s.current == cycle(was, 1, n) { 1 } else { -1 };
                let from = (s.players[was].age, s.players[was].minutes);
                let freer = |p: &crate::library::Profile| p.age > from.0 || from.1 > 0 && (p.minutes == 0 || p.minutes > from.1);
                while s.current != was && freer(&s.players[s.current]) {
                    s.current = cycle(s.current, step, n)
                }
                if s.current == was {
                    self.message = t["enterPin"].clone()
                }
            }
            if self.nav.press(ui, &t["enterPin"]) {
                match s.pin_wait() {
                    0 => self.edit(Edit::Pin, &t["enterPin"], String::new()),
                    wait => self.waiting(t, wait),
                }
            }
            return;
        }
        self.nav.choice(ui, &t["player"], &s.players.iter().map(|p| &p.name).collect::<Vec<_>>(), &mut s.current);
        if s.players.len() < 16 && self.nav.press(ui, &t["addPlayer"])
            && let Err(e) = s.add_player(format!("{} {}", t["player"], s.players.len() + 1))
        {
            self.message = e.to_string();
        }
        let p = s.active();
        if self.nav.press(ui, &format!("{}    {}", t["name"], p.name)) {
            self.edit(Edit::Name, &t["name"], p.name.clone())
        }
        p.age = self.nav.number(ui, &t["ageLimit"], p.age.into(), 18, 1) as u8;
        p.minutes = self.nav.number(ui, &t["timeLimit"], p.minutes, 720, 5);
        let used = if p.minutes == 0 { t["noLimit"].clone() } else { format!("{} / {} {}", p.seconds / 60, p.minutes, t["minutes"]) };
        self.nav.label(ui, &used, 15., ui.dim());
        if self.nav.press(ui, &t["newPin"]) {
            self.new_pin = None;
            self.edit(Edit::Pin, &format!("{} (4–12)", t["newPin"]), String::new())
        }
        if s.locked() && self.nav.press(ui, &t["removePin"]) {
            s.set_pin("").unwrap();
            // The row is gone: the one that took its place is not chosen for it.
            (self.unlocked, self.nav) = (false, Nav::default());
        }
        if s.players.len() > 1 && self.nav.press(ui, &t["removePlayer"]) {
            let p = s.player();
            self.ask(Pending::RemovePlayer(p.slot), p.name.clone(), &t["removePlayer"]);
        }
    }
    // Live axes and the seventeen standard gamepad buttons.
    fn controllers(&mut self, ui: &mut Ui, t: &T, pads: &[u8], x: f32, mut y: f32) -> f32 {
        let w = ui.w - 36. - x;
        ui.heading(&t["controllers"], x, y, w, 22., WHITE);
        y += 46.;
        let mut none = true;
        for r in pads.as_chunks::<{ crate::input::GAMEPAD_BYTES }>().0.iter().filter(|r| r[68] != 0) {
            if y + 108. > ui.h - 48. && x > 700. {
                break;
            }
            none = false;
            ui.round(x, y, w, 108., 16., ui.panel(), 235);
            let name = String::from_utf8_lossy(&r[..64]);
            ui.heading(name.trim_end_matches('\0'), x + 15., y + 8., w - 30., 15., WHITE);
            for axis in 0..2 {
                let center = x + 43. + axis as f32 * 63.;
                let value = |i: usize| f64::from_le_bytes(r[80 + 8 * i..88 + 8 * i].try_into().unwrap()) as f32;
                ui.round(center - 26., y + 41., 52., 52., 26., ui.dim(), 255);
                ui.round(center - 24., y + 43., 48., 48., 24., INK, 255);
                ui.round(center - 7. + value(axis * 2) * 17., y + 60. + value(axis * 2 + 1) * 17., 14., 14., 7., CYAN, 255);
            }
            let d = ((w - 165.) / 9.).min(31.);
            for i in 0..17 {
                let lit = r[112 + i * 16 + 1] != 0;
                let (u, v) = (x + 150. + (i % 9) as f32 * d, y + 36. + (i / 9) as f32 * 31.);
                ui.round(u, v, d - 2., 25., 7., if lit { CYAN } else { INK }, 255);
                ui.centered(&i.to_string(), u, v + 4., d - 2., 12., if lit { INK } else { ui.dim() });
            }
            y += 121.;
        }
        if none {
            ui.round(x, y, w, 122., 16., ui.panel(), 214);
            for i in 0..4 {
                let u = x + 17. + i as f32 * 48.;
                ui.round(u, y + 16., 39., 39., 19., INK, 255);
                ui.centered(&(i + 1).to_string(), u, y + 24., 39., 16., ui.dim());
            }
            ui.wrap(&t["connect"], x + 18., y + 70., w - 36., 15., ui.dim());
            y += 142.;
        }
        y
    }
    fn saves(&mut self, ui: &mut Ui, t: &T, s: &Settings, lib: &Library<'_>, digest: &str, title: &str) {
        let local = s.store(lib.root, digest);
        if self.usage.as_ref().is_none_or(|(path, _)| *path != local) {
            let text = if local.exists() { crate::saves::used(&local).map(|n| format!("{:.2} / 64 MiB", n as f64 / 1048576.)).unwrap_or_else(|e| e.to_string()) } else { t["noSaves"].clone() };
            self.usage = Some((local.clone(), text));
        }
        self.nav.label(ui, &format!("{}    {}", t["onConsole"], self.usage.as_ref().unwrap().1), 15., ui.dim());
        let mut actions = Vec::new();
        if !lib.drives.is_empty() {
            self.drive = self.drive.min(lib.drives.len() - 1);
            let old = self.drive;
            self.nav.choice(ui, &t["drive"], &lib.drives.iter().map(|p| p.display().to_string()).collect::<Vec<_>>(), &mut self.drive);
            if self.drive != old {
                self.message.clear();
            }
            let copy = s.store(&lib.drives[self.drive].join("Zeus 2"), digest);
            actions.push(("backUp", local.clone(), copy.clone()));
            actions.push(("restoreSaves", copy.clone(), local.clone()));
            actions.push(("recoverSaves", copy, local.clone()));
        }
        actions.push(("delete", local.clone(), PathBuf::new()));
        actions.push(("undoSaves", crate::saves::previous(&local), local.clone()));
        for (label, a, b) in actions {
            if !a.is_file() {
                continue;
            }
            // Different cartridge digests can share the same store. A confirmation
            // is for one build, player, drive and direction only.
            if self.nav.press(ui, &t[label]) {
                let mut about = if matches!(label, "delete" | "undoSaves") { title.to_owned() } else { format!("{title} — {}", lib.drives[self.drive].display()) };
                // What is written over is said, with its day: a stick may
                // hold another console's saves of the same game.
                if let Some(day) = b.metadata().ok().filter(|_| label != "recoverSaves").and_then(|m| m.modified().ok()) {
                    about = format!("{about}\n{} {}", t["replaces"], crate::library::date(day));
                }
                let media = if matches!(label, "delete" | "undoSaves") {
                    None
                } else {
                    let file = if label == "backUp" { &b } else { &a };
                    let stamp = match DriveCopy::stamp(file) {
                        Ok(stamp) => stamp,
                        Err(e) => {
                            self.message = format!("{} ({e})", t["savesFailed"]);
                            return;
                        }
                    };
                    Some(DriveCopy { drive: lib.drives[self.drive].clone(), file: file.clone(), stamp })
                };
                self.ask(Pending::Saves(s.player().slot, a, b, label, media), about, &t[label]);
            }
        }
    }

    pub fn draw(&mut self, ui: &mut Ui, s: &mut Settings, strings: &Strings, lib: Library<'_>, mut k: Keys) -> Option<Action> {
        let t = &strings[&s.locale];
        ui.backdrop(!self.browsing());
        let mut action = None;
        // While saves are copied nothing else is asked of the console.
        if let Some(work) = self.work.take_if(|w| w.is_finished()) {
            self.usage = None;
            match work.join() {
                Ok(SaveResult::Message(text)) => self.message = text,
                Ok(SaveResult::ConfirmDamaged(what, title)) => {
                    self.ask(what, format!("{title}\n{}", t["replaceDamaged"]), &t["restoreSaves"]);
                    return None;
                }
                Ok(SaveResult::Failed(e)) => self.message = format!("{} ({e})", t["savesFailed"]),
                Err(_) => self.message = t["savesFailed"].clone(),
            }
        }
        if self.work.is_some() {
            ui.busy(ui.w / 2. - 22., ui.h / 2. - 5., 10.);
            return None;
        }
        if let Some(kb) = &mut self.keyboard {
            if k.on(BACK) {
                self.keyboard = None;
                return None;
            }
            if kb.draw(ui, k, &s.locale) {
                let kb = self.keyboard.take().unwrap();
                match kb.field {
                    Edit::Name if !kb.text.trim().is_empty() => s.active().name = kb.text,
                    Edit::Name => {}
                    Edit::Query => {
                        self.query = kb.text;
                        self.index = 0;
                        self.scroll = 0.;
                        self.reset()
                    }
                    Edit::Pin => {
                        if s.locked() && !self.unlocked {
                            match s.try_pin(&kb.text) {
                                Ok(right) => {
                                    self.unlocked = right;
                                    self.message = if right { String::new() } else { t["wrongPin"].clone() };
                                    // Each wrong one after a few is waited for.
                                    if let (false, wait @ 1..) = (right, s.pin_wait()) {
                                        self.waiting(t, wait)
                                    }
                                }
                                Err(wait) => self.waiting(t, wait),
                            }
                        } else if kb.text.is_empty() {
                            self.new_pin = None
                        } else if !(4..=12).contains(&kb.text.len()) {
                            self.new_pin = None;
                            self.message = t["pinRule"].clone()
                        } else if let Some(first) = self.new_pin.take() {
                            // Typed unseen, so typed twice: a slip is not a PIN nobody knows.
                            self.message = if first != kb.text {
                                t["pinMismatch"].clone()
                            } else {
                                match s.set_pin(&kb.text) {
                                    Ok(()) => {
                                        // The rows under the lock are gone: the one
                                        // left where they were is not chosen for them.
                                        (self.unlocked, self.nav) = (false, Nav::default());
                                        t["pinSet"].clone()
                                    }
                                    Err(e) => e.to_string(),
                                }
                            }
                        } else {
                            self.message.clear();
                            self.new_pin = Some(kb.text);
                            self.edit(Edit::Pin, &t["pinAgain"], String::new())
                        }
                    }
                }
            }
            return action;
        }
        if let Some(ask) = &mut self.ask {
            let (x, w) = ((ui.w - 560f32.min(ui.w - 56.)) / 2., 560f32.min(ui.w - 56.));
            let top = (ui.h * 0.38 - 80.).max(50.);
            let height = (205. + 32. * ask.title.lines().count() as f32).min(ui.h - top - 18.);
            ui.panel_box(x - 24., top - 28., w + 48., height);
            ask.nav.begin(ui, k, x, top, w, top + height - 53.);
            for (i, line) in ask.title.lines().enumerate() {
                ask.nav.label(ui, line, if i == 0 { 26. } else { 17. }, if i == 0 { CYAN } else { ui.dim() });
            }
            ask.nav.y += 8.;
            let cancel = ask.nav.press(ui, &t["cancel"]) || k.on(BACK);
            let go = ask.nav.press(ui, &ask.action);
            ask.nav.end(ui);
            if !(cancel || go) {
                return None;
            }
            let ask = self.ask.take().unwrap();
            if cancel {
                return None;
            }
            match ask.what {
                Pending::Exit => return Some(Action::Exit),
                Pending::RemovePlayer(slot) => {
                    s.remove_player(slot);
                    self.nav = Nav::default();
                }
                Pending::Saves(slot, a, b, label, media) if slot == s.player().slot => {
                    let done = t["done"].clone();
                    let changed = t["backupChanged"].clone();
                    self.message.clear();
                    self.work = Some(std::thread::spawn(move || {
                        use crate::saves::{self, Transfer};
                        if media.as_ref().is_some_and(|m| !m.unchanged(&library::removable())) {
                            return SaveResult::Message(changed);
                        }
                        let result = match label {
                            "undoSaves" => saves::undo(&b).map(|_| done),
                            "delete" => saves::delete(&a).map(|_| done),
                            "recoverSaves" => saves::transfer(&a, &b, Transfer::Recover)
                                .map(|(n, skipped)| format!("{done} {n}/{}", n + skipped)),
                            "restoreSaves" => saves::transfer(&a, &b, Transfer::Restore).map(|_| done),
                            "replaceDamaged" => saves::transfer(&a, &b, Transfer::ReplaceDamaged).map(|_| done),
                            "backUp" => library::copy_save(&a, &b).map(|_| done),
                            _ => unreachable!(),
                        };
                        if label == "restoreSaves" && result.as_ref().is_err_and(|e| e.is::<saves::LocalDamage>()) {
                            return SaveResult::ConfirmDamaged(Pending::Saves(slot, a, b, "replaceDamaged", media), ask.title);
                        }
                        match result {
                            Ok(message) => SaveResult::Message(message),
                            Err(e) => SaveResult::Failed(format!("{e:#}")),
                        }
                    }));
                }
                Pending::Saves(..) => {}
            }
            return None;
        }
        let mut tab = self.tab;
        if k.on(BACK) {
            if self.details || self.approval {
                self.close_details();
                return None;
            }
            if self.tab != 3 && !self.query.is_empty() {
                self.query.clear();
                self.index = 0;
                self.scroll = 0.;
                self.reset();
                return None;
            }
            if self.tab == 0 {
                // One press of Back at home does not put the console away.
                self.ask(Pending::Exit, "Zeus 2".into(), &t["close"]);
                return None;
            }
            tab = 0;
            k = Keys::default()
        }
        if k.tab() != 0 {
            tab = cycle(tab, k.tab(), 4);
            k = Keys::default()
        }
        // The top line: the tabs, who is playing, and the way out.
        ui.mark(34., 17., 40., 255);
        let brand = 116. + ui.heading("ZEUS 2", 86., 18., 148., 25., WHITE);
        let close = ui.w - 82.;
        let labels = TABS.iter().map(|key| ui.width(&t[*key], 18.)).sum();
        let (mut x, dy, size) = tab_layout(ui.w, brand, close, labels);
        for (i, key) in TABS.iter().enumerate() {
            let w = ui.width(&t[*key], size);
            if ui.hit(x - 12., 12. + dy, w + 24., 50.) {
                tab = i
            }
            ui.text(&t[*key], x, 24. + dy, size, if i == tab { WHITE } else { ui.dim() });
            if i == tab {
                ui.glow(x + w * 0.5, 53. + dy, w * 1.7, 32., CYAN, 80);
                ui.round(x, 54. + dy, w, 3., 1.5, CYAN, 255);
            }
            x += w + 28.;
        }
        ui.round(close, 15., 44., 44., 22., ui.panel(), 245);
        ui.icon(Icon::Power, close + 11., 26., 22., WHITE);
        if ui.hit(close - 3., 12., 50., 50.) {
            self.ask(Pending::Exit, "Zeus 2".into(), &t["close"]);
            return None;
        }
        let room = close - if dy > 0. { brand } else { x };
        if room > 74. {
            let name = ui.fit(&s.player().name, 16., room - 64.);
            let w = ui.width(&name, 16.);
            ui.round(close - 61. - w, 21., 32., 32., 16., (39, 64, 88), 255);
            ui.icon(Icon::User, close - 54. - w, 28., 18., CYAN);
            ui.text(&name, close - 20. - w, 26., 16., WHITE);
        }
        ui.shade(34., 72. + dy, ui.w - 68., 1., ui.dim(), 49);
        if tab != self.tab {
            self.tab = tab;
            self.index = 0;
            self.scroll = 0.;
            self.reset();
        }
        let mut top = 76. + dy;
        if !self.message.is_empty() {
            let toast = ui.fit(&self.message, 15., ui.w - 94.);
            ui.round(34., top + 3., ui.w - 68., 32., 9., INK, 233);
            ui.text(&toast, 46., top + 8., 15., AMBER);
            top += 38.;
        }
        if tab == 3 {
            // The controller test goes beside the rows, or under them in a narrow window.
            let wide = ui.w >= 1080. && ui.h >= 654.;
            if wide {
                self.controllers(ui, t, lib.pads, 720., top + 14.);
            }
            // What the buttons do here, as on the shelf.
            let [tabs, .., back] = if lib.gamepad_hints { lib.prompts } else { ["PgUp/PgDn", "F2", "F3", "Enter", "Esc"] };
            if shelf::hints(ui, &[(tabs, &t["tabs"]), (back, &t["allGames"])]).is_some() {
                self.tab = 0;
                self.reset();
                return None;
            }
            self.nav.begin(ui, k, 36., top + 13., if wide { 650. } else { ui.w - 80. }, ui.h - 52.);
            self.settings(ui, s, t);
            if !wide {
                self.nav.y = self.controllers(ui, t, lib.pads, 36., self.nav.y + 14.);
            }
            self.nav.y += 10.;
            if self.nav.press(ui, &t["close"]) {
                self.ask(Pending::Exit, "Zeus 2".into(), &t["close"]);
            }
            self.nav.end(ui);
            return action;
        }
        if k.on(SEARCH) {
            self.edit(Edit::Query, &t["search"], self.query.clone());
            return None;
        }
        if k.on(REFRESH) && !lib.scanning {
            action = Some(Action::Rescan);
        }
        // An empty home shelf has room for the error and its own retry
        // button. Else keep usable games on screen below a single warning.
        if let Some(problem) = lib.problems.first()
            && (!lib.items.is_empty() || tab != 0 || !self.query.is_empty())
        {
            let w = ui.width(&t["retry"], 15.) + 28.;
            let x = ui.w - 28. - w;
            let reason = format!("{} ({})  {problem}", t["unreadable"], lib.problems.len());
            let reason = ui.fit(&reason, 15., x - 48.);
            ui.text(&reason, 28., top + 7., 15., AMBER);
            ui.plate(x, top, w, 34., false);
            ui.text(&t["retry"], x + 14., top + 7., 15., WHITE);
            if !lib.scanning && ui.hit(x, top, w, 34.) {
                action = Some(Action::Rescan);
            }
            top += 38.;
        }
        let [tabs, opts, find, play, back] = if lib.gamepad_hints {
            lib.prompts
        } else {
            ["PgUp/PgDn", "F2", "F3", "Enter", "Esc"]
        };
        if lib.scanning {
            ui.busy(ui.w - 62., ui.h - 26., 8.)
        }
        let query = self.query.to_lowercase();
        let p = s.player();
        let mut list = lib
            .items
            .iter()
            .enumerate()
            .filter(|(_, g)| {
                (match tab {
                    1 => p.favorites.contains(&g.meta.id),
                    2 => p.recent.contains(&g.meta.id),
                    _ => true,
                }) && g.meta.localized(&s.locale).0.to_lowercase().contains(&query)
            })
            .collect::<Vec<_>>();
        if tab == 2 {
            list.sort_by_key(|(_, g)| p.recent.iter().position(|id| id == &g.meta.id))
        }
        self.index = self.index.min(list.len().saturating_sub(1));
        let back_label = if self.details {
            "back"
        } else if !query.is_empty() {
            "clear"
        } else if tab == 0 {
            "close"
        } else {
            "allGames"
        };
        let mut hints = vec![(tabs, t["tabs"].as_str()), (find, t["search"].as_str())];
        if !list.is_empty() {
            hints.push((opts, &t["options"]));
        }
        hints.push((back, &t[back_label]));
        if let Some(i) = shelf::hints(ui, &hints) {
            if i == 0 {
                self.tab = cycle(tab, 1, TABS.len());
                self.index = 0;
                self.scroll = 0.;
                self.reset();
                return None;
            } else if i == 1 {
                self.edit(Edit::Query, &t["search"], self.query.clone());
                return None;
            } else if i == hints.len() - 1 {
                if self.details {
                    self.close_details();
                } else if !query.is_empty() {
                    self.query.clear();
                    self.index = 0;
                    self.reset();
                } else if tab == 0 {
                    self.ask(Pending::Exit, "Zeus 2".into(), &t["close"]);
                } else {
                    self.tab = 0;
                    self.index = 0;
                    self.reset();
                }
                return None;
            } else if i == 2 {
                k.0 |= MORE;
            }
        }
        if k.on(MORE) && !list.is_empty() {
            self.details = !self.details;
            self.nav = Nav::default();
            self.approval = false;
            k = Keys::default();
        }
        let (gx, gy, gw) = (36., top + 32., (ui.w * 0.52 - 36.).floor());
        if !self.query.is_empty() {
            let q = ui.fit(&self.query, 16., ui.w * 0.32);
            let w = ui.width(&q, 16.) + 57.;
            ui.round(ui.w - 36. - w, top, w, 32., 16., ui.panel(), 255);
            ui.icon(Icon::Search, ui.w - 24. - w, top + 7., 18., CYAN);
            ui.text(&q, ui.w - w, top + 5., 16., WHITE);
            if ui.hit(ui.w - 36. - w, top, w, 32.) {
                self.edit(Edit::Query, &t["search"], self.query.clone());
                return None;
            }
        }
        let tapped = !self.details && !list.is_empty() && self.rail(ui, s, &list, k, top);
        let Some(&(idx, g)) = list.get(self.index) else {
            self.disarm();
            let (status, button) = if !self.query.is_empty() {
                ("noMatches", "clear")
            } else if tab == 1 {
                ("noFavourites", "allGames")
            } else if tab == 2 {
                ("noRecent", "allGames")
            } else if lib.scanning {
                ("scanning", "retry")
            } else if !lib.problems.is_empty() {
                ("unreadable", "retry")
            } else {
                ("empty", "retry")
            };
            let mut y = ui.wrap(&t[status], gx, gy + 2., gw, 21., WHITE) + 10.;
            if status == "unreadable" {
                let details = format!("({})  {}", lib.problems.len(), lib.problems[0]);
                let details = ui.fit(&details, 15., gw * 2.);
                y = ui.wrap(&details, gx, y, gw, 15., AMBER) + 10.;
            }
            if status != "scanning" {
                ui.plate(gx, y, gw, 38., true);
                let caption = ui.fit(&format!("{play}    {}", t[button]), 16., gw - 22.);
                ui.text(&caption, gx + 11., y + 7., 16., INK);
                if k.on(ACCEPT) || ui.hit(gx, y, gw, 38.) {
                    match button {
                        "clear" => self.query.clear(),
                        "allGames" => self.tab = 0,
                        _ => action = Some(Action::Rescan),
                    }
                    self.reset();
                }
            }
            if button == "retry" {
                let px = gx + gw + 26.;
                let pw = ui.w - 28. - px;
                let mut y = ui.wrap(&t["folder"], px, top + 6., pw, 16., WHITE) + 10.;
                for path in lib.roots.iter().chain(lib.drives) {
                    if y + 22. > ui.h - 44. { break; }
                    let folder = ui.fit(&path.display().to_string(), 14., pw);
                    ui.text(&folder, px, y, 14., ui.dim());
                    y += 22.;
                }
            }
            return action;
        };
        self.target = Some(idx);
        let can = p.can_play(&g.meta);
        if !self.details {
            let watch = if lib.gamepad_hints { "↑" } else { &t["spaceKey"] };
            k.0 |= self.feature(ui, s, t, &list, top, [play, watch]).0;
            if (k.on(WATCH) || k.dy() < 0) && can && ui.can_watch {
                self.engaged = true;
                return Some(Action::Watch);
            }
            if k.dy() > 0 {
                self.details = true;
                self.nav = Nav::default();
                return None;
            }
        }
        if !self.details && (k.on(ACCEPT) || tapped) && can {
            if p.changed(&g.meta.id, &g.digest) {
                self.approval = true;
                self.details = true;
                self.nav = Nav::default();
                // A click on a cartridge must never also answer the trust prompt.
                return None;
            } else {
                action = Some(Action::Launch(idx, false))
            }
        }
        if !self.details {
            return action;
        }
        let pw = 610f32.min(ui.w - 88.);
        let px = ui.w - 56. - pw;
        if px > 300. {
            let w = (px - 114.).min((ui.h - top - 128.) * 1.42).min(390.);
            shelf::tile(ui, g, p, ((px - w) * 0.5, (ui.h - w / 1.42) * 0.5, w, w / 1.42), true);
        }
        ui.panel_box(px - 20., top + 8., pw + 40., ui.h - top - 68.);
        self.nav.begin(ui, k, px, top + 22., pw, ui.h - 74.);
        let mut star = None;
        // A block, so the column is closed whichever way it ends.
        'info: {
            let (title, desc) = g.meta.localized(&s.locale);
            self.nav.label(ui, title, 30., WHITE);
            self.nav.label(ui, &format!("{}+    {}", g.meta.age, g.meta.content.join("  ")), 15., CYAN);
            if !desc.is_empty() {
                self.nav.label(ui, desc, 16., ui.dim());
            }
            if !can {
                self.nav.label(ui, &t[if p.expired() { "timeUp" } else { "locked" }], 16., AMBER);
                break 'info;
            }
            if self.approval && p.changed(&g.meta.id, &g.digest) {
                self.nav.label(ui, &t["saveTrust"], 16., AMBER);
                if self.nav.press(ui, &t["fresh"]) {
                    action = Some(Action::Launch(idx, false))
                }
                if self.nav.press(ui, &t["shareSaves"]) {
                    action = Some(Action::Launch(idx, true))
                }
                if self.nav.press(ui, &t["cancel"]) {
                    self.reset();
                }
                break 'info;
            }
            if self.nav.press(ui, &t["play"]) {
                if p.changed(&g.meta.id, &g.digest) {
                    self.approval = true;
                    self.details = true;
                    self.nav = Nav::default();
                    break 'info;
                }
                action = Some(Action::Launch(idx, false))
            }
            let (mut fav, was) = (p.favorites.contains(&g.meta.id), p.favorites.contains(&g.meta.id));
            self.nav.toggle(ui, &t["favourite"], &mut fav);
            if fav != was {
                star = Some(g.meta.id.clone());
            }
            self.saves(ui, t, s, &lib, &g.digest, title);
            let path = ui.fit(&g.path.display().to_string(), 12., pw);
            self.nav.label(ui, &path, 12., ui.dim());
        }
        self.nav.end(ui);
        if let Some(id) = star {
            let favorites = &mut s.active().favorites;
            if !favorites.remove(&id) {
                favorites.insert(id);
            }
            // Only on the shelf of favourites has the game gone from under the player.
            if self.tab == 1 {
                self.reset();
            }
        }
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{LOCALES, draw};

    #[test]
    fn a_missing_drive_or_changed_backup_requires_a_new_confirmation() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let drive = dir.path().to_owned();
        let file = drive.join("backup.zst");
        let mut copy = DriveCopy { drive, file, stamp: None };
        let mounted = [copy.drive.clone()];
        assert!(copy.unchanged(&mounted));
        assert!(!copy.unchanged(&[]));
        std::fs::write(&copy.file, b"new backup")?;
        assert!(!copy.unchanged(&mounted));
        copy.stamp = DriveCopy::stamp(&copy.file)?;
        assert!(copy.unchanged(&mounted));
        std::fs::write(&copy.file, b"different backup")?;
        assert!(!copy.unchanged(&mounted));
        Ok(())
    }
    #[test]
    fn shelf_and_keyboards_fit_at_every_scale() {
        let strings: Strings = serde_json::from_str(include_str!("../../assets/locales.json")).unwrap();
        let latin = draw::load_font("en");
        for (locale, _) in LOCALES {
            let t = &strings[locale];
            let local = draw::load_font(locale);
            for scale in [75, 100, 125, 150, 175] {
                for (w, h) in [(960., 540.), (1280., 720.), (1024., 768.), (1920., 1080.), (3440., 1440.), (5120., 1440.)] {
                    let u = scale as f32 / 100. * f32::min(w / 1280., h / 720.);
                    let (w, h) = (w / u, h / u);
                    let width = |s: &str, size: f32| s.chars().map(|c| {
                        let face = latin.as_ref().filter(|f| f.has_glyph(c)).or(local.as_ref()).unwrap_or_else(|| draw::fallback());
                        face.metrics(c, (size * u).round()).advance_width / u
                    }).sum::<f32>();
                    let labels = |size| TABS.iter().map(|k| width(&t[*k], size)).sum::<f32>();
                    let brand = 116. + width("ZEUS 2", 27.);
                    let close = w - 82.;
                    let (x, dy, size) = tab_layout(w, brand, close, labels(18.));
                    let right = x + labels(size) + 3. * 28. + 12.;
                    assert!(brand < close && right <= if dy == 0. { close } else { w }, "{locale} {scale}%");
                    for (cols, rows, top, bottom) in [(10, 5, (h - 320.).clamp(116., 178.), 12.), (3, 4, 116., 12.), (10, 5, 16., 16.)] {
                        let (kw, kh, gap) = key_size(w - 32., h - top - bottom, cols, rows);
                        assert!(kw > width("OK", 22.) && kh > 30.);
                        assert!(cols as f32 * (kw + gap) - gap <= w - 31.99);
                        assert!(top + rows as f32 * (kh + gap) - gap <= h - bottom + 0.01);
                    }
                }
            }
        }
    }
}
