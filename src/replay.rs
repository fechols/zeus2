//! Versioned recordings of logical input and animation turns. The broker
//! never deserializes a launch configuration or a save directory from a file.
use crate::saves::Store;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{BufReader, BufWriter, Cursor, Read, Write},
    path::PathBuf,
    sync::{Mutex, OnceLock},
};
use zeus_cart::zstd;
use zeus_runtime::ipc::{self, Frame, InputTick, Save, SaveOp};

#[derive(Default)]
pub struct Options {
    pub record: Option<PathBuf>,
    pub replay: Option<PathBuf>,
    pub saves: bool,
    pub update: bool,
}
static OPTIONS: OnceLock<Options> = OnceLock::new();
pub fn configure(o: Options) {
    let _ = OPTIONS.set(o);
}
pub fn playing() -> bool {
    OPTIONS.get().is_some_and(|o| o.replay.is_some())
}
const MAGIC: &[u8] = b"ZINPUT\0\x01";
#[derive(Serialize, Deserialize)]
enum Event {
    Header {
        game: String,
        hash: String,
        width: u32,
        height: u32,
        hz: u64,
        cap: u8,
        locale: String,
        layout: Vec<(u32, char)>,
        saves: bool,
    },
    Save(String, bool, #[serde(with = "serde_bytes")] Vec<u8>),
    Ranks(usize),
    Tick(InputTick),
    Turn(Frame),
    Reply,
    End,
}
struct Writer {
    file: BufWriter<File>,
    buf: Vec<u8>,
    index: u64,
}
impl Writer {
    fn push(&mut self, e: &Event) -> Result<()> {
        ipc::write(&mut self.buf, e)?;
        if self.buf.len() >= 128 << 10 || matches!(e, Event::End) {
            self.flush()?;
        }
        Ok(())
    }
    fn flush(&mut self) -> Result<()> {
        let mut encoded = vec![];
        zstd::write(&mut encoded, &self.buf)?;
        let mut hash = Sha256::new();
        hash.update(self.index.to_le_bytes());
        hash.update(&encoded);
        self.file.write_all(&(encoded.len() as u32).to_le_bytes())?;
        self.file.write_all(&hash.finalize())?;
        self.file.write_all(&encoded)?;
        self.index += 1;
        self.buf.clear();
        Ok(())
    }
}
struct Reader {
    file: BufReader<File>,
    buf: Cursor<Vec<u8>>,
    index: u64,
    seq: u64,
    time: f64,
    elapsed: f64,
    ended: bool,
    width: u32,
    locked: bool,
    ranks: usize,
}
impl Reader {
    fn event(&mut self, max: usize) -> Result<Event> {
        if self.buf.position() == self.buf.get_ref().len() as u64 {
            let mut size = [0; 4];
            self.file.read_exact(&mut size).context("incomplete recording")?;
            let size = u32::from_le_bytes(size) as usize;
            ensure!(size <= max + 2 * zstd::CHUNK, "oversized recording chunk");
            let mut checksum = [0; 32];
            self.file.read_exact(&mut checksum)?;
            let mut data = vec![0; size];
            self.file.read_exact(&mut data)?;
            let mut hash = Sha256::new();
            hash.update(self.index.to_le_bytes());
            hash.update(&data);
            ensure!(hash.finalize()[..] == checksum, "corrupt recording chunk");
            self.index += 1;
            self.buf = Cursor::new(
                zstd::decode(&data, max + zstd::CHUNK).map_err(|_| anyhow::anyhow!("invalid recording compression"))?,
            );
        }
        ipc::read(&mut self.buf, max)
    }
    fn next(&mut self, tx: Option<&crossbeam_channel::Sender<InputTick>>, pending: bool) -> Result<Option<Frame>> {
        if self.ended {
            return Ok(None);
        }
        loop {
            match self.event(1 << 20)? {
                Event::Tick(t) => {
                    ensure!(
                        !t.preview
                            && t.sequence > self.seq
                            && t.timestamp.is_finite()
                            && t.timestamp >= self.time
                            && (t.gamepads.is_empty() || t.gamepads.len() == 4 * ipc::GAMEPAD_BYTES)
                            && t.events.len().is_multiple_of(ipc::EVENT_BYTES)
                            && t.events.len() <= ipc::MAX_EVENTS * ipc::EVENT_BYTES
                            && (t.sensors.is_empty() || t.sensors.len() == ipc::SENSORS * ipc::SENSOR_BYTES)
                            && t.sampled_sensors < 1 << ipc::SENSORS,
                        "invalid recorded tick"
                    );
                    self.seq = t.sequence;
                    self.time = t.timestamp;
                    if let Some(tx) = tx {
                        tx.send_timeout(t, std::time::Duration::from_secs(2))
                            .context("replay input stalled")?;
                    }
                }
                Event::Reply if pending => return Ok(None),
                Event::Turn(f) if !pending => {
                    ensure!(
                        !f.quit
                            && !f.pump
                            && f.released == 0
                            && f.sequence == self.seq
                            && f.elapsed.is_finite()
                            && f.elapsed >= self.elapsed
                            && f.width <= 65536
                            && f.device_results.len() <= 4096,
                        "invalid recorded frame"
                    );
                    self.elapsed = f.elapsed;
                    self.width = f.width;
                    self.locked = f.locked;
                    return Ok(Some(f));
                }
                Event::End if !pending => {
                    ensure!(
                        self.buf.position() == self.buf.get_ref().len() as u64 && self.file.read(&mut [0])? == 0,
                        "trailing replay data"
                    );
                    self.ended = true;
                    return Ok(None);
                }
                _ => bail!("unexpected recording event"),
            }
        }
    }
}
#[derive(Default)]
pub struct Capture {
    pending: bool,
    writer: Option<Mutex<Writer>>,
    reader: Option<Reader>,
}
impl Capture {
    pub fn start(&mut self, root: PathBuf, id: &str, digest: &str, opts: &mut ipc::Launch) -> Result<Store> {
        let Some(o) = OPTIONS.get() else {
            return Store::open(root);
        };
        self.open(o, root, id, digest, opts)
    }
    fn open(&mut self, o: &Options, root: PathBuf, id: &str, digest: &str, opts: &mut ipc::Launch) -> Result<Store> {
        if let Some(path) = &o.replay {
            let mut file = BufReader::new(File::open(path)?);
            let mut magic = [0; 8];
            file.read_exact(&mut magic)?;
            ensure!(magic == MAGIC, "unknown recording version");
            let mut r = Reader {
                file,
                buf: Default::default(),
                index: 0,
                seq: 0,
                time: 0.,
                elapsed: 0.,
                ended: false,
                width: 0,
                locked: false,
                ranks: 0,
            };
            let Event::Header {
                game,
                hash,
                width,
                height,
                hz,
                cap,
                locale,
                layout,
                saves,
            } = r.event(1 << 20)?
            else {
                bail!("missing recording header")
            };
            ensure!(game == id, "recording is for a different game");
            ensure!(
                hash == digest || o.update,
                "cartridge changed. Use --replay-allow-update to replay a new build of this game"
            );
            ensure!(
                width <= 65536
                    && height <= 65536
                    && hz == ipc::INPUT_HZ
                    && (1..=64).contains(&cap)
                    && layout.len() <= 1024
                    && locale.len() <= 128,
                "invalid recording header"
            );
            opts.width = width;
            opts.height = height;
            opts.ranks = cap;
            opts.locale = locale;
            opts.layout = layout;
            // No writes or reads can reach a real catalog, even on failure.
            let mut store = Store::replay();
            let mut total = 0;
            loop {
                match r.event(if saves { ipc::QUOTA + 8192 } else { 1 << 20 })? {
                    Event::Save(path, dir, bytes) if saves => {
                        total += bytes.len() + path.len();
                        ensure!(
                            total <= ipc::QUOTA + (8 << 20) && path.len() <= 4096 && (!dir || bytes.is_empty()),
                            "snapshot too large"
                        );
                        store.handle(Save {
                            op: if dir { SaveOp::Mkdir } else { SaveOp::Write },
                            path,
                            bytes,
                        })?;
                    }
                    Event::Ranks(n) if (1..=64).contains(&n) => {
                        r.ranks = n;
                        break;
                    }
                    _ => bail!("invalid starting state"),
                }
            }
            self.reader = Some(r);
            Ok(store)
        } else {
            let store = Store::open(root)?;
            let mut file =
                BufWriter::new(File::create_new(o.record.as_ref().unwrap()).context("create a new recording file")?);
            file.write_all(MAGIC)?;
            let mut w = Writer {
                file,
                buf: vec![],
                index: 0,
            };
            w.push(&Event::Header {
                game: id.into(),
                hash: digest.into(),
                width: opts.width,
                height: opts.height,
                hz: ipc::INPUT_HZ,
                cap: opts.ranks,
                locale: opts.locale.clone(),
                layout: opts.layout.clone(),
                saves: o.saves,
            })?;
            w.flush()?;
            if o.saves {
                for (name, bytes) in store.snapshot()? {
                    w.push(&Event::Save(name, bytes.is_none(), bytes.unwrap_or_default()))?;
                }
            }
            self.writer = Some(Mutex::new(w));
            Ok(store)
        }
    }
    pub fn ranks(&self, n: usize) -> Result<()> {
        if let Some(r) = &self.reader {
            ensure!(r.ranks == n, "recorded rank count unavailable");
        }
        if let Some(w) = &self.writer {
            w.lock().unwrap().push(&Event::Ranks(n))?;
        }
        Ok(())
    }
    pub fn tick(&self, t: &InputTick) -> Result<()> {
        if let Some(w) = &self.writer {
            w.lock().unwrap().push(&Event::Tick(t.clone()))?;
        }
        Ok(())
    }
    pub fn frame(&mut self, f: &Frame) -> Result<()> {
        self.pending = true;
        if let Some(w) = &self.writer {
            let mut f = f.clone();
            f.released = 0;
            w.lock().unwrap().push(&Event::Turn(f))?;
        }
        Ok(())
    }
    pub fn next(&mut self, tx: &crossbeam_channel::Sender<InputTick>) -> Result<Option<Frame>> {
        self.reader.as_mut().context("no playback")?.next(Some(tx), false)
    }
    /// A game can wait for a new input tick in the middle of an animation
    /// callback. Replay these samples on the independent pipe after dispatch.
    pub fn dispatched(&mut self, tx: &crossbeam_channel::Sender<InputTick>) -> Result<()> {
        if let Some(r) = &mut self.reader {
            r.next(Some(tx), true)?;
        }
        Ok(())
    }
    // A display pump depends on the current GPU queue. Keep the recorded
    // device state across extra pumps and consume no more recorded input.
    pub fn replay_pump(&self, released: u64) -> Option<Frame> {
        let r = self.reader.as_ref()?;
        Some(Frame {
            width: r.width,
            elapsed: r.elapsed,
            sequence: r.seq,
            locked: r.locked,
            quit: false,
            pump: true,
            released,
            device_results: Vec::new(),
        })
    }
    pub fn reply(&mut self) -> Result<()> {
        if std::mem::take(&mut self.pending)
            && let Some(w) = &self.writer
        {
            w.lock().unwrap().push(&Event::Reply)?;
        }
        Ok(())
    }
    pub fn finish(&mut self) -> Result<()> {
        self.reply()?;
        if let Some(r) = &mut self.reader {
            // Early guest exit must not conceal a truncated final chunk.
            while r.next(None, false)?.is_some() {
                r.next(None, true)?;
            }
        }
        if let Some(w) = self.writer.take() {
            let mut w = w.into_inner().unwrap();
            w.push(&Event::End)?;
            w.file.flush()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn launch() -> ipc::Launch {
        ipc::Launch {
            locale: "en".into(),
            live: false,
            preview: false,
            ranks: 64,
            width: 1280,
            height: 720,
            memory_bytes: 1 << 30,
            available_bytes: 1 << 30,
            record_pipelines: false,
            software_gpu: false,
            share: None,
            layout: vec![],
        }
    }
    fn save(op: SaveOp, bytes: &[u8]) -> Save {
        Save {
            op,
            path: "progress".into(),
            bytes: bytes.to_vec(),
        }
    }
    #[test]
    fn replay_isolated_and_checked() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let base = temp.path().join("primary");
        Store::open(base.clone())?.handle(save(SaveOp::Write, b"start"))?;
        for saves in [false, true] {
            let path = temp.path().join(format!("{saves}.zinput"));
            let o = Options {
                record: Some(path.clone()),
                saves,
                ..Default::default()
            };
            let mut w = Capture::default();
            let mut launch = launch();
            drop(w.open(&o, base.clone(), "game", "build", &mut launch)?);
            w.ranks(1)?;
            w.tick(&InputTick {
                sequence: 1,
                gamepads: vec![0; ipc::GAMEPAD_BYTES * 4],
                ..Default::default()
            })?;
            w.frame(&Frame {
                elapsed: 12.5,
                width: 1024,
                sequence: 1,
                pump: false,
                quit: false,
                released: 7,
                device_results: vec![],
                locked: true,
            })?;
            w.tick(&InputTick {
                sequence: 3,
                timestamp: 24.,
                ..Default::default()
            })?;
            w.reply()?;
            w.finish()?;
            let mut o = Options {
                replay: Some(path.clone()),
                ..Default::default()
            };
            let mut r = Capture::default();
            assert!(r.open(&o, base.clone(), "game", "new", &mut launch).is_err());
            o.update = true;
            assert!(r.open(&o, base.clone(), "other", "new", &mut launch).is_err());
            let mut overlay = r.open(&o, base.clone(), "game", "new", &mut launch)?;
            for discard in [true, false] {
                let err = overlay.choose(discard).unwrap_err();
                assert!(err.to_string().contains("cannot publish saves"));
            }
            let initial = overlay.handle(save(SaveOp::Read, b"")).ok();
            assert_eq!(initial, saves.then(|| b"start".to_vec()));
            overlay.handle(save(SaveOp::Write, b"replay"))?;
            assert_eq!(overlay.handle(save(SaveOp::Read, b""))?, b"replay");
            assert_eq!(Store::open(base.clone())?.handle(save(SaveOp::Read, b""))?, b"start");
            let (tx, rx) = crossbeam_channel::bounded(4);
            assert!(r.ranks(2).is_err());
            r.ranks(1)?;
            let f = r.next(&tx)?.unwrap();
            assert_eq!((f.released, f.elapsed, f.width, f.locked), (0, 12.5, 1024, true));
            assert_eq!(rx.recv()?.sequence, 1);
            assert!(rx.is_empty());
            r.dispatched(&tx)?;
            assert_eq!(rx.recv()?.sequence, 3);
            let pump = r.replay_pump(42).unwrap();
            assert!(pump.pump && pump.locked && pump.device_results.is_empty());
            assert_eq!(
                (pump.sequence, pump.width, pump.elapsed, pump.released),
                (3, 1024, 12.5, 42)
            );
            assert!(r.next(&tx)?.is_none());
            drop(r);
            let mut bytes = std::fs::read(&path)?;
            *bytes.last_mut().unwrap() ^= 1;
            std::fs::write(&path, &bytes)?;
            let mut bad = Capture::default();
            assert!(
                bad.open(&o, base.clone(), "game", "build", &mut launch)
                    .and_then(|_| bad.finish())
                    .is_err()
            );
        }
        Ok(())
    }
}
