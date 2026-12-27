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
    /// The console draws with the GPU of this id and can open pictures
    /// shared with it: none are copied if the cart's GPU is the same.
    pub share: Option<[u8; 16]>,
    /// The player allowed a GPU that is a program (`--software-gpu`).
    pub software_gpu: bool,
    /// What each writing-system key types with the player's keyboard
    /// layout: the key's `KeyCode` in `web.h`, and its character.
    pub layout: Vec<(u32, char)>,
}
/// A picture of the cart's surface that the console can open: an RGBA8
/// Vulkan image on memory of the cart's process (`zeus_gpu::share`).
#[derive(Serialize, Deserialize, Clone, Copy, Debug)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub mutable: bool,
    pub bytes: u64,
    pub handle: u64,
}
#[derive(Serialize, Deserialize)]
pub struct Frame {
    /// A completion turn, with no guest animation or clock advance.
    pub pump: bool,
    /// Last shared image no longer in use by the presenter.
    pub released: u64,
    /// Device commands are acknowledged on the reliable frame channel.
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
}

#[derive(Serialize, Deserialize)]
pub struct DeviceOutput {
    #[serde(with = "serde_bytes")]
    pub audio: Vec<u8>,
    pub sensors: u8,
}
/// `sizeof(Event)` in `web.h`.
pub const EVENT_BYTES: usize = 64;
/// `EVENT_VISIBILITYCHANGE` and `EVENT_PAGEHIDE` in `web.h`.
pub const VISIBILITYCHANGE: u32 = 14;
pub const PAGEHIDE: u32 = 15;
/// How long a game has to save once it is told that it is closing, in milliseconds.
pub const QUIT_GRACE_MS: u64 = 2000;
/// `sizeof(SensorReading)` in `web.h`, and how many `SensorType`s there are.
pub const SENSOR_BYTES: usize = 32;
pub const SENSORS: usize = 2;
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
    pub width: u32,
    pub height: u32,
    pub render_us: u64,
    pub readback_us: u64,
    #[serde(skip)]
    pub rgba: Vec<u8>,
    /// The surface's shared pictures, when the cart has (re)made them:
    /// they replace any before, and `picture` counts among them.
    pub pictures: Vec<Picture>,
    /// The shared picture to show from now on, in place of `rgba`.
    pub picture: Option<u32>,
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
    pub id: u32,
    pub index: u32,
    pub duration: u32,
    pub strong: f32,
    pub weak: f32,
    pub left: f32,
    pub right: f32,
}
#[derive(Serialize, Deserialize)]
pub struct Request {
    pub op: String,
    pub path: String,
    #[serde(with = "serde_bytes")]
    pub bytes: Vec<u8>,
}
#[derive(Serialize, Deserialize)]
pub enum Reply {
    Data(serde_bytes::ByteBuf),
    Refused,
    Damaged(String),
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
    Ok(postcard::from_bytes(&data)?)
}

// Keep the small envelope separate from the multi-megabyte pixel plane.
// Validate the dimensions before allocating, including for headless runs.
impl Output {
    fn image_bytes(&self) -> Result<usize> {
        ensure!(
            self.width <= 4096 && self.height <= 4096 && (self.width == 0) == (self.height == 0),
            "invalid frame dimensions"
        );
        ensure!(
            self.pictures.len() <= 8
                && self.effects.len() <= 32
                && self.audio.len() <= 384000
                && self.audio.len().is_multiple_of(8),
            "invalid frame payload"
        );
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
    pub fn receive(mut r: impl Read) -> Result<Self> {
        let mut out: Self = read(&mut r, 8 << 20)?;
        out.rgba.resize(out.image_bytes()?, 0);
        r.read_exact(&mut out.rgba)?;
        Ok(out)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_frames() {
        let mut f = Output {
            width: 2,
            height: 1,
            rgba: vec![41; 8],
            ..Default::default()
        };
        let mut bytes = vec![];
        f.send(&mut bytes).unwrap();
        assert_eq!(Output::receive(&bytes[..]).unwrap().rgba, f.rgba);
        bytes.pop();
        assert!(Output::receive(&bytes[..]).is_err());
        f.width = u32::MAX;
        bytes.clear();
        write(&mut bytes, &f).unwrap();
        assert!(Output::receive(&bytes[..]).is_err());
    }
}
