//! AV1-only WebCodecs for the sandbox. Every handle is opaque and rank-local.
//! The worker never has a guest memory reference or a guest callback.
#![forbid(unsafe_code)]
mod av1;
mod frame;
#[cfg(test)]
mod tests;
mod worker;

use Error::*;
pub use frame::Pixels;
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{
    Arc, Mutex, MutexGuard,
    atomic::{AtomicUsize, Ordering::AcqRel},
};
use worker::{Event, Input, Worker};

pub trait Budget: Send + Sync {
    fn take(&self, pages: u64) -> bool;
    fn give(&self, pages: u64);
}
pub trait Memory {
    fn owner(&self) -> usize;
    fn read(&self, at: u64, len: usize) -> Option<Vec<u8>>;
    fn write(&self, at: u64, bytes: &[u8]) -> bool;
}
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// Errors returned as negative i64 values. See webcodecs.h.
#[derive(Clone, Copy, PartialEq, Debug)]
#[repr(i32)]
enum Error {
    Invalid = 1,
    InvalidState,
    Unsupported,
    Data,
    Busy,
    Quota,
    Encoding,
    // 8 (WC_ABORTED) is delivered by the SDK on cancellation.
    TilesRequired = 9,
}
type R<T> = Result<T, Error>;
struct Charge {
    budget: Arc<dyn Budget>,
    pages: u64,
}
impl Charge {
    fn take(budget: &Arc<dyn Budget>, size: usize) -> R<Self> {
        let pages = (size as u64).div_ceil(65536);
        if !budget.take(pages) {
            return Err(Quota);
        }
        Ok(Self {
            budget: budget.clone(),
            pages,
        })
    }
}
impl Drop for Charge {
    fn drop(&mut self) {
        self.budget.give(self.pages)
    }
}

const CHUNK: usize = 64 << 20;
struct InputPermit {
    total: Arc<AtomicUsize>,
    len: usize,
    _charge: Charge,
}
impl Drop for InputPermit {
    fn drop(&mut self) {
        self.total.fetch_sub(self.len, AcqRel);
    }
}

#[derive(Default)]
struct Handles {
    next: u32,
    decoders: HashMap<(usize, u32), Arc<Worker>>,
    frames: HashMap<(usize, u32), Arc<frame::Picture>>,
}
impl Handles {
    fn id(&mut self) -> R<u32> {
        self.next = self.next.checked_add(1).ok_or(Quota)?;
        Ok(self.next)
    }
    fn insert(&mut self, owner: usize, frame: Arc<frame::Picture>) -> R<u64> {
        if self.frames.len() >= 256 {
            return Err(Quota);
        }
        let id = self.id()?;
        self.frames.insert((owner, id), frame);
        Ok(id.into())
    }
}
pub struct Engine {
    handles: Mutex<Handles>,
    input_bytes: Arc<AtomicUsize>,
    budget: Arc<dyn Budget>,
    workers: Arc<worker::Threads>,
    init: Arc<dyn Fn() + Send + Sync>,
}

