//! Per-cartridge asynchronous work. Jobs capture immutable native buffers
//! and owned request data. The event loop copies results to guest memory.
use super::*;
use crate::compression::Stream;
use std::{
    collections::HashMap,
    sync::mpsc::{SendError, Sender, channel},
};

/// The operations one rank may have unfinished at a time. A finished one
/// waits for its rank to collect it and takes no other's place.
const PENDING: usize = 1024;
/// Results in all, collected or not.
const RESULTS: usize = 1 << 16;
pub(super) const QUOTA: u64 = 1;
pub(super) const MISSING: u64 = 2;
pub(super) const INVALID: u64 = 3;
pub(super) const REFUSED: u64 = 4;
pub(super) const ABORTED: u64 = 5;
type Job = Box<dyn FnOnce() + Send>;
// What is queued for a worker is bounded by what its ranks may have unfinished.
fn worker(name: &str) -> Result<Sender<Job>> {
    let (send, recv) = channel::<Job>();
    std::thread::Builder::new().name(name.into()).spawn(move || {
        while let Ok(run) = recv.recv() {
            run()
        }
    })?;
    Ok(send)
}

struct Blob {
    data: Vec<u8>,
    budget: Arc<crate::Budget>,
}
impl AsRef<[u8]> for Blob {
    fn as_ref(&self) -> &[u8] {
        &self.data
    }
}
impl Drop for Blob {
    fn drop(&mut self) {
        self.budget.give(self.data.capacity().div_ceil(65536) as u64);
    }
}

