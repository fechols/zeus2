//! The player's devices as the web has them, in the records `web.h` lays
//! out: Gamepad for controllers, Pointer Events for mouse, touch and pen,
//! UI Events for keys and the wheel.
use anyhow::{Context, Result};
use sdl3::{
    event::Event,
    gamepad::{Axis, Button, Gamepad, GamepadType},
    joystick::JoystickId,
    keyboard::Mod,
};
use zeus_runtime::ipc::{EVENT_BYTES, Effect, SENSOR_BYTES, SENSORS};

use zeus_runtime::ipc::DeviceResult;
#[derive(Default)]
pub struct Commands {
    pending: Vec<(u32, u32, f64)>,
    results: Vec<(u32, DeviceResult)>,
}
impl Commands {
    pub fn lock(&mut self, id: u32, ok: bool) {
        if id != 0 {
            self.results.push((id, if ok { DeviceResult::Complete } else { DeviceResult::Refused }));
        }
    }
    pub fn rumble(&mut self, e: &Effect, accepted: bool, now: f64) {
        if !accepted {
            self.results.push((e.id, DeviceResult::Refused));
            return;
        }
        if let Some(i) = self.pending.iter().position(|p| p.0 == e.index) {
            let (_, id, deadline) = self.pending.swap_remove(i);
            self.results.push((
                id,
                if now >= deadline {
                    DeviceResult::Complete
                } else {
                    DeviceResult::Preempted
                },
            ));
        }
        if e.reset {
            self.results.push((e.id, DeviceResult::Complete));
            return;
        }
        self.pending.push((e.index, e.id, now + e.duration.min(5000) as f64));
    }
    pub fn collect(&mut self,now:f64,paused:bool)->Vec<(u32,DeviceResult)> {
        self.pending.retain(|&(_,id,deadline)| {
            if now<deadline && !paused {return true}
            self.results.push((id,if now>=deadline{DeviceResult::Complete}else{DeviceResult::Preempted}));
            false
        });
        std::mem::take(&mut self.results)
    }
}

/// `sizeof(Gamepad)` in `web.h`.
pub const GAMEPAD_BYTES: usize = 384;
// `EventType` in `web.h`.
const KEYDOWN: u32 = 1;
const KEYUP: u32 = 2;
const POINTERDOWN: u32 = 3;
const POINTERMOVE: u32 = 4;
const POINTERUP: u32 = 5;
const POINTERCANCEL: u32 = 6;
const WHEEL: u32 = 7;
const GAMEPADCONNECTED: u32 = 8;
const GAMEPADDISCONNECTED: u32 = 9;
const COMPOSITIONUPDATE: u32 = 11;
const COMPOSITIONEND: u32 = 12;
const GEOMETRYCHANGE: u32 = 13;
const MOUSE: u8 = 0;
const TOUCH: u8 = 1;
const PEN: u8 = 2;