impl Engine {
    pub fn new(budget: impl Budget + 'static) -> Self {
        Self {
            handles: Default::default(),
            input_bytes: Default::default(),
            budget: Arc::new(budget),
            workers: Default::default(),
            init: Arc::new(|| {}),
        }
    }
    /// On Linux a worker spawned by a pinned Turbo rank inherits its single
    /// CPU. Restore the game's original CPU mask before starting native jobs.
    pub fn on_worker_start(&mut self, init: impl Fn() + Send + Sync + 'static) {
        self.init = Arc::new(init);
    }
    fn packet(&self, guest: &dyn Memory, at: u64, len: u64) -> R<(Vec<u8>, InputPermit)> {
        if at == 0 || len == 0 || len > CHUNK as u64 {
            return Err(Invalid);
        }
        let len = len as usize;
        let charge = Charge::take(&self.budget, len)?;
        let old = self.input_bytes.fetch_add(len, AcqRel);
        let permit = InputPermit {
            total: self.input_bytes.clone(),
            len,
            _charge: charge,
        };
        if old > (128 << 20) - len {
            return Err(Busy);
        }
        let data = guest.read(at, len).ok_or(Invalid)?;
        Ok((data, permit))
    }
    /// Retain the picture now, so closing the guest handle cannot race a copy.
    pub fn copy_job(&self, owner: usize, id: u32, plane: u32) -> Option<impl FnOnce() -> Option<Pixels> + Send + 'static> {
        let frame = lock(&self.handles).frames.get(&(owner, id))?.clone();
        Some(move || frame.pixels(plane).ok())
    }

    pub fn call(
        &self,
        guest: &dyn Memory,
        op: u32,
        args: &[u64],
        upload: impl FnOnce(u64, u64, bool, &Pixels) -> bool,
    ) -> u64 {
        catch_unwind(AssertUnwindSafe(|| self.dispatch(guest, op, args, upload)))
            .unwrap_or(Err(Encoding))
            .unwrap_or_else(|e| (-(e as i64)) as u64)
    }

    fn dispatch(
        &self,
        g: &dyn Memory,
        op: u32,
        a: &[u64],
        upload: impl FnOnce(u64, u64, bool, &Pixels) -> bool,
    ) -> R<u64> {
        // webcodecs.c's operation numbers and fixed argument counts.
        const COUNTS: [usize; 16] = [0, 8, 8, 1, 1, 6, 1, 1, 1, 1, 2, 1, 1, 4, 4, 3];
        if COUNTS.get(op as usize) != Some(&a.len()) {
            return Err(Invalid);
        }
        let owner = g.owner();
        let word = |i: usize| u32::try_from(a[i]).map_err(|_| Invalid);
        let put = |at: u64, b: &[u8]| {
            if at != 0 && g.write(at, b) {
                Ok(0)
            } else {
                Err(Invalid)
            }
        };
        if op == 0 {
            let mut h = lock(&self.handles);
            if h.decoders.len() >= 4 {
                return Err(Quota);
            }
            let id = h.id()?;
            let worker = Worker::new(&self.budget, self.workers.clone(), self.init.clone())?;
            h.decoders.insert((owner, id), Arc::new(worker));
            return Ok(id.into());
        }
        if op == 15 {
            // Extract configuration from a container's first random access point.
            let (bytes, _permit) = self.packet(g, a[0], a[1])?;
            let (Some(s), true) = av1::inspect(&bytes)? else {
                return Err(Data);
            };
            return put(
                a[2],
                &[s.width, s.height, s.profile, s.level, s.tier, s.mono as u32]
                    .into_iter()
                    .flat_map(u32::to_le_bytes)
                    .collect::<Vec<_>>(),
            );
        }
        let key = (owner, word(0)?);
        let decoder = || {
            lock(&self.handles)
                .decoders
                .get(&key)
                .cloned()
                .ok_or(InvalidState)
        };
        match op {
            1 | 2 => {
                if a[2] > 64 || a[1] == 0 {
                    return Err(Invalid);
                }
                let codec = g.read(a[1], a[2] as usize).ok_or(Invalid)?;
                let config = av1::Config::parse(
                    std::str::from_utf8(&codec).map_err(|_| Invalid)?,
                    word(3)?,
                    word(4)?,
                    word(5)?,
                    word(6)?,
                    word(7)?,
                );
                if op == 1 {
                    return Ok(config.is_ok() as u64);
                }
                decoder()?.configure(config?)?;
            }
            3 => return Ok(decoder()?.status()),
            4 => return Ok(decoder()?.pending() as u64),
            5 => {
                let d = decoder()?;
                if a[1] > 1 || (a[3] as i64) < -1 {
                    return Err(Invalid);
                }
                if d.pending() >= 8 {
                    return Err(Busy);
                }
                let (data, permit) = self.packet(g, a[4], a[5])?;
                d.decode(Input {
                    data,
                    permit,
                    key: a[1] == 1,
                    time: a[2] as i64,
                    duration: a[3] as i64,
                })?;
            }
            6 => decoder()?.flush()?,
            7 => decoder()?.reset()?,
            8 => {
                let d = lock(&self.handles)
                    .decoders
                    .remove(&key)
                    .ok_or(InvalidState)?;
                drop(d);
            }
            9 => {
                // (event kind << 32) | payload, or zero
                let mut h = lock(&self.handles);
                let room = h.frames.len() < 256;
                return Ok(match h.decoders.get(&key).ok_or(InvalidState)?.poll(room) {
                    None => 0,
                    Some(Event::Output(frame)) => (1 << 32) | h.insert(owner, frame)?,
                    Some(Event::Flushed) => 2 << 32,
                    Some(Event::Dequeue) => 3 << 32,
                    Some(Event::Failure(e)) => (4 << 32) | (e as u64),
                });
            }
            12 => {
                lock(&self.handles)
                    .frames
                    .remove(&key)
                    .ok_or(InvalidState)?;
            }
            10 | 11 | 13 | 14 => {
                let frame = lock(&self.handles)
                    .frames
                    .get(&key)
                    .cloned()
                    .ok_or(InvalidState)?;
                match op {
                    10 => return put(a[1], &frame.info()),
                    11 => return lock(&self.handles).insert(owner, frame),
                    13 => {
                        let pixels = frame.pixels(word(1)?)?;
                        if pixels.bytes.len() as u64 > a[3] {
                            return Err(Invalid);
                        }
                        return put(a[2], &pixels.bytes);
                    }
                    _ => {
                        if a[1] == 0 || a[2] == 0 || a[3] == 0 {
                            return Err(Invalid);
                        }
                        let pixels = frame.pixels(word(1)?)?;
                        if !upload(a[2], a[3], a[1] == 4, &pixels) {
                            return Err(Invalid);
                        }
                    }
                }
            }
            _ => return Err(Invalid),
        }
        Ok(0)
    }
}
