//! The shelf of cartridges, the settings, and a keyboard for a controller.
use super::{draw::*, *};
use crate::library::{Item, Profile, RESOLUTIONS};

#[derive(Clone, Copy, PartialEq)]
enum Edit {
    Query,
    Name,
    Pin,
}
/// A key's width and height, and the gap between two.
const KEY: (f32, f32, f32) = (64., 54., 8.);
/// Rows of keys that a controller moves over and a pointer presses: the one
/// chosen now, if any.
fn grid(ui: &mut Ui, k: Keys, index: &mut usize, keys: &[String], cols: usize, x: f32, y: f32) -> Option<usize> {
    let (kw, kh, gap) = KEY;
    *index = cycle(*index, k.dy() * cols as i32 + k.dx(), keys.len());
    let mut chosen = k.on(ACCEPT).then_some(*index);
    for (i, label) in keys.iter().enumerate() {
        let (kx, ky) = (x + (i % cols) as f32 * (kw + gap), y + (i / cols) as f32 * (kh + gap));
        let active = i == *index;
        ui.plate(kx, ky, kw, kh, active);
        ui.centered(if label == " " { "[  ]" } else { label }, kx, ky + 12., kw, 22., if active { INK } else { WHITE });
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
        let (kw, kh, gap) = KEY;
        let w = Self::COLS as f32 * (kw + gap) - gap;
        let h = (keys.len() / Self::COLS) as f32 * (kh + gap) - gap;
        let place = ((ui.w - w) / 2. - 16., ui.h - h - 32., w + 32., h + 32.);
        ui.shade(place.0, place.1, place.2, place.3, INK, 225);
        let chosen = grid(ui, k, &mut self.index, &keys, Self::COLS, place.0 + 16., place.1 + 16.);
        // The left face button erases, as it does on a console.
        let typed = match chosen.map(|i| keys[i].as_str()) {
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
    text: String,
    index: usize,
}
impl Keyboard {
    fn draw(&mut self, ui: &mut Ui, k: Keys, t: &T) -> bool {
        let pin = self.field == Edit::Pin;
        let (cols, max) = if pin { (3, 12usize) } else { (10, 32) };
        let mut keys: Vec<String> = (if pin { "1234567890" } else { "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_. " }).chars().map(String::from).collect();
        keys.extend(["‹×".into(), "OK".into()]);
        // A real keyboard types straight into the field.
        let room = max.saturating_sub(self.text.chars().count());
        self.text.extend(ui.typed.chars().filter(|c| if pin { c.is_ascii_digit() } else { !c.is_control() }).take(room));
        if k.on(ERASE) {
            self.text.pop();
        }
        let w = cols as f32 * (KEY.0 + KEY.2) - KEY.2;
        let (x, field) = ((ui.w - w) / 2., (ui.w - 520.) / 2.);
        ui.text(&t[["search", "name", "pin"][self.field as usize]], field, 56., 26., WHITE);
        ui.plate(field, 104., 520., 52., false);
        ui.frame(field, 104., 520., 52., 2., CYAN);
        let shown = if pin { "•".repeat(self.text.len()) } else { self.text.clone() };
        let end = field + 16. + ui.text(&shown, field + 16., 115., 22., WHITE);
        ui.fill(end + 2., 116., 2., 28., CYAN);
        let chosen = grid(ui, k, &mut self.index, &keys, cols, x, 178.);
        if k.on(ENTER) {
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
    query: String,
    unlocked: bool,
    approval: bool,
    details: bool,
    pub message: String,
    nav: Nav,
    keyboard: Option<Keyboard>,
    drive: usize,
    transfer: Option<(PathBuf, PathBuf)>,
    usage: Option<(PathBuf, String)>,
    remove: bool,
}
pub enum Action {
    /// Which, and whether it shares the saves of the version before it.
    Launch(usize, bool),
    Exit,
}
pub struct Library<'a> {
    pub root: &'a Path,
    pub drives: &'a [PathBuf],
    pub items: &'a [Item],
    /// `Gamepad` records, for the controller test.
    pub pads: &'a [u8],
    pub scanning: bool,
}
impl Menu {
    /// Forget all but the place on the shelf.
    pub fn reset(&mut self) {
        *self = Self { tab: self.tab, index: self.index, scroll: self.scroll, query: std::mem::take(&mut self.query), drive: self.drive, ..Default::default() }
    }
    fn edit(&mut self, field: Edit, text: String) {
        self.keyboard = Some(Keyboard { field, text, index: 0 });
    }
    fn settings(&mut self, ui: &mut Ui, s: &mut Settings, t: &T, root: &Path) {
        let mut lang = ui.locales.iter().position(|(id, _)| *id == s.locale).unwrap_or(0);
        let labels: Vec<_> = ui.locales.iter().map(|&(_, label)| label).collect();
        self.nav.choice(ui, &t["language"], &labels, &mut lang);
        if ui.locales[lang].0 != s.locale {
            s.locale = ui.locales[lang].0.into()
        }
        let c = &mut s.console;
        self.nav.av(ui, t, c);
        self.nav.choice(ui, &t["resolution"], &RESOLUTIONS.map(|(w, h)| format!("{w} × {h}")), &mut c.resolution);
        c.scale = self.nav.number(ui, &t["uiScale"], c.scale.into(), 175, 25).max(75) as u16;
        self.nav.toggle(ui, &t["contrast"], &mut c.contrast);
        c.deadzone = self.nav.number(ui, &t["deadzone"], c.deadzone.into(), 50, 1) as u8;
        self.nav.y += 10.;
        self.nav.label(ui, &t["family"], 22., WHITE);
        if s.locked() && !self.unlocked {
            if self.nav.press(ui, &t["enterPin"]) {
                self.edit(Edit::Pin, String::new())
            }
            return;
        }
        self.nav.choice(ui, &t["player"], &s.players.iter().map(|p| &p.name).collect::<Vec<_>>(), &mut s.current);
        if s.players.len() < 16 && self.nav.press(ui, &t["addPlayer"]) {
            s.current = s.players.len();
            s.players.push(Profile::new(format!("{} {}", t["player"], s.current + 1)));
        }
        let p = s.active();
        if self.nav.press(ui, &format!("{}    {}", t["name"], p.name)) {
            self.edit(Edit::Name, p.name.clone())
        }
        p.age = self.nav.number(ui, &t["ageLimit"], p.age.into(), 18, 1) as u8;
        p.minutes = self.nav.number(ui, &t["timeLimit"], p.minutes, 720, 5);
        let used = if p.minutes == 0 { t["noLimit"].clone() } else { format!("{} / {} {}", p.seconds / 60, p.minutes, t["minutes"]) };
        self.nav.label(ui, &used, 15., ui.dim());
        if self.nav.press(ui, &t["newPin"]) {
            self.edit(Edit::Pin, String::new())
        }
        if s.locked() && self.nav.press(ui, &t["removePin"]) {
            s.set_pin("").unwrap();
            self.unlocked = false;
        }
        let label = if self.remove { format!("{} · {}", t["removePlayer"], t["confirm"]) } else { t["removePlayer"].clone() };
        if s.players.len() > 1 && self.nav.press(ui, &label) {
            self.remove = !self.remove;
            if !self.remove {
                // Saves are kept by a player's place in the list: close the gap.
                let saves = |n: usize| root.join("saves").join(n.to_string());
                s.players.remove(s.current);
                // The player's saves are set aside, not destroyed.
                let aside = (1..).map(|n| root.join("saves").join(format!("removed {n}"))).find(|p| !p.exists()).unwrap();
                let _ = std::fs::rename(saves(s.current), aside);
                for n in s.current..s.players.len() {
                    let _ = std::fs::rename(saves(n + 1), saves(n));
                }
                s.current = s.current.min(s.players.len() - 1);
            }
        }
    }
    // What the controllers say, beside the settings.
    fn controllers(&mut self, ui: &mut Ui, t: &T, pads: &[u8], x: f32, mut y: f32) -> f32 {
        ui.text(&t["controllers"], x, y, 22., WHITE);
        let w = ui.w - 28. - x;
        let mut none = true;
        for r in pads.chunks_exact(crate::input::GAMEPAD_BYTES).filter(|r| r[68] != 0) {
            none = false;
            let name = String::from_utf8_lossy(&r[..64]);
            y = ui.wrap(name.trim_end_matches('\0'), x, y + 40., w, 16., WHITE);
            let axes: String = (0..4).map(|n| format!("{:+.2}   ", f64::from_le_bytes(r[80 + n * 8..88 + n * 8].try_into().unwrap()))).collect();
            let held: String = (0..17).filter(|b| r[112 + b * 16 + 1] != 0).map(|b| format!("{b}  ")).collect();
            ui.text(&axes, x, y, 15., ui.dim());
            ui.text(&held, x, y + 22., 15., CYAN);
            y += 14.
        }
        if none {
            ui.text("—", x, y + 40., 16., ui.dim());
        }
        y + 70.
    }
    fn saves(&mut self, ui: &mut Ui, t: &T, s: &Settings, lib: &Library<'_>, digest: &str) {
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
                self.transfer = None;
                self.message.clear();
            }
            let copy = s.store(&lib.drives[self.drive].join("Zeus 2"), digest);
            actions.push(("backUp", local.clone(), copy.clone()));
            actions.push(("restoreSaves", copy, local.clone()));
        }
        actions.push(("delete", local, PathBuf::new()));
        for (label, a, b) in actions {
            if !a.is_file() {
                continue;
            }
            let pair = (a, b);
            let confirmed = self.transfer.as_ref() == Some(&pair);
            let title = if confirmed { format!("{} · {}", t[label], t["confirm"]) } else { t[label].clone() };
            if self.nav.press(ui, &title) {
                if !confirmed {
                    self.transfer = Some(pair);
                    self.message = t["confirm"].clone();
                } else {
                    let (a, b) = pair;
                    let result = if b.as_os_str().is_empty() { std::fs::remove_file(a).map_err(Into::into) } else { library::copy_save(&a, &b) };
                    self.message = result.map(|_| t["done"].clone()).unwrap_or_else(|e| e.to_string());
                    self.usage = None;
                    self.transfer = None;
                }
            }
        }
    }

    pub fn draw(&mut self, ui: &mut Ui, s: &mut Settings, strings: &Strings, lib: Library<'_>, mut k: Keys) -> Option<Action> {
        let t = &strings[&s.locale];
        let mut action = None;
        if let Some(kb) = &mut self.keyboard {
            if k.on(BACK) {
                self.keyboard = None;
                return None;
            }
            if kb.draw(ui, k, t) {
                let kb = self.keyboard.take().unwrap();
                match kb.field {
                    Edit::Name if !kb.text.trim().is_empty() => s.active().name = kb.text,
                    Edit::Name => {}
                    Edit::Query => {
                        self.query = kb.text;
                        self.index = 0;
                        self.reset()
                    }
                    Edit::Pin => {
                        if s.locked() && !self.unlocked {
                            self.unlocked = s.verify(&kb.text);
                            self.message = if self.unlocked { String::new() } else { t["locked"].clone() };
                        } else if !kb.text.is_empty() {
                            match s.set_pin(&kb.text) {
                                Ok(()) => {
                                    self.unlocked = false;
                                    self.message = t["pinSet"].clone()
                                }
                                Err(e) => self.message = e.to_string(),
                            }
                        }
                    }
                }
            }
            return action;
        }
        let mut tab = self.tab;
        if k.on(BACK) {
            if self.details || self.approval {
                self.reset();
                return None;
            }
            if self.tab == 0 {
                return Some(Action::Exit);
            }
            tab = 0;
            k = Keys::default()
        }
        if k.tab() != 0 {
            tab = cycle(tab, k.tab(), 4);
            k = Keys::default()
        }
        // The top line: the tabs, who is playing, and the way out.
        let mut x = 28. + ui.text("ZEUS 2", 28., 16., 30., CYAN) + 30.;
        for (i, key) in ["allGames", "favourite", "lastPlayed", "settings"].iter().enumerate() {
            let w = ui.width(&t[*key], 18.);
            if ui.hit(x - 12., 12., w + 24., 50.) {
                tab = i
            }
            ui.text(&t[*key], x, 26., 18., if i == tab { CYAN } else { WHITE });
            if i == tab {
                ui.fill(x, 56., w, 3., CYAN)
            }
            x += w + 28.;
        }
        let w = ui.width(&t["close"], 16.) + 28.;
        let close = ui.w - 28. - w;
        ui.plate(close, 20., w, 36., false);
        ui.text(&t["close"], close + 14., 27., 16., WHITE);
        if ui.hit(close, 20., w, 36.) {
            action = Some(Action::Exit)
        }
        let w = ui.width(&s.player().name, 16.);
        if close - 16. - w > x {
            ui.text(&s.player().name, close - 16. - w, 27., 16., ui.dim());
        }
        ui.fill(28., 68., ui.w - 56., 1., ui.panel());
        if tab != self.tab {
            self.tab = tab;
            self.index = 0;
            self.reset();
        }
        let mut top = 76.;
        if !self.message.is_empty() {
            top = ui.wrap(&self.message, 28., top, ui.w - 56., 15., AMBER) + 4.;
        }
        if tab == 3 {
            // The controller test goes beside the rows, or under them in a narrow window.
            let wide = ui.w >= 1000.;
            if wide {
                self.controllers(ui, t, lib.pads, 720., top + 6.);
            }
            self.nav.begin(ui, k, 28., top + 6., 660f32.min(ui.w - 64.), ui.h - 16.);
            self.settings(ui, s, t, lib.root);
            if !wide {
                self.nav.y = self.controllers(ui, t, lib.pads, 28., self.nav.y + 10.);
            }
            self.nav.y += 10.;
            if self.nav.press(ui, &t["close"]) {
                action = Some(Action::Exit)
            }
            self.nav.end(ui);
            return action;
        }
        if k.on(SEARCH) {
            self.edit(Edit::Query, self.query.clone());
            return None;
        }
        let hint = format!("LB  RB   {}     ·     Y   {}     ·     X   {}     ·     A   {}", t["tabs"], t["options"], t["search"], t["play"]);
        ui.text(&hint, 28., ui.h - 32., 14., ui.dim());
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
        if k.on(MORE) && !list.is_empty() {
            let go = !self.details;
            self.reset();
            self.details = go;
            k = Keys::default();
        }
        // The shelf: a grid of covers, and beside it the chosen one.
        let (gx, gy, gw, gap) = (28., top + 52., (ui.w * 0.6 - 28.).floor(), 14.);
        let cols = ((gw / 240.) as usize).max(2);
        let tw = (gw - gap * (cols - 1) as f32) / cols as f32;
        let (th, pitch, view) = (tw * 9. / 16., tw * 9. / 16. + 30. + gap, ui.h - 44. - gy);
        if !self.details && (k.dx() != 0 || k.dy() != 0) && !list.is_empty() {
            let (n, to) = (list.len(), self.index as i32 + k.dy() * cols as i32);
            self.index = if k.dx() != 0 {
                cycle(self.index, k.dx(), n)
            } else if to < 0 || to as usize >= n && self.index / cols == (n - 1) / cols {
                self.index
            } else {
                (to as usize).min(n - 1)
            };
            let y = (self.index / cols) as f32 * pitch;
            self.scroll = self.scroll.max(y + pitch - view).min(y);
        }
        if ui.wheel.0 < gx + gw {
            self.scroll -= ui.wheel.2 * 60.
        }
        self.scroll = self.scroll.min(list.len().div_ceil(cols) as f32 * pitch - view).max(0.);
        ui.plate(gx, top + 6., gw, 34., false);
        let (label, ink) = if self.query.is_empty() { (&t["search"], ui.dim()) } else { (&self.query, WHITE) };
        ui.text(label, gx + 12., top + 12., 16., ink);
        if ui.hit(gx, top + 6., gw, 34.) {
            self.edit(Edit::Query, self.query.clone());
            return None;
        }
        let mut tapped = false;
        ui.clip(Some((gx - 4., gy - 4., gw + 8., view + 4.)));
        for (i, (_, g)) in list.iter().enumerate() {
            let (x, y) = (gx + (i % cols) as f32 * (tw + gap), gy + (i / cols) as f32 * pitch - self.scroll);
            if y + pitch < gy || y > gy + view {
                continue;
            }
            let title = g.meta.localized(&s.locale).0;
            ui.plate(x, y, tw, th, false);
            match &g.cover {
                Some(cover) if p.can_play(&g.meta) => ui.image(&g.digest, cover, x, y, tw, th),
                _ => drop(ui.wrap(title, x + 12., y + 10., tw - 24., 19., ui.dim())),
            }
            if p.favorites.contains(&g.meta.id) {
                ui.fill(x + tw - 24., y + 10., 14., 14., CYAN)
            }
            if i == self.index {
                ui.frame(x - 4., y - 4., tw + 8., th + 8., 3., if self.details { ui.dim() } else { CYAN })
            }
            let name = ui.fit(title, 15., tw);
            ui.text(&name, x, y + th + 7., 15., if i == self.index { WHITE } else { ui.dim() });
            if ui.hit(x, y, tw, pitch - gap) {
                // A second tap on the chosen cover plays it.
                tapped = i == self.index && !self.details;
                if !tapped {
                    self.index = i;
                    self.reset();
                }
            }
        }
        ui.clip(None);
        let Some(&(idx, g)) = list.get(self.index) else {
            ui.text(&t["empty"], gx, gy + 6., 24., WHITE);
            ui.wrap(&t["folder"], gx, gy + 46., gw, 16., ui.dim());
            return action;
        };
        let can = p.can_play(&g.meta);
        if !self.details && (k.on(ACCEPT) || tapped) && can {
            if p.changed(&g.meta.id, &g.digest) {
                self.approval = true;
                self.details = true;
                self.nav = Nav::default();
                k = Keys::default();
            } else {
                action = Some(Action::Launch(idx, false))
            }
        }
        let px = gx + gw + 26.;
        let pw = ui.w - 28. - px;
        self.nav.begin(ui, if self.details { k } else { Keys::default() }, px, top + 6., pw, ui.h - 44.);
        let mut star = None;
        // A block, so the column is closed whichever way it ends.
        'info: {
            if let Some(cover) = &g.cover
                && can
            {
                ui.image(&g.digest, cover, px, self.nav.y, pw, 180.);
                self.nav.y += 190.;
            }
            let (title, desc) = g.meta.localized(&s.locale);
            self.nav.label(ui, title, 27., WHITE);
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
                if self.nav.press(ui, &t["play"]) {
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
            self.saves(ui, t, s, &lib, &g.digest);
            let path = ui.fit(&g.path.display().to_string(), 12., pw);
            self.nav.label(ui, &path, 12., ui.dim());
        }
        self.nav.end(ui);
        if let Some(id) = star {
            let favorites = &mut s.active().favorites;
            if !favorites.remove(&id) {
                favorites.insert(id);
            }
            self.reset();
        }
        action
    }
}