struct Entry {
    owner: usize,
    references: u32,
    bytes: Arc<Blob>,
}
pub(super) enum Value {
    Number(u64),
    Data(Vec<u8>),
    Error(u64),
    Pending,
}
#[derive(Default)]
struct Table {
    next: u32,
    results: HashMap<u32, (usize, Option<[u64; 3]>)>,
    buffers: HashMap<u32, Entry>,
    devices: std::collections::HashSet<u32>,
}
impl Table {
    /// Whether `owner` may begin another operation, leaving `spare` of its own free.
    fn room(&self, owner: usize, spare: usize) -> bool {
        self.results.len() < RESULTS
            && self.results.values().filter(|r| r.0 == owner && r.1.is_none()).count() < PENDING - spare
    }
    fn id(&mut self) -> Option<u32> {
        self.next = self.next.checked_add(1)?;
        Some(self.next)
    }
    fn insert(&mut self, owner: usize, data: Vec<u8>, budget: &Arc<crate::Budget>) -> Option<u32> {
        if self.buffers.len() >= 4096 {
            return None;
        }
        let id = self.id()?;
        if !budget.take(data.capacity().div_ceil(65536) as u64) {
            return None;
        }
        self.buffers.insert(
            id,
            Entry {
                owner,
                references: 1,
                bytes: Arc::new(Blob {
                    data,
                    budget: budget.clone(),
                }),
            },
        );
        Some(id)
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Worker {
    Assets,
    Storage,
    Streams,
    Media,
    Controls,
    Uploads,
    AudioPrep,
}

pub(super) struct Jobs {
    table: Mutex<Table>,
    budget: Arc<crate::Budget>,
    storage: Sender<Job>,
    handoff: Mutex<()>,
    assets: Sender<Job>,
    streams: Sender<Job>,
    media: Sender<Job>,
    controls: Sender<Job>,
    uploads: Sender<Job>,
    pub(super) surfaces: Sender<Job>,
    audio_prep: Sender<Job>,
    writes: AtomicUsize,
    pub closing: AtomicBool,
    pub save_failed: AtomicBool,
}
impl Jobs {
    pub fn new(budget: Arc<crate::Budget>) -> Result<Self> {
        Ok(Self {
            budget,
            table: Mutex::default(),
            storage: worker("storage")?,
            handoff: Mutex::new(()),
            assets: worker("assets")?,
            streams: worker("streams")?,
            media: worker("media-copy")?,
            controls: worker("audio-control")?,
            uploads: worker("gpu-upload")?,
            surfaces: worker("surface")?,
            audio_prep: worker("audio-prepare")?,
            writes: AtomicUsize::new(0),
            closing: AtomicBool::new(false),
            save_failed: AtomicBool::new(false),
        })
    }
    pub fn buffer(&self, owner: usize, id: u32) -> Option<Arc<dyn AsRef<[u8]> + Send + Sync>> {
        Some(
            self.table
                .lock()
                .unwrap()
                .buffers
                .get(&id)
                .filter(|b| b.owner == owner)?
                .bytes
                .clone(),
        )
    }
    /// Stop a released context's mixer on the audio control worker: here, if
    /// that is gone.
    pub fn release_context(&self, close: Job) {
        if let Err(SendError(close)) = self.controls.send(close) {
            close()
        }
    }
    /// Fence asynchronously submitted OPFS operations before exposing the
    /// first playable tick, including on carts with multiple input ranks.
    pub fn choose(&self, shared: &Arc<Shared>) -> Result<()> {
        let _gate = self.handoff.lock().unwrap();
        let (tx, rx) = channel();
        let sh = shared.clone();
        self.storage
            .send(Box::new(move || {
                let demo = sh.program.get().unwrap().demo;
                let _ = tx.send((|| -> Result<()> {
                    let mut guard = sh.broker.lock().unwrap();
                    ipc::write(&mut guard.0, &ipc::Request::Choose { discard_demo: demo })?;
                    ensure!(matches!(ipc::read(&mut guard.1, 32)?, ipc::Reply::Chosen), "cannot activate saves");
                    Ok(())
                })());
            }))
            .map_err(|_| anyhow::anyhow!("storage stopped"))?;
        rx.recv()??;
        shared.preview.store(false, Release);
        Ok(())
    }

    pub fn writing(&self) -> bool {
        self.writes.load(Acquire) != 0
    }
    pub fn device(&self, owner: usize, active: bool) -> u32 {
        let mut t = self.table.lock().unwrap();
        if !t.room(owner, 16) {
            return 0;
        }
        let Some(id) = t.id() else { return 0 };
        if active && !self.closing.load(Acquire) {
            t.results.insert(id, (owner, None));
            t.devices.insert(id);
        } else {
            t.results.insert(id, (owner, Some([REFUSED, 0, 0])));
        }
        id
    }
    pub fn acknowledge(&self, id: u32, result: ipc::DeviceResult) {
        let mut t = self.table.lock().unwrap();
        if t.devices.remove(&id) {
            t.results.get_mut(&id).unwrap().1 = Some(match result {
                ipc::DeviceResult::Complete => [0, 1, 0],
                ipc::DeviceResult::Preempted => [0, 0, 0],
                ipc::DeviceResult::Refused => [REFUSED, 0, 0],
            });
        }
    }
    pub fn close(&self) {
        self.closing.store(true, Release);
        let mut t = self.table.lock().unwrap();
        for id in std::mem::take(&mut t.devices) {
            t.results.get_mut(&id).unwrap().1 = Some([ABORTED, 0, 0]);
        }
    }
    fn finish(&self, id: u32, v: Value) {
        let mut t = self.table.lock().unwrap();
        let Some(&(owner, None)) = t.results.get(&id) else {
            return;
        };
        let result = match v {
            Value::Error(e) => [e, 0, 0],
            Value::Number(n) => [0, n, 0],
            Value::Data(b) => match t.insert(owner, b, &self.budget) {
                Some(key) => [0, key as u64, 1],
                None => [QUOTA, 0, 0],
            },
            Value::Pending => return,
        };
        t.results.insert(id, (owner, Some(result)));
    }

    pub(super) fn submit(
        &self,
        sh: &Arc<Shared>,
        owner: usize,
        worker: Worker,
        f: impl FnOnce(&Shared, u32) -> Result<Value> + Send + 'static,
    ) -> u64 {
        let mut t = self.table.lock().unwrap();
        // Keep slots for storage even when a decoder has saturated the queue.
        let save = worker == Worker::Storage;
        if !t.room(owner, if save { 0 } else { 16 }) {
            return 0;
        }
        let Some(id) = t.id() else { return 0 };
        t.results.insert(id, (owner, None));
        let tx = match worker {
            Worker::Storage => &self.storage,
            Worker::Streams => &self.streams,
            Worker::Media => &self.media,
            Worker::Controls => &self.controls,
            Worker::Uploads => &self.uploads,
            Worker::AudioPrep => &self.audio_prep,
            Worker::Assets => &self.assets,
        };
        if save {
            self.writes.fetch_add(1, AcqRel);
        }
        let shared = sh.clone();
        if tx
            .send(Box::new(move || {
                let job = &shared.jobs;
                let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&shared, id)));
                let value = match res {
                    Ok(Ok(v)) => v,
                    Ok(Err(e)) => {
                        shared.fail(format!("{e:#}"));
                        Value::Error(ABORTED)
                    }
                    Err(_) => {
                        shared.fail("async worker panicked".into());
                        Value::Error(ABORTED)
                    }
                };
                job.finish(id, value);
                if save {
                    job.writes.fetch_sub(1, AcqRel);
                }
            }))
            .is_err()
        {
            if save {
                self.writes.fetch_sub(1, AcqRel);
            }
            t.results.remove(&id);
            return 0;
        }
        id as u64
    }
}

