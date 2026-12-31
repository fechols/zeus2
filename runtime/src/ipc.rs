use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::io::{Read, Write};

#[derive(Serialize, Deserialize)]
pub struct Launch {
    pub locale: String,
    /// Live audio travels independently of frame output.
    pub live: bool,
    pub preview: bool,
    /// Optional developer cap. Physical placement still determines the maximum.
    pub ranks: u8,
    pub width: u32,
    pub height: u32,
    /// The most linear memory the cart may grow to.
    pub memory_bytes: u64,
    /// Available physical memory sampled by the broker before compilation.
    pub available_bytes: u64,
    /// Report every pipeline the cart makes, for its pipeline list.
    pub record_pipelines: bool,
    // XPC services do not inherit the developer's environment.
    #[cfg(all(target_os = "macos", feature = "canary"))]
    pub canary: bool,
    pub software_gpu: bool,
    /// Physical device and driver UUIDs. No sharing in headless or copy mode.
    pub share: Option<([u8; 16], [u8; 16])>,
    /// What each writing-system key types with the player's keyboard
    /// layout: the key's `KeyCode` in `web.h`, and its character.
    pub layout: Vec<(u32, char)>,
}
/// An untrusted request for a fixed-format four-image ring.
#[derive(Serialize, Deserialize, Clone, Copy, Debug)]
pub struct Surface {
    pub width: u32,
    pub height: u32,
    pub mutable: bool,
}
impl Surface {
    pub fn valid(self) -> bool {
        zeus_gpu::share::valid_size(self.width, self.height)
    }
}