// Indices follow the W3C "standard" physical layout, independent of labels;
// 6 and 7 are the triggers.
const BUTTONS: [Option<Button>; 17] = [
    Some(Button::South),
    Some(Button::East),
    Some(Button::West),
    Some(Button::North),
    Some(Button::LeftShoulder),
    Some(Button::RightShoulder),
    None,
    None,
    Some(Button::Back),
    Some(Button::Start),
    Some(Button::LeftStick),
    Some(Button::RightStick),
    Some(Button::DPadUp),
    Some(Button::DPadDown),
    Some(Button::DPadLeft),
    Some(Button::DPadRight),
    Some(Button::Guide),
];
fn axis(n: i16) -> f32 {
    n as f32 / if n < 0 { 32768.0 } else { 32767.0 }
}
/// A stick with its dead zone taken from how far it is pushed, whichever
/// way: a diagonal is as free as an axis, and the rest of the travel is
/// the whole range.
fn stick(x: f32, y: f32, deadzone: u8) -> (f32, f32) {
    let (edge, far) = (f32::from(deadzone) / 100., x.hypot(y));
    if far <= edge {
        return (0., 0.);
    }
    let scale = ((far - edge) / (1. - edge)).min(far) / far;
    (x * scale, y * scale)
}
/// What a controller of this make calls the shelf's controls: the tabs,
/// details, search, play and back. The buttons are where they are on any.
pub fn labels(model: GamepadType) -> [&'static str; 5] {
    use GamepadType::*;
    match model {
        PS3 | PS4 | PS5 => ["L1/R1", "Triangle", "Square", "Cross", "Circle"],
        NintendoSwitchPro | NintendoSwitchJoyconLeft | NintendoSwitchJoyconRight | NintendoSwitchJoyconPair => ["L/R", "X", "Y", "B", "A"],
        _ => ["LB/RB", "Y", "X", "A", "B"],
    }
}
pub fn hints() {
    for driver in ["", "_PS4", "_PS5", "_XBOX", "_XBOX_ONE", "_XBOX_360", "_SWITCH", "_JOY_CONS"] {
        sdl3::hint::set(&format!("SDL_JOYSTICK_HIDAPI{driver}"), "1");
    }
    sdl3::hint::set("SDL_JOYSTICK_ENHANCED_REPORTS", "1");
    // A finger or a pen is a pointer of its own, not a second mouse.
    sdl3::hint::set("SDL_TOUCH_MOUSE_EVENTS", "0");
    sdl3::hint::set("SDL_PEN_MOUSE_EVENTS", "0");
}
struct Pad {
    id: JoystickId,
    device: Gamepad,
}
/// Where the game's picture is in the window: pointer positions are the
/// picture's pixels.
#[derive(Clone, Copy, Default)]
pub struct View {
    pub x: f32,
    pub y: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub window_width: f32,
    pub window_height: f32,
}
impl View {
    pub fn picture_position(self, (x, y): (f32, f32)) -> (f32, f32) {
        ((x - self.x) / self.scale_x, (y - self.y) / self.scale_y)
    }
}
/// Track only events actually handed to this game. A release while the
/// console menu owns the devices will never reach the game on its own.
#[derive(Default)]
pub struct Pressed {
    held: std::collections::BTreeMap<(u32, u8), [u8; EVENT_BYTES]>,
    releases: Vec<u8>,
}
impl Pressed {
    pub fn cancel(&mut self) {
        for mut record in std::mem::take(&mut self.held).into_values() {
            record[4..8].fill(0); // modifiers
            if record[0] == KEYDOWN as u8 {
                record[0] = KEYUP as u8;
                record[12] = 0; // repeat
            } else {
                record[0] = POINTERCANCEL as u8;
                record[14] = u8::MAX; // button = -1
                record[15..20].fill(0); // buttons and pressure
                record[28..36].fill(0); // movement
            }
            self.releases.extend(record);
        }
    }
    pub fn deliver(&mut self, events: Vec<u8>) -> Vec<u8> {
        for r in events.chunks_exact(EVENT_BYTES) {
            let id = u32::from_le_bytes(r[8..12].try_into().unwrap());
            let pointer = (id, r[12]);
            let key = (id, u8::MAX);
            match u32::from_le_bytes(r[..4].try_into().unwrap()) {
                KEYDOWN => { self.held.insert(key, r.try_into().unwrap()); }
                KEYUP => { self.held.remove(&key); }
                POINTERDOWN => { self.held.insert(pointer, r.try_into().unwrap()); }
                POINTERCANCEL => { self.held.remove(&pointer); }
                POINTERUP if r[15] == 0 => { self.held.remove(&pointer); }
                POINTERMOVE | POINTERUP => {
                    if let Some(old) = self.held.get_mut(&pointer) {
                        old.copy_from_slice(r);
                    }
                }
                _ => {}
            }
        }
        if self.releases.is_empty() {
            return events;
        }
        let mut all = std::mem::take(&mut self.releases);
        all.extend(events);
        all
    }
}
pub struct Input {
    pub deadzone: u8,
    subsystem: sdl3::GamepadSubsystem,
    pads: [Option<Pad>; 4],
    events: Vec<u8>,
    buttons: u8,
    mods: u32,
    fingers: Vec<u64>,
    last: [(f32, f32); 2],
    /// A controller has gone since this was last false.
    pub lost: bool,
}
impl Input {
    pub fn has_gamepad(&self) -> bool {
        self.pads.iter().any(Option::is_some)
    }
    /// The labels of the first controller with a button down in `held`
    /// (`Gamepad` records), or without it of the first connected.
    pub fn prompts(&self, held: Option<&[u8]>) -> Option<[&'static str; 5]> {
        let down = |i: usize| held.is_none_or(|pads| (0..17).any(|b| pads[i * GAMEPAD_BYTES + 112 + b * 16] != 0));
        let pad = (0..4).find(|&i| self.pads[i].is_some() && down(i)).and_then(|i| self.pads[i].as_ref())?;
        Some(labels(self.subsystem.type_for_id(pad.id)))
    }
    pub fn new(sdl: &sdl3::Sdl) -> Result<Self> {
        let mut input = Self {
            deadzone: 10,
            subsystem: sdl.gamepad()?,
            pads: Default::default(),
            events: vec![],
            buttons: 0,
            mods: 0,
            fingers: vec![],
            last: Default::default(),
            lost: false,
        };
        input.refresh();
        Ok(input)
    }
    fn push(&mut self, ty: u32, body: impl FnOnce(&mut [u8])) {
        if self.events.len() < 512 * EVENT_BYTES {
            let mut r = [0u8; EVENT_BYTES];
            r[..4].copy_from_slice(&ty.to_le_bytes());
            r[4..8].copy_from_slice(&self.mods.to_le_bytes());
            body(&mut r[8..]);
            self.events.extend(r)
        }
    }
    fn refresh(&mut self) {
        for i in 0..4 {
            if self.pads[i].as_ref().is_some_and(|p| !p.device.connected()) {
                self.pads[i] = None;
                self.lost = true;
                self.push(GAMEPADDISCONNECTED, |b| b[..4].copy_from_slice(&(i as i32).to_le_bytes()));
            }
        }
        for id in self.subsystem.gamepads().unwrap_or_default() {
            if self.pads.iter().flatten().any(|p| p.id == id) {
                continue;
            }
            let Some(index) = self.pads.iter().position(Option::is_none) else {
                break;
            };
            if let Ok(device) = self.subsystem.open(id) {
                let _ = device.set_player_index(index as u16);
                self.pads[index] = Some(Pad { id, device });
                self.push(GAMEPADCONNECTED, |b| b[..4].copy_from_slice(&(index as i32).to_le_bytes()));
            }
        }
    }
    pub fn effect(&mut self, e: &Effect) -> bool {
        let Some(Some(p)) = self.pads.get_mut(e.index as usize) else {
            return false;
        };
        let power = |p: f32| (p.clamp(0., 1.) * 65535.) as u16;
        let ms = e.duration.min(5000);
        let motors = p.device.set_rumble(power(e.strong), power(e.weak), ms);
        let triggers = p.device.set_rumble_triggers(power(e.left), power(e.right), ms);
        if e.reset {
            return motors.is_ok() || triggers.is_ok();
        }
        if e.left > 0. || e.right > 0. {
            triggers.is_ok()
        } else {
            motors.is_ok()
        }
    }
    pub fn silence(&mut self) {
        self.stop_vibration();
        self.reset_controls();
    }
    pub fn stop_vibration(&mut self) {
        for p in self.pads.iter_mut().flatten() {
            let _ = p.device.set_rumble(0, 0, 0);
            let _ = p.device.set_rumble_triggers(0, 0, 0);
        }
    }
    /// Inputs the menu used must not reappear in a game as held modifiers
    /// or a mouse drag, even if focus was lost before the release arrived.
    pub fn reset_controls(&mut self) {
        self.events.clear();
        self.buttons = 0;
        self.mods = 0;
        self.fingers.clear();
    }
    pub fn enter_game(&mut self) {
        self.reset_controls();
        for index in 0..self.pads.len() {
            if self.pads[index].is_some() {
                self.push(GAMEPADCONNECTED, |b| b[..4].copy_from_slice(&(index as i32).to_le_bytes()));
            }
        }
    }
    /// A `SensorReading` for each sensor in `wanted` (a bit for each
    /// `SensorType`), from the first controller that has it. A sensor
    /// runs only while a game wants it.
    pub fn sensors(&self, wanted: u8, now_ms: f64) -> Vec<u8> {
        use sdl3::sensor::SensorType::{Accelerometer, Gyroscope};
        let mut out = vec![0u8; SENSORS * SENSOR_BYTES];
        for (i, kind) in [Accelerometer, Gyroscope].into_iter().enumerate() {
            let on = wanted >> i & 1 != 0;
            // The first pad that has the sensor is the one read; any other's is off.
            let mut pad = None;
            for d in self.pads.iter().flatten().map(|p| &p.device) {
                // SAFETY: each pad is an open controller.
                if !unsafe { d.has_sensor(kind) } {
                    continue;
                }
                let run = on && pad.is_none();
                if d.sensor_enabled(kind) != run {
                    let _ = d.sensor_set_enabled(kind, run);
                }
                pad = pad.or(Some(d));
            }
            let mut data = [0f32; 3];
            if on && pad.is_some_and(|d| d.sensor_get_data(kind, &mut data).is_ok()) {
                let r = &mut out[i * SENSOR_BYTES..][..SENSOR_BYTES];
                for (n, v) in data.iter().map(|v| f64::from(*v)).chain([now_ms.max(f64::MIN_POSITIVE)]).enumerate() {
                    r[n * 8..n * 8 + 8].copy_from_slice(&v.to_le_bytes())
                }
            }
        }
        out
    }
    /// `navigator.getGamepads()`: four `Gamepad` records.
    pub fn gamepads(&self, now_ms: f64) -> Vec<u8> {
        let mut out = vec![0u8; 4 * GAMEPAD_BYTES];
        for (i, r) in out.chunks_exact_mut(GAMEPAD_BYTES).enumerate() {
            r[64..68].copy_from_slice(&(i as i32).to_le_bytes());
            let Some(pad) = &self.pads[i] else { continue };
            let d = &pad.device;
            let name = d.name().unwrap_or_else(|| "Gamepad".into());
            let n = name.floor_char_boundary(name.len().min(63));
            r[..n].copy_from_slice(&name.as_bytes()[..n]);
            r[68] = 1; // connected
            r[69] = 1; // mapping: standard
            r[72..80].copy_from_slice(&now_ms.to_le_bytes());
            for (a, [x, y]) in [[Axis::LeftX, Axis::LeftY], [Axis::RightX, Axis::RightY]].into_iter().enumerate() {
                let (x, y) = stick(axis(d.axis(x)), axis(d.axis(y)), self.deadzone);
                r[80 + a * 16..88 + a * 16].copy_from_slice(&f64::from(x).to_le_bytes());
                r[88 + a * 16..96 + a * 16].copy_from_slice(&f64::from(y).to_le_bytes());
            }
            for (b, which) in BUTTONS.into_iter().enumerate() {
                let value = match (which, b) {
                    (Some(button), _) => f32::from(u8::from(d.button(button))),
                    (None, 6) => axis(d.axis(Axis::TriggerLeft)).max(0.),
                    _ => axis(d.axis(Axis::TriggerRight)).max(0.),
                };
                let at = 112 + b * 16;
                r[at] = (value > 0.5) as u8; // pressed
                r[at + 1] = (value > 0.) as u8; // touched
                r[at + 8..at + 16].copy_from_slice(&f64::from(value).to_le_bytes());
            }
        }
        out
    }
    /// Text from the on-screen keyboard, as a keyboard's own arrives.
    pub fn typed(&mut self, text: &str) {
        self.push(COMPOSITIONEND, |b| b[..text.len().min(55)].copy_from_slice(&text.as_bytes()[..text.len().min(55)]))
    }
    /// A key of the on-screen keyboard that types nothing, down and up.
    pub fn tap(&mut self, code: u32, key: &str) {
        for ty in [KEYDOWN, KEYUP] {
            self.push(ty, |b| {
                b[..4].copy_from_slice(&code.to_le_bytes());
                b[5..5 + key.len()].copy_from_slice(key.as_bytes());
            })
        }
    }
    /// `geometrychange`: where the on-screen keyboard is in the picture.
    pub fn geometry(&mut self, rect: [f64; 4]) {
        self.push(GEOMETRYCHANGE, |b| {
            for (i, v) in rect.iter().enumerate() {
                b[i * 8..i * 8 + 8].copy_from_slice(&v.to_le_bytes())
            }
        })
    }
    /// The events since the last frame, as `Event` records.
    pub fn events(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.events)
    }
    #[allow(clippy::too_many_arguments)]
    fn pointer(&mut self, ty: u32, id: i32, kind: u8, button: i8, pressure: f32, at: (f32, f32), moved: Option<(f32, f32)>, v: View) {
        if v.scale_x <= 0. || v.scale_y <= 0. {
            return;
        }
        let (x, y) = v.picture_position(at);
        let slot = usize::from(kind != MOUSE);
        // A pointer that has just come down has not moved yet.
        let moved = moved.or((ty == POINTERDOWN).then_some((0., 0.)));
        let (dx, dy) = moved.map_or((x - self.last[slot].0, y - self.last[slot].1), |(dx, dy)| (dx / v.scale_x, dy / v.scale_y));
        self.last[slot] = (x, y);
        let buttons = if kind == MOUSE { self.buttons } else { u8::from(ty != POINTERUP) };
        let primary = kind != TOUCH || self.fingers.first().is_none_or(|&f| f as i32 == id);
        self.push(ty, |b| {
            b[..4].copy_from_slice(&id.to_le_bytes());
            b[4] = kind;
            b[5] = primary as u8;
            b[6] = button as u8;
            b[7] = buttons;
            b[8..12].copy_from_slice(&pressure.to_le_bytes());
            b[12..16].copy_from_slice(&1f32.to_le_bytes());
            b[16..20].copy_from_slice(&1f32.to_le_bytes());
            b[20..24].copy_from_slice(&dx.to_le_bytes());
            b[24..28].copy_from_slice(&dy.to_le_bytes());
            b[32..40].copy_from_slice(&f64::from(x).to_le_bytes());
            b[40..48].copy_from_slice(&f64::from(y).to_le_bytes());
        })
    }
    pub fn event(&mut self, e: &Event, v: View) {
        use Event::*;
        match e {
            GamepadAdded { .. } | GamepadRemoved { .. } | GamepadRemapped { .. } => self.refresh(),
            KeyDown { keycode, scancode, keymod, repeat, .. } | KeyUp { keycode, scancode, keymod, repeat, .. } => {
                let has = |m: Mod| keymod.intersects(m);
                let shift = has(Mod::LSHIFTMOD | Mod::RSHIFTMOD);
                self.mods = shift as u32
                    | (has(Mod::LCTRLMOD | Mod::RCTRLMOD) as u32) << 1
                    | (has(Mod::LALTMOD | Mod::RALTMOD) as u32) << 2
                    | (has(Mod::LGUIMOD | Mod::RGUIMOD) as u32) << 3;
                // SDL's scancodes are USB usages, and so are `KeyCode`'s numbers.
                let code = scancode.map_or(0, |s| s as i32 as u32);
                let name = keycode.map(|k| k.name()).unwrap_or_default();
                let key = match name.as_str() {
                    "Up" | "Down" | "Left" | "Right" => format!("Arrow{name}"),
                    "Return" => "Enter".into(),
                    "Space" => " ".into(),
                    c if !shift && c.len() == 1 => c.to_lowercase(),
                    _ => name.replace(' ', ""),
                };
                let ty = if matches!(e, KeyDown { .. }) { KEYDOWN } else { KEYUP };
                self.push(ty, |b| {
                    b[..4].copy_from_slice(&code.to_le_bytes());
                    b[4] = *repeat as u8;
                    let n = key.floor_char_boundary(key.len().min(19));
                    b[5..5 + n].copy_from_slice(&key.as_bytes()[..n]);
                })
            }
            TextInput { text, .. } | TextEditing { text, .. } => {
                let ty = if matches!(e, TextInput { .. }) { COMPOSITIONEND } else { COMPOSITIONUPDATE };
                self.push(ty, |b| {
                    let n = text.floor_char_boundary(text.len().min(55));
                    b[..n].copy_from_slice(&text.as_bytes()[..n]);
                })
            }
            MouseMotion { x, y, xrel, yrel, .. } => self.pointer(POINTERMOVE, 1, MOUSE, -1, 0.5 * f32::from(self.buttons.min(1)), (*x, *y), Some((*xrel, *yrel)), v),
            MouseButtonDown { x, y, mouse_btn, .. } | MouseButtonUp { x, y, mouse_btn, .. } => {
                // The web's numbers: left, middle, right; and as bits left, right, middle.
                let button = *mouse_btn as i8 - 1;
                let bit = [1, 4, 2, 8, 16].get(button as usize).copied().unwrap_or(0);
                let down = matches!(e, MouseButtonDown { .. });
                self.buttons = if down { self.buttons | bit } else { self.buttons & !bit };
                self.pointer(if down { POINTERDOWN } else { POINTERUP }, 1, MOUSE, button, if down { 0.5 } else { 0. }, (*x, *y), Some((0., 0.)), v)
            }
            FingerDown { finger_id, x, y, pressure, .. } | FingerUp { finger_id, x, y, pressure, .. } | FingerMotion { finger_id, x, y, pressure, .. } => {
                let (ty, button) = match e {
                    FingerDown { .. } => (POINTERDOWN, 0),
                    FingerUp { .. } => (POINTERUP, 0),
                    _ => (POINTERMOVE, -1),
                };
                if ty == POINTERDOWN {
                    self.fingers.push(*finger_id)
                }
                // Integer scaling can leave an extra pixel on one side.
                let at = (x * v.window_width, y * v.window_height);
                self.pointer(ty, *finger_id as i32, TOUCH, button, *pressure, at, None, v);
                if ty == POINTERUP {
                    self.fingers.retain(|f| f != finger_id)
                }
            }
            PenDown { x, y, .. } => self.pointer(POINTERDOWN, 2, PEN, 0, 0.5, (*x, *y), None, v),
            PenUp { x, y, .. } => self.pointer(POINTERUP, 2, PEN, 0, 0., (*x, *y), None, v),
            PenMotion { x, y, .. } => self.pointer(POINTERMOVE, 2, PEN, -1, 0., (*x, *y), None, v),
            MouseWheel { x, y, .. } => {
                // A notch is 100 pixels, as browsers have it.
                let (dx, dy) = (f64::from(*x) * 100., f64::from(-*y) * 100.);
                self.push(WHEEL, |b| {
                    b[..8].copy_from_slice(&dx.to_le_bytes());
                    b[8..16].copy_from_slice(&dy.to_le_bytes());
                })
            }
            _ => {}
        }
    }
}
/// The buttons of `--input`, by the names it takes.
const NAMES: [(&str, Button); 15] = [
    ("a", Button::South), ("b", Button::East), ("x", Button::West), ("y", Button::North),
    ("lb", Button::LeftShoulder), ("rb", Button::RightShoulder), ("select", Button::Back), ("start", Button::Start),
    ("guide", Button::Guide), ("ls", Button::LeftStick), ("rs", Button::RightStick),
    ("up", Button::DPadUp), ("down", Button::DPadDown), ("left", Button::DPadLeft), ("right", Button::DPadRight),
];
/// Devices with no player: a virtual controller and made-up events put
/// through the same translation, for `--test-input` and `--input`.
pub struct Script {
    /// `--input`: from each frame on, the buttons held.
    plan: Option<Vec<(u32, Vec<Button>)>>,
    /// A wall-clock run turns as many frames as it can, so its plan
    /// follows elapsed time instead, at 60 frames a second.
    pub timed: bool,
    /// The last frame of the plan that was applied.
    reached: Option<u32>,
    input: Input,
    pump: sdl3::EventPump,
    pad: sdl3::joystick::Joystick,
    /// The pad has an accelerometer and a gyroscope.
    motion: bool,
    _sdl: sdl3::Sdl,
}
impl Script {
    /// `--input "60:a,90:,120:right+a"`: A is held from frame 60, nothing
    /// from frame 90, and right with A from frame 120.
    pub fn planned(plan: &str) -> Result<Self> {
        let step = |step: &str| {
            let (frame, held) = step.split_once(':')?;
            let held = held.split('+').filter(|name| !name.is_empty());
            let held = held.map(|name| NAMES.iter().find(|n| n.0 == name).map(|n| n.1)).collect::<Option<_>>()?;
            Some((frame.trim().parse().ok()?, held))
        };
        let plan = plan.split(',').map(step).collect::<Option<_>>();
        let names: Vec<_> = NAMES.iter().map(|n| n.0).collect();
        let plan = plan.with_context(|| format!("--input takes FRAME:BUTTON+BUTTON,... with buttons of {}", names.join(" ")))?;
        Ok(Self { plan: Some(plan), ..Self::new()? })
    }
    pub fn new() -> Result<Self> {
        use sdl3::sys::joystick::*;
        sdl3::hint::set("SDL_VIDEO_DRIVER", "dummy");
        hints();
        let sdl = sdl3::init()?;
        let pump = sdl.event_pump()?;
        let mut desc = SDL_VirtualJoystickDesc::new();
        desc.name = c"Test pad".as_ptr();
        desc.r#type = SDL_JOYSTICK_TYPE_GAMEPAD.0 as u16;
        (desc.vendor_id, desc.product_id, desc.naxes, desc.nbuttons) = (0x045e, 0x0b12, 6, 15);
        let sensors = [sdl3::sys::sensor::SDL_SENSOR_ACCEL, sdl3::sys::sensor::SDL_SENSOR_GYRO].map(|r#type| SDL_VirtualJoystickSensorDesc { r#type, rate: 120. });
        // SDL 3.2's virtual pad corrupts its memory when sent a sensor's
        // reading (seen with 3.2.10 on the Pi), so only a newer one's has them.
        let version = sdl3::version::version();
        let motion = (version.major, version.minor) >= (3, 4);
        if motion {
            (desc.nsensors, desc.sensors) = (2, sensors.as_ptr());
        }
        // SAFETY: SDL copies the descriptor and the name is static.
        let id = unsafe { SDL_AttachVirtualJoystick(&desc) };
        anyhow::ensure!(id.0 != 0, "no virtual controller");
        let pad = sdl.joystick()?.open(id.into())?;
        let mut input = Input::new(&sdl)?;
        // Only the virtual one: the machine may have real controllers too.
        let device = input.subsystem.open(pad.id())?;
        input.pads = [Some(Pad { id: pad.id(), device }), None, None, None];
        input.events.clear();
        input.push(GAMEPADCONNECTED, |_| {});
        Ok(Self { plan: None, timed: false, reached: None, input, pump, pad, motion, _sdl: sdl })
    }
    /// What frame `n` sends: gamepads, events, and readings of the sensors
    /// in `wanted`.
    pub fn frame(&mut self, n: u32, wanted: u8, elapsed_ms: f64) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
        use sdl3::{keyboard::*, mouse::MouseButton};
        let view = View { x: 100., y: 0., scale_x: 2., scale_y: 2., window_width: 1480., window_height: 720. };
        let key = |down: bool, scancode, keycode, keymod| {
            let (timestamp, window_id, which, raw, repeat) = (0, 0, 0, 0, false);
            let (keycode, scancode) = (Some(keycode), Some(scancode));
            if down {
                Event::KeyDown { timestamp, window_id, keycode, scancode, keymod, repeat, which, raw }
            } else {
                Event::KeyUp { timestamp, window_id, keycode, scancode, keymod, repeat, which, raw }
            }
        };
        if let Some(plan) = &self.plan {
            // A slow turn can pass several steps. Apply each once, in order.
            let n = if self.timed { (elapsed_ms * 0.06) as u32 } else { n };
            let reached = self.reached.replace(n);
            for (_, held) in plan.iter().filter(|step| step.0 <= n && reached.is_none_or(|r| step.0 > r)) {
                for (_, button) in NAMES {
                    let _ = self.pad.set_virtual_button(button as u32, held.contains(&button));
                }
            }
            self.pump.pump_events();
            let sensors = self.input.sensors(wanted, elapsed_ms);
            return (self.input.gamepads(elapsed_ms), self.input.events(), sensors);
        }
        let events = match n {
            1 => vec![key(true, Scancode::A, Keycode::A, Mod::NOMOD), key(false, Scancode::A, Keycode::A, Mod::NOMOD), key(true, Scancode::Up, Keycode::Up, Mod::LSHIFTMOD)],
            2 => vec![
                Event::MouseButtonDown { timestamp: 0, window_id: 0, which: 0, mouse_btn: MouseButton::Right, clicks: 1, x: 300., y: 50. },
                Event::MouseButtonUp { timestamp: 0, window_id: 0, which: 0, mouse_btn: MouseButton::Right, clicks: 1, x: 300., y: 50. },
                Event::FingerDown { timestamp: 0, touch_id: 1, finger_id: 7, x: 0.5, y: 0.5, dx: 0., dy: 0., pressure: 0.75, window_id: 0 },
                Event::FingerUp { timestamp: 0, touch_id: 1, finger_id: 7, x: 0.5, y: 0.5, dx: 0., dy: 0., pressure: 0., window_id: 0 },
                Event::PenDown { timestamp: 0, which: 1, window: 0, x: 420., y: 230., eraser: false },
                Event::PenUp { timestamp: 0, which: 1, window: 0, x: 420., y: 230., eraser: false },
                Event::MouseWheel { timestamp: 0, window_id: 0, which: 0, x: 0., y: -1., direction: sdl3::mouse::MouseWheelDirection::Normal, mouse_x: 0., mouse_y: 0., integer_x: 0, integer_y: -1 },
                Event::TextInput { timestamp: 0, window_id: 0, text: "é".into() },
            ],
            3 => {
                let _ = self.pad.set_virtual_button(Button::South as u32, true);
                let _ = self.pad.set_virtual_axis(Axis::LeftX as u32, i16::MIN);
                let _ = self.pad.set_virtual_axis(Axis::TriggerRight as u32, i16::MAX);
                vec![]
            }
            6 => vec![key(true, Scancode::Escape, Keycode::Escape, Mod::NOMOD)],
            _ => vec![],
        };
        // The pad lies flat and turns about its upright axis, faster each frame.
        let readings = [(sdl3::sys::sensor::SDL_SENSOR_ACCEL, [0., 9.81, 0.]), (sdl3::sys::sensor::SDL_SENSOR_GYRO, [0., n as f32 / 10., 0.])];
        for (kind, data) in readings.into_iter().filter(|_| self.motion) {
            // SAFETY: the joystick is open and `data` is three floats.
            unsafe { sdl3::sys::joystick::SDL_SendJoystickVirtualSensorData(self.pad.raw(), kind, u64::from(n), data.as_ptr(), 3) };
        }
        self.pump.pump_events();
        for e in &events {
            self.input.event(e, view)
        }
        let sensors = self.input.sensors(wanted, elapsed_ms);
        (self.input.gamepads(elapsed_ms), self.input.events(), sensors)
    }
}
/// What each writing-system key types with the keyboard's layout now, for
/// the Keyboard Map: letters, digits, punctuation and the two ISO keys.
pub fn layout() -> Vec<(u32, char)> {
    use sdl3::keyboard::{Keycode, Scancode};
    let keys = (4..=39).chain(45..=56).chain([100]);
    keys.filter_map(|code| {
        let key = Keycode::from_scancode(Scancode::from_i32(code)?, Mod::NOMOD, false)?;
        Some((code as u32, char::from_u32(key as u32).filter(|c| !c.is_control())?))
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pause_releases_only_held_devices_once() {
        let mut held = Pressed::default();
        let event = |ty: u32, id: u8| {
            let mut r = [0; EVENT_BYTES];
            r[..4].copy_from_slice(&ty.to_le_bytes());
            r[8] = id;
            r
        };
        held.deliver([event(KEYDOWN, 4), event(KEYDOWN, 5), event(KEYUP, 5),
                      event(POINTERDOWN, 1), event(POINTERMOVE, 1)].concat());
        held.cancel();
        let mut cancel = event(POINTERCANCEL, 1);
        cancel[14] = u8::MAX;
        assert_eq!(held.deliver(vec![]), [cancel, event(KEYUP, 4)].concat());
        held.cancel();
        assert!(held.deliver(vec![]).is_empty());
    }
    #[test]
    fn standard_layout() {
        assert_eq!(stick(-0.1, 0., 10), (0., 0.));
        assert_eq!(stick(-1., 0., 20), (-1., 0.));
        assert!((stick(0.6, 0., 20).0 - 0.5).abs() < 1e-5);
        // A diagonal inside the dead zone of neither axis alone still moves, evenly.
        let (x, y) = stick(0.3, -0.3, 40);
        assert!(x > 0. && x == -y);
        assert_eq!(stick(0.2, 0.2, 40), (0., 0.));
        // A square gate's corner stays within the range.
        assert_eq!(stick(1., 1., 10), (1., 1.));
        assert_eq!(labels(GamepadType::PS5)[3], "Cross");
        assert_eq!(labels(GamepadType::NintendoSwitchPro)[3..], ["B", "A"]);
        assert_eq!(labels(GamepadType::XboxOne), labels(GamepadType::Unknown));
        assert_eq!(BUTTONS[0], Some(Button::South));
        assert_eq!(BUTTONS[8], Some(Button::Back));
        assert_eq!(BUTTONS[16], Some(Button::Guide));
        assert_eq!([axis(i16::MIN), axis(0), axis(i16::MAX)], [-1., 0., 1.]);
        assert_eq!(112 + 17 * 16, GAMEPAD_BYTES);
    }
}