/// (opcode, handle, address, length, offset, option). A result ID and a
/// buffer handle are different capabilities. Neither is a native pointer.
pub(super) fn operation(c: &mut Call<'_>, a: &[u64]) -> Result<u64> {
    let sh = &c.data.shared;
    let jobs = &sh.jobs;
    let owner = c.data.rank;
    let (op, key, ptr, n, off, arg) = (a[0] as u32, a[1] as u32, a[2], a[3] as usize, a[4], a[5]);
    let mut table = jobs.table.lock().unwrap();
    match op {
        0 => {
            // collect once
            let Some(&(o, r)) = table.results.get(&key) else {
                return Ok(0);
            };
            if owner != o {
                return Ok(0);
            }
            let Some(words) = r else { return Ok(1) };
            c.memory
                .write(ptr, &words.into_iter().flat_map(u64::to_le_bytes).collect::<Vec<_>>())?;
            table.results.remove(&key);
            return Ok(2);
        }
        1 => {
            if n > (256 << 20) || n.div_ceil(65536) as u64 > jobs.budget.left() {
                return Ok(0);
            }
            let data = c.memory.snapshot(ptr, n)?;
            return Ok(table.insert(owner, data, &jobs.budget).unwrap_or(0) as u64);
        }
        2..=5 => {
            let Some(e) = table.buffers.get_mut(&key).filter(|e| e.owner == owner) else {
                return Ok(0);
            };
            match op {
                2 => {
                    let Some(refs) = e.references.checked_add(1) else {
                        return Ok(0);
                    };
                    e.references = refs;
                }
                3 => {
                    e.references -= 1;
                    if e.references == 0 {
                        table.buffers.remove(&key);
                    }
                }
                4 => return Ok(e.bytes.data.len() as u64),
                _ => {
                    let b = e.bytes.clone();
                    drop(table);
                    let from = off.min(b.data.len() as u64) as usize;
                    let count = n.min(b.data.len() - from);
                    c.memory.write(ptr, &b.data[from..from + count])?;
                    return Ok(count as u64);
                }
            }
            return Ok(key as u64);
        }
        _ => {}
    }
    let input = table
        .buffers
        .get(&key)
        .filter(|b| b.owner == owner)
        .map(|b| b.bytes.clone());
    drop(table);
    let path = if matches!(op,10..=12|20..=24|43|44) {
        super::web::text(c, ptr, n as u64)?
    } else {
        String::new()
    };
    if op == 30 || op == 31 {
        let mut list = sh.streams.lock().unwrap();
        let Some(s) = Stream::new(key, op == 31) else {
            return Ok(0);
        };
        if list.len() >= compression::STREAMS {
            return Ok(0);
        }
        let id = sh.stream_id.fetch_add(1, Relaxed);
        list.insert(
            (owner, id),
            Arc::new(Mutex::new(Channel {
                codec: s,
                reads: VecDeque::new(),
                closed: false,
            })),
        );
        return Ok(id.into());
    }
    let lane = match op {
        20..=25 => Worker::Storage,
        32..=37 => Worker::Streams,
        40..=42 => Worker::Controls,
        43 | 44 => Worker::AudioPrep,
        _ => Worker::Assets,
    };
    let _gate = (lane == Worker::Storage && sh.launch.preview).then(|| jobs.handoff.lock().unwrap());
    let ticket = jobs.submit(sh, owner, lane, move |s, id| {
        let data = input.as_ref().map(|b| b.data.as_slice());
        let v = match op {
            10..=12 => asset(s, &path, op, off, arg)?,
            13 => Value::Data(fonts::records().to_vec()),
            14 if key == 0 => Value::Data(fonts::bytes().to_vec()),
            15 => Value::Data(
                s.launch
                    .layout
                    .iter()
                    .find(|k| u32::from(k.0) == key)
                    .map(|k| k.1.to_string().into_bytes())
                    .unwrap_or_default(),
            ),
            20..=25 => {
                use ipc::SaveOp;
                let action = match op {
                    20 => SaveOp::Read,
                    21 => SaveOp::Write,
                    22 if arg != 0 => SaveOp::Recursive,
                    22 => SaveOp::Remove,
                    23 => SaveOp::Mkdir,
                    24 => SaveOp::List,
                    _ => SaveOp::Estimate,
                };
                let result = if op == 21 && data.is_none_or(|b| b.len() > ipc::QUOTA) {
                    Value::Error(QUOTA)
                } else {
                    store(s, action, path, if op == 21 { data.unwrap_or_default() } else { &[] })?
                };
                if matches!(op, 21..=23) && matches!(result, Value::Error(_)) && s.jobs.closing.load(Acquire) {
                    s.jobs.save_failed.store(true, Release);
                }
                result
            }
            32..=35 => stream(s, owner, id, op, arg as u32, data, off as usize)?,
            36 | 37 if data.is_some() => through(arg as u32, op == 37, data.unwrap())?,
            43 | 44 => {
                let Some(size) = s.game.file_len(&path) else {
                    return Ok(Value::Error(MISSING));
                };
                if !s.budget.take(MEDIA_PAGES) {
                    return Ok(Value::Error(QUOTA));
                }
                let asset = Arc::new(MediaFile {
                    game: s.game.clone(),
                    budget: s.budget.clone(),
                    size,
                    path,
                });
                if op == 43 {
                    s.audio
                        .open_stream(key.into(), asset, off as usize)
                        .map_or(Value::Error(INVALID), Value::Number)
                } else {
                    zeus_audio::movie_tracks(asset).map_or(Value::Error(INVALID), Value::Data)
                }
            }
            40..=42 => {
                let r = s.audio.control(key, op - 40);
                if r { Value::Number(1) } else { Value::Error(REFUSED) }
            }
            _ => Value::Error(INVALID),
        };
        Ok(v)
    });
    if ticket == 0 && matches!(op, 21..=23) && jobs.closing.load(Acquire) {
        jobs.save_failed.store(true, Release);
    }
    Ok(ticket)
}