/// Only the parent can send a grant. Unix descriptors travel separately.
#[derive(Serialize, Deserialize, Debug)]
pub struct Grant {
    pub generation: u64,
    pub bytes: u64,
    pub memory_type: u32,
    #[cfg(windows)]
    pub handles: [u64; zeus_gpu::share::SLOTS],
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Picture {
    pub generation: u64,
    pub slot: u32,
}
#[derive(Serialize, Deserialize)]
pub struct Frame {
    /// Preferred picture width for this animation turn, or zero to keep it.
    pub width: u32,
    /// A completion turn, with no guest animation or clock advance.
    pub pump: bool,
    /// Last shared image no longer in use by the presenter.
    pub released: u64,
    /// Device commands are acknowledged on the reliable frame channel.
    pub locked: bool,
    pub device_results: Vec<(u32,DeviceResult)>,
    pub elapsed: f64,
    pub quit: bool,
    /// Finish ingesting this tick before dispatch (important for scripted input).
    pub sequence: u64,
}

pub const INPUT_HZ: u64 = 120;
pub const GAMEPAD_BYTES: usize = 384;
pub const MAX_EVENTS: usize = 512;
/// Independent of display cadence. Time in milliseconds since play began.
#[derive(Serialize, Deserialize, Default, Clone)]
pub struct InputTick {
    pub sequence: u64,
    pub timestamp: f64,
    pub hidden: bool,
    pub preview: bool,
    /// Four `Gamepad` records, as `web.h` lays them out.
    #[serde(with = "serde_bytes")]
    pub gamepads: Vec<u8>,
    /// Whole `Event` records of `EVENT_BYTES` each, oldest first.
    #[serde(with = "serde_bytes")]
    pub events: Vec<u8>,
    /// A `SensorReading` of `web.h` for each `SensorType` the cart has
    /// started (`Output::sensors`); one with no timestamp is no reading.
    #[serde(with = "serde_bytes")]
    pub sensors: Vec<u8>,
    pub sampled_sensors: u8,
}

#[derive(Serialize, Deserialize)]
pub struct DeviceOutput {
    #[serde(with = "serde_bytes")]
    pub audio: Vec<u8>,
    pub sensors: u8,
}
/// `sizeof(Event)` in `web.h`.
pub const EVENT_BYTES: usize = 64;
/// Appended event types from `web.h`. Keep existing numbers stable.
pub const VISIBILITYCHANGE: u32 = 14;
pub const PAGEHIDE: u32 = 15;
pub const SENSORACTIVATE: u32 = 16;
pub const SENSORREADING: u32 = 17;
pub const SENSORERROR: u32 = 18;
pub const POINTERLOCKCHANGE: u32 = 19;
pub const POINTERLOCKERROR: u32 = 20;
pub const RESIZE: u32 = 21;
/// How long a game has to save once it is told that it is closing, in milliseconds.
pub const QUIT_GRACE_MS: u64 = 2000;
/// `sizeof(SensorReading)` in `web.h`, and how many `SensorType`s there are.
pub const SENSOR_BYTES: usize = 32;
pub const SENSORS: usize = 2;
/// The stages of a launch, in the order they happen. The console copies
/// the cartridge, the worker verifies it and builds what it declares, and
/// the game then loads until its first picture.
pub mod stage {
    pub const COPY: usize = 0;
    pub const VERIFY: usize = 1;
    pub const COMPILE: usize = 2;
    pub const DEVICE: usize = 3;
    pub const SHADERS: usize = 4;
    pub const PIPELINES: usize = 5;
    pub const GAME: usize = 6;
    pub const COUNT: usize = 7;
}
/// What the worker says on its output while it opens a cartridge: how far
/// the verification is, then the manifest and the sizes of what compiles.
#[derive(Serialize, Deserialize, Debug)]
pub enum Opening {
    Verified(u16),
    Manifest { json: String, program_bytes: u64, pipelines_bytes: u64 },
}
/// Sent once after the guest's initialization, before any frame request.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default)]
pub struct Startup {
    /// Active capacity at launch, before any rank returns from main.
    pub ranks: usize,
    pub ram_budget_bytes: u64,
    pub compile_us: u64,
    pub device_us: u64,
    pub shaders_us: u64,
    pub pipelines_us: u64,
    pub init_us: u64,
}
#[derive(Serialize, Deserialize, Default)]
pub struct Output {
    pub picture_sequence: u64,
    pub pending_pictures: u32,
    pub blocked: bool,
    pub ready: Option<Startup>,
    pub driver: Option<String>,
    /// Pipelines the cart made that its list did not declare.
    pub undeclared_pipelines: u64,
    /// WebGPU errors no scope caught and Web Audio calls refused, so far:
    /// each is in the log.
    pub errors: u64,
    /// `requestPointerLock` is in effect.
    pub pointer_lock: bool,
    pub lock_id: u32,
    /// The on-screen keyboard is asked for (not 0); another number is
    /// another asking.
    pub keyboard: u32,
    /// The sensors started: a bit for each `SensorType`.
    pub sensors: u8,
    /// Override captured when this picture was submitted. Zero uses the manifest.
    pub scaling: u8,
    pub width: u32,
    pub height: u32,
    pub render_us: u64,
    pub readback_us: u64,
    #[serde(skip)]
    pub rgba: Vec<u8>,
    /// A slot in a ring issued to this session. Never a platform handle.
    pub picture: Option<Picture>,
    #[serde(with = "serde_bytes")]
    pub audio: Vec<u8>,
    pub effects: Vec<Effect>,
    /// Every pipeline made so far, as a pipeline list, when that was asked
    /// for and one was made since the last frame.
    #[serde(with = "serde_bytes")]
    pub pipelines: Vec<u8>,
    pub done: bool,
}
#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum DeviceResult { Complete, Preempted, Refused }
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Effect {
    pub reset: bool,
    pub id: u32,
    pub index: u32,
    pub duration: u32,
    pub strong: f32,
    pub weak: f32,
    pub left: f32,
    pub right: f32,
}
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum SaveOp {
    Read, Write, List, Estimate, Mkdir, Remove, Recursive,
}

/// Only Write has a trailing byte plane. Never allocate a quota-sized
/// buffer just to decode an operation or path.
#[derive(Serialize, Deserialize, Debug)]
pub enum Request {
    /// How far one stage of the launch is, of 1000. The console weighs the stages.
    Progress { stage: u8, permille: u16 },
    Exit(u32),
    Save { op: SaveOp, path: String, size: u32 },
    Surface(Surface),
    Choose { discard_demo: bool },
}

pub struct Save {
    pub op: SaveOp,
    pub path: String,
    pub bytes: Vec<u8>,
}

impl Save {
    pub fn receive(mut reader: impl Read, op: SaveOp, path: String, size: u32) -> Result<Self> {
        ensure!(path.len() <= 4096, "excessive save path");
        ensure!(size as usize <= QUOTA && (size == 0 || op == SaveOp::Write), "invalid save payload");
        let mut bytes = vec![0; size as usize];
        reader.read_exact(&mut bytes)?;
        Ok(Self { op, path, bytes })
    }
}

#[derive(Serialize, Deserialize)]
pub enum Reply {
    Data(serde_bytes::ByteBuf),
    Refused,
    Damaged(String),
    Surface(Grant),
    Chosen,
}
pub const QUOTA: usize = 64 << 20;

pub fn write<T: Serialize>(mut w: impl Write, value: &T) -> Result<()> {
    let data = postcard::to_stdvec(value)?;
    w.write_all(&u32::try_from(data.len())?.to_le_bytes())?;
    w.write_all(&data)?;
    w.flush()?;
    Ok(())
}
pub fn read<T: DeserializeOwned>(mut r: impl Read, max: usize) -> Result<T> {
    let mut size = [0; 4];
    r.read_exact(&mut size)?;
    let size = u32::from_le_bytes(size) as usize;
    ensure!(size <= max, "excessive message size");
    let mut data = vec![0; size];
    r.read_exact(&mut data)?;
    let (value, rest) = postcard::take_from_bytes(&data)?;
    ensure!(rest.is_empty(), "trailing IPC data");
    Ok(value)
}

// Keep the small envelope separate from the multi-megabyte pixel plane.
// Validate the dimensions before allocating, including for headless runs.
impl Effect {
    fn valid(&self) -> bool {
        (!self.reset || (self.duration == 0 && [self.strong, self.weak, self.left, self.right] == [0.; 4]))
            && self.id != 0 && self.duration <= 5000 && self.index < 4
            && [self.strong, self.weak, self.left, self.right].iter().all(|v| (0.0..=1.0).contains(v))
    }
}

impl DeviceOutput {
    pub fn receive(r: impl Read) -> Result<Self> {
        let batch: Self = read(r, 128 << 10)?;
        ensure!(batch.audio.len().is_multiple_of(8) && batch.sensors >> SENSORS == 0, "invalid device output");
        Ok(batch)
    }
}

/// The console chooses the packet budget from the outstanding request.
#[derive(Clone, Copy, Debug)]
pub enum Expected {
    Startup,
    Live,
    Headless,
    Recording,
}

impl Output {
    fn image_bytes(&self) -> Result<usize> {
        ensure!(
            (self.width, self.height) == (0, 0) || zeus_gpu::share::valid_size(self.width, self.height),
            "invalid frame dimensions"
        );
        ensure!(self.scaling == 0 || self.picture_sequence != 0 && zeus_cart::Scaling::from_code(self.scaling.into()).is_some(),
            "invalid picture scaling");
        ensure!(
            self.pending_pictures <= zeus_gpu::share::SLOTS as u32
                && self.driver.as_ref().is_none_or(|d| d.len() <= 4096 && !d.chars().any(char::is_control))
                && self.sensors >> SENSORS == 0
                && self.effects.len() <= 32
                && self.effects.iter().all(Effect::valid)
                && self.audio.len() <= 384000
                && self.audio.len().is_multiple_of(8),
            "invalid frame payload"
        );
        if let Some(p) = self.picture {
            ensure!(self.width == 0 && p.slot < zeus_gpu::share::SLOTS as u32 && p.generation != 0,
                "invalid shared picture");
        }
        ensure!((self.picture_sequence != 0) == (self.picture.is_some() || self.width != 0),
            "invalid picture sequence");
        Ok(self.width as usize * self.height as usize * 4)
    }
    pub fn send(&self, mut w: impl Write) -> Result<()> {
        ensure!(
            self.image_bytes()? == self.rgba.len(),
            "invalid frame pixels"
        );
        write(&mut w, self)?;
        w.write_all(&self.rgba)?;
        w.flush()?;
        Ok(())
    }
    pub fn receive(mut r: impl Read, expected: Expected) -> Result<Self> {
        let max = match expected {
            Expected::Startup => 512,
            Expected::Live => 8192,
            Expected::Headless => 400_000, // up to 384,000 bytes of audio
            Expected::Recording => 8 << 20,
        };
        let startup = matches!(expected, Expected::Startup);
        let mut out: Self = read(&mut r, max)?;
        let bytes = out.image_bytes()?;
        ensure!(out.ready.is_some() == startup && (!startup || out.picture_sequence == 0),
            "unexpected worker startup state");
        out.rgba.resize(bytes, 0);
        r.read_exact(&mut out.rgba)?;
        Ok(out)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn reject(out: Output) {
        let mut bytes = Vec::new();
        write(&mut bytes, &out).unwrap();
        assert!(Output::receive(&bytes[..], Expected::Live).is_err());
    }

    #[test]
    fn reject_malformed_envelopes_and_devices() {
        let mut packet = Vec::new();
        write(&mut packet, &1u8).unwrap();
        packet[0] += 1;
        packet.push(2);
        assert!(read::<u8>(&packet[..], 2).is_err());
        assert!(read::<u8>(&u32::MAX.to_le_bytes()[..], 4096).is_err());
        for (n, sensors) in [(1, 0), (8, 4), (131_072, 0)] {
            packet.clear();
            write(&mut packet, &DeviceOutput { audio: vec![0; n], sensors }).unwrap();
            assert!(DeviceOutput::receive(&packet[..]).is_err());
        }
        reject(Output { sensors: 4, ..Default::default() });
        reject(Output { scaling: 2, ..Default::default() });
        reject(Output { picture_sequence: 1, picture: Some(Picture { generation: 1, slot: 0 }), scaling: 6, ..Default::default() });
        reject(Output { driver: Some("gpu\nname".into()), ..Default::default() });
        reject(Output { ready: Some(Startup::default()), ..Default::default() });
        for (generation, slot) in [(0, 0), (1, zeus_gpu::share::SLOTS as u32)] {
            reject(Output { picture_sequence: 1, picture: Some(Picture { generation, slot }), ..Default::default() });
        }
        let mut effect = Effect { reset: false, id: 1, index: 0, duration: 1, strong: 1., weak: 0., left: 0., right: 0. };
        reject(Output { effects: vec![effect.clone(); 33], ..Default::default() });
        for value in [f32::NAN, f32::INFINITY, -0.1, 1.1] {
            effect.strong = value;
            reject(Output { effects: vec![effect.clone()], ..Default::default() });
        }
    }

    #[test]
    fn save_header_controls_the_byte_plane() {
        let mut wire = Vec::new();
        write(&mut wire, &Request::Save { op: SaveOp::Write, path: "a".into(), size: 3 }).unwrap();
        wire.extend_from_slice(b"abc!");
        let mut stream = &wire[..];
        let Request::Save { op, path, size } = read(&mut stream, 4112).unwrap() else { panic!() };
        let save = Save::receive(&mut stream, op, path, size).unwrap();
        assert_eq!(save.bytes, b"abc");
        assert_eq!(stream, b"!");
        for (op, n) in [(SaveOp::List, 1), (SaveOp::Write, u32::MAX), (SaveOp::Read, 2)] {
            assert!(Save::receive(&mut stream, op, "a".into(), n).is_err());
            assert_eq!(stream, b"!");
        }
        assert!(Save::receive(stream, SaveOp::Write, "a".into(), 2).is_err());
    }

    #[test]
    fn bounded_frames() {
        let mut f = Output {
            picture_sequence: 1,
            scaling: 5,
            width: 2,
            height: 1,
            rgba: vec![41; 8],
            ..Default::default()
        };
        let mut bytes = vec![];
        f.send(&mut bytes).unwrap();
        let received = Output::receive(&bytes[..], Expected::Headless).unwrap();
        assert_eq!(received.rgba, f.rgba);
        assert_eq!(received.scaling, f.scaling);
        bytes.pop();
        assert!(Output::receive(&bytes[..], Expected::Headless).is_err());
        f.width = u32::MAX;
        bytes.clear();
        write(&mut bytes, &f).unwrap();
        assert!(Output::receive(&bytes[..], Expected::Headless).is_err());
    }
}