const MEDIA_PAGES: u64 = 128;
struct MediaFile {
    game: Game,
    budget: Arc<Budget>,
    size: usize,
    path: String,
}
impl Drop for MediaFile {
    fn drop(&mut self) {
        self.budget.give(MEDIA_PAGES)
    }
}
impl zeus_audio::Asset for MediaFile {
    fn length(&self) -> u64 {
        self.size as u64
    }
    fn read_at(&self, offset: u64, out: &mut [u8]) -> std::io::Result<()> {
        let mut at = 0;
        self.game
            .read_range(&self.path, offset as usize, out.len(), |part| {
                out[at..at + part.len()].copy_from_slice(part);
                at += part.len();
                Ok(())
            })
            .map_err(std::io::Error::other)?;
        if at != out.len() {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        Ok(())
    }
}

fn asset(s: &Shared, url: &str, op: u32, offset: u64, room: u64) -> Result<Value> {
    let (name, query) = url.split_once('?').unwrap_or((url, ""));
    let Some(size) = s.game.file_len(name) else {
        return Ok(Value::Error(MISSING));
    };
    let range = |size: usize| {
        let start = offset.min(size as u64) as usize;
        start..start + (size - start).min(room as usize)
    };
    if let Some(tex) = s.game.manifest.textures.get(name).filter(|_| !query.is_empty()) {
        let mut last = s.fetched.lock().unwrap();
        if last.0 != url {
            let data = s.game.file(name)?;
            let result = if query == "info" {
                let i = tex.info(&data, s.compression)?;
                [
                    super::web::format(&i.format),
                    i.width,
                    i.height,
                    i.levels,
                    i.layers,
                    i.faces,
                ]
                .into_iter()
                .flat_map(u32::to_le_bytes)
                .collect()
            } else {
                let number = |key| {
                    query
                        .split('&')
                        .find_map(|p| p.strip_prefix(key)?.parse().ok())
                        .unwrap_or(0)
                };
                tex.image(&data, s.compression, number("level="), number("layer="))?
            };
            *last = (url.to_string(), Arc::new(result));
        }
        let result = last.1.clone();
        drop(last);
        return Ok(match op {
            11 => Value::Number(result.len() as u64),
            12 => Value::Data(result[range(result.len())].to_vec()),
            _ => Value::Data(result.to_vec()),
        });
    }
    if op == 11 {
        return Ok(Value::Number(size as u64));
    }
    let r = if op == 10 { 0..size } else { range(size) };
    if r.len() > u32::MAX as usize || r.len().div_ceil(65536) as u64 > s.jobs.budget.left() {
        return Ok(Value::Error(QUOTA));
    }
    let mut out = Vec::new();
    if out.try_reserve_exact(r.len()).is_err() {
        return Ok(Value::Error(QUOTA));
    }
    s.game.read_range(name, r.start, r.len(), |part| {
        out.extend(part);
        Ok(())
    })?;
    Ok(Value::Data(out))
}

fn store(s: &Shared, op: ipc::SaveOp, path: String, bytes: &[u8]) -> Result<Value> {
    use ipc::SaveOp;
    let mut guard = s.broker.lock().unwrap();
    ipc::write(&mut guard.0, &ipc::Request::Save { op, path, size: u32::try_from(bytes.len())? })?;
    if !bytes.is_empty() {
        guard.0.write_all(bytes)?;
        guard.0.flush()?;
    }
    Ok(match ipc::read(&mut guard.1, ipc::QUOTA + 4096)? {
        ipc::Reply::Data(b) => match op {
            SaveOp::Read | SaveOp::List => Value::Data(b.into_vec()),
            SaveOp::Estimate => Value::Number(u64::from_le_bytes(b.as_slice().try_into()?)),
            _ => Value::Number(1),
        },
        ipc::Reply::Refused => Value::Error(if matches!(op, SaveOp::Read | SaveOp::List) {
            MISSING
        } else {
            REFUSED
        }),
        ipc::Reply::Damaged(message) => anyhow::bail!(message),
        ipc::Reply::Surface(_) | ipc::Reply::Chosen => bail!("unexpected save response"),
    })
}

pub(super) struct Channel {
    codec: Stream,
    reads: VecDeque<(u32, usize)>,
    closed: bool,
}
fn stream(s: &Shared, owner: usize, id: u32, op: u32, key: u32, data: Option<&[u8]>, room: usize) -> Result<Value> {
    let mut list = s.streams.lock().unwrap();
    let entry = if op == 35 {
        list.remove(&(owner, key))
    } else {
        list.get(&(owner, key)).cloned()
    };
    drop(list);
    let Some(entry) = entry else {
        return Ok(Value::Error(INVALID));
    };
    let mut guard = entry.lock().unwrap();
    let channel = &mut *guard;
    let codec = &mut channel.codec;
    let result = match op {
        32 if !channel.closed && data.is_some() => Value::Number(codec.write(data.unwrap()) as u64),
        33 if !channel.closed => {
            channel.closed = true;
            codec.close();
            Value::Number(1)
        }
        34 if room != 0 => {
            channel.reads.push_back((id, room.min(compression::LIMIT)));
            Value::Pending
        }
        35 => {
            for (r, _) in channel.reads.drain(..) {
                s.jobs.finish(r, Value::Error(ABORTED))
            }
            return Ok(Value::Number(1));
        }
        _ => return Ok(Value::Error(INVALID)),
    };
    while let Some(&(r, n)) = channel.reads.front() {
        let v = match codec.read(n) {
            Some(b) if b.is_empty() && !channel.closed => break,
            Some(b) => Value::Data(b),
            None => Value::Error(INVALID),
        };
        channel.reads.pop_front();
        s.jobs.finish(r, v);
    }
    if let Some(message) = codec.integrity_error() {
        anyhow::bail!(message)
    }
    Ok(result)
}
fn through(fmt: u32, decompress: bool, mut input: &[u8]) -> Result<Value> {
    let Some(mut codec) = Stream::new(fmt, decompress) else {
        return Ok(Value::Error(INVALID));
    };
    let mut out = Vec::new();
    loop {
        let last = input.is_empty();
        let before = (input.len(), out.len());
        if last {
            codec.close()
        } else {
            input = &input[codec.write(input)..]
        }
        loop {
            let b = codec.read(65536);
            if let Some(message) = codec.integrity_error() {
                anyhow::bail!(message)
            }
            let Some(b) = b else { return Ok(Value::Error(INVALID)) };
            if b.is_empty() {
                break;
            }
            if b.len() + out.len() > ipc::QUOTA {
                return Ok(Value::Error(QUOTA));
            }
            out.extend(b)
        }
        if last {
            return Ok(Value::Data(out));
        }
        if before == (input.len(), out.len()) {
            return Ok(Value::Error(INVALID));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_work_keeps_one_charge_and_cannot_cross_ranks() {
        let budget = crate::Budget::new(1);
        let jobs = Jobs::new(budget.clone()).unwrap();
        let id = jobs.table.lock().unwrap().insert(7, vec![42; 1024], &budget).unwrap();
        assert!(jobs.buffer(8, id).is_none());
        let first = jobs.buffer(7, id).unwrap();
        let second = jobs.buffer(7, id).unwrap();
        assert!(Arc::ptr_eq(&first, &second));
        jobs.table.lock().unwrap().buffers.remove(&id);
        drop(first);
        assert_eq!(budget.left(), 0);
        assert_eq!(second.as_ref().as_ref()[0], 42);
        drop(second);
        assert_eq!(budget.left(), 1);
    }

    #[test]
    fn device_commands_settle_once_and_leave_space_for_closing_saves() {
        let jobs = Jobs::new(crate::Budget::new(1)).unwrap();
        let completed = jobs.device(0, true);
        let pending = jobs.device(1, true);
        jobs.acknowledge(completed, ipc::DeviceResult::Complete);
        jobs.acknowledge(completed, ipc::DeviceResult::Refused);
        for _ in 0..PENDING {
            jobs.device(1, true);
        }
        assert_eq!(jobs.device(1, true), 0);
        // One rank's unfinished work takes no room from another, and what
        // has finished and waits to be collected takes none at all.
        assert_ne!(jobs.device(0, true), 0);
        for _ in 0..PENDING {
            let id = jobs.device(2, true);
            assert_ne!(id, 0);
            jobs.acknowledge(id, ipc::DeviceResult::Complete);
        }
        jobs.close();
        let t = jobs.table.lock().unwrap();
        assert_eq!(t.results.len(), 2 * PENDING - 16 + 2);
        assert_eq!(t.results[&completed], (0, Some([0, 1, 0])));
        assert_eq!(t.results[&pending], (1, Some([ABORTED, 0, 0])));
        assert!(t.devices.is_empty());
    }

    #[test]
    fn large_round_trip_drains_each_compression_frame() {
        let input = vec![9u8; (8 << 20) + 3];
        let Value::Data(encoded) = through(3, false, &input).unwrap() else {
            panic!()
        };
        let Value::Data(decoded) = through(3, true, &encoded).unwrap() else {
            panic!()
        };
        assert_eq!(decoded, input);
    }
}
